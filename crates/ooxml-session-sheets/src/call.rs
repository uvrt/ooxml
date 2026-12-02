//! Owns: one tool call on a workbook as its handler runs it ([`SheetsCall`]: the workbook read
//! at the version the call reads, the name the call gives it).
//!
//! Must not: change the workbook but through the session's store.

use ooxml_base::Cancel;
use ooxml_sheets::Workbook;
use ooxml_tools::{FormatCall, Run, ToolError, ToolResult};
use ooxml_tools_sheets::{BookCall, Sheets};
use serde_json::{Map, Value};
use std::any::Any;

/// One call on a workbook.
pub struct SheetsCall<'a> {
    /// The workbook at the version the call reads.
    pub book: &'a Workbook,
    /// The name the call gives it.
    pub name: &'a str,
    /// The call's cancellation.
    pub cancel: &'a dyn Cancel,
}

impl FormatCall for SheetsCall<'_> {
    fn run(&self, tool: &str, arguments: &Map<String, Value>, run: &dyn Any) -> ToolResult<Value> {
        let Some(run) = run.downcast_ref::<Run<Sheets>>() else {
            return ToolResult::failed(ToolError::internal(
                format!("{tool} is not a workbook tool"),
                "session-sheets:call",
            ));
        };
        let call = BookCall {
            book: self.book,
            doc: self.name,
            tool,
            arguments,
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
