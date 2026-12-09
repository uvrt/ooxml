//! Excel's format of the session (design phase 3, section 3; layer 5.1; phase 4, S3).
//!
//! Owns: [`SheetsFormat`], how a session opens workbooks and their tools -- detected and
//! refused as xlsx-agent 0.1.43 detected and refused them, held through the shared store
//! ([`Book`]: ids, versions, undo and redo), saved losslessly, summarised as xlsx-agent's
//! `open_document` summarised them, made by `new_document` (blank or from a template), with
//! the application's configuration -- and one open
//! workbook as the session holds it ([`SheetsDoc`]), whose tool calls run their handlers on
//! the workbook at the version the call reads ([`SheetsCall`]), and the rows its `t:`
//! addresses name for another document's call (saved values only where Excel keeps them); and the definitions a session
//! of workbooks serves ([`exports`]).
//!
//! Must not: hold a session's table of documents or dispatch a call (`ooxml-session` does),
//! implement a tool's logic (`ooxml-tools-sheets` does), or depend on `ooxml-host`.
#![forbid(unsafe_code)]

mod book;
mod call;
mod editor;
mod format;
mod new_book;
mod source;
mod touched;
mod undo_scope;
mod validation;

pub use book::{Book, BookError};
pub use call::SheetsCall;
pub use format::{SheetsDoc, SheetsFormat, TABLE_PREFIX};
pub use ooxml_tools_sheets::RESAVE;

use ooxml_session::{DocKind, Format, Registry};
use std::sync::Arc;

/// The definitions a session of workbooks serves (as [`Registry::export`]).
#[must_use]
pub fn exports() -> Vec<serde_json::Value> {
    let formats: Vec<Arc<dyn Format>> = vec![Arc::new(SheetsFormat::default())];
    Registry::of(&formats).export(DocKind::Xlsx)
}
