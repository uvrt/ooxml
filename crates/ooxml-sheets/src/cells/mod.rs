//! Owns: a sheet's cells read row by row and typed as xlsx-agent 0.1 types them
//! ([`TypedCell`], [`read_cells`]): a number as stored, or a percent, a date, a time or both
//! (ISO 8601 text, in the workbook's date system) as its number format says; text, booleans,
//! errors and blanks; with what is odd about each value ([`Issue`]), and for a formula cell
//! its text, its saved value and what that value is worth ([`Cache`]).
//!
//! A pass also finds what 0.1's scan finds of the sheet ([`SheetFacts`]): the used range,
//! computed from the cells that hold a value or a formula (a `dimension` is never trusted),
//! the merged areas, in the file's order, and the columns given their own width ([`ColumnWidth`]).
//!
//! Must not: evaluate a formula (a formula cell holds the value Excel last saved), or hold
//! more than one row of the sheet.

mod at;
mod carry;
mod filled;
mod looks;
mod serial;
mod stored;
mod stream;
mod structure;
mod whole;

pub(crate) use at::{holds_something, CellsAt};
pub(crate) use filled::block_of;
pub use filled::Filled;

pub use looks::{
    is_volatile, looks_like_date, looks_like_number, reads_by_locale, text_date, text_number, ReadSettings,
};
pub use serial::{day_serial, is_real_day, serial_day, serial_text};
pub use stored::{stored_sheet, Stored, StoredCell, StoredSheet, StoredValue};
pub use stream::{read_area_rows, SheetPiece, SheetReader, TypedRow};
pub use structure::{ConditionalFormat, RuleNode, SheetStructure};
pub(crate) use whole::{before_the_sheet, part_facts, sheet_facts, sheet_facts_of_rows};

use crate::address::names::{cell_parts, column_number, number};
use crate::address::{MAX_COLUMN, MAX_ROW};
use crate::book::{
    decode_xstring, on, BuiltinFormats, Cache, FormatKind, NumberFormat, SharedStrings, SheetEntry, StaleReason, Styles,
};
use crate::items::{is_main, local};
use crate::protection::Allowance;
use crate::redact::Redaction;
use crate::store::{
    CellRef, FormulaKind, FormulaRef, InlineRun, Item, Kind, RowView, SheetStore, RUN_BOLD, RUN_ITALIC, RUN_STRIKE,
};
use crate::{Area, Cell, SheetsError, Workbook};
use ooxml_base::pystr::{py_float, py_int, py_space};
use ooxml_markdown::runs::{merge, Run};
use ooxml_xml::Element;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

/// The most characters a cell holds in Excel; text this long was probably cut.
pub const TEXT_LIMIT: usize = 32_767;

/// A value's type, as 0.1 names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueType {
    /// A number as stored.
    Number,
    /// A percent (the stored fraction).
    Percent,
    /// A date (ISO 8601).
    Date,
    /// A time of day, or elapsed time.
    Time,
    /// A date and time.
    DateTime,
    /// Text.
    Text,
    /// A boolean.
    Bool,
    /// An error's code (`#N/A`).
    Error,
    /// Nothing.
    Blank,
}

impl ValueType {
    /// The type as 0.1 names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ValueType::Number => "number",
            ValueType::Percent => "percent",
            ValueType::Date => "date",
            ValueType::Time => "time",
            ValueType::DateTime => "datetime",
            ValueType::Text => "text",
            ValueType::Bool => "bool",
            ValueType::Error => "error",
            ValueType::Blank => "blank",
        }
    }
}

/// What a value is, as 0.1's `v` holds it.
#[derive(Debug, Clone, PartialEq)]
pub enum CellData {
    /// No value.
    Blank,
    /// A whole number written without a point or an exponent (Python's `int`).
    Integer(i128),
    /// Any other number (Python's `float`).
    Float(f64),
    /// Text: a string, an ISO 8601 date or time, or an error's code.
    Text(String),
    /// A boolean.
    Bool(bool),
}

/// What is odd about a value, as 0.1 names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Issue {
    /// A formula with no saved value.
    NoCachedValue,
    /// Text that looks like a number in the locale.
    NumberAsText,
    /// Text that looks like a date.
    DateAsText,
    /// A date or time format's number outside the date system.
    DateOutOfRange,
    /// A number in a built-in format whose kind depends on the UI language.
    AmbiguousFormat,
    /// A number in a built-in format the standard does not list, with no code.
    UnknownFormat,
    /// A value that is not what its type says.
    BadValue,
    /// A shared-string index the table does not have.
    MissingString,
}

impl Issue {
    /// The code as 0.1 names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Issue::NoCachedValue => "no_cached_value",
            Issue::NumberAsText => "number_as_text",
            Issue::DateAsText => "date_as_text",
            Issue::DateOutOfRange => "date_out_of_range",
            Issue::AmbiguousFormat => "ambiguous_format",
            Issue::UnknownFormat => "unknown_format",
            Issue::BadValue => "bad_value",
            Issue::MissingString => "missing_string",
        }
    }
}

/// The shared formula groups a pass passed, by their first cell's address (`Stock!F2`): the
/// group's text as written (for this crate's and a tool's judging of it, never a result) and
/// the range it fills as written, when the file says.
pub type SharedGroups = HashMap<String, (String, Option<String>)>;

/// A formula cell's formula, and what its saved value is worth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formula {
    /// Its text: a normal or array formula's, or a shared group's first cell's.
    pub text: Option<String>,
    /// A shared group's other cell: the address of the cell that holds the text.
    pub shared_from: Option<String>,
    /// The range an array formula (or a spill) fills.
    pub array: Option<String>,
    /// It calls NOW, TODAY, RAND, OFFSET or INDIRECT.
    pub volatile: bool,
    /// It refers to another workbook (0.1's `external`: a shared group's other cell its
    /// group's).
    pub external: bool,
    /// What its saved value is worth.
    pub cache: Cache,
    /// Its text holds a term the workbook redacts: withheld (`text` is `None`), as 0.1's
    /// `formula_withheld`; kept for this crate's own reads of it (an external reference).
    pub withheld: Option<Withheld>,
}

/// A formula's text withheld from every result: read only inside this crate (whether it
/// reaches another workbook), never shown.
#[derive(Clone, PartialEq, Eq)]
pub struct Withheld(pub(crate) String);

impl std::fmt::Debug for Withheld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Withheld")
    }
}

impl Formula {
    /// Its text as written, withheld or not: for this crate's own reads, never a result.
    pub(crate) fn written(&self) -> Option<&str> {
        self.text.as_deref().or(self.withheld.as_ref().map(|w| w.0.as_str()))
    }
}

