//! Owns: what a calculation takes and gives: a cell's place, a value, why one is not
//! calculated, and the port to the host's cells ([`Cells`]).
//!
//! Must not: calculate anything.

use crate::evaluate::Content;
use crate::parse::Formula;
use ooxml_base::Rests;
use std::sync::Arc;

/// A cell of one of the host's sheets, rows and columns from 1; ordered by sheet, row and
/// column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cell {
    /// The host's number for the sheet.
    pub sheet: u32,
    /// The row.
    pub row: u32,
    /// The column.
    pub column: u32,
}

/// A rectangle of cells on one sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// The top left cell.
    pub first: Cell,
    /// The bottom right cell.
    pub last: Cell,
}

/// Excel's error values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // each is its code
pub enum ExcelError {
    Null,
    DivideByZero,
    Value,
    Reference,
    Name,
    Number,
    NotAvailable,
}

impl ExcelError {
    const CODES: [(ExcelError, &'static str); 7] = [
        (ExcelError::Null, "#NULL!"),
        (ExcelError::DivideByZero, "#DIV/0!"),
        (ExcelError::Value, "#VALUE!"),
        (ExcelError::Reference, "#REF!"),
        (ExcelError::Name, "#NAME?"),
        (ExcelError::Number, "#NUM!"),
        (ExcelError::NotAvailable, "#N/A"),
    ];

    /// Its place among them, to hold it by.
    pub(crate) fn place(self) -> u64 {
        ExcelError::CODES
            .iter()
            .zip(0..)
            .find(|((e, _), _)| *e == self)
            .map_or(0, |(_, place)| place)
    }

    /// The error of a [`ExcelError::place`].
    pub(crate) fn at_place(place: u64) -> ExcelError {
        let found = usize::try_from(place)
            .ok()
            .and_then(|place| ExcelError::CODES.get(place));
        found.map_or(ExcelError::Value, |(error, _)| *error)
    }

    /// As a cell shows it (`#DIV/0!`).
    #[must_use]
    pub fn code(self) -> &'static str {
        ExcelError::CODES
            .iter()
            .find(|(e, _)| *e == self)
            .map_or("", |(_, code)| code)
    }

    /// The error a code names, case aside; `None` for one these functions were not measured
    /// with (`#SPILL!`).
    #[must_use]
    pub fn from_code(code: &str) -> Option<ExcelError> {
        let found = ExcelError::CODES.iter().find(|(_, c)| c.eq_ignore_ascii_case(code));
        found.map(|(error, _)| *error)
    }
}

/// Why a value is not calculated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// A function this crate does not have; the name is the function's, as written.
    UnknownFunction,
    /// A part of the formula language it does not have (`array`, `union`, `spill`...).
    Unsupported,
    /// An input Excel was not measured with (`text_number`, `text_order`...).
    Unmeasured,
    /// A sheet, name or table the host does not resolve; the name is the reference's.
    Reference,
    /// A formula that does not read as one, or is past a limit (`formula_length`, `depth`).
    Unreadable,
    /// The cell depends on itself.
    Circular,
    /// The host does not give the cell's value.
    Withheld,
    /// It needs the day or the time, and the host gave none ([`crate::Setup::clock`]); the
    /// name is the function's.
    TimeZone,
}

/// What a defined name or a structured reference stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    /// These cells.
    Cells(Area),
    /// An error of Excel's (the formula's own row of a table, outside its rows).
    Error(ExcelError),
}

/// What a name that stands for no one area may rest on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reached {
    /// Nothing known.
    Nothing,
    /// Cells of an area.
    Cells(Area),
    /// The clock: its own formula asks for it.
    Clock,
}

/// The moment a calculation takes as now, as the workbook counts days.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clock {
    /// `TODAY()`.
    pub today: f64,
    /// `NOW()`.
    pub now: f64,
}

/// What a result rests on beside the cells it read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct On {
    /// A value the host does not vouch for ([`Content::Unverified`]).
    pub(crate) unverified: bool,
    pub(crate) rests: Rests,
}

impl On {
    pub(crate) fn add(&mut self, other: On) {
        self.unverified |= other.unverified;
        self.rests = self.rests.max(other.rests);
    }
}

