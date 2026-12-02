//! Owns: `xlsx_compare`'s definition (xlsx-agent 0.1.43's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::ToolArgs;

/// `xlsx_compare`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_compare",
    description = include_str!("compare.md"),
    documents("a", "b")
)]
pub struct XlsxCompare {
    /// Older document id.
    pub a: String,
    /// Newer document id.
    pub b: String,
    /// Tables or regions, same name in both (t:Products). Default every table.
    pub tables: Option<Vec<String>>,
    /// b's name for the one table given, if it differs.
    pub table_b: Option<String>,
    /// Key column. Default the declared or only key column in both.
    pub key: Option<String>,
    /// Compare only these columns' cells.
    pub columns: Option<Vec<String>>,
    /// Every cell by address instead: formulas by text, even if values match; names, validations, merges, conditional formats; changes outside the write policy.
    pub cells: Option<bool>,
    /// With cells: formulas' text.
    pub formula_text: Option<bool>,
    /// next_cursor of the previous page, with the same call.
    pub cursor: Option<String>,
}
