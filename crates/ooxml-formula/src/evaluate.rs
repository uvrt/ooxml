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
use crate::value::{Area, Cell, Cells, ExcelError, Fault, NotCalculated, Reason, Value};
use foldhash::fast::RandomState;
use ooxml_base::Cancel;
use std::collections::HashMap;
use std::sync::Arc;

/// The most characters (UTF-16 units) of a cell's text; what Excel makes of more was not
/// measured.
const MAX_TEXT: usize = 32_767;
/// How many cells are read between two looks at the cancellation.
const CANCEL_EVERY: u64 = 1024;

/// What a host's cell holds.
#[derive(Debug, Clone)]
pub enum Content {
    /// A value, one it does not give included ([`Reason::Withheld`]).
    Value(Value),
    /// A formula.
    Formula(Arc<Formula>),
}

/// How a calculation runs.
#[derive(Debug, Clone, Copy)]
pub struct Setup {
    /// The most cells read and formulas calculated, a cell counted each time it is read.
    pub cells: u64,
    /// Whether numbers are written as en-US writes them (`.` before decimals): in another
    /// region a number with decimals joined to text is not calculated.
    pub en_us: bool,
}

/// Why a calculation stopped without a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// The caller cancelled it.
    Cancelled,
    /// It would pass [`Setup::cells`].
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

enum Slot {
    Open,
    Done(Value),
}

/// A formula being calculated.
struct Frame {
    at: Cell,
    formula: Arc<Formula>,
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
    Needs(Cell, Arc<Formula>),
    /// It needs a cell that needs it.
    Circle(Cell),
    Done(Value),
}

/// The cells of one version calculated on demand, each result kept.
pub struct Calculation<'c, C: Cells + ?Sized> {
    cells: &'c C,
    cancel: &'c dyn Cancel,
    setup: Setup,
    results: HashMap<Cell, Slot, RandomState>,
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
            results: HashMap::default(),
            stack: Vec::new(),
            read: 0,
        }
    }

    /// The value of the cell `at`.
    ///
    /// # Errors
    /// [`Stopped`]; the values finished before it stay, nothing half done does.
    pub fn value(&mut self, at: Cell) -> Result<Value, Stopped> {
        let formula = match self.look(at, self.cells.cell(at)) {
            Err(Step::Needs(_, formula)) => formula,
            Ok(value) | Err(Step::Done(value)) => return Ok(value),
            Err(Step::Next | Step::Circle(_)) => return Ok(Value::Blank), // nothing is open yet
        };
        let mut frames = Vec::new();
        let result = self.run(at, formula, &mut frames);
        if result.is_err() {
            self.results.retain(|_, slot| matches!(slot, Slot::Done(_)));
        }
        self.stack.clear();
        result
    }

    fn run(&mut self, at: Cell, formula: Arc<Formula>, frames: &mut Vec<Frame>) -> Result<Value, Stopped> {
        let mut frame = self.open(at, formula)?;
        loop {
            let value = match self.advance(&mut frame)? {
                Step::Next => continue,
                Step::Needs(at, formula) => {
                    let above = self.open(at, formula)?;
                    frames.push(std::mem::replace(&mut frame, above));
                    continue;
                }
                Step::Circle(cell) => {
                    // the circle is the formulas from the one that opened `cell` to this one
                    let open = std::iter::once(&frame).chain(frames.iter().rev()).map(|f| f.at);
                    let first = open.take_while(|at| *at != cell).fold(cell, Cell::min);
                    not(Reason::Circular, "", first)
                }
                Step::Done(value) => value,
            };
            self.stack.truncate(frame.base);
            match frames.pop() {
                Some(below) => {
                    self.results.insert(frame.at, Slot::Done(value));
                    frame = below;
                }
                None => {
                    self.results.insert(frame.at, Slot::Done(value.clone()));
                    return Ok(value);
                }
            }
        }
    }

    fn open(&mut self, at: Cell, formula: Arc<Formula>) -> Result<Frame, Stopped> {
        self.count()?;
        self.results.insert(at, Slot::Open);
        Ok(Frame {
            at,
            formula,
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

    /// What a cell's content comes to: its value, or the step to take without one.
    fn look(&self, at: Cell, content: Content) -> Result<Value, Step> {
        match content {
            Content::Value(Value::Number(n)) => Ok(Value::Number(numbers::flushed(n))),
            Content::Value(value) => calculated(value),
            Content::Formula(formula) => match self.results.get(&at) {
                Some(Slot::Done(value)) => calculated(value.clone()),
                Some(Slot::Open) => Err(Step::Circle(at)),
                None => Err(Step::Needs(at, formula)),
            },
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
                    Ok(area) => self.place(area)?,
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
        frame: &Frame,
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
        match (first.on(sheet, frame.at), last.unwrap_or(first).on(sheet, frame.at)) {
            (Some(first), Some(last)) => self.place(area(first, last)),
            _ => Ok(self.give(Value::Error(ExcelError::Reference))),
        }
    }

    /// An area as an operand; a single cell with its value.
    fn place(&mut self, area: Area) -> Result<Step, Stopped> {
        if area.first != area.last {
            self.stack.push(Operand::Area(area));
            return Ok(Step::Next);
        }
        self.count()?;
        Ok(match self.look(area.first, self.cells.cell(area.first)) {
            Ok(value) => {
                self.stack.push(Operand::Cell(value));
                Step::Next
            }
            Err(step) => step,
        })
    }

    /// The top `count` operands made values: of a range, the cell in the formula's row or
    /// column (a formula that is no array formula: `#VALUE!` where there is none).
    fn settle(&mut self, count: usize, frame: &Frame) -> Result<Step, Stopped> {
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
                        match self.look(cell, self.cells.cell(cell)) {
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
                                if let Ok(value) = self.look(cell, content) {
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
                    match self.look(cell, content) {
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
