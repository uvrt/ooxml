//! Owns: `ppt_draft_slides`'s definition (pptx-agent 0.1.27's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::ToolArgs;

/// `ppt_draft_slides`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_draft_slides",
    description = include_str!("draft_slides.md"),
    group = "ppt_slides",
    mutates
)]
pub struct DraftSlides {
    /// Document id.
    pub doc: String,
    /// The outline.
    #[arg(facts_in_markup)]
    pub markdown: String,
    /// First new slide's position from 1. Default last.
    #[arg(minimum = 1, maximum = 10000)]
    pub at: Option<i64>,
}