/// One cell's value, typed.
#[derive(Debug, Clone, PartialEq)]
pub struct TypedCell {
    /// The cell.
    pub cell: Cell,
    /// Its address, `Stock!F2`.
    pub address: String,
    /// The value.
    pub v: CellData,
    /// Its type.
    pub t: ValueType,
    /// What is odd about it.
    pub issue: Option<Issue>,
    /// On a hidden sheet, row or column.
    pub hidden: bool,
    /// Text of [`TEXT_LIMIT`] characters or more.
    pub at_limit: bool,
    /// A date's or time's stored number.
    pub serial: Option<f64>,
    /// Its number format's code (`None` when the format has none).
    pub format: Option<Arc<str>>,
    /// Its formula, for a formula cell.
    pub formula: Option<Formula>,
    /// What it has of another cell's formula that fills it; not said of a workbook without edits
    /// since Excel calculated it.
    pub filled: Option<Filled>,
    /// Where a text's runs are, beside its text: its shared string, or an inline string's
    /// rich runs ([`Workbook::text_runs`] gives them).
    pub rich: Option<TextRuns>,
}

impl TypedCell {
    /// The formula cell at `cell` of `sheet` (as an address writes it) by its place alone, its
    /// value and text not read: what [`Serving`](crate::calculated::Serving) is asked with where
    /// `cache` is all that is kept of a cell.
    #[must_use]
    pub fn formula_at(sheet: &str, cell: Cell, cache: Cache) -> TypedCell {
        let formula = Formula {
            text: None,
            shared_from: None,
            array: None,
            volatile: false,
            external: false,
            cache,
            withheld: None,
        };
        TypedCell {
            formula: Some(formula),
            ..blank(sheet, cell, false)
        }
    }

    /// The cell at `cell` that the block starting at `first` fills, as [`TypedCell::formula_at`].
    #[must_use]
    pub fn filled_at(sheet: &str, cell: Cell, first: Cell) -> TypedCell {
        TypedCell {
            filled: Some(Filled::By(first)),
            ..blank(sheet, cell, false)
        }
    }

    /// Whether a formula gives its value: its own, or one that fills it.
    pub(crate) fn has_formula(&self) -> bool {
        self.formula.is_some() || self.filled.is_some()
    }

    /// Its value as a number format shows it (`ooxml_numfmt::cell_text`, [`CellFormat`]): a
    /// date's or time's stored number, an error's code, text, a boolean or a number; `None`
    /// for a blank.
    ///
    /// [`CellFormat`]: ooxml_numfmt::CellFormat
    #[must_use]
    pub fn shown_value(&self) -> Option<ooxml_numfmt::CellValue<'_>> {
        use ooxml_numfmt::CellValue;
        Some(match (&self.v, self.t) {
            (_, ValueType::Blank) | (CellData::Blank, _) => return None,
            (CellData::Text(code), ValueType::Error) => CellValue::Error(code),
            (_, ValueType::Date | ValueType::Time | ValueType::DateTime) => CellValue::Number(self.serial?),
            (CellData::Text(text), _) => CellValue::Text(text),
            (CellData::Bool(b), _) => CellValue::Bool(*b),
            #[allow(clippy::cast_precision_loss)]
            (CellData::Integer(n), _) => CellValue::Number(*n as f64),
            (CellData::Float(f), _) => CellValue::Number(*f),
        })
    }
}

/// Where a text cell's formatted runs are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextRuns {
    /// The shared string of this index.
    Shared(usize),
    /// An inline string's rich runs, their escapes decoded, not redacted.
    Inline(Arc<[Run]>),
}

/// What a pass found of the sheet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetFacts {
    /// The smallest area holding every cell with a value or a formula.
    pub used: Option<Area>,
    /// The merged areas, in the file's order.
    pub merges: Vec<Area>,
    /// The blocks its array formulas (and dynamic arrays' spills) fill, each as its formula's
    /// `ref` gives it, in reading order.
    pub arrays: Vec<Area>,
    /// The `dimension` as written, never trusted.
    pub dimension: Option<String>,
    /// The hyperlinks, in the file's order.
    pub hyperlinks: Vec<Hyperlink>,
    /// The data-validation rules, standard and `x14`, in the file's order.
    pub validations: Vec<Validation>,
    /// Its `sheetProtection` turns protection on (`sheet`).
    pub protected: bool,
    /// What its protection still allows, in [`Allowance::ALL`]'s order (empty while it is not
    /// protected). Never the password: [`SheetFacts::password`] says only whether there is one.
    pub allowed: Vec<Allowance>,
    /// Its protection has a password (a hash, or the legacy `password`).
    pub password: bool,
    /// Its own AutoFilter's area, where it reads as one (round 63).
    pub auto_filter: Option<Area>,
    /// Its own AutoFilter has criteria (a `filterColumn` with a filter in it).
    pub filtering: bool,
    /// A cell names a shared string the table lacks (it reads as no value, until a string
    /// added to the table gives it one).
    pub strings_missing: bool,
    /// The columns given their own width (`customWidth`), shown (not hidden), in the file's
    /// order.
    pub widths: Vec<ColumnWidth>,
}

/// Columns given their own width: a `col` with `customWidth` on (ECMA-376 Part 1, §18.3.1.13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnWidth {
    /// The first column's number, from 1.
    pub first: u32,
    /// The last column's number.
    pub last: u32,
    /// The width as stored (`width`: characters of the default font's widest digit, the
    /// padding counted in; [`crate::widths::shown_width`] gives what Excel shows).
    pub width: String,
}

/// One data-validation rule as the sheet writes it (ECMA-376 Part 1, §18.3.1.32
/// `dataValidation`, or the `x14:dataValidation` of the worksheet's `extLst`). Its formulas
/// are content, for a program only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Validation {
    /// ST_DataValidationType as written (`none` when the file gives none).
    pub kind: String,
    /// The cells it covers (a reference that is not one left out).
    pub areas: Vec<Area>,
    /// Its first formula's text.
    pub formula1: Option<String>,
    /// Its second formula's text (a `between` rule's upper bound).
    pub formula2: Option<String>,
    /// Whether it is an `x14` rule (else a standard one).
    pub x14: bool,
    /// The `operator` as written (`None` when absent or empty).
    pub operator: Option<String>,
    /// `allowBlank`.
    pub allow_blank: bool,
    /// The cells as written, spaces made single.
    pub sqref: String,
}

/// Microsoft's [MS-XLSX] extension namespaces: `x14` and `xm`.
const NS_X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const NS_XM: &str = "http://schemas.microsoft.com/office/excel/2006/main";

/// The rules in `element` and below, in document order (0.1's `_standard_validation` and
/// `_x14_validation`).
pub(crate) fn validations_in(element: &Element, out: &mut Vec<Validation>) {
    let name = element.name();
    let x14 = name.is(Some(NS_X14), "dataValidation");
    if x14 || is_main(element, "dataValidation") {
        let text = |e: &Element| crate::items::leading_text(e);
        let (mut formula1, mut formula2, mut sqref) = (None, None, None);
        for child in element.child_elements() {
            if x14 {
                let f = || {
                    child
                        .child_elements()
                        .find(|f| f.name().is(Some(NS_XM), "f"))
                        .and_then(|f| text(f))
                };
                if child.name().is(Some(NS_X14), "formula1") {
                    formula1 = Some(f());
                } else if child.name().is(Some(NS_X14), "formula2") {
                    formula2 = Some(f());
                } else if child.name().is(Some(NS_XM), "sqref") {
                    sqref = text(child);
                }
            } else if formula1.is_none() && is_main(child, "formula1") {
                formula1 = Some(text(child));
            } else if formula2.is_none() && is_main(child, "formula2") {
                formula2 = Some(text(child));
            }
        }
        let sqref = if x14 {
            sqref
        } else {
            element.attribute(None, "sqref").map(str::to_owned)
        };
        let written: Vec<&str> = sqref.as_deref().unwrap_or_default().split_whitespace().collect();
        let operator = element.attribute(None, "operator").filter(|o| !o.is_empty());
        out.push(Validation {
            kind: element
                .attribute(None, "type")
                .filter(|t| !t.is_empty())
                .unwrap_or("none")
                .trim()
                .to_owned(),
            areas: written.iter().filter_map(|w| area_of(w)).collect(),
            formula1: formula1.flatten(),
            formula2: formula2.flatten(),
            x14,
            operator: operator.map(|o| o.trim().to_owned()),
            allow_blank: on(element.attribute(None, "allowBlank")),
            sqref: written.join(" "),
        });
        return;
    }
    for child in element.child_elements() {
        validations_in(child, out);
    }
}

