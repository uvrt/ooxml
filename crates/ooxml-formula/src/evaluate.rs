//! Owns: a cell's value calculated on demand ([`Calculation`]): the formulas it needs, each
//! once, on a stack of its own (a chain of any length recurses nowhere); a cell that depends
//! on itself; the limit on cells and cancellation.
//!
//! An operand that is not calculated ends its formula at once, before any error beside it is
//! looked at. So whether a cell is calculated, and the first cause where it is not, are the
//! same whichever cell is asked for first and however many threads calculate.
//!
//! An argument calculated as an array goes through the same nodes: before an operation the
//! parser puts a [`Node::Map`], which does it for each element where an operand is of more
//! than one cell.
//!
//! A formula whose saved value the host keeps unless it rests on the clock
//! ([`Setup::keeps`]) is calculated to learn that: it is its saved value where it does not.
//! Where it cannot be calculated, the cells it refers to say it ([`Probe`]).
//!
//! Must not: keep a value of a run that was stopped, or recurse.

use crate::arrays::{self, Array, Charge, Size, View, A_CELL};
use crate::collate::Letters;
use crate::columns::{element, Column, Want};
use crate::formatted::Codes;
use crate::functions::{self, number, Choice, Function, In, Kind, Outcome, Read};
use crate::number::{self as numbers, kept, power, settled};
use crate::parse::{area, Corner, Formula, Node, Operator};
use crate::refer;
use crate::results::{Results, Slot};
use crate::text;
use crate::value::{Area, Cell, Cells, Clock, ExcelError, Fault, Named, NotCalculated, On, Reached, Reason, Value};
use ooxml_base::Cancel;
use ooxml_base::Rests;
use std::rc::Rc;
use std::sync::Arc;

/// How many cells are read between two looks at the cancellation.
const CANCEL_EVERY: u64 = 1024;
/// How many characters of text a function that reads for itself goes through for what counts
/// as one more cell read.
const TEXT_A_CELL: usize = 64;
/// How many defined names, one in the formula of another, are gone into.
const MOST_NAMES: usize = 16;

/// What a host's cell holds.
#[derive(Debug, Clone)]
pub enum Content {
    /// A value.
    Value(Value),
    /// A formula's value as saved, which may not be the one Excel would calculate: what rests
    /// on it says so ([`Calculation::rests`]).
    Unverified(Value),
    /// A value, or why there is none, that rests on the clock.
    Resting(Value),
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
    /// Where the host's alphabet has its accented letters: texts are ordered by it.
    pub letters: Letters,
    /// Whether the host's application is an English one that writes numbers as en-US does: in
    /// another the letters of a format code are others (`jjjj` for `yyyy`), so `TEXT` is not
    /// calculated.
    pub english: bool,
    /// Whether the workbook counts its dates from 1904 (`date1904`).
    pub from_1904: bool,
    /// The moment `TODAY` and `NOW` give; `None`: they are not calculated
    /// ([`Reason::TimeZone`]).
    pub clock: Option<Clock>,
    /// Whether the host keeps saved values unless they rest on the clock ([`Cells::saved`]).
    pub keeps: bool,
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
#[derive(Debug, Clone)]
pub(crate) enum Operand {
    Value(Value),
    /// An argument left out: a blank of its own.
    Missing,
    /// A cell's value: what a function makes of one differs from an argument's own.
    Cell(Value),
    /// A reference, a single cell too: read only where its value is needed.
    Area(Area),
    /// Many values; where one is needed, the first.
    Array(Rc<Array>),
}

impl Operand {
    pub(crate) fn value(&self) -> &Value {
        match self {
            Operand::Value(v) | Operand::Cell(v) => v,
            Operand::Missing | Operand::Area(_) | Operand::Array(_) => &Value::Blank,
        }
    }
}

/// A formula being calculated.
struct Frame {
    at: Cell,
    number: u64,
    formula: Arc<Formula>,
    /// Inside the formula of a defined name: those that name it, the cell's own first, each with
    /// the node after the name.
    names: Vec<(Arc<Formula>, usize)>,
    /// What the values it read rest on.
    on: On,
    /// What is left to learn that from, once it is known not to be calculated.
    probe: Option<Box<Probe>>,
    /// Why it is not.
    cause: Option<Value>,
    next: usize,
    /// Its first operand on the stack.
    base: usize,
    /// How far a function's ranges are calculated: its argument, and the last cell seen.
    argument: usize,
    seen: Option<Cell>,
}

impl Frame {
    /// The cell's own formula again, and `value` as its result: a cause inside a name's formula is
    /// told by the name.
    fn outside(&mut self, value: Value) -> Value {
        let Some((formula, next)) = self.names.drain(..).next() else {
            return value;
        };
        self.formula = formula;
        match &value {
            Value::NotCalculated(cause)
                if cause.at == self.at && !cause.name.is_empty() && cause.reason != Reason::TimeZone =>
            {
                not(cause.reason, &self.name_before(next), self.at)
            }
            _ => value,
        }
    }