impl Reason {
    /// The reason as a reply names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::UnknownFunction => "unknown_function",
            Reason::Unsupported => "unsupported",
            Reason::Unmeasured => "unmeasured",
            Reason::Reference => "reference",
            Reason::Unreadable => "unreadable",
            Reason::Circular => "circular",
            Reason::Withheld => "withheld",
            Reason::TimeZone => "time_zone",
        }
    }
}

/// The first cause of a value that is not calculated: the same whichever cell is asked for
/// first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotCalculated {
    /// Why.
    pub reason: Reason,
    /// The function, feature, input or reference, at most [`NotCalculated::MAX_NAME`]
    /// characters.
    pub name: String,
    /// The cell it arose in; of a circle, its first cell in the grid's order.
    pub at: Cell,
}

impl NotCalculated {
    /// The most characters of a name kept.
    pub const MAX_NAME: usize = 64;

    /// A cause, its name cut to [`NotCalculated::MAX_NAME`] characters.
    #[must_use]
    pub fn new(reason: Reason, name: &str, at: Cell) -> NotCalculated {
        let name = name.chars().take(NotCalculated::MAX_NAME).collect();
        NotCalculated { reason, name, at }
    }
}

/// A cell's value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// An empty cell, or an argument left out.
    Blank,
    /// A number (a date is its serial).
    Number(f64),
    /// A logical value.
    Bool(bool),
    /// Text.
    Text(Arc<str>),
    /// One of Excel's errors.
    Error(ExcelError),
    /// No value, and why.
    NotCalculated(Arc<NotCalculated>),
}

/// A host's cells, as they are for one calculation: the same question has the same answer
/// throughout it.
pub trait Cells {
    /// What `at` holds ([`Value::Blank`] where nothing is stored).
    fn cell(&self, at: Cell) -> Content;

    /// The formula of the cell `at`, which [`Cells::cell`] said holds one: asked for once, when
    /// it is calculated.
    fn formula(&self, at: Cell) -> Arc<Formula>;

    /// The first stored cell of `area` after `after` (from its start for `None`), row by row
    /// (measured: of a range's errors, the first row's wins).
    fn next(&self, area: &Area, after: Option<Cell>) -> Option<(Cell, Content)>;

    /// The sheet a reference's prefix names, as written without its `!` (`Stock`,
    /// `'Q3 sales'`, `[1]Prices`).
    ///
    /// # Errors
    /// Why the host does not give it, usually [`Reason::Reference`].
    fn sheet(&self, prefix: &str) -> Result<u32, Reason>;

    /// What a defined name or a structured reference stands for in a formula at `at`.
    ///
    /// # Errors
    /// Why the host does not say, usually [`Reason::Reference`].
    fn named(&self, text: &str, at: Cell) -> Result<Named, Reason>;

    /// The formula of the defined name `text`, which [`Cells::named`] does not give, where what
    /// it comes to in a formula at `at` is a reference or a constant ([`Formula::constant`]).
    fn name_formula(&self, _text: &str, _at: Cell) -> Option<Arc<Formula>> {
        None
    }

    /// The cells of the defined name (`Rate`, `Stock!Rate`) or the structured reference
    /// (`Sales[Qty]`, without a sheet) a text spells for `INDIRECT` in a formula at `at`; `None`
    /// where Excel finds no reference by it.
    ///
    /// # Errors
    /// Why the host does not say.
    fn written(&self, _text: &str, _at: Cell) -> Result<Option<Area>, Reason> {
        Err(Reason::Reference)
    }

    /// The saved value of the formula cell `at`, where the host keeps it unless its calculation
    /// rests on the clock: asked for only with [`crate::Setup::keeps`].
    fn saved(&self, _at: Cell) -> Option<Value> {
        None
    }

    /// What `text`, which [`Cells::named`] does not give, may rest on.
    fn reached(&self, _text: &str, _at: Cell) -> Reached {
        Reached::Nothing
    }

    /// Whether `SUBTOTAL` leaves the stored cell `at` out: it holds a subtotal itself
    /// ([`Formula::is_subtotal`]), or its row is hidden on a sheet a filter hides rows of, or,
    /// with `by_hand`, on any.
    fn left_out(&self, _at: Cell, _by_hand: bool) -> bool {
        false
    }

    /// Whether a formula's text result is one the host does not tell ([`Reason::Withheld`]).
    fn withholds(&self, _text: &str) -> bool {
        false
    }
}

/// What stops an operation: one of Excel's errors, or an input not measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    Error(ExcelError),
    Unmeasured(&'static str),
}
