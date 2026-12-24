//! Owns: `ppt_set_shape`'s definition (pptx-agent 0.1.27's; a picture fill, decision
//! ppt-picture-fill-blob-2026-12-12; a sheet's background, decision
//! slide-background-tool-2026-12-15; `targets`, decision one-change-many-shapes-2026-12-23: with
//! it the tool has the 24 optional fields a strict definition may have, and no room for one
//! more).
//!
//! Must not: hold a handler.

use super::common::{Adjustment, Line};
use ooxml_tools::ToolArgs;

/// Part of `ppt_set_shape`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetShapeStops {
    /// 0-100 %.
    #[arg(minimum = 0, maximum = 100)]
    pub position: f64,
    pub color: String,
}

/// Part of `ppt_set_shape`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetShapeGradient {
    pub stops: Vec<SetShapeStops>,
    /// Degrees. Default 90.
    #[arg(minimum = 0, maximum = 360)]
    pub angle: Option<f64>,
}

/// Part of `ppt_set_shape`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetShapeItem {
    /// Shape, e.g. 256.5 or $ref. A slide (256), layout (L2), master (M0) or all (Apply to All; graphics kept) sets its background: fill or gradient only.
    #[arg(refs)]
    pub target: Option<String>,
    /// Instead of target: several, each given this change.
    #[arg(refs)]
    pub targets: Option<Vec<String>>,
    #[arg(minimum = -10000, maximum = 10000)]
    pub x: Option<f64>,
    #[arg(minimum = -10000, maximum = 10000)]
    pub y: Option<f64>,
    #[arg(minimum = 0, maximum = 10000)]
    pub w: Option<f64>,
    #[arg(minimum = 0, maximum = 10000)]
    pub h: Option<f64>,
    /// Degrees clockwise.
    #[arg(minimum = -360, maximum = 360)]
    pub rotation: Option<f64>,
    pub flip_h: Option<bool>,
    pub flip_v: Option<bool>,
    /// Colour, none, inherit, or image blob (b2): picture fill. A background: inherit follows the layout or master.
    pub fill: Option<String>,
    pub gradient: Option<SetShapeGradient>,
    pub line: Option<Line>,
    /// New geometry, e.g. roundRect.
    pub preset: Option<String>,
    /// Preset adjustments.
    pub adjustments: Option<Vec<Adjustment>>,
    pub name: Option<String>,
    /// Alt text; "" removes.
    pub alt_text: Option<String>,
    /// Alt text title; "" removes.
    pub alt_title: Option<String>,
    /// Click hyperlink URL; "" removes.
    pub link: Option<String>,
}

/// `ppt_set_shape`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_set_shape",
    description = include_str!("set_shape.md"),
    mutates
)]
pub struct SetShape {
    /// Document id.
    pub doc: String,
    /// Shapes and their changes.
    pub items: Vec<SetShapeItem>,
}