/// One hyperlink as the sheet writes it (ECMA-376 Part 1, §18.3.1.47 `hyperlink`): the cells
/// it covers, its relationship (an external target) and its `location` (a place in the
/// workbook), each `None` when not given. Content, for a result only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hyperlink {
    /// The cells it covers.
    pub area: Area,
    /// Its relationship's id.
    pub rel_id: Option<String>,
    /// A place in the workbook (`Sheet2!A1`, a defined name).
    pub location: Option<String>,
}

/// The relationships namespaces, transitional and strict.
const NS_R: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    "http://purl.oclc.org/ooxml/officeDocument/relationships",
];

/// `\$?([A-Za-z]{1,3})\$?([0-9]{1,7})` corner to corner, as 0.1's `_area` reads a `ref`: the
/// area on the grid, corners in either order; `None` for anything else.
#[must_use]
pub fn area_of(reference: &str) -> Option<Area> {
    if reference.is_empty() {
        return None;
    }
    let (first, last) = match reference.split_once(':') {
        Some((first, "")) => (first, first),
        Some((first, last)) => (first, last),
        None => (reference, reference),
    };
    let corner = |text: &str| {
        let (letters, digits) = cell_parts(text)?;
        Some((number(digits), u64::from(column_number(letters))))
    };
    let (a, b) = (corner(first)?, corner(last)?);
    let rows = (a.0.min(b.0), a.0.max(b.0));
    let columns = (a.1.min(b.1), a.1.max(b.1));
    if rows.0 < 1 || rows.1 > u64::from(MAX_ROW) || columns.0 < 1 || columns.1 > u64::from(MAX_COLUMN) {
        return None;
    }
    let at = |row: u64, column: u64| Cell {
        row: u32::try_from(row).unwrap_or(MAX_ROW),
        column: u32::try_from(column).unwrap_or(MAX_COLUMN),
    };
    Some(Area {
        first: at(rows.0, columns.0),
        last: at(rows.1, columns.1),
    })
}

/// What one pass keeps while it reads: the workbook's facts it types with, and what it
/// learnt of the sheet so far.
struct Pass<'w> {
    sheet: String,
    sheet_hidden: bool,
    settings: &'w ReadSettings,
    strings: std::sync::Arc<crate::book::SharedStrings>,
    styles: Styles,
    /// Each style's format, and its code shared by its cells.
    formats: HashMap<i64, (NumberFormat, Option<Arc<str>>)>,
    /// Each column's letters, as made.
    letters: Vec<String>,
    date1904: bool,
    cache: Cache,
    hidden_columns: Vec<(u32, u32)>,
    hidden_rows: std::collections::HashSet<u32>,
    /// Each shared group's first cell, and whether its formula is volatile and external.
    shared: HashMap<String, (String, bool, bool)>,
    /// Each shared group passed, by its first cell's address: its text as written and the
    /// range it fills, as written (0.1's `shared_groups`).
    groups: SharedGroups,
    /// The defined names that refer to another workbook, for a formula's `external`.
    external: crate::source::External,
    /// The blocks the array formulas read so far fill.
    arrays: Vec<Area>,
    /// Those and the data tables', where an edit may have outdated what fills them.
    fills: Option<filled::Fills>,
    /// The workbook's redaction: applied to every text (the shared strings come redacted), a
    /// number format's code and a formula's text.
    redaction: Option<Arc<Redaction>>,
    /// The used range so far: top, left, bottom, right.
    bounds: Option<(u32, u32, u32, u32)>,
    /// Whether a cell named a shared string the table lacks.
    strings_missing: bool,
    /// For a pass that starts at a later row than the first: the store and that row's
    /// place. The shared formula groups of the rows before it are found when a cell names
    /// one ([`Pass::note_master`]), as a pass from the first row would have noted them.
    before: Option<(Arc<SheetStore>, usize)>,
}

/// Every cell `sheet` stores, typed, in the order of the file (a cell with only a style
/// comes as a blank), each handed to `visit` until it stops; and what the pass found of the
/// sheet, when it read to the end.
///
/// # Errors
/// The sheet's, the shared strings' or the styles' XML error.
pub fn read_cells(
    workbook: &Workbook,
    sheet: &SheetEntry,
    settings: &ReadSettings,
    visit: &mut dyn FnMut(TypedCell) -> bool,
) -> Result<SheetFacts, SheetsError> {
    read_cells_hiding(workbook, sheet, settings, visit).map(|(facts, _)| facts)
}

/// Which rows and columns of a sheet are hidden (its `row`s' and `col`s' `hidden`), as a
/// pass read them.
#[derive(Debug, Clone, Default)]
pub struct Hiding {
    rows: std::collections::HashSet<u32>,
    columns: Vec<(u32, u32)>,
}

impl Hiding {
    /// Whether `cell`'s row or column is hidden.
    #[must_use]
    pub fn hides(&self, cell: Cell) -> bool {
        self.rows.contains(&cell.row) || self.columns.iter().any(|(a, b)| (*a..=*b).contains(&cell.column))
    }

    /// The hidden rows as runs (first, last), in order.
    #[must_use]
    pub fn row_runs(&self) -> Vec<(u32, u32)> {
        let mut rows: Vec<u32> = self.rows.iter().copied().collect();
        rows.sort_unstable();
        runs(rows.into_iter().map(|r| (r, r)))
    }

    /// The hidden columns as runs (first, last), in order.
    #[must_use]
    pub fn column_runs(&self) -> Vec<(u32, u32)> {
        let mut columns = self.columns.clone();
        columns.sort_unstable();
        runs(columns.into_iter())
    }
}

/// Spans in order joined where they touch or overlap.
fn runs(spans: impl Iterator<Item = (u32, u32)>) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (first, last) in spans {
        match out.last_mut() {
            Some(run) if first <= run.1.saturating_add(1) => run.1 = run.1.max(last),
            _ => out.push((first, last)),
        }
    }
    out
}

