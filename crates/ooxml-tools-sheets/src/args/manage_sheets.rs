//! Owns: `xlsx_manage_sheets`'s definition (xlsx-agent 0.1.43's, with round 61's protect and unprotect).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManageSheetsAction {
    Add,
    Rename,
    Clear,
    Delete,
    Hide,
    Unhide,
    Protect,
    Unprotect,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManageSheetsAllow {
    SelectLocked,
    SelectUnlocked,
    FormatCells,
    FormatColumns,
    FormatRows,
    InsertColumns,
    InsertRows,
    InsertHyperlinks,
    DeleteColumns,
    DeleteRows,
    Sort,
    Autofilter,
    PivotTables,
    Objects,
    Scenarios,
}

/// `xlsx_manage_sheets`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_manage_sheets",
    description = include_str!("manage_sheets.md"),
    group = "xlsx_edit",
    mutates,
    strict = false
)]
pub struct XlsxManageSheets {
    /// Document id.
    pub doc: String,
    /// What to do.
    pub action: ManageSheetsAction,
    /// The sheet: its name or #id.
    pub sheet: Option<String>,
    /// add, rename: the new name (31 characters at most).
    pub name: Option<String>,
    /// add: 1 is the first tab; default the end.
    pub position: Option<i64>,
    /// delete: write #REF! into what refers to it. clear: into formulas naming its tables. unprotect: no password.
    pub force: Option<bool>,
    /// protect, unprotect: the sheet's password.
    pub password: Option<String>,
    /// protect: what stays allowed; default select_locked, select_unlocked.
    pub allow: Option<Vec<ManageSheetsAllow>>,
}
