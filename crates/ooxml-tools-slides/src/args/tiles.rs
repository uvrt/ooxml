//! Owns: `ppt_tiles`' definition (new since 0.1: decision tiles-from-rows-2026-12-23; with
//! `look`: looks-in-drawings-2027-01-01) and
//! which of its calls only read (`preview`).
//!
//! Must not: hold a handler.

use super::common::Bounds;
use ooxml_tools::{ReadsWhen, ToolArgs};

/// How the tiles are laid out.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct TilesGrid {
    /// Default the content area.
    #[arg(rename = "box")]
    pub box_: Option<Bounds>,
    #[allow(missing_docs)]
    #[arg(minimum = 1, maximum = 50)]
    pub columns: i64,
    /// Between tiles, points.
    #[arg(minimum = 0, maximum = 1000)]
    pub gap: f64,
    /// Between groups. Default gap.
    #[arg(minimum = 0, maximum = 1000)]
    pub group_gap: Option<f64>,
}

/// `ppt_tiles`' arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_tiles",
    description = include_str!("tiles.md"),
    group = "ppt_graphics",
    mutates
)]
pub struct Tiles {
    /// Document id.
    pub doc: String,
    /// Slide for new shapes, s:256 or $ref; with grid.
    #[arg(refs)]
    pub slide: Option<String>,
    /// Or existing shapes to fill, row k in the k-th; each keeps its own place and format.
    #[arg(refs)]
    pub targets: Option<Vec<String>>,
    /// Rows of d:<id> or t:<table>, /#1:#45 for some; one shape each.
    #[arg(rename = "from", sources)]
    pub from_: String,
    /// Each shape's text: {column} or {column:0.0}; \n paragraphs, \v line breaks, \{ a brace.
    #[arg(facts)]
    pub text: String,
    /// New shapes copy this one: geometry, fill, outline, text format line by line. Default a plain rectangle.
    #[arg(refs)]
    pub like: Option<String>,
    /// New shapes: one of the deck's looks (describe).
    #[arg(empty_is_absent)]
    pub look: Option<String>,
    /// Equal cells, row by row.
    pub grid: Option<TilesGrid>,
    /// Column; each group starts a new line.
    pub group_by: Option<String>,
    /// Report only, write nothing.
    pub preview: Option<bool>,
    /// Retry key: a repeat with the same key makes nothing new.
    pub key: Option<String>,
}

/// Its previews add nothing.
impl ReadsWhen for Tiles {
    fn reads(&self) -> bool {
        self.preview == Some(true)
    }
}