/// [`read_cells`], and which rows and columns the pass found hidden.
///
/// # Errors
/// The sheet's, the shared strings' or the styles' XML error.
pub fn read_cells_hiding(
    workbook: &Workbook,
    sheet: &SheetEntry,
    settings: &ReadSettings,
    visit: &mut dyn FnMut(TypedCell) -> bool,
) -> Result<(SheetFacts, Hiding), SheetsError> {
    let Some(part) = sheet.part.clone() else {
        return Ok((SheetFacts::default(), Hiding::default()));
    };
    if !workbook.package().has_part(&part) {
        return Ok((SheetFacts::default(), Hiding::default()));
    }
    let mut pass = Pass::new(workbook, sheet, settings)?;
    let Some(store) = workbook.store(&part)? else {
        return Ok((SheetFacts::default(), Hiding::default()));
    };
    let mut facts = SheetFacts::default();
    // The root's other children are noted where the file has them among the rows.
    store.items_from(0, true, &mut |item| match item {
        Item::Other(element) => {
            pass.note(element, &mut facts);
            true
        }
        Item::Row(row) => pass.row(row, visit),
    })?;
    facts.arrays = std::mem::take(&mut pass.arrays);
    facts.strings_missing = pass.strings_missing;
    if let Some((top, left, bottom, right)) = pass.bounds {
        facts.used = Some(Area {
            first: Cell { row: top, column: left },
            last: Cell {
                row: bottom,
                column: right,
            },
        });
    }
    let hiding = Hiding {
        rows: std::mem::take(&mut pass.hidden_rows),
        columns: std::mem::take(&mut pass.hidden_columns),
    };
    Ok((facts, hiding))
}

/// The cells of an area of a sheet, read in one pass ([`read_area`]): each stored cell
/// typed at its place in the area (`None`: the sheet stores none there), and what a blank
/// in its place is (its sheet's, row's or column's hiding).
#[derive(Debug, Clone, Default)]
pub struct AreaCells {
    /// The area read.
    pub area: Option<Area>,
    /// The shared formula groups the pass passed, by first cell (see [`SharedGroups`]).
    pub groups: SharedGroups,
    /// A row per row of the area, a cell per column.
    pub rows: Vec<Vec<Option<TypedCell>>>,
    sheet: String,
    sheet_hidden: bool,
    hidden_rows: std::collections::HashSet<u32>,
    hidden_columns: Vec<(u32, u32)>,
}

impl AreaCells {
    /// Every row with every cell, as 0.1's `read_area` gives them: a cell the sheet does not
    /// store a blank at its place, hidden as its sheet, row or column is.
    #[must_use]
    pub fn filled(self) -> Vec<Vec<TypedCell>> {
        self.rows_with(Some)
            .into_iter()
            .map(|row| row.into_iter().flatten().collect())
            .collect()
    }

    /// The rows as stored, a cell the sheet does not store `None` unless its sheet, row or
    /// column is hidden: then the hidden blank [`Self::filled`] gives (0.1's reader said so
    /// of every blank it gave).
    #[must_use]
    pub fn hidden_filled(self) -> Vec<Vec<Option<TypedCell>>> {
        self.rows_with(|blank| blank.hidden.then_some(blank))
    }

    /// The rows, each cell the sheet does not store what `fill` makes of its blank.
    fn rows_with(self, fill: impl Fn(TypedCell) -> Option<TypedCell>) -> Vec<Vec<Option<TypedCell>>> {
        let Some(area) = self.area else { return Vec::new() };
        let (sheet, sheet_hidden) = (&self.sheet, self.sheet_hidden);
        let (hidden_rows, hidden_columns) = (&self.hidden_rows, &self.hidden_columns);
        self.rows
            .into_iter()
            .zip(area.first.row..)
            .map(|(cells, row)| {
                cells
                    .into_iter()
                    .zip(area.first.column..)
                    .map(|(cell, column)| match cell {
                        Some(cell) => Some(cell),
                        None => fill(blank(
                            sheet,
                            Cell { row, column },
                            sheet_hidden || hidden_rows.contains(&row) || hidden_by(hidden_columns, column),
                        )),
                    })
                    .collect()
            })
            .collect()
    }
}

/// The blank [`AreaCells::filled`] gives at `cell` of `sheet` (as an address writes it), a
/// cell the sheet does not store: `hidden` as its sheet, row or column is.
fn blank(sheet: &str, cell: Cell, hidden: bool) -> TypedCell {
    TypedCell {
        cell,
        address: crate::address::format_cell(sheet, cell.row, cell.column),
        v: CellData::Blank,
        t: ValueType::Blank,
        issue: None,
        hidden,
        at_limit: false,
        serial: None,
        format: None,
        formula: None,
        filled: None,
        rich: None,
    }
}

/// Whether `hidden_columns` (first and last, a pass's `cols`) hide `column`.
fn hidden_by(hidden_columns: &[(u32, u32)], column: u32) -> bool {
    hidden_columns.iter().any(|(a, b)| (*a..=*b).contains(&column))
}

/// The cells `sheet` stores in `area`, typed with `settings`, in one pass of the sheet that
/// stops after the area's last row (a cell stored twice is the later); the cells outside it
/// are not typed, a shared formula's first cell among them noted for its group's others.
///
/// # Errors
/// The sheet's, the shared strings' or the styles' XML error.
pub fn read_area(
    workbook: &Workbook,
    sheet: &SheetEntry,
    area: Area,
    settings: &ReadSettings,
) -> Result<AreaCells, SheetsError> {
    let width = usize::try_from(area.last.column - area.first.column + 1).unwrap_or(0);
    let height = usize::try_from(area.last.row - area.first.row + 1).unwrap_or(0);
    let mut out = AreaCells {
        area: Some(area),
        rows: (0..height).map(|_| vec![None; width]).collect(),
        sheet: sheet.written(),
        sheet_hidden: !sheet.visible(),
        ..AreaCells::default()
    };
    let Some(part) = sheet.part.as_deref().filter(|p| workbook.package().has_part(p)) else {
        return Ok(out);
    };
    let Some(store) = workbook.store(part)? else {
        return Ok(out);
    };
    let mut pass = Pass::new(workbook, sheet, settings)?;
    let rows = &mut out.rows;
    store.items_from(0, true, &mut |item| match item {
        Item::Other(element) => {
            pass.note(element, &mut SheetFacts::default());
            true
        }
        Item::Row(row) => pass.row_within(row, area, &mut |cell| {
            let at = (cell.cell.row - area.first.row, cell.cell.column - area.first.column);
            let (Ok(k), Ok(c)) = (usize::try_from(at.0), usize::try_from(at.1)) else {
                return;
            };
            if let Some(slot) = rows.get_mut(k).and_then(|r| r.get_mut(c)) {
                *slot = Some(cell);
            }
        }),
    })?;
    out.hidden_rows = std::mem::take(&mut pass.hidden_rows);
    out.hidden_columns = std::mem::take(&mut pass.hidden_columns);
    out.groups = std::mem::take(&mut pass.groups);
    Ok(out)
}

