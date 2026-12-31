//! Owns: `ppt_manage_slides`'s definition (pptx-agent 0.1.27's, byte-equal).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManageSlidesAction {
    Duplicate,
    Move,
    Delete,
    FindByTitle,
    DeleteEmptyPlaceholders,
    SetLayout,
    Import,
}

/// `ppt_manage_slides`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_manage_slides",
    description = include_str!("manage_slides.md"),
    group = "ppt_slides",
    mutates,
    documents("doc", "source_doc")
)]
pub struct ManageSlides {
    /// Document id.
    pub doc: String,
    /// What to do.
    pub action: ManageSlidesAction,
    /// The slide, s:256 or $ref (import: in source_doc).
    #[arg(refs)]
    pub slide: Option<String>,
    /// move, duplicate, import: new position from 1. Default after it; import: last.
    #[arg(minimum = 1, maximum = 10000, alias = "at")]
    pub to: Option<i64>,
    /// duplicate, import: the copy's notes.
    #[arg(facts)]
    pub notes: Option<String>,
    /// find_by_title: the title.
    pub title: Option<String>,
    /// duplicate, import: ref name for the copy.
    #[arg(rename = "ref")]
    pub ref_: Option<String>,
    /// set_layout: L2 or its name. import: source copies the source's layout in if missing.
    pub layout: Option<String>,
    /// import: the deck to copy from, d2.
    pub source_doc: Option<String>,
}
