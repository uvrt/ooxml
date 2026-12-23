//! Owns: a cell's value calculated on demand ([`Calculation`]): the formulas it needs, each
//! once, on a stack of its own (a chain of any length recurses nowhere); a cell that depends
//! on itself; the limit on cells and cancellation.
//!
//! An operand that is not calculated ends its formula at once, before any error beside it is
//! looked at. So whether a cell is calculated, and the first cause where it is not, are the
//! same whichever cell is asked for first and however many threads calculate.
//!
//! Must not: keep a value of a run that was stopped, or recurse.

use crate::functions::{self, number, Choice, Function, Kind, Outcome};
use crate::number::{self as numbers, kept, power, settled};
use crate::parse::{area, Formula, Node, Operator};
use crate::results::{Results, Slot};
use crate::value::{Area, Cell, Cells, ExcelError, Fault, NotCalculated, Reason, Value};
use ooxml_base::Cancel;
use std::sync::Arc;

/// The most characters (UTF-16 units) of a cell's text; what Excel makes of more was not
/// measured.
const MAX_TEXT: usize = 32_767;
/// How many cells are read between two looks at the cancellation.
const CANCEL_EVERY: u64 = 1024;

/// What a host's cell holds.
#[derive(Debug, Clone)]
pub enum Content {
    /// A value.
    Value(Value),
    /// A formula's value as saved, which may not be the one Excel would calculate: what rests
    /// on it says so ([`Calculation::unverified`]).
    Unverified(Value),
    /// A formula ([`Cells::formula`]), and the host's number for it: one a cell, and close
    /// together for cells close together.
    Formula(u64),
    /// Nothing the host tells: the formula that reads it is not calculated
    /// ([`Reason::Withheld`]), and is the cell named for it.
    Withheld,
    /// The host was cancelled while it read the cell: the calculation stops there
    /// ([`Stopped::Cancelled`]).
    Stopped,
}

/// How a calculation runs.
#[derive(Debug, Clone, Copy)]
pub struct Setup {
    /// The most cells read and formulas calculated, a cell counted each time it is read.
    pub cells: u64,
    /// The most bytes of results kept ([`Results::bytes`]).
    pub bytes: usize,
    /// Whether numbers are written as en-US writes them (`.` before decimals): in another
    /// region a number with decimals joined to text is not calculated.
    pub en_us: bool,
}

/// Why a calculation stopped without a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// The caller cancelled it.
    Cancelled,
    /// It would pass [`Setup::cells`] or [`Setup::bytes`].
    Limit,
}

/// An operand on the stack.
#[derive(Debug)]
pub(crate) enum Operand {
    Value(Value),
    /// A cell's value: what a function makes of one differs from an argument's own.
    Cell(Value),
    Area(Area),
}

impl Operand {
    pub(crate) fn value(&self) -> &Value {
        match self {
            Operand::Value(v) | Operand::Cell(v) => v,
            Operand::Area(_) => &Value::Blank,
        }
    }
}

/// A formula being calculated.
struct Frame {
    at: Cell,
    number: u64,
    formula: Arc<Formula>,
    /// Whether a value it read rests on one the host does not vouch for.
    unverified: bool,
    next: usize,
    /// Its first operand on the stack.
    base: usize,
    /// How far a function's ranges are calculated: its argument, and the last cell seen.
    argument: usize,
    seen: Option<Cell>,
}

/// How a formula goes on.
enum Step {
    Next,
    /// It needs this formula's value first, then takes the same step again.
    Needs(Cell, u64),
    /// It needs a cell that needs it.
    Circle(Cell),
    Done(Value),
    /// The host stopped ([`Content::Stopped`]).
    Stopped,
}

/// The cells of one version calculated on demand, each result kept.
pub struct Calculation<'c, C: Cells + ?Sized> {
    cells: &'c C,
    cancel: &'c dyn Cancel,
    setup: Setup,
    results: Results,
    stack: Vec<Operand>,
    read: u64,
}

