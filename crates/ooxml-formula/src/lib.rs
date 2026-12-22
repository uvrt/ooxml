//! Excel's formulas (docs/architecture/README.md, section 3 `ooxml-formula`; layer 2).
//!
//! Owns: a formula's text as tokens ([`tokens`]), compared and moved ([`normalise`],
//! [`shift`]).
//!
//! Must not: know a workbook, XML or a tool.
#![forbid(unsafe_code)]

pub mod grid;
mod lexer;
mod same;

pub use lexer::{tokens, Token, TokenKind, Unclosed};
pub use same::{normalise, shift, ShiftError};
