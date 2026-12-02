//! Owns: `find_text`'s definition (one schema for every kind, as the shared tool has: a
//! deck's `slides`, a workbook's `range`).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, IntOrStr, ToolArgs};

/// Which stories a search covers.
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindStories {
    /// The body.
    Body,
    /// Every story.
    All,
    /// A deck's layouts.
    Layouts,
    /// A deck's masters.
    Masters,
}

/// `find_text`'s arguments, shared by every format.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "find_text", description = include_str!("find_text.md"))]
pub struct FindText {
    /// Document id.
    pub doc: String,
    /// Text to find.
    pub text: String,
    /// text is a Python regex. Default false.
    pub regex: Option<bool>,
    /// Decks: slide numbers from 1, or ids (s:256, $ref). Default all.
    #[arg(kinds("pptx"), refs)]
    pub slides: Option<Vec<IntOrStr<1>>>,
    /// Documents: only within this block or span (p:A..t:B). Workbooks: a sheet, range or table.
    #[arg(
        kinds("docx", "xlsx"),
        kind_description("docx", "Only within this block or span (p:A..t:B)."),
        kind_description("xlsx", "Only within this sheet, range or table.")
    )]
    pub range: Option<String>,
    /// Documents: body (default) or all stories. Decks: body is the slides; layouts, masters, or all.
    #[arg(
        kinds("pptx", "docx"),
        kind_value("layouts", "pptx"),
        kind_value("masters", "pptx"),
        kind_description("pptx", "Body (default): the slides; layouts, masters, or all."),
        kind_description("docx", "Body (default) or all stories."),
        kind_neutral("body", "all")
    )]
    pub stories: Option<FindStories>,
    /// next_cursor of the previous page.
    pub cursor: Option<String>,
}
