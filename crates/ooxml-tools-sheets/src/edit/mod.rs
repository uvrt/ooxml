//! Owns: a workbook's edits as the tools work them out ([`BookEdit`]: on the head version
//! the session hands it, a new package or nothing), and what the session commits them
//! through ([`BookEditor`]).
//!
//! Must not: commit anything (the session's editor does).

use ooxml_opc::Package;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::source::{Regions, SourceCache};
use ooxml_sheets::Workbook;
use ooxml_tools::ToolError;
use serde_json::Value;
use std::sync::Arc;

/// The version an edit is worked out on: the head as the session's store holds it.
pub struct Head<'a> {
    /// The workbook read from it.
    pub book: &'a Arc<Workbook>,
    /// Its regions.
    pub regions: &'a Regions,
    /// How its cells are read (the format's reader settings).
    pub settings: &'a ReadSettings,
    /// What reading it keeps.
    pub sources: &'a SourceCache,
    /// Its package, which the edit's changes go from.
    pub package: &'a Package,
    /// Its number (what a call's `revision` names).
    pub version: u64,
}

/// What an edit worked out: its reply's data and, where it changes the workbook, the
/// package it leaves, with the parts its outcome rests on beside the ones it changes.
pub struct Prepared {
    /// The reply's data.
    pub out: Value,
    /// The workbook after it; `None`: nothing changed.
    pub package: Option<Package>,
    /// The parts it read, beside those it changed (a commit meanwhile that changes one
    /// makes the edit worked out again).
    pub reads: Vec<String>,
}

/// One edit, worked out on whatever head the session commits it on.
pub trait BookEdit {
    /// The edit on `head`.
    ///
    /// # Errors
    /// Its refusal, nothing changed.
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError>;
}

/// What an edit's commit gave the call.
#[derive(Debug, Clone)]
pub struct Edited {
    /// The reply's data, as the edit worked it out on the head it committed on.
    pub out: Value,
    /// Whether it changed the workbook.
    pub changed: bool,
}

/// Where a call's edits are committed: the session's.
pub trait BookEditor {
    /// `edit`, worked out on the head and committed as one step.
    ///
    /// # Errors
    /// The edit's refusal, or the store's; nothing changed.
    fn run(&self, edit: &dyn BookEdit) -> Result<Edited, ToolError>;
}
