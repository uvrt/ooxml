//! Owns: `ppt_add_slide`'s definition (pptx-agent 0.1.27's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::ToolArgs;

/// `ppt_add_slide`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_add_slide",
    description = include_str!("add_slide.md"),
    group = "ppt_slides",
    mutates
)]
pub struct AddSlide {
    /// Document id.
    pub doc: String,
    /// Layout name, from describe, e.g. Title and Content.
    pub layout: String,
    /// Position from 1. Default last.
    #[arg(minimum = 1, maximum = 10000)]
    pub at: Option<i64>,
    /// Title text.
    #[arg(facts)]
    pub title: Option<String>,
    /// Body text: a paragraph per line, two spaces of indent per level.
    #[arg(facts)]
    pub body: Option<String>,
    /// Speaker notes.
    #[arg(facts)]
    pub notes: Option<String>,
    /// Ref name for the slide, e.g. page: later ops of a batch write its placeholders by type, idx or name ($page/title, $page/13).
    #[arg(rename = "ref")]
    pub ref_: Option<String>,
    /// Retry key: a repeat with the same key makes nothing new.
    pub key: Option<String>,
}
