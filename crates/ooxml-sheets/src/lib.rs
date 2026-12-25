//! Workbooks, read (docs/architecture/README.md, section 3 `ooxml-sheets`; layer 3): what
//! ooxml-edit 0.1's Python workbook reader read of a SpreadsheetML package, ported for the chart
//! tools first (a chart's embedded workbook, read cell by cell through its series' formulas)
//! and kept general for the sheets phase to build on.
//!
//! Owns: addresses -- an agent's forms, read and written in one canonical form, and A1
//! references and chart formulas beneath them ([`address`]); a workbook opened from its package,
//! its sheets found by name through the main part's relationships, its shared strings and
//! its date system ([`Workbook`]); a sheet's cells read by position ([`Worksheet`],
//! [`Value`]).
//!
//! Exact arithmetic over a workbook's doubles, as xlsx-agent 0.1's derive does it: sums held
//! exactly, rationals rounded once, `round` half away from zero on the repr ([`exact`]).
//!
//! The rows a `t:` address names, as a document's or deck's `from` takes them, saved values
//! only where Excel keeps them ([`source`]).
//!
//! What Excel would repair in how the parts hold together, by code and address
//! ([`structure`]).
//!
//! Beside the reading, [`write`]: a workbook written cell by cell ([`WorkbookWriter`]), as
//! ooxml-edit writes the cells a chart edit changes, and a new one-sheet workbook
//! ([`NewBook`]), as ooxml-edit writes the one behind a new chart.
//!
//! The values of its formulas ([`calculated`]), which `ooxml-formula` calculates over its cells.
//!
//! Must not: calculate a formula itself (`ooxml-formula` does), or hold state beyond what one opened
//! workbook memoises: every value is `Send + Sync`, and nothing here depends on an
//! interpreter lock.
#![forbid(unsafe_code)]

pub mod address;
pub mod book;
pub mod calculated;
pub mod cells;
pub mod clean;
pub mod config;
pub mod declare;
mod error;
pub mod exact;
pub mod filter;
pub mod formula;
mod items;
pub mod manage;
pub mod notes;
/// What tests and fuzz targets outside the crate compare (not an interface).
#[doc(hidden)]
pub mod probe {
    pub use crate::store::quick::agree as plain_rows_agree;
}
pub mod pivots;
pub mod policy;
pub mod protection;
mod read;
pub mod redact;
pub mod restructure;
mod sheet;
pub mod source;
mod store;
pub mod structure;
pub mod widths;
pub mod write;

pub use address::{
    canonical_address, column_index, column_letters, parse_address, parse_formula, Address, AddressError, Area, Cell,
    InvalidAddress, SheetRange, MAX_COLUMN, MAX_ROW,
};
pub use book::Workbook;
pub use error::SheetsError;
pub use sheet::{Value, Worksheet};
pub use write::{Axis, NewBook, NewCell, NewValue, Shift, WorkbookWriter, Write};

/// SpreadsheetML's main namespace (transitional), the one ooxml-edit reads.
pub const SML_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
