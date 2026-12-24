//! Owns: `xlsx_trace`'s definition (xlsx-agent 0.1.43's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::ToolArgs;

/// `xlsx_trace`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_trace",
    description = include_str!("trace.md"),
    group = "xlsx_trace"
)]
pub struct XlsxTrace {
    /// Document id.
    pub doc: String,
    /// t:Items/I-4, t:Items/{I-4,I-7}, t:Items/#3:#9, d:by_owner/#2, a whole table or dataset.
    #[arg(min_items = 1, datasets)]
    pub rows: Vec<String>,
    /// How far names are followed. Default 2.
    #[arg(minimum = 0, maximum = 4)]
    pub depth: Option<i64>,
    /// Characters per reply. Leave it out for the largest reply.
    #[arg(minimum = 1000)]
    pub max_chars: Option<i64>,
}
