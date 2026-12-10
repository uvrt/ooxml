//! Owns: `set_properties`' definition (one schema for every kind, as the shared tool has).
//!
//! Must not: hold a handler.

use ooxml_tools::ToolArgs;

/// `set_properties`'s arguments, shared by every format.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(
    name = "set_properties",
    description = include_str!("set_properties.md"),
    group = "shared_misc",
    mutates
)]
pub struct SetProperties {
    /// Document id.
    pub doc: String,
    /// Title.
    pub title: Option<String>,
    /// Author.
    pub author: Option<String>,
    /// Editing language, e.g. en-US.
    pub language: Option<String>,
    /// Subject.
    pub subject: Option<String>,
    /// Decks: first remove every property naming people or origin (core, company, manager, custom, thumbnail).
    #[arg(kinds("pptx"))]
    pub clear: Option<bool>,
}
