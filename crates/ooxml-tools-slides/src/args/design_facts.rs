//! Owns: `ppt_design_facts`'s definition (pptx-agent 0.1.27's, byte-equal).
//!
//! Must not: hold a handler.

use super::common::Bounds;
use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesignFactsInclude {
    Palette,
    Groups,
    Empty,
    Alignment,
    Vocabulary,
    TextSizes,
    ZOrder,
}

/// `ppt_design_facts`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_design_facts",
    description = include_str!("design_facts.md"),
    group = "ppt_graphics"
)]
pub struct DesignFacts {
    /// Document id.
    pub doc: String,
    /// Slide, s:256 or $ref.
    #[arg(refs)]
    pub slide: String,
    /// Only shapes centred here. Default the slide (content area for empty regions).
    pub region: Option<Bounds>,
    /// Near-miss tolerance. Default 2.
    #[arg(minimum = 0, maximum = 100)]
    pub within: Option<f64>,
    /// Facts to report. Default all.
    pub include: Option<Vec<DesignFactsInclude>>,
}