    /// The name the node before `next` is.
    fn name_before(&self, next: usize) -> Arc<str> {
        match next.checked_sub(1).and_then(|at| self.formula.nodes.get(at)) {
            Some(Node::Named(name)) => self.formula.text(*name),
            _ => "".into(),
        }
    }

    /// Whether one cell of `area` may not be taken for it: a name's formula is calculated as an
    /// array formula, which takes them all.
    fn takes_all(&self, area: &Area) -> bool {
        !self.names.is_empty() && area.first != area.last
    }
}

/// The cells a formula that is not calculated refers to, looked at for what they rest on.
struct Probe {
    areas: Vec<Area>,
    area: usize,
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

    /// The format codes read.
    fn codes(&mut self) -> &mut Codes;

    /// An operand's value; of a range, the cell in the formula's row or column.
    fn value(&mut self, operand: &Operand) -> Result<Value, Halt>;

    /// The first stored cell of `area` after `after`.
    fn next(&mut self, area: &Area, after: Option<Cell>) -> Result<Option<(Cell, Value)>, Halt>;

    /// `TODAY` (`time`: `NOW`), noted as what the formula rests on.
    fn clock(&mut self, time: bool) -> Result<f64, Halt>;

    /// What reading `area` whole finds; for more than [`Want::Cells`], one row or column.
    fn column(&mut self, area: &Area, want: Want) -> Result<Arc<Column>, Halt>;

    /// An operand by row and column, its range calculated before ([`arrays::views`]).
    fn view<'a>(&mut self, operand: &'a Operand) -> Result<View<'a>, Halt>;

    /// An array to fill, once there is room for it.
    fn array(&mut self, size: Size, held: u32) -> Result<Array, Halt>;

    /// Whether so many bytes more may be held.
    fn room(&mut self, bytes: usize) -> Result<(), Halt>;

    /// Elements gone through, [`A_CELL`] as the one cell they take the time of.
    fn elements(&mut self, count: usize) -> Result<(), Halt>;

    /// [`crate::text::like`], its steps counted.
    fn like(&mut self, pattern: &str, text: &str) -> Result<bool, Halt>;

    /// The sheet a reference's prefix names ([`Cells::sheet`]).
    fn sheet(&self, prefix: &str) -> Result<u32, Reason>;

    /// The cells of a name or a table a text spells ([`Cells::written`]).
    fn written(&self, text: &str) -> Result<Option<Area>, Reason>;

    /// Whether the host does not tell a text ([`Cells::withholds`]).
    fn withholds(&self, text: &str) -> bool;

    /// Whether `SUBTOTAL` leaves a stored cell out ([`Cells::left_out`]).
    fn left_out(&self, at: Cell, by_hand: bool) -> bool;

    /// The end of the formula, not calculated.
    fn refuse(&self, reason: Reason, name: &str) -> Halt {
        Halt::Step(Step::Done(not(reason, name, self.at())))
    }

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
    /// The bytes of the arrays on the stack, those of formulas left open too.
    arrays: Rc<std::cell::Cell<usize>>,
    codes: Codes,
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
            arrays: Rc::default(),
            codes: Codes::default(),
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
    /// ([`Content::Unverified`]), never so for a value not calculated; and what it rests on of
    /// the clock. `at` was calculated before.
    #[must_use]
    pub fn rests(&self, at: Cell) -> (bool, Rests) {
        match self.cells.cell(at) {
            Content::Unverified(_) => (true, Rests::Neither),
            Content::Formula(number) => {
                let on = self.results.on(number);
                (on.unverified, on.rests)
            }
            Content::Resting(_) => (false, Rests::Moment),
            Content::Value(_) | Content::Withheld | Content::Stopped => (false, Rests::Neither),
        }
    }

