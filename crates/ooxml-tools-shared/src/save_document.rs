//! Owns: `save_document`'s definition (one schema for every kind, as the shared tool has)
//! and the formats it names.
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

/// The formats `save_document` names (every kind's).
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveFormat {
    /// A deck.
    Pptx,
    /// A deck's template.
    Potx,
    /// A document.
    Docx,
    /// A document's template.
    Dotx,
    /// A workbook.
    Xlsx,
    /// A workbook with macros.
    Xlsm,
    /// A workbook's template.
    Xltx,
    /// A document's text copy.
    Markdown,
    /// A deck's text copy.
    Outline,
}

impl SaveFormat {
    /// The format as the tool names it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Pptx => "pptx",
            Self::Potx => "potx",
            Self::Docx => "docx",
            Self::Dotx => "dotx",
            Self::Xlsx => "xlsx",
            Self::Xlsm => "xlsm",
            Self::Xltx => "xltx",
            Self::Markdown => "markdown",
            Self::Outline => "outline",
        }
    }
}

/// `save_document`'s arguments, shared by every format.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(
    name = "save_document",
    description = include_str!("save_document.md"),
    group = "core",
    role = "any",
    batchable = false
)]
pub struct SaveDocument {
    /// Document id.
    pub doc: String,
    /// File name, e.g. q3-review.pptx.
    pub name: String,
    /// potx/dotx/xltx: a template; outline (decks) or markdown (documents): a text copy.
    pub format: SaveFormat,
    /// Documents: strip what Word never draws (orphaned parts, rsids, web divs, template link). Default false.
    #[arg(kinds("docx"))]
    pub clean: Option<bool>,
}
