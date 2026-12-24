//! Owns: the arguments that say how a shape looks beyond a colour and a line, as `ppt_add_shape`
//! and `ppt_set_shape` share them: a gradient (pptx-agent 0.1.27's, with the kinds that go from
//! the middle outwards) and a shadow (decision `shape-effects-2026-12-24`).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

/// One colour of a gradient.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct GradientStop {
    /// 0-100 %.
    #[arg(minimum = 0, maximum = 100)]
    pub position: f64,
    pub color: String,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientKind {
    Linear,
    Circle,
    Rect,
    Shape,
}

/// A gradient.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct Gradient {
    pub stops: Vec<GradientStop>,
    /// linear, or from the middle (position 0) outwards in circles, rectangles or the shape's outline.
    #[arg(sent_required, alias = "path")]
    pub kind: Option<GradientKind>,
    /// Degrees, linear only. Default 90.
    #[arg(minimum = 0, maximum = 360)]
    pub angle: Option<f64>,
}

/// An outer shadow.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct Shadow {
    /// With its opacity, e.g. 000000 alpha=40%. none removes the shadow; inherit gives the theme's back.
    #[arg(sent_required)]
    pub color: Option<String>,
    /// Points.
    #[arg(sent_required, minimum = 0, maximum = 1000)]
    pub blur: Option<f64>,
    /// Points from the shape.
    #[arg(sent_required, minimum = 0, maximum = 1000)]
    pub distance: Option<f64>,
    /// Degrees: 0 right, 90 below.
    #[arg(sent_required, minimum = 0, maximum = 360)]
    pub angle: Option<f64>,
}