    /// The value of the cell `at`.
    ///
    /// # Errors
    /// [`Stopped`]; the values finished before it stay, nothing half done does.
    pub fn value(&mut self, at: Cell) -> Result<Value, Stopped> {
        let number = match self.look(at, self.cells.cell(at), at, &mut On::default()) {
            Err(Step::Needs(_, number)) => number,
            Ok(value) | Err(Step::Done(value)) => return Ok(value),
            Err(Step::Stopped) => return Err(Stopped::Cancelled),
            Err(Step::Next | Step::Circle(_)) => return Ok(Value::Blank), // nothing is open yet
        };
        let mut frames = Vec::new();
        let result = self.run(at, number, &mut frames);
        for frame in frames {
            self.results.set(frame.number, Slot::Empty, On::default()); // stopped: left open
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
                Ok(Step::Circle(cell)) => self.circle(&mut frame, frames, cell),
                Ok(Step::Done(Value::Text(text))) if self.cells.withholds(&text) => not(Reason::Withheld, "", frame.at),
                Ok(Step::Done(value)) => value,
            };
            let value = frame.outside(value);
            self.stack.truncate(frame.base);
            let value = match self.kept(&mut frame, value) {
                Some(value) => value,
                None => continue, // its probe is open now
            };
            // around a circle it would depend on the cell asked for
            frame.on.unverified &= !matches!(value, Value::NotCalculated(_));
            self.results.set(frame.number, Slot::Done(value), frame.on);
            let Some(below) = frames.pop() else {
                return Ok(match self.results.get(frame.number) {
                    Slot::Done(value) => value.clone(),
                    Slot::Empty | Slot::Open => Value::Blank, // set just above
                });
            };
            frame = below;
        }
    }

    /// What a circle comes to: the formulas from the one that opened `cell` to `frame`. Where one
    /// of them only looks for what it rests on, it is that one, its cause known, that ends: `frame`
    /// is it then, and those above it are calculated when asked for. So each has the same cause
    /// whichever was asked for first.
    fn circle(&mut self, frame: &mut Frame, frames: &mut Vec<Frame>, cell: Cell) -> Value {
        let from = match frames.iter().rposition(|f| f.at == cell) {
            Some(from) if frame.at != cell => from,
            _ => frames.len(),
        };
        if frame.probe.is_none() {
            let circle = frames.get(from..).unwrap_or_default();
            let Some(probing) = circle.iter().rposition(|f| f.probe.is_some()) else {
                let first = circle.iter().map(|f| f.at).fold(frame.at, Cell::min);
                // whether there is one may rest on what a formula of it chose by
                frame.on.rests = Rests::Moment;
                return not(Reason::Circular, "", first);
            };
            while frames.len() > from + probing {
                self.results.set(frame.number, Slot::Empty, On::default());
                match frames.pop() {
                    Some(below) => *frame = below,
                    None => break,
                }
            }
            self.results.drop_columns(); // one may be read in part
        }
        frame.on.rests = Rests::Moment;
        frame.cause.clone().unwrap_or(Value::Blank)
    }

    /// The result of `frame`, whose calculation came to `value`: its saved value, where the host
    /// keeps that and neither the day nor the moment is behind it. `None`: `frame` goes on, to
    /// learn that from the cells it refers to.
    fn kept(&self, frame: &mut Frame, value: Value) -> Option<Value> {
        if !self.setup.keeps || frame.on.rests != Rests::Neither {
            return Some(value);
        }
        let Some(saved) = self.cells.saved(frame.at) else {
            return Some(value);
        };
        let Value::NotCalculated(cause) = &value else {
            return Some(saved);
        };
        // not to be learned: said, whatever it rests on
        if matches!(cause.reason, Reason::Withheld | Reason::Unreadable) {
            return Some(value);
        }
        if frame.probe.is_none() {
            let areas = self.areas(frame);
            let Some(areas) = areas.filter(|_| !frame.formula.clocked) else {
                frame.on.rests = Rests::Moment;
                return Some(value);
            };
            frame.probe = Some(Box::new(Probe {
                areas,
                area: 0,
                seen: None,
            }));
            frame.cause = Some(value);
            return None;
        }
        frame.on.unverified = true;
        Some(saved)
    }

    /// The cells the formula of `frame` refers to, read or not; `None`: a name of it asks for
    /// the clock.
    fn areas(&self, frame: &Frame) -> Option<Vec<Area>> {
        let sheet_of = |prefix: Option<u32>| match prefix {
            None => Some(frame.at.sheet),
            Some(prefix) => self.cells.sheet(&frame.formula.text(prefix)).ok(),
        };
        let nodes = frame.formula.nodes.iter().chain(&frame.formula.lost);
        let mut areas = Vec::new();
        for node in nodes {
            areas.extend(match *node {
                Node::Cell { sheet, at } => sheet_of(sheet).map(|sheet| {
                    let cell = at.on(sheet, frame.at);
                    Area {
                        first: cell,
                        last: cell,
                    }
                }),
                Node::Area { sheet, first, last } => {
                    sheet_of(sheet).map(|sheet| area(first.on(sheet, frame.at), last.on(sheet, frame.at)))
                }
                Node::Named(name) => {
                    let text = frame.formula.text(name);
                    let reached = || self.cells.reached(&text, frame.at);
                    let named = match self.cells.named(&text, frame.at) {
                        Ok(Named::Cells(area)) => Reached::Cells(area),
                        Ok(Named::Error(_)) => Reached::Nothing,
                        Err(_) => reached(),
                    };
                    match named {
                        Reached::Cells(area) => Some(area),
                        Reached::Nothing => None,
                        Reached::Clock => return None,
                    }
                }
                _ => None,
            });
        }
        Some(areas)
    }

    /// A formula that is not calculated goes on through the cells it refers to, until one rests
    /// on the clock.
    fn probe(&mut self, frame: &mut Frame, probe: &mut Probe) -> Result<Step, Stopped> {
        while let Some(area) = probe.areas.get(probe.area) {
            while let Some((cell, content)) = self.cells.next(area, probe.seen) {
                self.count()?;
                match self.look(cell, content, frame.at, &mut frame.on) {
                    Err(Step::Done(Value::NotCalculated(cause))) if cause.reason == Reason::Withheld => {
                        return Ok(Step::Done(Value::NotCalculated(cause)));
                    }
                    Ok(_) | Err(Step::Done(_)) => probe.seen = Some(cell),
                    Err(step) => return Ok(step),
                }
                if frame.on.rests != Rests::Neither {
                    break;
                }
            }
            if frame.on.rests != Rests::Neither {
                break;
            }
            (probe.area, probe.seen) = (probe.area + 1, None);
        }
        Ok(Step::Done(frame.cause.clone().unwrap_or(Value::Blank)))
    }

    fn open(&mut self, at: Cell, number: u64) -> Result<Frame, Stopped> {
        self.count()?;
        self.room(0)?;
        self.results.set(number, Slot::Open, On::default());
        Ok(Frame {
            at,
            number,
            formula: self.cells.formula(at),
            names: Vec::new(),
            on: On::default(),
            probe: None,
            cause: None,
            next: 0,
            base: self.stack.len(),
            argument: 0,
            seen: None,
        })
    }

    fn room(&mut self, more: usize) -> Result<(), Stopped> {
        let over = |results: &Results| results.bytes() + self.arrays.get() + more > self.setup.bytes;
        if over(&self.results) {
            self.results.drop_columns(); // made again when needed
            if over(&self.results) {
                return Err(Stopped::Limit);
            }
        }
        Ok(())
    }

    fn count(&mut self) -> Result<(), Stopped> {
        self.count_as(1)
    }

    /// A text gone through, or part of it, so many times: as the cells it takes the time of.
    fn count_text(&mut self, characters: usize) -> Result<(), Halt> {
        let cells = u64::try_from(characters / TEXT_A_CELL).unwrap_or(u64::MAX);
        self.count_as(cells).map_err(Halt::Stopped)
    }

    fn count_elements(&mut self, count: usize) -> Result<(), Stopped> {
        self.count_as(u64::try_from(count.div_ceil(A_CELL)).unwrap_or(u64::MAX))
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
    /// the step to take without one; what it rests on added to `on`.
    fn look(&self, at: Cell, content: Content, reader: Cell, on: &mut On) -> Result<Value, Step> {
        let value = match content {
            Content::Value(value) => value,
            Content::Unverified(value) => {
                on.unverified = true;
                value
            }
            Content::Resting(value) => {
                on.rests = Rests::Moment;
                value
            }
            Content::Formula(number) => match self.results.get(number) {
                Slot::Done(value) => {
                    on.add(self.results.on(number));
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
        if let Some(mut probe) = frame.probe.take() {
            let step = self.probe(frame, &mut probe);
            frame.probe = Some(probe);
            return step;
        }
        let Some(node) = frame.formula.nodes.get(frame.next).copied() else {
            return self.end(frame);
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
            Node::Named(name) => return self.named(frame, name),
            Node::Between => {
                let result = match (self.stack.pop(), self.stack.pop()) {
                    (Some(last), Some(first)) => refer::between(&first, &last),
                    _ => Err(Fault::Unmeasured("argument")),
                };
                match result {
                    Ok(area) => self.push(Operand::Area(area)),
                    Err(fault) => self.finish(0, Err(fault), frame.at),
                }
            }
            Node::One(operator) => match self.settle(1, frame)? {
                Step::Next => {
                    let result = one(operator, self.top(0));
                    self.finish(1, result, frame.at)
                }
                wait => wait,
            },
            Node::Map(count) => return self.map(frame, usize::from(count)),
            Node::Two { operator, last } => match self.settle(2, frame)? {
                Step::Next => {
                    let result = two(operator, last, self.top(1), self.top(0), &self.setup);
                    self.finish(2, result, frame.at)
                }
                wait => wait,
            },
            Node::Call { function, count } => self.call(frame, function, usize::from(count))?,
            Node::Choose { .. } => return Ok(self.choose(frame, frame.next, None)),
            Node::Chosen { head, index } => {
                let reads = match frame.formula.nodes.get(head as usize) {
                    Some(Node::Choose {
                        function:
                            Function {
                                kind: Kind::Choose(c), ..
                            },
                        count,
                        ..
                    }) => (c.reads)(index, *count),
                    _ => false,
                };
                let wait = if reads { self.settle(1, frame)? } else { Step::Next };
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

    /// The end of a formula: of a name's, the one that names it goes on with the reference or
    /// the constant it came to; of the cell's, its value.
    fn end(&mut self, frame: &mut Frame) -> Result<Step, Stopped> {
        if let Some((formula, next)) = frame.names.pop() {
            let of = std::mem::replace(&mut frame.formula, formula);
            frame.next = next;
            // of a name that is another name, what that one came to
            let constant = || of.constant() || matches!(*of.nodes, [Node::Named(_)]);
            return Ok(match self.stack.last() {
                Some(Operand::Area(_) | Operand::Value(Value::Error(_))) => Step::Next,
                Some(Operand::Value(_)) if constant() => Step::Next,
                _ => Step::Done(not(Reason::Reference, &frame.name_before(next), frame.at)),
            });
        }
        let step = self.settle(1, frame)?;
        Ok(match (step, self.stack.pop()) {
            (Step::Next, Some(Operand::Value(Value::Blank) | Operand::Missing) | None) => {
                Step::Done(Value::Number(0.0))
            }
            (Step::Next, Some(operand)) => Step::Done(operand.value().clone()),
            (step, operand) => {
                self.stack.extend(operand); // the same step again
                step
            }
        })
    }

    /// What a defined name or a structured reference stands for: cells, an error, or a formula
    /// gone into.
    fn named(&mut self, frame: &mut Frame, name: u32) -> Result<Step, Stopped> {
        let name = frame.formula.text(name);
        let reason = match self.cells.named(&name, frame.at) {
            Ok(named) => {
                frame.next += 1;
                return Ok(self.push(match named {
                    Named::Cells(area) => Operand::Area(area),
                    Named::Error(error) => Operand::Value(Value::Error(error)),
                }));
            }
            Err(Reason::Withheld) => return Ok(Step::Done(not(Reason::Withheld, "", frame.at))),
            Err(reason) => reason,
        };
        let Some(formula) = self.cells.name_formula(&name, frame.at) else {
            return Ok(Step::Done(not(reason, &name, frame.at)));
        };
        if frame.names.len() == MOST_NAMES {
            return Ok(Step::Done(not(Reason::Unreadable, "depth", frame.at)));
        }
        self.count()?;
        let named = std::mem::replace(&mut frame.formula, formula);
        frame.names.push((named, frame.next + 1));
        frame.next = 0;
        Ok(Step::Next)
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
                Operand::Array(array) if frame.names.is_empty() => View::Array(array).get(0, 0),
                Operand::Array(_) => return Ok(not_one(frame.at)),
                Operand::Area(area) if frame.takes_all(area) => return Ok(not_one(frame.at)),
                Operand::Area(area) => match crossing(area, frame.at) {
                    None => Value::Error(ExcelError::Value),
                    Some(cell) => {
                        self.count()?;
                        match self.look(cell, self.cells.cell(cell), frame.at, &mut frame.on) {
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
            Kind::Read(run) | Kind::Refer(run) => return self.run_reader(frame, run, count),
            Kind::Of(_) | Kind::Choose(_) => self.settle(count, frame)?,
        };
        if !matches!(wait, Step::Next) {
            return Ok(wait);
        }
        let from = self.stack.len().saturating_sub(count);
        for index in from..self.stack.len() {
            if let Some(Operand::Array(array)) = self.stack.get(index) {
                let elements = array.size().elements();
                self.count_elements(elements)?;
            }
        }
        let cancelled = std::cell::Cell::new(false);
        let arguments = self.stack.get(from..).unwrap_or_default();
        let result = match function.kind {
            Kind::Over(run) => run(&|visit| {
                for argument in arguments {
                    match argument {
                        Operand::Value(_) | Operand::Missing => visit(argument.value(), true)?,
                        Operand::Cell(value) => visit(value, false)?,
                        Operand::Array(array) => array.visit(&mut |value, done| {
                            if done % (CANCEL_EVERY * 8) == 0 && self.cancel.is_cancelled() {
                                cancelled.set(true);
                                return Err(Fault::Unmeasured("")); // told below
                            }
                            visit(value, false)
                        })?,
                        Operand::Area(area) => {
                            let mut seen = None;
                            while let Some((cell, content)) = self.cells.next(area, seen) {
                                if let Ok(value) = self.look(cell, content, frame.at, &mut On::default()) {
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
            Kind::Choose(_) | Kind::Read(_) | Kind::Refer(_) => Ok(Value::Blank), // not run here
        };
        if cancelled.get() {
            return Err(Stopped::Cancelled);
        }
        Ok(self.finish(count, result, frame.at))
    }

    /// A function that reads for itself: run again from its start once a formula it needs is
    /// calculated.
    fn run_reader(&mut self, frame: &mut Frame, run: Read, count: usize) -> Result<Step, Stopped> {
        let arguments = self.stack.split_off(self.stack.len().saturating_sub(count));
        let result = run(&mut Reading { run: self, frame }, &arguments);
        self.given(result, arguments, None, frame)
    }

    /// What a function that reads for itself gave, or how it goes on: its arguments, and what
    /// it made of them so far, are then on the stack again.
    fn given(
        &mut self,
        result: Result<Operand, Halt>,
        arguments: Vec<Operand>,
        made: Option<Array>,
        frame: &Frame,
    ) -> Result<Step, Stopped> {
        Ok(match result {
            Ok(operand) => self.push(operand),
            Err(Halt::Fault(fault)) => self.finish(0, Err(fault), frame.at),
            Err(Halt::Stopped(stopped)) => return Err(stopped),
            Err(Halt::Step(step)) => {
                self.stack.extend(arguments);
                self.stack.extend(made.map(|made| Operand::Array(Rc::new(made))));
                step
            }
        })
    }

    /// The operation after a [`Node::Map`]: done here for each element, where an operand it is
    /// done so for is of more than one cell; else it is the next step.
    fn map(&mut self, frame: &mut Frame, count: usize) -> Result<Step, Stopped> {
        let unfinished = |operand: &mut Operand| matches!(operand, Operand::Array(array) if !array.whole());
        let made = self.stack.pop_if(unfinished);
        let mut made = made.and_then(|operand| match operand {
            Operand::Array(array) => Rc::into_inner(array),
            _ => None,
        });
        let node = frame.formula.nodes.get(frame.next + 1).copied();
        let within = match node {
            Some(Node::Call { function, .. }) => function.within,
            _ => |_| In::Each,
        };
        let from = self.stack.len().saturating_sub(count);
        let mut operands = (0..=u8::MAX).zip(self.stack.iter().skip(from));
        if !operands.any(|(index, operand)| arrays::by_element(within(index), operand)) {
            frame.next += 1;
            return Ok(Step::Next);
        }
        let operands = self.stack.split_off(from);
        let setup = self.setup;
        let reading = &mut Reading { run: self, frame };
        let value = |outcome: Outcome| Ok(Operand::Value(outcome?));
        let done = match node {
            Some(Node::One(operator)) => arrays::each(reading, &operands, within, true, &mut made, |_, v| match v {
                [a] => value(one(operator, a.value())),
                _ => value(Ok(Value::Blank)),
            }),
            Some(Node::Two { operator, last }) => {
                arrays::each(reading, &operands, within, true, &mut made, |_, v| match v {
                    [a, b] => value(two(operator, last, a.value(), b.value(), &setup)),
                    _ => value(Ok(Value::Blank)),
                })
            }
            Some(Node::Call { function, .. }) => match function.kind {
                Kind::Of(run) => arrays::each(reading, &operands, within, false, &mut made, |_, v| value(run(v))),
                Kind::Read(run) => arrays::each(reading, &operands, within, false, &mut made, run),
                Kind::Over(_) | Kind::Choose(_) | Kind::Refer(_) => Err(Fault::Unmeasured("array_argument").into()),
            },
            _ => Err(Fault::Unmeasured("array_argument").into()),
        };
        let result = match (done, made.take()) {
            (Ok(()), Some(array)) => Ok(Operand::Array(Rc::new(array))),
            (Ok(()), None) => Ok(Operand::Missing),
            (Err(halt), left) => {
                made = left;
                Err(halt)
            }
        };
        let step = self.given(result, operands, made, frame)?;
        if matches!(step, Step::Next) {
            frame.next += 2;
        }
        Ok(step)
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
            self.look(cell, content, frame.at, &mut On::default())
                .map_err(Halt::Step)?;
        }
        if column.covers(area.last) {
            return Ok(()); // a cell of it is not calculated
        }
        while let Some((cell, content)) = self.cells.next(area, column.seen) {
            self.count().map_err(Halt::Stopped)?;
            if matches!(want, Want::Values | Want::Ranks) {
                let more = column.values.short_of(element(area, cell) + 1);
                if more > 0 {
                    self.count_elements(more).map_err(Halt::Stopped)?;
                    self.room(column.bytes() + more * size_of::<u64>())
                        .map_err(Halt::Stopped)?;
                    column.values.reserve(more);
                }
            }
            let withheld = matches!(content, Content::Withheld);
            let mut on = On::default();
            let looked = self.look(cell, content, frame.at, &mut on);
            if matches!(looked, Ok(_) | Err(Step::Done(_))) {
                column.note(cell, on);
            }
            match looked {
                Ok(value) => {
                    self.count_value(&value)?;
                    column.put(area, cell, &value, want, &self.setup);
                }
                // named for its reader where it is withheld: not the same for the next one
                Err(Step::Done(value)) if !withheld => {
                    column.not = Some((cell, value));
                    return Ok(());
                }
                Err(step) => return Err(Halt::Step(step)),
            }
        }
        if want == Want::Ranks {
            let count = column.values.len();
            self.count_elements(count).map_err(Halt::Stopped)?;
            self.room(column.bytes() + count * size_of::<u64>())
                .map_err(Halt::Stopped)?;
            column.rank();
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
                    match self.look(area.first, content, frame.at, &mut frame.on) {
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
                    match self.look(cell, content, frame.at, &mut frame.on) {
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
        let mut below = self.stack.iter().rev();
        let given = read.zip(below.next());
        let held = chooser.keeps && read.is_some_and(|index| index > 0);
        let kept = below.next().filter(|_| held).unwrap_or(&Operand::Missing);
        let choice = (chooser.next)(given, kept, count);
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
            Some(result) => self.finish(taken + usize::from(held), result, frame.at),
            None if goes_to < count => {
                let over = usize::from(read.is_some_and(|index| index > 0 || !chooser.keeps));
                self.stack.truncate(self.stack.len().saturating_sub(over));
                Step::Next
            }
            None => {
                if let Some(first) = self.stack.len().checked_sub(2).filter(|_| held) {
                    self.stack.swap_remove(first); // the result in its place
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

    fn codes(&mut self) -> &mut Codes {
        &mut self.run.codes
    }

    fn value(&mut self, operand: &Operand) -> Result<Value, Halt> {
        let area = match operand {
            Operand::Area(area) if self.frame.takes_all(area) => return Err(Halt::Step(not_one(self.frame.at))),
            Operand::Area(area) => area,
            Operand::Array(array) => return Ok(View::Array(array).get(0, 0)),
            operand => return Ok(operand.value().clone()),
        };
        let Some(cell) = crossing(area, self.frame.at) else {
            return Ok(Value::Error(ExcelError::Value));
        };
        self.run.count().map_err(Halt::Stopped)?;
        let content = self.run.cells.cell(cell);
        let value = self.run.look(cell, content, self.frame.at, &mut self.frame.on);
        let value = value.map_err(Halt::Step)?;
        self.run.count_value(&value)?;
        Ok(value)
    }

    fn next(&mut self, area: &Area, after: Option<Cell>) -> Result<Option<(Cell, Value)>, Halt> {
        let Some((cell, content)) = self.run.cells.next(area, after) else {
            return Ok(None);
        };
        self.run.count().map_err(Halt::Stopped)?;
        let value = self.run.look(cell, content, self.frame.at, &mut self.frame.on);
        let value = value.map_err(Halt::Step)?;
        self.run.count_value(&value)?;
        Ok(Some((cell, value)))
    }

    fn sheet(&self, prefix: &str) -> Result<u32, Reason> {
        self.run.cells.sheet(prefix)
    }

    fn written(&self, text: &str) -> Result<Option<Area>, Reason> {
        self.run.cells.written(text, self.frame.at)
    }

    fn withholds(&self, text: &str) -> bool {
        self.run.cells.withholds(text)
    }

    fn left_out(&self, at: Cell, by_hand: bool) -> bool {
        self.run.cells.left_out(at, by_hand)
    }

    fn view<'a>(&mut self, operand: &'a Operand) -> Result<View<'a>, Halt> {
        let area = match operand {
            Operand::Array(array) => return Ok(View::Array(array)),
            Operand::Area(area) if area.first != area.last => area,
            operand => return Ok(View::One(self.value(operand)?)),
        };
        let column = self.column(area, Want::Values)?;
        // another range of this function may have taken its place among the results
        let name = (area.first, area.last.column, Want::Values);
        let bytes = column.bytes();
        let charge = (!self.run.results.holds(name, &column)).then(|| Charge::new(&self.run.arrays, bytes));
        self.room(0)?;
        Ok(View::Range {
            size: Size::of(operand).unwrap_or(Size::ONE),
            column,
            _charge: charge,
        })
    }

    fn array(&mut self, size: Size, held: u32) -> Result<Array, Halt> {
        let bytes = Array::room(size, held);
        self.room(bytes)?;
        Ok(Array::new(size, held, Charge::new(&self.run.arrays, bytes)))
    }

    fn room(&mut self, bytes: usize) -> Result<(), Halt> {
        self.run.room(bytes).map_err(Halt::Stopped)
    }

    fn elements(&mut self, count: usize) -> Result<(), Halt> {
        self.run.count_elements(count).map_err(Halt::Stopped)
    }

    fn like(&mut self, pattern: &str, text: &str) -> Result<bool, Halt> {
        let mut steps = 0;
        let like = text::like(pattern, text, &mut steps);
        self.run.count_text(steps)?;
        Ok(like?)
    }

    fn clock(&mut self, time: bool) -> Result<f64, Halt> {
        let (rests, name) = if time {
            (Rests::Moment, "NOW")
        } else {
            (Rests::Day, "TODAY")
        };
        self.frame.on.rests = self.frame.on.rests.max(rests);
        match self.run.setup.clock {
            Some(clock) => Ok(if time { clock.now } else { clock.today }),
            None => Err(Halt::Step(Step::Done(not(Reason::TimeZone, name, self.frame.at)))),
        }
    }

    fn column(&mut self, area: &Area, want: Want) -> Result<Arc<Column>, Halt> {
        let name = (area.first, area.last.column, want);
        let mut kept = self.run.results.take_column(name);
        let mut looked_at = None;
        if Arc::get_mut(&mut kept).is_none() && !kept.covers(area.last) {
            // this function holds it, for a shorter range: it stays, and this one is not kept
            looked_at = Some(std::mem::take(&mut kept));
        }
        let read = match Arc::get_mut(&mut kept) {
            Some(column) => self.run.read_on(area, want, column, self.frame),
            None => Ok(()), // read whole
        };
        let most = self.run.setup.bytes / 4;
        self.run
            .results
            .keep_column(name, looked_at.as_ref().unwrap_or(&kept), most);
        self.frame.on.add(kept.on(area.last));
        read?;
        if let Some((_, value)) = kept.not.as_ref().filter(|(at, _)| *at <= area.last) {
            return Err(Halt::Step(Step::Done(value.clone())));
        }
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

/// The end of a name's formula that needs one value of many ([`Frame::takes_all`]).
fn not_one(at: Cell) -> Step {
    Step::Done(not(Reason::Unmeasured, "array_argument", at))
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

fn two(operator: Operator, last: bool, a: &Value, b: &Value, setup: &Setup) -> Outcome {
    let compared = |accept, ordered: bool| functions::compared(a, b, accept, ordered.then_some(setup.letters));
    match operator {
        Operator::Join => return join(a, b, setup.en_us),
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
    text::push(&mut joined, a, en_us)?;
    text::push(&mut joined, b, en_us)?;
    if text::past(&joined) {
        return Err(Fault::Unmeasured("text_length"));
    }
    Ok(Value::Text(joined.into()))
}