/// `sheet`'s cells to read by their place, typed with `settings`, and `facts` (what a whole
/// pass found of it, [`read_cells`]); `None` when its part is missing.
///
/// # Errors
/// The sheet's, the shared strings' or the styles' XML error.
pub(crate) fn cells_at<'w>(
    workbook: &Workbook,
    sheet: &SheetEntry,
    settings: &'w ReadSettings,
    facts: SheetFacts,
) -> Result<Option<CellsAt<'w>>, SheetsError> {
    let Some(part) = sheet.part.as_deref() else {
        return Ok(None);
    };
    if !workbook.package().has_part(part) {
        return Ok(None);
    }
    let mut pass = Pass::new(workbook, sheet, settings)?;
    let Some(store) = workbook.store(part)? else {
        return Ok(None);
    };
    let cells = store.decoded()?;
    let mut ignored = SheetFacts::default();
    for (_, element) in store.others() {
        pass.note(&element, &mut ignored);
    }
    Ok(Some(CellsAt::new(cells, pass, facts)))
}

impl<'w> Pass<'w> {
    /// A pass over `sheet` typing with `settings`.
    fn new(workbook: &Workbook, sheet: &SheetEntry, settings: &'w ReadSettings) -> Result<Pass<'w>, SheetsError> {
        Ok(Pass {
            sheet: sheet.written(),
            sheet_hidden: !sheet.visible(),
            settings,
            strings: workbook.strings()?,
            styles: workbook.styles(BuiltinFormats::for_locale(&settings.locale))?,
            formats: HashMap::new(),
            letters: Vec::new(),
            date1904: workbook.date1904(),
            cache: workbook.calculation().cache(),
            hidden_columns: Vec::new(),
            hidden_rows: std::collections::HashSet::new(),
            shared: HashMap::new(),
            groups: SharedGroups::new(),
            redaction: workbook.redaction().cloned(),
            external: crate::source::External::of(workbook),
            arrays: Vec::new(),
            fills: (workbook.calculation().cache() == EDITED).then(filled::Fills::default),
            bounds: None,
            strings_missing: false,
            before: None,
        })
    }
}

/// What the saved values are worth after any edit.
const EDITED: Cache = Cache::Stale(StaleReason::FullCalcOnLoad);

impl Pass<'_> {
    /// A row's cells, typed and handed to `visit`, as 0.1 places them; whether to read on.
    fn row(&mut self, view: RowView<'_>, visit: &mut dyn FnMut(TypedCell) -> bool) -> bool {
        let row = view.entry.number();
        let row_hidden = view.entry.hidden();
        if row_hidden {
            self.hidden_rows.insert(row);
        }
        for node in view.cells() {
            if node.off_grid() {
                continue;
            }
            let (cell_row, column) = (node.row(view.entry), node.column());
            let hidden_row = if cell_row == row {
                row_hidden
            } else {
                self.hidden_rows.contains(&cell_row)
            };
            let typed = self.value(cell_row, column, hidden_row, node);
            // the whole-sheet facts count it without typing it (`whole::sheet_facts`)
            debug_assert_eq!(
                holds_value(node, &self.strings) || node.formula().is_some(),
                typed.t != ValueType::Blank || typed.formula.is_some()
            );
            if typed.t != ValueType::Blank || typed.formula.is_some() {
                self.bounds = Some(match self.bounds {
                    None => (cell_row, column, cell_row, column),
                    Some((t, l, b, r)) => (t.min(cell_row), l.min(column), b.max(cell_row), r.max(column)),
                });
            }
            if !visit(typed) {
                return false;
            }
        }
        true
    }

    /// A row's cells inside `area` typed and handed to `place`, the others passed over untyped
    /// (a shared formula's first cell noted for its group, a block's for its others); whether to read on: not past the
    /// area's last row.
    fn row_within(&mut self, view: RowView<'_>, area: Area, place: &mut dyn FnMut(TypedCell)) -> bool {
        let row = view.entry.number();
        let row_hidden = view.entry.hidden();
        if row_hidden {
            self.hidden_rows.insert(row);
        }
        for node in view.cells() {
            if node.off_grid() {
                continue;
            }
            let (cell_row, column) = (node.row(view.entry), node.column());
            if cell_row > area.last.row {
                return false;
            }
            if cell_row < area.first.row || column < area.first.column || column > area.last.column {
                self.note_shared(cell_row, column, node);
                continue;
            }
            let hidden_row = if cell_row == row {
                row_hidden
            } else {
                self.hidden_rows.contains(&cell_row)
            };
            place(self.value(cell_row, column, hidden_row, node));
        }
        true
    }

    /// The block that `f` fills noted.
    fn note_block(&mut self, f: &FormulaRef<'_>) {
        if let (Some(fills), Some(block)) = (&mut self.fills, block_of(f)) {
            fills.add(block);
        }
    }

    /// A cell passed over: when it is a shared formula's first cell, its group noted; a
    /// block's, the block.
    fn note_shared(&mut self, row: u32, column: u32, node: CellRef<'_>) {
        let Some(f) = node.formula() else { return };
        self.note_block(&f);
        if f.kind() != FormulaKind::Shared {
            return;
        }
        if let (Some(written), Some(group)) = (f.text().filter(|t| !t.is_empty()), f.group()) {
            let first = self.address(row, column);
            self.groups
                .insert(first.clone(), (written.to_owned(), f.reference().map(str::to_owned)));
            let entry = (first, is_volatile(written), self.external.holds(written));
            self.shared.insert(group.to_owned(), entry);
        }
    }

    /// In a pass that starts at a later row ([`Pass::before`]): `group`'s last first cell in
    /// the rows before it, noted as a pass from the first row notes it on the way.
    fn note_master(&mut self, group: &str) {
        let Some((block, k, at)) = self
            .before
            .as_ref()
            .and_then(|(store, row)| store.master_before(group, *row))
        else {
            return;
        };
        let Some(view) = block.row(k) else { return };
        let node = block.cell(at);
        self.note_shared(node.row(view.entry), node.column(), node);
    }

    /// A child of the sheet's root other than `sheetData`: hidden columns, and what
    /// [`note_fact`] notes.
    fn note(&mut self, element: &Element, facts: &mut SheetFacts) {
        note_fact(element, facts);
        if local(element) != "cols" {
            return;
        }
        for col in element.child_elements().filter(|c| is_main(c, "col")) {
            if !on(col.attribute(None, "hidden")) {
                continue;
            }
            let first = col.attribute(None, "min").and_then(py_int);
            let end = col.attribute(None, "max").and_then(py_int);
            if let (Some(first), Some(end)) = (first, end) {
                if 1 <= first && first <= end {
                    let clip = |n: i64| u32::try_from(n.min(i64::from(MAX_COLUMN))).unwrap_or(MAX_COLUMN);
                    self.hidden_columns.push((clip(first), clip(end)));
                }
            }
        }
    }

    fn column_hidden(&self, column: u32) -> bool {
        self.hidden_columns
            .iter()
            .any(|(first, last)| (*first..=*last).contains(&column))
    }

    /// The format of a cell of the style `style` (its `s`, read as 0.1 reads it), and its code,
    /// made once per style.
    fn format(&mut self, style: i64) -> &(NumberFormat, Option<Arc<str>>) {
        let (styles, redaction) = (&self.styles, &self.redaction);
        self.formats.entry(style).or_insert_with(|| {
            let found = styles.format(style);
            let code = found.code.as_deref().map(|code| match redaction {
                Some(redaction) => Arc::from(redaction.text(code)),
                None => Arc::from(code),
            });
            (found, code)
        })
    }

