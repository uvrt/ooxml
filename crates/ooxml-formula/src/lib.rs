//! Excel's formulas (docs/architecture/README.md, section 3 `ooxml-formula`; layer 2).
//!
//! Owns: a formula's text as tokens ([`tokens`]), compared and moved ([`normalise`],
//! [`shift`]); and Excel's values and arithmetic.
//!
//! **The central rule.** A result is a value (Excel's errors included) or
//! [`Value::NotCalculated`] with the reason and the first cell it arose in. Only behaviour
//! measured in Excel is calculated (crates/ooxml-oracle/excel/observations/
//! formulas-excel.json); an unknown function, an unsupported feature or
//! an unmeasured input is never guessed, nor is anything that depends on it.
//!
//! Must not: know a workbook, XML or a tool; recurse over cells; or use a standard maths
//! function whose last bit differs by platform (`clippy.toml` lists them).
#![forbid(unsafe_code)]

pub mod grid;
mod lexer;
mod number;
mod same;
mod text;
mod value;

pub use lexer::{tokens, Token, TokenKind, Unclosed};
pub use same::{normalise, shift, ShiftError};
pub use value::{Area, Cell, ExcelError, NotCalculated, Reason, Value};
