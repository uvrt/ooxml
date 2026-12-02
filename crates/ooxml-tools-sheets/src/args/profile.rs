//! Owns: `xlsx_profile`'s definition (xlsx-agent 0.1.43's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::ToolArgs;

/// `xlsx_profile`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_profile",
    description = include_str!("profile.md")
)]
pub struct XlsxProfile {
    /// Document id.
    pub doc: String,
    /// A table or region (t:Products), or one column (t:Products[Price]).
    pub target: String,
    /// Only these columns, by name. Default all.
    pub columns: Option<Vec<String>>,
    /// next_cursor of the previous page, with the same target.
    pub cursor: Option<String>,
}