    /// A cell's address, `Stock!F2`, its column's letters made once.
    fn address(&mut self, row: u32, column: u32) -> String {
        let at = column as usize;
        if self.letters.len() <= at {
            let from = self.letters.len();
            self.letters.extend(
                (from..=at).map(|c| crate::address::column_letters(u32::try_from(c).unwrap_or(0)).unwrap_or_default()),
            );
        }
        let letters = self.letters.get(at).map_or("", String::as_str);
        let mut out = String::with_capacity(self.sheet.len() + letters.len() + 8);
        out.push_str(&self.sheet);
        out.push('!');
        out.push_str(letters);
        let _ = write!(out, "{row}");
        out
    }

    /// What text looks like, as an issue.
    fn looks(&self, text: &str) -> Option<Issue> {
        if looks_like_number(text, self.settings) {
            Some(Issue::NumberAsText)
        } else if looks_like_date(text, self.settings) {
            Some(Issue::DateAsText)
        } else {
            None
        }
    }

    /// The typed value of the `c` element `node` at `row`, `column`.
    fn value(&mut self, row: u32, column: u32, row_hidden: bool, node: CellRef<'_>) -> TypedCell {
        let hidden = self.sheet_hidden || row_hidden || self.column_hidden(column);
        let address = self.address(row, column);
        let mut cell = TypedCell {
            cell: Cell { row, column },
            address,
            v: CellData::Blank,
            t: ValueType::Blank,
            issue: None,
            hidden,
            at_limit: false,
            serial: None,
            format: None,
            formula: None,
            filled: None,
            rich: None,
        };
        let v_text = node.v();
        if let Some(f) = node.formula() {
            self.note_block(&f);
            self.formula(&mut cell, f);
        }
        let style = node.style();
        cell.format = self.format(style).1.clone();
        match node.kind() {
            Kind::Shared => self.shared_string(&mut cell, v_text),
            Kind::Inline => {
                if let Some(item) = node.is() {
                    self.text(&mut cell, decode_xstring(item));
                    cell.rich = node.is_runs().map(inline_runs);
                } else if let Some(v) = v_text {
                    self.text(&mut cell, decode_xstring(v));
                }
            }
            Kind::Str => {
                if let Some(v) = v_text {
                    self.text(&mut cell, decode_xstring(v));
                }
            }
            Kind::Bool => {
                let flag = v_text.unwrap_or_default().trim_matches(py_space);
                if matches!(flag, "1" | "true") {
                    (cell.v, cell.t) = (CellData::Bool(true), ValueType::Bool);
                } else if matches!(flag, "0" | "false") {
                    (cell.v, cell.t) = (CellData::Bool(false), ValueType::Bool);
                } else if v_text.is_some() && cell.formula.is_none() {
                    cell.issue = Some(Issue::BadValue);
                }
            }
            Kind::Error => {
                if let Some(code) = v_text.map(|v| v.trim_matches(py_space)).filter(|v| !v.is_empty()) {
                    (cell.v, cell.t) = (CellData::Text(code.to_owned()), ValueType::Error);
                }
            }
            Kind::Date => iso(&mut cell, v_text),
            Kind::Number => self.number(&mut cell, v_text, style),
        }
        if let Some(formula) = cell.formula.as_mut() {
            if cell.t == ValueType::Blank && cell.issue.is_none() {
                cell.issue = Some(Issue::NoCachedValue);
            }
            formula.cache = if cell.issue == Some(Issue::NoCachedValue) {
                Cache::Absent
            } else {
                self.cache.of(node.formula().is_some_and(|f| f.marked()))
            };
        } else if cell.t != ValueType::Blank {
            cell.filled = self.fills.as_mut().and_then(|fills| fills.of(cell.cell));
        }
        cell
    }

    fn shared_string(&mut self, cell: &mut TypedCell, v_text: Option<&str>) {
        let Some((index, text)) = shared_text(v_text, &self.strings) else {
            cell.issue = Some(Issue::MissingString);
            self.strings_missing = true;
            return;
        };
        cell.at_limit = text.chars().count() >= TEXT_LIMIT;
        if cell.formula.is_none() {
            cell.issue = self.looks(text);
        }
        (cell.v, cell.t) = (CellData::Text(text.to_owned()), ValueType::Text);
        cell.rich = Some(TextRuns::Shared(index));
    }

    fn text(&self, cell: &mut TypedCell, text: String) {
        let text = match &self.redaction {
            Some(redaction) => match redaction.text(&text) {
                std::borrow::Cow::Owned(changed) => changed,
                std::borrow::Cow::Borrowed(_) => text,
            },
            None => text,
        };
        if text.chars().count() >= TEXT_LIMIT {
            cell.at_limit = true;
        }
        if cell.formula.is_none() {
            cell.issue = self.looks(&text);
        }
        (cell.v, cell.t) = (CellData::Text(text), ValueType::Text);
    }

    fn number(&mut self, cell: &mut TypedCell, v_text: Option<&str>, style: i64) {
        let Some(text) = v_text.filter(|v| !v.is_empty()) else {
            return;
        };
        let Some(value) = number_of(text) else {
            cell.issue = Some(Issue::BadValue);
            return;
        };
        let format = &self.format(style).0;
        let (kind, elapsed) = (format.kind, format.elapsed);
        numbered(cell, value, (kind, elapsed), self.date1904);
    }

    /// A formula cell's formula, from its last `f`.
    fn formula(&mut self, cell: &mut TypedCell, f: FormulaRef<'_>) {
        let text = f.text();
        let mut formula = Formula {
            text: None,
            shared_from: None,
            array: None,
            volatile: false,
            external: false,
            cache: self.cache,
            withheld: None,
        };
        if f.kind() == FormulaKind::Shared {
            let group = f.group();
            match (text, group) {
                (Some(written), _) if !written.is_empty() => {
                    formula.text = Some(decode_xstring(written));
                    formula.volatile = is_volatile(written);
                    formula.external = self.external.holds(written);
                    if let Some(group) = group {
                        self.shared.insert(
                            group.to_owned(),
                            (cell.address.clone(), formula.volatile, formula.external),
                        );
                        self.groups.insert(
                            cell.address.clone(),
                            (written.to_owned(), f.reference().map(str::to_owned)),
                        );
                    }
                }
                (_, Some(group)) => {
                    if !self.shared.contains_key(group) {
                        self.note_master(group);
                    }
                    if let Some((from, volatile, external)) = self.shared.get(group) {
                        (formula.shared_from, formula.volatile, formula.external) =
                            (Some(from.clone()), *volatile, *external);
                    }
                }
                _ => {}
            }
            cell.formula = Some(self.withheld(formula));
            return;
        }
        if f.kind() == FormulaKind::Array {
            let reference =
                crate::address::column_letters(cell.cell.column).unwrap_or_default() + &cell.cell.row.to_string();
            let written = f.reference().filter(|r| !r.is_empty()).map_or(reference, str::to_owned);
            formula.array = Some(match area_of(&written) {
                Some(block) => {
                    self.arrays.push(block);
                    block.reference().unwrap_or(written)
                }
                None => written,
            });
        }
        if let Some(written) = text.filter(|t| !t.is_empty()) {
            formula.volatile = is_volatile(written);
            formula.external = self.external.holds(written);
            formula.text = Some(decode_xstring(written));
        }
        cell.formula = Some(self.withheld(formula));
    }

