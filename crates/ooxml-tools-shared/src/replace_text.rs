//! Owns: `replace_text`'s definition (one schema for every kind, as the shared tool has).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, IntOrStr, ToolArgs};

/// How many matches a call expects.
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// Exactly one.
    One,
    /// Every one.
    All,
}

/// Which stories a search covers.
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplaceStories {
    /// The body.
    Body,
    /// Every story.
    All,
    /// A deck's layouts.
    Layouts,
    /// A deck's masters.
    Masters,
}

/// `replace_text`'s arguments, shared by every format.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "replace_text", description = include_str!("replace_text.md"), mutates)]
pub struct ReplaceText {
    /// Document id.
    pub doc: String,
    /// Text to replace.
    pub find: String,
    /// Replacement; with regex, \1 is a group.
    #[arg(facts)]
    pub replace: String,
    /// Matches expected.
    #[arg(default = "one")]
    pub expect: Expect,
    /// Decks: slide numbers from 1, or ids (s:256, $ref). Default all.
    #[arg(kinds("pptx"), refs)]
    pub slides: Option<Vec<IntOrStr<1>>>,
    /// Documents: only within this block or span (p:A..t:B).
    #[arg(kinds("docx"))]
    pub range: Option<String>,
    /// Documents: body (default) or all stories. Decks: body is the slides; layouts, masters, or all.
    #[arg(
        kinds("pptx", "docx"),
        kind_value("layouts", "pptx"),
        kind_value("masters", "pptx"),
        kind_description("pptx", "Body (default): the slides; layouts, masters, or all."),
        kind_description("docx", "Body (default) or all stories.")
    )]
    pub stories: Option<ReplaceStories>,
    /// find is a Python regex. Default false.
    pub regex: Option<bool>,
}