impl<'c, C: Cells + ?Sized> Calculation<'c, C> {
    /// Nothing calculated yet.
    pub fn new(cells: &'c C, cancel: &'c dyn Cancel, setup: Setup) -> Calculation<'c, C> {
        Calculation {
            cells,
            cancel,
            setup,
            results: Results::default(),
            stack: Vec::new(),
            read: 0,
        }
    }

    /// This calculation with what an earlier one over the same cells found.
    #[must_use]
    pub fn with(self, results: Results) -> Calculation<'c, C> {
        Calculation { results, ..self }
    }

    /// The bytes of what it found.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.results.bytes()
    }

    /// How many cells it read and formulas it calculated ([`Setup::cells`]).
    #[must_use]
    pub fn spent(&self) -> u64 {
        self.read
    }

    /// What it found.
    #[must_use]
    pub fn into_results(self) -> Results {
        self.results
    }

    /// Whether the value of `at` is, or rests on, one the host does not vouch for
    /// ([`Content::Unverified`]); `at` calculated before. Never so for a value not calculated.
    #[must_use]
    pub fn unverified(&self, at: Cell) -> bool {
        match self.cells.cell(at) {
            Content::Unverified(_) => true,
            Content::Formula(number) => self.results.unverified(number),
            Content::Value(_) | Content::Withheld | Content::Stopped => false,
        }
    }

    /// The value of the cell `at`.
    ///
    /// # Errors
    /// [`Stopped`]; the values finished before it stay, nothing half done does.
    pub fn value(&mut self, at: Cell) -> Result<Value, Stopped> {
        let number = match self.look(at, self.cells.cell(at), at, &mut false) {
            Err(Step::Needs(_, number)) => number,
            Ok(value) | Err(Step::Done(value)) => return Ok(value),
            Err(Step::Stopped) => return Err(Stopped::Cancelled),
            Err(Step::Next | Step::Circle(_)) => return Ok(Value::Blank), // nothing is open yet
        };
        let mut frames = Vec::new();
        let result = self.run(at, number, &mut frames);
        for frame in frames {
            self.results.set(frame.number, Slot::Empty, false); // stopped: left open
        }
        self.stack.clear();
        result
    }

    fn run(&mut self, at: Cell, number: u64, frames: &mut Vec<Frame>) -> Result<Value, Stopped> {
        let mut frame = self.open(at, number)?;
        loop {
            let step = match self.advance(&mut frame) {
                Ok(Step::Needs(at, number)) => self.open(at, number).map(|above| {
                    frames.push(std::mem::replace(&mut frame, above));
                    Step::Next
                }),
                Ok(Step::Stopped) => Err(Stopped::Cancelled),
                step => step,
            };
            let value = match step {
                Err(stopped) => {
                    frames.push(frame);
                    return Err(stopped);
                }
                Ok(Step::Next | Step::Needs(..) | Step::Stopped) => continue,
                Ok(Step::Circle(cell)) => {
                    // the circle is the formulas from the one that opened `cell` to this one
                    let open = std::iter::once(&frame).chain(frames.iter().rev()).map(|f| f.at);
                    let first = open.take_while(|at| *at != cell).fold(cell, Cell::min);
                    not(Reason::Circular, "", first)
                }
                Ok(Step::Done(Value::Text(text))) if self.cells.withholds(&text) => not(Reason::Withheld, "", frame.at),
                Ok(Step::Done(value)) => value,
            };
            self.stack.truncate(frame.base);
            // around a circle it would depend on the cell asked for
            let unverified = frame.unverified && !matches!(value, Value::NotCalculated(_));
            self.results.set(frame.number, Slot::Done(value), unverified);
            let Some(below) = frames.pop() else {
                return Ok(match self.results.get(frame.number) {
                    Slot::Done(value) => value.clone(),
                    Slot::Empty | Slot::Open => Value::Blank, // set just above
                });
            };
            frame = below;
        }
    }

    fn open(&mut self, at: Cell, number: u64) -> Result<Frame, Stopped> {
        self.count()?;
        if self.results.bytes() > self.setup.bytes {
            return Err(Stopped::Limit);
        }
        self.results.set(number, Slot::Open, false);
        Ok(Frame {
            at,
            number,
            formula: self.cells.formula(at),
            unverified: false,
            next: 0,
            base: self.stack.len(),
            argument: 0,
            seen: None,
        })
    }

    fn count(&mut self) -> Result<(), Stopped> {
        self.read += 1;
        if self.read > self.setup.cells {
            return Err(Stopped::Limit);
        }
        if self.read.is_multiple_of(CANCEL_EVERY) && self.cancel.is_cancelled() {
            return Err(Stopped::Cancelled);
        }
        Ok(())
    }

    /// What the content of the cell `at` comes to for the formula in `reader`: its value, or
    /// the step to take without one; `unverified` set where it rests on such a value.
    fn look(&self, at: Cell, content: Content, reader: Cell, unverified: &mut bool) -> Result<Value, Step> {
        let value = match content {
            Content::Value(value) => value,
            Content::Unverified(value) => {
                *unverified = true;
                value
            }
            Content::Formula(number) => match self.results.get(number) {
                Slot::Done(value) => {
                    *unverified |= self.results.unverified(number);
                    return calculated(value.clone());
                }
                Slot::Open => return Err(Step::Circle(at)),
                Slot::Empty => return Err(Step::Needs(at, number)),
            },
            Content::Withheld => return Err(Step::Done(not(Reason::Withheld, "", reader))),
            Content::Stopped => return Err(Step::Stopped),
        };
        match value {
            Value::Number(n) => Ok(Value::Number(numbers::flushed(n))),
            value => calculated(value),
        }
    }

    /// The next step of a formula: a node, or its result.
    fn advance(&mut self, frame: &mut Frame) -> Result<Step, Stopped> {
        let Some(node) = frame.formula.nodes.get(frame.next).copied() else {
            let step = self.settle(1, frame)?;
            return Ok(match (step, self.stack.pop()) {
                (Step::Next, Some(Operand::Value(Value::Blank)) | None) => Step::Done(Value::Number(0.0)),
                (Step::Next, Some(operand)) => Step::Done(operand.value().clone()),
                (step, operand) => {
                    self.stack.extend(operand); // the same step again
                    step
                }
            });
        };
        let step = match node {
            Node::Number(n) => self.give(Value::Number(n)),
            Node::Text(index) => self.give(Value::Text(frame.formula.text(index))),
            Node::Bool(b) => self.give(Value::Bool(b)),
            Node::Error(e) => self.give(Value::Error(e)),
            Node::Missing => self.give(Value::Blank),
            Node::Not { reason, name } => Step::Done(not(reason, &frame.formula.text(name), frame.at)),
            Node::Cell { sheet, at } => self.reference(frame, sheet, at, None)?,
            Node::Area { sheet, first, last } => self.reference(frame, sheet, first, Some(last))?,
            Node::Named(name) => {
                let name = frame.formula.text(name);
                match self.cells.named(&name, frame.at) {
                    Ok(area) => self.place(area, frame)?,
                    Err(reason) => Step::Done(not(reason, &name, frame.at)),
                }
            }
            Node::One(operator) => match self.settle(1, frame)? {
                Step::Next => {
                    let result = one(operator, self.top(0));
                    self.finish(1, result, frame.at)
                }
                wait => wait,
            },
            Node::Two { operator, last } => match self.settle(2, frame)? {
                Step::Next => {
                    let result = two(operator, last, self.top(1), self.top(0), self.setup.en_us);
                    self.finish(2, result, frame.at)
                }
                wait => wait,
            },
            Node::Call { function, count } => self.call(frame, function, usize::from(count))?,
            Node::Choose { .. } => return Ok(self.choose(frame, frame.next, None)),
            Node::Chosen { head, index } => {
                let values = match frame.formula.nodes.get(head as usize) {
                    Some(Node::Choose {
                        function:
                            Function {
                                kind: Kind::Choose(c), ..
                            },
                        ..
                    }) => c.values,
                    _ => 0,
                };
                let wait = if index < values {
                    self.settle(1, frame)?
                } else {
                    Step::Next
                };
                return Ok(match wait {
                    Step::Next => self.choose(frame, head as usize, Some(index)),
                    wait => wait,
                });
            }
        };
        if matches!(step, Step::Next) {
            frame.next += 1;
        }
        Ok(step)
    }

    fn give(&mut self, value: Value) -> Step {
        self.stack.push(Operand::Value(value));
        Step::Next
    }

    /// The value `back` places under the top of the stack.
    fn top(&self, back: usize) -> &Value {
        self.stack.iter().rev().nth(back).map_or(&Value::Blank, Operand::value)
    }

    /// The top `count` operands replaced by a result.
    fn finish(&mut self, count: usize, result: Outcome, at: Cell) -> Step {
        self.stack.truncate(self.stack.len().saturating_sub(count));
        match result {
            Ok(value) => self.give(value),
            Err(Fault::Error(error)) => self.give(Value::Error(error)),
            Err(Fault::Unmeasured(input)) => Step::Done(not(Reason::Unmeasured, input, at)),
        }
    }

    fn reference(
        &mut self,
        frame: &mut Frame,
        sheet: Option<u32>,
        first: crate::parse::Corner,
        last: Option<crate::parse::Corner>,
    ) -> Result<Step, Stopped> {
        let sheet = match sheet {
            None => frame.at.sheet,
            Some(prefix) => {
                let prefix = frame.formula.text(prefix);
                match self.cells.sheet(&prefix) {
                    Ok(sheet) => sheet,
                    Err(reason) => return Ok(Step::Done(not(reason, &prefix, frame.at))),
                }
            }
        };
        let last = last.unwrap_or(first).on(sheet, frame.at);
        self.place(area(first.on(sheet, frame.at), last), frame)
    }

    /// An area as an operand; a single cell with its value.
    fn place(&mut self, area: Area, frame: &mut Frame) -> Result<Step, Stopped> {
        if area.first != area.last {
            self.stack.push(Operand::Area(area));
            return Ok(Step::Next);
        }
        self.count()?;
        let content = self.cells.cell(area.first);
        Ok(match self.look(area.first, content, frame.at, &mut frame.unverified) {
            Ok(value) => {
                self.stack.push(Operand::Cell(value));
                Step::Next
            }
            Err(step) => step,
        })
    }

    /// The top `count` operands made values: of a range, the cell in the formula's row or
    /// column (a formula that is no array formula: `#VALUE!` where there is none).
    fn settle(&mut self, count: usize, frame: &mut Frame) -> Result<Step, Stopped> {
        let from = self.stack.len().saturating_sub(count);
        for index in from..self.stack.len() {
            let Some(operand) = self.stack.get_mut(index) else {
                break;
            };
            let value = match operand {
                Operand::Value(_) => continue,
                Operand::Cell(value) => std::mem::replace(value, Value::Blank),
                Operand::Area(area) => match crossing(area, frame.at) {
                    None => Value::Error(ExcelError::Value),
                    Some(cell) => {
                        self.count()?;
                        match self.look(cell, self.cells.cell(cell), frame.at, &mut frame.unverified) {
                            Ok(value) => value,
                            Err(step) => return Ok(step),
                        }
                    }
                },
            };
            if let Some(operand) = self.stack.get_mut(index) {
                *operand = Operand::Value(value);
            }
        }
        Ok(Step::Next)
    }

    fn call(&mut self, frame: &mut Frame, function: &Function, count: usize) -> Result<Step, Stopped> {
        let wait = match function.kind {
            Kind::Over(_) => self.calculate_ranges(frame, count)?,
            _ => self.settle(count, frame)?,
        };
        if !matches!(wait, Step::Next) {
            return Ok(wait);
        }
        let arguments = self
            .stack
            .get(self.stack.len().saturating_sub(count)..)
            .unwrap_or_default();
        let result = match function.kind {
            Kind::Over(run) => run(&|visit| {
                for argument in arguments {
                    match argument {
                        Operand::Value(value) => visit(value, true)?,
                        Operand::Cell(value) => visit(value, false)?,
                        Operand::Area(area) => {
                            let mut seen = None;
                            while let Some((cell, content)) = self.cells.next(area, seen) {
                                if let Ok(value) = self.look(cell, content, frame.at, &mut false) {
                                    visit(&value, false)?;
                                }
                                seen = Some(cell);
                            }
                        }
                    }
                }
                Ok(())
            }),
            Kind::Of(run) => run(arguments),
            Kind::Choose(_) => Ok(Value::Blank), // a node of its own
        };
        Ok(self.finish(count, result, frame.at))
    }

    /// Every formula in the ranges of a function's arguments calculated, from where the frame
    /// was left; the first cell not calculated is the result.
    fn calculate_ranges(&mut self, frame: &mut Frame, count: usize) -> Result<Step, Stopped> {
        let from = self.stack.len().saturating_sub(count);
        while frame.argument < count {
            if let Some(Operand::Area(area)) = self.stack.get(from + frame.argument) {
                let area = *area;
                while let Some((cell, content)) = self.cells.next(&area, frame.seen) {
                    self.count()?;
                    match self.look(cell, content, frame.at, &mut frame.unverified) {
                        Ok(_) => frame.seen = Some(cell),
                        Err(step) => return Ok(step),
                    }
                }
            }
            frame.argument += 1;
            frame.seen = None;
        }
        frame.argument = 0;
        Ok(Step::Next)
    }

    /// The argument a choosing function reads next, or its result: after the argument
    /// `read`, whose value is on the stack.
    fn choose(&mut self, frame: &mut Frame, head: usize, read: Option<u8>) -> Step {
        let Some(Node::Choose {
            function: Function {
                kind: Kind::Choose(chooser),
                ..
            },
            count,
            first,
        }) = frame.formula.nodes.get(head).copied()
        else {
            return Step::Done(not(Reason::Unreadable, "formula", frame.at));
        };
        let choice = (chooser.next)(read.map(|index| (index, self.top(0))), count);
        let (goes_to, given) = match choice {
            Ok(Choice::Argument(index)) => (index, None),
            Ok(Choice::Keep) => (count, None),
            Ok(Choice::Give(value)) => (count, Some(Ok(value))),
            Err(fault) => (count, Some(Err(fault))),
        };
        frame.next = frame
            .formula
            .blocks
            .get(first as usize + usize::from(goes_to))
            .map_or(usize::MAX, |b| *b as usize);
        let taken = usize::from(read.is_some());
        match given {
            Some(result) => self.finish(taken, result, frame.at),
            None => {
                if goes_to < count {
                    self.stack.truncate(self.stack.len().saturating_sub(taken));
                }
                Step::Next
            }
        }
    }
}