    /// `formula` with its text withheld when it holds a term the workbook redacts.
    fn withheld(&self, mut formula: Formula) -> Formula {
        if let (Some(redaction), Some(text)) = (&self.redaction, &formula.text) {
            if redaction.holds(text) {
                formula.withheld = formula.text.take().map(Withheld);
            }
        }
        formula
    }

    /// The text a shared group's other cell `member` holds: its group's first cell's text,
    /// moved from that cell to `member`'s ([`ooxml_formula::shift`]). `None` where `member`
    /// is no such cell, the pass has not passed the group's first cell, the text is withheld
    /// (it holds a term the workbook redacts), or a reference would leave the grid.
    fn member_text(&self, member: &TypedCell) -> Option<String> {
        let from = member.formula.as_ref()?.shared_from.as_deref()?;
        let (written, _) = self.groups.get(from)?;
        let text = decode_xstring(written);
        if self.redaction.as_ref().is_some_and(|r| r.holds(&text)) {
            return None;
        }
        let first = area_of(from.rsplit_once('!').map_or(from, |(_, cell)| cell))?.first;
        let rows = i64::from(member.cell.row) - i64::from(first.row);
        let columns = i64::from(member.cell.column) - i64::from(first.column);
        ooxml_formula::shift(&text, rows, columns).ok()
    }
}

/// `cell` given the number `value`, typed as its format's kind says (and whether it shows
/// elapsed time).
#[allow(clippy::cast_precision_loss)]
fn numbered(cell: &mut TypedCell, value: CellData, (kind, elapsed): (FormatKind, bool), date1904: bool) {
    let serial = match &value {
        CellData::Integer(n) => *n as f64,
        CellData::Float(f) => *f,
        _ => 0.0,
    };
    (cell.v, cell.t) = (value, ValueType::Number);
    match kind {
        FormatKind::General | FormatKind::Number | FormatKind::Text => {}
        FormatKind::Percent => cell.t = ValueType::Percent,
        FormatKind::Date | FormatKind::Time | FormatKind::DateTime => {
            match serial_text(serial, kind, date1904, elapsed) {
                None => cell.issue = Some(Issue::DateOutOfRange),
                Some(iso) => {
                    cell.t = match kind {
                        FormatKind::Date => ValueType::Date,
                        FormatKind::Time => ValueType::Time,
                        _ => ValueType::DateTime,
                    };
                    (cell.v, cell.serial) = (CellData::Text(iso), Some(serial));
                }
            }
        }
        FormatKind::Ambiguous => cell.issue = Some(Issue::AmbiguousFormat),
        FormatKind::Unknown => cell.issue = Some(Issue::UnknownFormat),
    }
}

/// `cell` (a formula's, or one a block fills) without its saved value: an edit outdated it.
pub(crate) fn outdated(cell: &mut TypedCell) {
    (cell.v, cell.t, cell.issue) = (CellData::Blank, ValueType::Blank, Some(Issue::NoCachedValue));
    (cell.at_limit, cell.serial, cell.rich) = (false, None, None);
    if let Some(formula) = &mut cell.formula {
        formula.cache = Cache::Outdated;
    } else {
        cell.filled = Some(Filled::Outdated);
    }
}

/// `cell` (a formula's) given `value` (`Err`: an error's code), calculated for it, in place of
/// the one saved, typed as a saved one of its `format` is; `on`: why a saved value it rests on
/// may be stale.
pub(crate) fn calculated(
    cell: &mut TypedCell,
    value: Result<CellData, &str>,
    format: &NumberFormat,
    date1904: bool,
    on: Option<StaleReason>,
) {
    (cell.v, cell.t, cell.issue) = (CellData::Blank, ValueType::Blank, None);
    (cell.at_limit, cell.serial, cell.rich) = (false, None, None);
    if let Some(formula) = &mut cell.formula {
        formula.cache = Cache::Calculated(on);
    }
    match value {
        Err(code) => (cell.v, cell.t) = (CellData::Text(code.to_owned()), ValueType::Error),
        Ok(CellData::Blank) => {}
        Ok(CellData::Bool(b)) => (cell.v, cell.t) = (CellData::Bool(b), ValueType::Bool),
        Ok(CellData::Text(text)) => {
            cell.at_limit = text.chars().count() >= TEXT_LIMIT;
            (cell.v, cell.t) = (CellData::Text(text), ValueType::Text);
        }
        Ok(number) => numbered(cell, number, (format.kind, format.elapsed), date1904),
    }
}

/// A child of a sheet's root other than `sheetData`, as a pass notes it in the sheet's facts:
/// merges, hyperlinks, data-validation rules, the dimension, the protection.
fn note_fact(element: &Element, facts: &mut SheetFacts) {
    match local(element) {
        "mergeCells" => {
            for merge in element.child_elements().filter(|c| is_main(c, "mergeCell")) {
                if let Some(area) = merge.attribute(None, "ref").and_then(area_of) {
                    facts.merges.push(area);
                }
            }
        }
        "hyperlinks" => {
            for link in element.child_elements().filter(|c| is_main(c, "hyperlink")) {
                if let Some(area) = link.attribute(None, "ref").and_then(area_of) {
                    let rel_id = NS_R
                        .iter()
                        .find_map(|ns| link.attribute(Some(ns), "id").filter(|id| !id.is_empty()));
                    facts.hyperlinks.push(Hyperlink {
                        area,
                        rel_id: rel_id.map(str::to_owned),
                        location: link
                            .attribute(None, "location")
                            .filter(|l| !l.is_empty())
                            .map(str::to_owned),
                    });
                }
            }
        }
        "dimension" if is_main(element, "dimension") => {
            facts.dimension = element.attribute(None, "ref").map(str::to_owned);
        }
        "dataValidations" | "extLst" => validations_in(element, &mut facts.validations),
        "sheetProtection" if is_main(element, "sheetProtection") => {
            facts.protected = on(element.attribute(None, "sheet"));
            if facts.protected {
                facts.allowed = Allowance::ALL.into_iter().filter(|a| a.allowed_by(element)).collect();
                facts.password = ["hashValue", "password"]
                    .iter()
                    .any(|name| element.attribute(None, name).is_some_and(|v| !v.trim().is_empty()));
            }
        }
        "autoFilter" if is_main(element, "autoFilter") => {
            facts.auto_filter = element.attribute(None, "ref").and_then(|r| Area::parse(r).ok());
            facts.filtering = has_criteria(element);
        }
        "cols" if is_main(element, "cols") => {
            for col in element.child_elements().filter(|c| is_main(c, "col")) {
                if let Some(width) = column_width(col) {
                    facts.widths.push(width);
                }
            }
        }
        _ => {}
    }
}

/// Whether an `autoFilter` (a sheet's or a table's) has criteria: a `filterColumn` holding
/// a filter, not only a button setting.
#[must_use]
pub fn has_criteria(auto_filter: &Element) -> bool {
    auto_filter
        .child_elements()
        .filter(|c| local(c) == "filterColumn")
        .any(|column| column.child_elements().next().is_some())
}

