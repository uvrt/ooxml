//! Owns: one tool call on a workbook as its handler runs it ([`SheetsCall`]: the workbook read
//! at the version the call reads, with its regions and what reading it keeps; the settings it
//! is read with, the host's limits, the name the call gives it; the other documents it names).
//!
//! Must not: change the workbook but through the session's store.

use crate::book::{Book, Read};
use ooxml_base::Cancel;
use ooxml_fonts::OfficeTables;
use ooxml_sheets::calculated::{Seen, Versions};
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::config::WritePolicy;
use ooxml_sheets::Workbook;
use ooxml_tools::datasets::DatasetAccess;
use ooxml_tools::{FormatCall, Limits, Run, ToolError, ToolResult};
use ooxml_tools_sheets::{BookCall, OtherDoc, Sheets};
use serde_json::{Map, Value};
use std::any::Any;
use std::sync::Arc;

/// One call on a workbook.
pub struct SheetsCall<'a> {
    /// The workbook at the version the call reads.
    pub book: &'a Book,
    /// What that version reads from its package.
    pub read: &'a Read,
    /// What the workbook's versions keep of their formulas' calculations.
    pub versions: &'a Versions,
    /// Where the call's edits are committed.
    pub editor: Option<&'a dyn ooxml_tools_sheets::edit::BookEditor>,
    /// How its cells are read.
    pub settings: &'a ReadSettings,
    /// The host's limits on the reply.
    pub limits: &'a Limits,
    /// The name the call gives it.
    pub name: &'a str,
    /// The number of its state the call reads (the reply's `version`).
    pub version: u64,
    /// Its own name, as it was opened.
    pub file: &'a str,
    /// The application's write policies on it.
    pub policies: &'a [WritePolicy],
    /// The call's cancellation.
    pub cancel: &'a dyn Cancel,
    /// The session's datasets as the call reads them.
    pub datasets: Option<&'a dyn DatasetAccess>,
    /// The other documents the call names, at the versions it reads.
    pub others: &'a [OtherDoc<'a>],
    /// The workbook as it was opened.
    pub opened: &'a Arc<Workbook>,
    /// The Office tables its column widths are measured with.
    pub office: &'a OfficeTables,
}

impl FormatCall for SheetsCall<'_> {
    fn run(&self, tool: &str, arguments: &Map<String, Value>, run: &dyn Any) -> ToolResult {
        let Some(run) = run.downcast_ref::<Run<Sheets>>() else {
            return ToolResult::failed(ToolError::internal(
                format!("{tool} is not a workbook tool"),
                "session-sheets:call",
            ));
        };
        let call = BookCall {
            book: self.read.workbook(),
            regions: self.read.regions(),
            sources: self.read.sources(),
            versions: self.versions,
            cancel: self.cancel,
            settings: self.settings,
            seen: &Seen::default(),
            limits: self.limits,
            noted: self.book.noted(),
            doc: self.name,
            version: self.version,
            name: self.file,
            policies: self.policies,
            tool,
            arguments,
            datasets: self.datasets,
            others: self.others,
            editor: self.editor,
            opened: Some(self.opened),
            office: self.office,
        };
        match run {
            Run::Read(read) => match read(&call, self.cancel) {
                Ok(done) => ToolResult::done(done),
                Err(error) => ToolResult::failed(error),
            },
            Run::Edit(edit) => edit(&call),
            Run::Tracking(edit) => edit(&call).0,
        }
    }
}
