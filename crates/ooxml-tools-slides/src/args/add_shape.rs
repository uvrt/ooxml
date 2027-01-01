//! Owns: `ppt_add_shape`'s definition (pptx-agent 0.1.27's, with a run's `symbol`: decision
//! symbol-write-2026-12-15; a gradient, a shadow and a soft edge, decision
//! shape-effects-2026-12-24; a shape of one's own from a `path`, decision
//! shape-from-path-2026-12-24, for which `preset` and `box` are no longer required; formats
//! named once, for which it is never sent strict, decision named-formats-2026-12-29).
//!
//! Must not: hold a handler.

use super::common::{Adjustment, Bounds, Format, Line, Paragraph, TextFrame};
use super::look::{Gradient, Shadow};
use ooxml_tools::{ArgEnum, Named, ReadsWhen, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddShapePreset {
    Textbox,
    Rect,
    #[arg(rename = "roundRect")]
    RoundRect,
    Ellipse,
    Triangle,
    Diamond,
    Parallelogram,
    Pentagon,
    Hexagon,
    Chevron,
    #[arg(rename = "homePlate")]
    HomePlate,
    #[arg(rename = "rightArrow")]
    RightArrow,
    #[arg(rename = "leftArrow")]
    LeftArrow,
    #[arg(rename = "upArrow")]
    UpArrow,
    #[arg(rename = "downArrow")]
    DownArrow,
    #[arg(rename = "flowChartProcess")]
    FlowChartProcess,
    #[arg(rename = "flowChartDecision")]
    FlowChartDecision,
    #[arg(rename = "flowChartTerminator")]
    FlowChartTerminator,
    #[arg(rename = "flowChartAlternateProcess")]
    FlowChartAlternateProcess,
    #[arg(rename = "wedgeRoundRectCallout")]
    WedgeRoundRectCallout,
    #[arg(rename = "snip1Rect")]
    Snip1Rect,
    #[arg(rename = "round2SameRect")]
    Round2SameRect,
    Can,
    Star5,
    Line,
    Other,
}

/// Part of `ppt_add_shape`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct AddShapeItem {
    /// textbox: a plain text box; other: see preset_name.
    pub preset: Option<AddShapePreset>,
    /// Instead of preset and box, a shape of your own: SVG path data in slide points, e.g. M 60 200 C 200 200 260 240 400 240 L 400 280 Z. Open (no Z): a line, unfilled unless fill is given. Overlapping parts are holes. With a box, stretched into it.
    pub path: Option<String>,
    /// Points; needed with preset. Measuring: w is the width; h, if over 0, is checked.
    #[arg(rename = "box")]
    pub box_: Option<Bounds>,
    /// Any preset, when preset is other.
    pub preset_name: Option<String>,
    /// Plain text; \n paragraphs, \v line breaks.
    #[arg(facts)]
    pub text: Option<String>,
    /// Text spec, instead of text.
    pub paragraphs: Option<Vec<Paragraph>>,
    /// Text frame.
    pub frame: Option<TextFrame>,
    /// Set h to what the text needs. Default false.
    pub fit_height: Option<bool>,
    /// One of the deck's looks (describe); what you state goes over it.
    #[arg(empty_is_absent)]
    pub look: Option<String>,
    /// Colour or none. Default the theme's; arcs, brackets, braces: none.
    pub fill: Option<String>,
    /// Instead of fill.
    pub gradient: Option<Gradient>,
    pub line: Option<Line>,
    #[arg(text_as = "color")]
    pub shadow: Option<Shadow>,
    /// Edge faded over so many points.
    #[arg(minimum = 0, maximum = 1000)]
    pub soft_edge: Option<f64>,
    /// Preset adjustments; one left out keeps its default.
    pub adjustments: Option<Vec<Adjustment>>,
    /// Measuring: measure as this shape (font, insets, placeholder) instead of preset.
    #[arg(refs)]
    pub like: Option<String>,
    pub name: Option<String>,
    #[arg(facts)]
    pub alt_text: Option<String>,
    /// Ref name (a-z, 0-9, _): later arguments write $name.
    #[arg(rename = "ref")]
    pub ref_: Option<String>,
}

/// `ppt_add_shape`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_add_shape",
    description = include_str!("add_shape.md"),
    group = "ppt_graphics",
    mutates,
    strict = false
)]
pub struct AddShape {
    /// Document id.
    pub doc: String,
    /// Slide, s:256 or $ref.
    #[arg(refs)]
    pub slide: String,
    /// As in ppt_set_text: {"head": {"bold": true, "size": 13}}.
    #[arg(empty_is_absent)]
    pub styles: Option<Named<Format>>,
    /// The shapes, back to front.
    pub items: Vec<AddShapeItem>,
    /// Measure the items' text only; add nothing. Default false.
    pub measure: Option<bool>,
    /// Retry key: a repeat with the same key makes nothing new.
    pub key: Option<String>,
}

/// Its calls that measure (`measure: true`) add nothing.
impl ReadsWhen for AddShape {
    fn reads(&self) -> bool {
        self.measure == Some(true)
    }
}