/// A `col`'s own width: `customWidth` on, a `width`, not hidden, its columns within the grid.
fn column_width(col: &Element) -> Option<ColumnWidth> {
    if !on(col.attribute(None, "customWidth")) || on(col.attribute(None, "hidden")) {
        return None;
    }
    let width = col
        .attribute(None, "width")
        .map(str::trim)
        .filter(|w| py_float(w).is_some_and(|f| f.is_finite() && f >= 0.0))?;
    let first = col.attribute(None, "min").and_then(py_int)?;
    let last = col.attribute(None, "max").and_then(py_int)?;
    if !(1 <= first && first <= last && first <= i64::from(MAX_COLUMN)) {
        return None;
    }
    let clip = |n: i64| u32::try_from(n.min(i64::from(MAX_COLUMN))).unwrap_or(MAX_COLUMN);
    Some(ColumnWidth {
        first: clip(first),
        last: clip(last),
        width: width.to_owned(),
    })
}

/// A shared-string cell's index (its `v`) and its text, where the table has it.
fn shared_text<'s>(v_text: Option<&str>, strings: &'s SharedStrings) -> Option<(usize, &'s str)> {
    let index = shared_index(v_text)?;
    strings.get(index).map(|text| (index, text))
}

/// The shared string's index a shared-string cell's `v` names, as 0.1 reads it.
pub(crate) fn shared_index(v_text: Option<&str>) -> Option<usize> {
    v_text.and_then(py_int).and_then(|i| usize::try_from(i).ok())
}

/// A number cell's `v` (not empty) as a number, as 0.1 reads it: `None` when it is none.
pub(crate) fn number_of(text: &str) -> Option<CellData> {
    let text = text.trim_matches(py_space);
    if !text.is_ascii() {
        None
    } else if is_integer(text) {
        text.parse::<i128>().ok().map(CellData::Integer)
    } else {
        py_float(text).filter(|f| f.is_finite()).map(CellData::Float)
    }
}

/// Whether the `c` element `node` holds a value as [`Pass::value`] types it (its type not
/// blank), found without typing it ([`holds`]).
fn holds_value(node: CellRef<'_>, strings: &SharedStrings) -> bool {
    holds(node.kind(), node.v(), node.is().is_some(), strings)
}

/// Whether a cell of `kind`, its value read from its `v` (`v`) or its `is` (`is`), holds a
/// value as [`Pass::value`] types it (its type not blank): what a whole pass's used range
/// counts, with a formula. It does not depend on the cell's format, the locale or the
/// redaction.
fn holds(kind: Kind, v: Option<&str>, is: bool, strings: &SharedStrings) -> bool {
    match holding(kind, v, is) {
        Holding::Value(holds) => holds,
        Holding::Shared(index) => index.is_some_and(|i| strings.get(i).is_some()),
    }
}

/// What [`holds`] tells of a cell without the shared strings: whether it holds a value, or, for
/// a shared-string cell, the index its `v` names (`None`: none), which holds a value where the
/// table has that item (a whole pass's used range and missing strings, found by a row pass
/// that does not read the table: [`crate::store::notes`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Holding {
    /// Not a shared-string cell: whether it holds a value.
    Value(bool),
    /// A shared-string cell: the index it names.
    Shared(Option<usize>),
}

/// [`Holding`] of a cell of `kind`, its value read from its `v` (`v`) or its `is` (`is`).
pub(crate) fn holding(kind: Kind, v: Option<&str>, is: bool) -> Holding {
    let trimmed = || v.map(|v| v.trim_matches(py_space)).filter(|v| !v.is_empty());
    Holding::Value(match kind {
        Kind::Shared => return Holding::Shared(shared_index(v)),
        Kind::Inline => is || v.is_some(),
        Kind::Str => v.is_some(),
        Kind::Bool => matches!(
            v.unwrap_or_default().trim_matches(py_space),
            "1" | "true" | "0" | "false"
        ),
        Kind::Error => trimmed().is_some(),
        Kind::Date => trimmed().is_some_and(|text| iso_kind(text).is_some()),
        Kind::Number => v.filter(|v| !v.is_empty()).and_then(number_of).is_some(),
    })
}

/// `[+-]?[0-9]+`, the whole text.
fn is_integer(text: &str) -> bool {
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit())
}

/// A `t="d"` cell: an ISO 8601 date, time or both, kept as given.
fn iso(cell: &mut TypedCell, v_text: Option<&str>) {
    let Some(text) = v_text.map(|v| v.trim_matches(py_space)).filter(|v| !v.is_empty()) else {
        return;
    };
    match iso_kind(text) {
        None => cell.issue = Some(Issue::BadValue),
        Some(t) => (cell.v, cell.t) = (CellData::Text(text.to_owned()), t),
    }
}

/// The type of `(?:(\d{4}-\d{2}-\d{2})(?:T(TIME))?|(TIME))(?:Z|[+-]\d{2}:\d{2})?`, TIME
/// `\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?`, the whole text.
fn iso_kind(text: &str) -> Option<ValueType> {
    let chars: Vec<char> = text.chars().collect();
    let digit = |c: &char| ooxml_base::pystr::is_decimal(*c);
    let run = |at: usize, n: usize| chars.get(at..at + n).is_some_and(|s| s.iter().all(digit));
    let time = |at: usize| -> Option<usize> {
        if !(run(at, 2) && chars.get(at + 2) == Some(&':') && run(at + 3, 2)) {
            return None;
        }
        let mut end = at + 5;
        if chars.get(end) == Some(&':') && run(end + 1, 2) {
            end += 3;
            if chars.get(end) == Some(&'.') {
                let n = chars
                    .get(end + 1..)
                    .unwrap_or_default()
                    .iter()
                    .take_while(|c| digit(c))
                    .count();
                if n > 0 {
                    end += 1 + n;
                }
            }
        }
        Some(end)
    };
    let zone_ok = |at: usize| match chars.get(at..).unwrap_or_default() {
        [] | ['Z'] => true,
        ['+' | '-', ..] => chars.len() == at + 6 && run(at + 1, 2) && chars.get(at + 3) == Some(&':') && run(at + 4, 2),
        _ => false,
    };
    let date = run(0, 4) && chars.get(4) == Some(&'-') && run(5, 2) && chars.get(7) == Some(&'-') && run(8, 2);
    if date {
        if chars.get(10) == Some(&'T') {
            if let Some(end) = time(11) {
                if zone_ok(end) {
                    return Some(ValueType::DateTime);
                }
            }
        }
        if zone_ok(10) {
            return Some(ValueType::Date);
        }
    }
    let end = time(0)?;
    zone_ok(end).then_some(ValueType::Time)
}

/// An inline string's rich runs as xlsx-agent 0.1 reads them (`item_runs`): each run's text
/// decoded, neighbours alike joined.
fn inline_runs(runs: &[InlineRun]) -> TextRuns {
    let runs = merge(runs.iter().map(|(text, marks)| Run {
        text: decode_xstring(text),
        bold: marks & RUN_BOLD != 0,
        italic: marks & RUN_ITALIC != 0,
        strike: marks & RUN_STRIKE != 0,
        code: false,
    }));
    TextRuns::Inline(runs.into())
}
