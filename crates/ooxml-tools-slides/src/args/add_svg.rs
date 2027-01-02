//! Owns: `ppt_add_svg`'s definition (new since 0.1: decisions svg-to-shapes-2026-12-25, svg-text-wraps-2026-12-25,
//! svg-reply-lists-2026-12-26, svg-places-children-2026-12-28, svg-images-2026-12-29,
//! svg-places-shapes-2026-12-31, looks-in-drawings-2027-01-01,
//! drawn-text-side-2027-01-02, drawn-tiles-2027-01-02).
//!
//! Must not: hold a handler.

use super::common::Bounds;
use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddSvgText {
    Auto,
    Separate,
}

/// `ppt_add_svg`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_add_svg",
    description = include_str!("add_svg.md"),
    group = "ppt_graphics",
    mutates,
    exactly_one("svg", "image")
)]
pub struct AddSvg {
    /// Document id.
    pub doc: String,
    /// Slide, s:256 or $ref.
    #[arg(refs)]
    pub slide: String,
    /// The SVG's markup.
    #[arg(facts_in_markup)]
    pub svg: Option<String>,
    /// Or an SVG blob, e.g. b2.
    pub image: Option<String>,
    /// Where the viewBox goes, its proportions kept. Default the whole slide.
    #[arg(rename = "box")]
    pub box_: Option<Bounds>,
    /// separate: every text a text box of its own. Default auto.
    pub text: Option<AddSvgText>,
    /// Retry key: a repeat with the same key makes nothing new.
    pub key: Option<String>,
}
