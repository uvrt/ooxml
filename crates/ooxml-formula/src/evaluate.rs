//! Owns: a cell's value calculated on demand ([`Calculation`]): the formulas it needs, each
//! once, on a stack of its own (a chain of any length recurses nowhere); a cell that depends
//! on itself; the limit on cells and cancellation.
//!
//! An operand that is not calculated ends its formula at once, before any error beside it is
//! looked at. So whether a cell is calculated, and the first cause where it is not, are the
//! same whichever cell is asked for first and however many threads calculate.
//!
//! Must not: keep a value of a run that was stopped, or recurse.

use crate::columns::{Column, Want};
use crate::functions::{self, number, Choice, Function, Kind, Outcome, Read};
use crate::number::{self as numbers, kept, power, settled};
use crate::parse::{area, Corner, Formula, Node, Operator};
use crate::results::{Results, Slot};
use crate::text;
use crate::value::{Area, Cell, Cells, ExcelError, Fault, NotCalculated, Reason, Value};
use ooxml_base::Cancel;
use std::sync::Arc;

/// The most characters (UTF-16 units) of a cell's text; what Excel makes of more was not
/// measured.
const MAX_TEXT: usize = 32_767;
/// How many cells are read between two looks at the cancellation.
const CANCEL_EVERY: u64 = 1024;
/// How many characters of text a function that reads for itself goes through for what counts
/// as one more cell read.
const TEXT_A_CELL: usize = 64;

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
    /// The most cells read and formulas calculated, a cell counted each time it is read, and
    /// a long text that is looked into as more than one.
    pub cells: u64,
    /// The most bytes of results kept ([`Results::bytes`]).
    pub bytes: usize,
    /// Whether numbers are written as en-US writes them (`.` before decimals): in another
    /// region a number with decimals joined to text is not calculated.
    pub en_us: bool,
    /// Whether the workbook counts its dates from 1904 (`date1904`).
    pub from_1904: bool,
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
    /// An argument left out: a blank of its own.
    Missing,
    /// A cell's value: what a function makes of one differs from an argument's own.
    Cell(Value),
    /// A reference, a single cell too: read only where its value is needed.
    Area(Area),
}

