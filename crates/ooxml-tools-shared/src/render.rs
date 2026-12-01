//! Owns: `render`'s definition (one schema for every kind, as the shared tool has).
//!
//! Must not: hold a handler.

use ooxml_tools::{IntOrStr, ToolArgs};

/// `render`'s sheet: the pages tiled into one labelled image.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderSheet {
    #[arg(minimum = 1, maximum = 8)]
    pub columns: Option<i64>,
    /// Each tile's px.
    #[arg(minimum = 160, maximum = 1280)]
    pub width: Option<i64>,
}

/// `render`'s arguments, shared by every format.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "render", description = include_str!("render.md"), batchable = false, read_batchable)]
pub struct Render {
    /// Document id.
    pub doc: String,
    /// Decks: slide numbers from 1, or ids (s:256, $ref); layouts L2, masters M0.
    #[arg(kinds("pptx"), refs)]
    pub slides: Option<Vec<IntOrStr<1>>>,
    /// Documents: page numbers from 1.
    #[arg(kinds("docx"), minimum = 1)]
    pub pages: Option<Vec<i64>>,
    /// Pixels, 200-2576. Default 1280 (slides), 1000 (pages).
    #[arg(minimum = 200, maximum = 2576)]
    pub width: Option<i64>,
    /// Up to 30 in one labelled image; {} for defaults.
    pub sheet: Option<RenderSheet>,
    /// Documents: blocks, spans p:A..t:B or sections s:2; their facts, pages.
    #[arg(kinds("docx"), single_as_list)]
    pub range: Option<Vec<String>>,
    /// Quicker image while building: same layout, approximate pixels; the result says so.
    /// Default false.
    #[arg(kinds("docx"))]
    pub fast: Option<bool>,
}
