//! Owns: `ppt_set_text`'s definition (pptx-agent 0.1.27's, with a run's `symbol`: decision
//! symbol-write-2026-12-15).
//!
//! Must not: hold a handler.

use super::common::{Paragraph, TextFrame};
use ooxml_tools::ToolArgs;

/// Part of `ppt_set_text`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetTextItem {
    /// Shape 256.5, cell 256.7/cell1,2, notes 256/notes, or $ref.
    #[arg(refs)]
    pub target: String,
    /// Plain text; \n paragraphs, \v line breaks.
    #[arg(facts)]
    pub text: Option<String>,
    /// Text spec, instead of text.
    pub paragraphs: Option<Vec<Paragraph>>,
    /// Text frame.
    pub frame: Option<TextFrame>,
}

/// `ppt_set_text`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_set_text",
    description = include_str!("set_text.md"),
    mutates
)]
pub struct SetText {
    /// Document id.
    pub doc: String,
    /// Targets and their text.
    pub items: Vec<SetTextItem>,
}
