//! Owns: what a workbook's tool is handed ([`BookCall`]: the workbook at the version the call
//! reads, with its regions, what reading it keeps and the settings it is read with; the name
//! the call gives it, the tool and its arguments as the host took them, the host's limits on
//! the reply), the
//! format's types ([`Sheets`]), and the refusal of a tool or form not ported yet
//! ([`not_supported`], decision D1's shape).
//!
//! Must not: change the workbook.

use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::config::WritePolicy;
use ooxml_sheets::source::{Regions, SourceCache};
use ooxml_sheets::Workbook;
use ooxml_tools::datasets::DatasetAccess;
use ooxml_tools::{FormatTypes, Limits, ToolError, WayOut};
use serde_json::{Map, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The tools a workbook is served by today, besides the session's history (`undo`): what a
/// not-supported refusal names as the way out.
pub const SERVED: [&str; 4] = ["open_document", "close_document", "read_blob", "undo"];

/// The workbook format's types: a tool reads, and edits through, one [`BookCall`].
#[derive(Debug, Clone, Copy)]
pub struct Sheets;

impl FormatTypes for Sheets {
    type Version<'a> = BookCall<'a>;
    type Editing<'a> = BookCall<'a>;
    type Tracked = ();
}

/// One call on a workbook, as its handler is handed it.
#[derive(Clone, Copy)]
pub struct BookCall<'a> {
    /// The workbook at the version the call reads, shared (a dataset the call makes may keep
    /// it, to read its cells' rich text when asked for).
    pub book: &'a Arc<Workbook>,
    /// Its regions at that version: its Excel tables, the tables the application declared
    /// and the sheets it withholds.
    pub regions: &'a Regions,
    /// What reading that version keeps (each table's cells, each sheet's facts).
    pub sources: &'a SourceCache,
    /// How its cells are read (the format's reader settings).
    pub settings: &'a ReadSettings,
    /// The host's limits on the reply.
    pub limits: &'a Limits,
    /// What the workbook's session has said once.
    pub noted: &'a Noted,
    /// The name the call gives the workbook (its reply names it so).
    pub doc: &'a str,
    /// The number of the workbook's state the call reads (its reply's `version`): what a
    /// cursor of a check of it belongs to.
    pub version: u64,
    /// The workbook's own name, as it was opened (`describe` names it).
    pub name: &'a str,
    /// The application's write policies on it, each narrowing the ones before (none: the
    /// session's role decides what is written).
    pub policies: &'a [WritePolicy],
    /// The tool called.
    pub tool: &'a str,
    /// Its arguments, as the host took them.
    pub arguments: &'a Map<String, Value>,
    /// The session's datasets as the call reads them (`d:...`); `None`: the host hands none.
    pub datasets: Option<&'a dyn DatasetAccess>,
}

impl<'a> BookCall<'a> {
    /// The call as asked, apart from its workbook.
    #[must_use]
    pub fn asked(&self) -> Asked<'a> {
        Asked {
            tool: self.tool,
            arguments: self.arguments,
            limits: self.limits,
        }
    }
}

/// A call as asked, apart from any workbook: the tool, its arguments and the host's limits on
/// the reply (what a refusal's way out and a page's budget are made of).
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// The tool called.
    pub tool: &'a str,
    /// Its arguments, as the host took them.
    pub arguments: &'a Map<String, Value>,
    /// The host's limits on the reply.
    pub limits: &'a Limits,
}

/// What a workbook's session has said once, as 0.1 kept it on the workbook: a note the
/// first such call gives, and none after (every version of the workbook shares it).
#[derive(Debug, Default)]
pub struct Noted {
    rows_for_cells: AtomicBool,
}

impl Noted {
    /// Whether this is the first read of a sheet's cells as the table rows that hold them.
    pub(crate) fn first_rows_for_cells(&self) -> bool {
        !self.rows_for_cells.swap(true, Ordering::Relaxed)
    }
}

/// The refusal of `call` as not supported yet: the tool, with its action where it has one
/// (`xlsx_manage_sheets rename`), as the form; the tools a workbook is served by as the way
/// out. Nothing was changed.
#[must_use]
pub fn not_supported(call: &BookCall<'_>) -> ToolError {
    let form = match call.arguments.get("action").and_then(Value::as_str) {
        Some(action) => format!("{} {action}", call.tool),
        None => call.tool.to_owned(),
    };
    refusal(&format!("{form} on a workbook"))
}

/// The not-supported refusal of `form`, with the tools a workbook is served by as the way out.
#[must_use]
pub fn refusal(form: &str) -> ToolError {
    let way_out = WayOut::names(SERVED).unwrap_or_else(|| WayOut::one(Value::from(SERVED[0])));
    ToolError::not_supported(form, way_out)
}

#[cfg(test)]
mod tests;
