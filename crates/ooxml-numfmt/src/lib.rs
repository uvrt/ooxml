//! Number formats, dates and locales (docs/architecture/README.md, section 3
//! `ooxml-numfmt`; layer 1), ported from ooxml-common's Python `numfmt.py`, `dates.py` and
//! `locales.py` (phase P3, lane P3b2). The first two are gone (phase 5): their measured
//! cases are `tests/data`, which `tests/measured.rs` holds this crate to.
//!
//! Owns: a format code's sections and tokens and what a section shows ([`code`]); the
//! locale a number is written for ([`locale`]); a date serial written through a date code,
//! with each language's month and day names ([`dates`]); a number as a chart writes it
//! ([`number`], the Python reference's rules); a cell's value as Excel shows it through its
//! number format ([`cell`], Excel's rules, measured).
//!
//! Must not: read a workbook or a document, or hold state: every value is immutable and
//! `Send + Sync`, and nothing here depends on an interpreter lock.
#![forbid(unsafe_code)]

pub mod accepted;
pub mod cell;
pub mod code;
pub mod dates;
pub mod locale;
pub mod number;

pub use cell::{cell_text, CellFormat, CellValue};
pub use code::{classify, is_date_code, sections, tokens, Classification, Kind, Token, TokenKind};
pub use dates::{date_of_serial, format_serial, format_serial_in_region, lcid_for, measured_names, Date, DateNames};
pub use locale::{canonical_language, Locale, LocaleError, EN_US};
pub use number::{format_number, shows_date};