impl Operand {
    pub(crate) fn value(&self) -> &Value {
        match self {
            Operand::Value(v) | Operand::Cell(v) => v,
            Operand::Missing | Operand::Area(_) => &Value::Blank,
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

/// What ends a function before its result.
pub(crate) enum Halt {
    Fault(Fault),
    /// A formula to calculate first: the function is then run again from its start.
    Step(Step),
    Stopped(Stopped),
}

impl From<Fault> for Halt {
    fn from(fault: Fault) -> Halt {
        Halt::Fault(fault)
    }
}

/// What a function that takes references reads the cells with.
pub(crate) trait Reader {
    /// The formula's own cell.
    fn at(&self) -> Cell;

    fn setup(&self) -> Setup;

    /// An operand's value; of a range, the cell in the formula's row or column.
    fn value(&mut self, operand: &Operand) -> Result<Value, Halt>;

    /// The first stored cell of `area` after `after`.
    fn next(&mut self, area: &Area, after: Option<Cell>) -> Result<Option<(Cell, Value)>, Halt>;

    /// What reading `area` whole finds; for more than [`Want::Cells`], one row or column.
    fn column(&mut self, area: &Area, want: Want) -> Result<Arc<Column>, Halt>;

    /// [`crate::text::like`], its steps counted.
    fn like(&mut self, pattern: &str, text: &str) -> Result<bool, Halt>;

    fn cell(&mut self, at: Cell) -> Result<Value, Halt> {
        self.value(&Operand::Area(Area { first: at, last: at }))
    }
}

/// How a formula goes on.
pub(crate) enum Step {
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
        if result.is_err() {
            self.results.drop_columns(); // one may be read in part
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
            self.results.drop_columns(); // made again when needed
            if self.results.bytes() > self.setup.bytes {
                return Err(Stopped::Limit);
            }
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
        self.count_as(1)
    }

    /// A text gone through, or part of it, so many times: as the cells it takes the time of.
    fn count_text(&mut self, characters: usize) -> Result<(), Halt> {
        let cells = u64::try_from(characters / TEXT_A_CELL).unwrap_or(u64::MAX);
        self.count_as(cells).map_err(Halt::Stopped)
    }

    fn count_value(&mut self, value: &Value) -> Result<(), Halt> {
        match value {
            Value::Text(t) => self.count_text(t.len()),
            _ => Ok(()),
        }
    }

    fn count_as(&mut self, cells: u64) -> Result<(), Stopped> {
        let looks = self.read / CANCEL_EVERY;
        self.read = self.read.saturating_add(cells);
        if self.read > self.setup.cells {
            return Err(Stopped::Limit);
        }
        if self.read / CANCEL_EVERY > looks && self.cancel.is_cancelled() {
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
                (Step::Next, Some(Operand::Value(Value::Blank) | Operand::Missing) | None) => {
                    Step::Done(Value::Number(0.0))
                }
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
            Node::Missing => self.push(Operand::Missing),
            Node::Not { reason, name } => Step::Done(not(reason, &frame.formula.text(name), frame.at)),
            Node::Cell { sheet, at } => self.reference(frame, sheet, at, at),
            Node::Area { sheet, first, last } => self.reference(frame, sheet, first, last),
            Node::Named(name) => {
                let name = frame.formula.text(name);
                match self.cells.named(&name, frame.at) {
                    Ok(area) => self.push(Operand::Area(area)),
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

    fn push(&mut self, operand: Operand) -> Step {
        self.stack.push(operand);
        Step::Next
    }

    fn give(&mut self, value: Value) -> Step {
        self.push(Operand::Value(value))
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

    fn reference(&mut self, frame: &Frame, sheet: Option<u32>, first: Corner, last: Corner) -> Step {
        let sheet = match sheet {
            None => frame.at.sheet,
            Some(prefix) => {
                let prefix = frame.formula.text(prefix);
                match self.cells.sheet(&prefix) {
                    Ok(sheet) => sheet,
                    Err(reason) => return Step::Done(not(reason, &prefix, frame.at)),
                }
            }
        };
        let area = area(first.on(sheet, frame.at), last.on(sheet, frame.at));
        self.push(Operand::Area(area))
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
                Operand::Value(_) | Operand::Missing => continue,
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
            Kind::Read(run) => return self.run_reader(frame, run, count),
            Kind::Of(_) | Kind::Choose(_) => self.settle(count, frame)?,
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
                        Operand::Value(_) | Operand::Missing => visit(argument.value(), true)?,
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
            Kind::Choose(_) | Kind::Read(_) => Ok(Value::Blank), // not run here
        };
        Ok(self.finish(count, result, frame.at))
    }

    /// A function that reads for itself: run again from its start once a formula it needs is
    /// calculated.
    fn run_reader(&mut self, frame: &mut Frame, run: Read, count: usize) -> Result<Step, Stopped> {
        let arguments = self.stack.split_off(self.stack.len().saturating_sub(count));
        let result = run(&mut Reading { run: self, frame }, &arguments);
        Ok(match result {
            Ok(operand) => self.push(operand),
            Err(Halt::Fault(fault)) => self.finish(0, Err(fault), frame.at),
            Err(Halt::Stopped(stopped)) => return Err(stopped),
            Err(Halt::Step(step)) => {
                self.stack.extend(arguments);
                step
            }
        })
    }

    /// Reads on in `area` to its end, or to its first cell that is not calculated.
    fn read_on(&mut self, area: &Area, want: Want, column: &mut Column, frame: &mut Frame) -> Result<(), Halt> {
        if column.whole.is_some_and(|whole| whole >= area.last) {
            return Ok(());
        }
        // the host says of a range's start alone that it may not be read
        let start = self.cells.next(area, None);
        if let Some((cell, content @ (Content::Withheld | Content::Value(Value::NotCalculated(_))))) = start {
            self.count().map_err(Halt::Stopped)?;
            self.look(cell, content, frame.at, &mut false).map_err(Halt::Step)?;
        }
        if column.covers(area.last) {
            return Ok(()); // a cell of it is not calculated
        }
        while let Some((cell, content)) = self.cells.next(area, column.seen) {
            self.count().map_err(Halt::Stopped)?;
            let withheld = matches!(content, Content::Withheld);
            let mut unverified = false;
            match self.look(cell, content, frame.at, &mut unverified) {
                Ok(value) => {
                    self.count_value(&value)?;
                    column.put(area, cell, &value, unverified, want, self.setup.en_us);
                }
                // named for its reader where it is withheld: not the same for the next one
                Err(Step::Done(value)) if !withheld => {
                    column.not = Some((cell, value));
                    return Ok(());
                }
                Err(step) => return Err(Halt::Step(step)),
            }
        }
        column.whole = Some(area.last);
        Ok(())
    }

    /// Every formula in the ranges of a function's arguments calculated, from where the frame
    /// was left; the first cell not calculated is the result. A single cell is its value.
    fn calculate_ranges(&mut self, frame: &mut Frame, count: usize) -> Result<Step, Stopped> {
        let from = self.stack.len().saturating_sub(count);
        while frame.argument < count {
            if let Some(Operand::Area(area)) = self.stack.get(from + frame.argument) {
                let area = *area;
                if area.first == area.last {
                    self.count()?;
                    let content = self.cells.cell(area.first);
                    match self.look(area.first, content, frame.at, &mut frame.unverified) {
                        Ok(value) => {
                            if let Some(operand) = self.stack.get_mut(from + frame.argument) {
                                *operand = Operand::Cell(value);
                            }
                        }
                        Err(step) => return Ok(step),
                    }
                    frame.argument += 1;
                    continue;
                }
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

/// The [`Reader`] of one formula.
struct Reading<'r, 'c, C: Cells + ?Sized> {
    run: &'r mut Calculation<'c, C>,
    frame: &'r mut Frame,
}

impl<C: Cells + ?Sized> Reader for Reading<'_, '_, C> {
    fn at(&self) -> Cell {
        self.frame.at
    }

    fn setup(&self) -> Setup {
        self.run.setup
    }

    fn value(&mut self, operand: &Operand) -> Result<Value, Halt> {
        let Operand::Area(area) = operand else {
            return Ok(operand.value().clone());
        };
        let Some(cell) = crossing(area, self.frame.at) else {
            return Ok(Value::Error(ExcelError::Value));
        };
        self.run.count().map_err(Halt::Stopped)?;
        let content = self.run.cells.cell(cell);
        let value = self.run.look(cell, content, self.frame.at, &mut self.frame.unverified);
        let value = value.map_err(Halt::Step)?;
        self.run.count_value(&value)?;
        Ok(value)
    }

    fn next(&mut self, area: &Area, after: Option<Cell>) -> Result<Option<(Cell, Value)>, Halt> {
        let Some((cell, content)) = self.run.cells.next(area, after) else {
            return Ok(None);
        };
        self.run.count().map_err(Halt::Stopped)?;
        let value = self.run.look(cell, content, self.frame.at, &mut self.frame.unverified);
        let value = value.map_err(Halt::Step)?;
        self.run.count_value(&value)?;
        Ok(Some((cell, value)))
    }

    fn like(&mut self, pattern: &str, text: &str) -> Result<bool, Halt> {
        let mut steps = 0;
        let like = text::like(pattern, text, &mut steps);
        self.run.count_text(steps)?;
        Ok(like?)
    }

    fn column(&mut self, area: &Area, want: Want) -> Result<Arc<Column>, Halt> {
        let name = (area.first, area.last.column, want);
        let mut kept = self.run.results.take_column(name);
        if Arc::get_mut(&mut kept).is_none() && !kept.covers(area.last) {
            kept = Arc::default(); // this function holds it, for a shorter range
        }
        let read = match Arc::get_mut(&mut kept) {
            Some(column) => self.run.read_on(area, want, column, self.frame),
            None => Ok(()), // read whole
        };
        self.run.results.keep_column(name, &kept, self.run.setup.bytes / 4);
        read?;
        if let Some((_, value)) = kept.not.as_ref().filter(|(at, _)| *at <= area.last) {
            return Err(Halt::Step(Step::Done(value.clone())));
        }
        self.frame.unverified |= kept.unverified(area.last);
        Ok(kept)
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

/// The cell of a one-column or one-row range in the row or column of `at`; a single cell
/// wherever it is.
fn crossing(area: &Area, at: Cell) -> Option<Cell> {
    let (first, last) = (area.first, area.last);
    if first == last {
        Some(first)
    } else if first.column == last.column {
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