/// A value, or the end of the formula that needs it where it is not calculated.
fn calculated(value: Value) -> Result<Value, Step> {
    if matches!(value, Value::NotCalculated(_)) {
        Err(Step::Done(value))
    } else {
        Ok(value)
    }
}

fn not(reason: Reason, name: &str, at: Cell) -> Value {
    Value::NotCalculated(Arc::new(NotCalculated::new(reason, name, at)))
}

/// The cell of a one-column or one-row range in the row or column of `at`.
fn crossing(area: &Area, at: Cell) -> Option<Cell> {
    let (first, last) = (area.first, area.last);
    if first.column == last.column {
        (first.row..=last.row)
            .contains(&at.row)
            .then_some(Cell { row: at.row, ..first })
    } else if first.row == last.row {
        (first.column..=last.column).contains(&at.column).then_some(Cell {
            column: at.column,
            ..first
        })
    } else {
        None
    }
}

fn one(operator: Operator, value: &Value) -> Outcome {
    Ok(match operator {
        Operator::Negate => Value::Number(numbers::flushed(-number(value)?)),
        Operator::Percent => Value::Number(kept(number(value)? / 100.0)?),
        _ => value.clone(),
    })
}

fn two(operator: Operator, last: bool, a: &Value, b: &Value, en_us: bool) -> Outcome {
    let compared = |accept, ordered| functions::compared(a, b, accept, ordered);
    match operator {
        Operator::Join => return join(a, b, en_us),
        Operator::Equal => return compared(|o| o.is_eq(), false),
        Operator::NotEqual => return compared(|o| o.is_ne(), false),
        Operator::Less => return compared(|o| o.is_lt(), true),
        Operator::LessEqual => return compared(|o| o.is_le(), true),
        Operator::Greater => return compared(|o| o.is_gt(), true),
        Operator::GreaterEqual => return compared(|o| o.is_ge(), true),
        _ => {}
    }
    let (a, b) = (number(a)?, number(b)?);
    let near = |result: f64| Ok(if last { settled(a, kept(result)?) } else { kept(result)? });
    Ok(Value::Number(match operator {
        Operator::Add => near(a + b)?,
        Operator::Subtract => near(a - b)?,
        Operator::Multiply => kept(a * b)?,
        Operator::Divide if b == 0.0 => return Err(Fault::Error(ExcelError::DivideByZero)),
        Operator::Divide => kept(a / b)?,
        _ => power(a, b)?,
    }))
}

fn join(a: &Value, b: &Value, en_us: bool) -> Outcome {
    let mut joined = String::new();
    for value in [a, b] {
        match value {
            Value::Text(t) => joined.push_str(t),
            Value::Number(n) => {
                let text = numbers::text(*n);
                if !en_us && text.contains('.') {
                    return Err(Fault::Unmeasured("number_text"));
                }
                joined.push_str(&text);
            }
            Value::Bool(b) => joined.push_str(if *b { "TRUE" } else { "FALSE" }),
            Value::Error(e) => return Err(Fault::Error(*e)),
            Value::Blank | Value::NotCalculated(_) => {}
        }
    }
    if joined.len() > MAX_TEXT && joined.encode_utf16().count() > MAX_TEXT {
        return Err(Fault::Unmeasured("text_length"));
    }
    Ok(Value::Text(joined.into()))
}
