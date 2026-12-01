//! Owns: `describe`'s definition (one schema for every kind, as the shared `describe` has).
//!
//! Must not: hold a handler.

use ooxml_tools::ToolArgs;

/// `describe`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "describe", description = include_str!("describe.md"))]
pub struct Describe {
    /// Document id.
    pub doc: String,
}
