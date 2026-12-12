//! Excel's tools (design section 9; phase 4, S3: the shim).
//!
//! Owns: every tool xlsx-agent offers for workbooks, defined in Rust -- its own (`xlsx_*`,
//! [`args`]) and the shared ones it serves (`ooxml-tools-shared`'s `describe`, `find_text`
//! and `save_document`) -- registered for workbooks ([`register`]); the call a handler is
//! handed ([`BookCall`], the format's [`Sheets`] types); the not-supported refusal every
//! handler answers until its port ([`not_supported`]); a workbook's refusals as tool errors
//! ([`source_error`]); the reading tools ported (`xlsx_read`); the names a model writes that the host
//! does not settle ([`TOOL_HINTS`]); and the application's configuration of the format,
//! checked for its form as xlsx-agent 0.1.43 checks it ([`config`]: declared tables, the
//! write policy, the reader's settings), held for the ports that apply it.
//!
//! Must not: change a workbook: a refused call changes nothing.
#![forbid(unsafe_code)]

mod alone;
pub mod args;
mod call;
pub mod codes;
pub mod config;
mod dataset;
pub mod edit;
mod hints;
mod markdown;
mod ranges;
mod read;
mod refusals;
mod register;
mod save;
pub mod undo_scope;

pub use alone::without_workbook;
pub use call::{not_supported, refusal, Asked, BookCall, Noted, OtherBook, OtherDoc, Sheets, SERVED};
pub use hints::TOOL_HINTS;
pub use refusals::{config_refused, source_error, source_error_or, RESAVE};
pub use register::register;
