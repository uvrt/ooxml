//! Excel's formulas (docs/architecture/README.md, section 3 `ooxml-formula`; layer 2).
//!
//! Owns: a formula's text as tokens ([`tokens`]), compared and moved ([`normalise`],
//! [`shift`]); a formula parsed once per different relative formula ([`Formulas`]); and a
//! cell's value calculated on demand ([`Calculation`]) over a host's cells ([`Cells`]); and
//! whether that may be another since some of them changed ([`Outdated`]).
//!
//! **The central rule.** A result is a value (Excel's errors included) or
//! [`Value::NotCalculated`] with the reason and the first cell it arose in. Only behaviour
//! measured in Excel is calculated (crates/ooxml-oracle/excel/observations/
//! formulas-excel.json, `tests/measured.rs`); an unknown function, an unsupported feature or
//! an unmeasured input is never guessed, nor is anything that depends on it.
//!
//! Must not: know a workbook, XML or a tool; recurse over cells; or use a standard maths
//! function whose last bit differs by platform (`clippy.toml` lists them).
#![forbid(unsafe_code)]

mod alike;
mod arrays;
pub mod collate;
mod columns;
mod criteria;
mod dates;
mod evaluate;
mod formatted;
mod functions;
pub mod grid;
mod lexer;
mod logs;
mod lookup;
mod number;
mod outdated;
mod parse;
mod ranks;
mod refer;
mod results;
mod same;
mod spans;
mod strings;
mod subtotal;
mod text;
mod times;
mod value;

pub use evaluate::{Calculation, Content, Setup, Stopped};
pub use lexer::{tokens, Token, TokenKind, Unclosed};
pub use ooxml_base::Rests;
pub use outdated::{Changes, Outdated, Refers};
pub use parse::{Formula, Formulas, MAX_DEPTH, MAX_LENGTH};
pub use results::Results;
pub use same::{normalise, shift, ShiftError};
pub use value::{Area, Cell, Cells, Clock, ExcelError, Named, NotCalculated, Reached, Reason, Value};
