//! Owns: `ppt_compare_slides`'s definition (pptx-agent 0.1.27's, its reference's slide by $ref too:
//! decision equal-differences-once-2026-12-26).
//!
//! Must not: hold a handler.

use ooxml_tools::{IntOrStr, ToolArgs};

/// Expected values: fixes go toward it.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct CompareSlidesReference {
    /// s:300 or $ref.
    #[arg(refs)]
    pub slide: String,
    /// Default doc.
    pub doc: Option<String>,
}

/// `ppt_compare_slides`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_compare_slides",
    description = include_str!("compare_slides.md"),
    group = "ppt_slides",
    documents("doc", "reference.doc")
)]
pub struct CompareSlides {
    /// Document id.
    pub doc: String,
    /// Slide numbers from 1, or ids (s:256, $ref); at least two (one with reference).
    #[arg(refs)]
    pub slides: Vec<IntOrStr<1>>,
    /// Expected values: fixes go toward it.
    pub reference: Option<CompareSlidesReference>,
    /// next_cursor of the previous page.
    pub cursor: Option<String>,
}
