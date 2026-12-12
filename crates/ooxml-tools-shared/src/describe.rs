//! Owns: `describe`'s definition (one schema for every kind, as the shared `describe` has;
//! a workbook's catalogue its token target too: round 61).
//!
//! Must not: hold a handler.

use ooxml_tools::ToolArgs;

/// `describe`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "describe", description = include_str!("describe.md"))]
pub struct Describe {
    /// Document id. Omit for the session: open documents, datasets and exports.
    pub doc: Option<String>,
    /// Workbooks: the reply's token target; default 3000, at most 60000 (every region and column, if it fits).
    #[arg(kinds("xlsx"), minimum = 1000, maximum = 60000)]
    pub max_tokens: Option<i64>,
}
