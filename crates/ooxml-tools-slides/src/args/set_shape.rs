//! Owns: `ppt_set_shape`'s definition (pptx-agent 0.1.27's; a picture fill, decision
//! ppt-picture-fill-blob-2026-12-12; a sheet's background, decision
//! slide-background-tool-2026-12-15; `targets`, decision one-change-many-shapes-2026-12-23; a
//! shadow, a soft edge and gradients from the middle, decision shape-effects-2026-12-24: the
//! definition then shows `targets` as required and `target` not at all, and has the 24 optional
//! fields a strict one may have, with no room for one more; `look`, decision look-set-2027-01-01, has the
//! room of `flip_h` and `flip_v`, which `flip` says as one and which are taken still).
//!
//! Must not: hold a handler.

use super::common::{Adjustment, Line};
use super::look::{Gradient, Shadow};
use ooxml_tools::{ArgEnum, ToolArgs};

/// How a shape is mirrored.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flip {
    Horizontal,
    Vertical,
    Both,
    None,
}

/// Part of `ppt_set_shape`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetShapeItem {
    /// Shapes, each given this change, e.g. ["256.5"] or ["$card", "256.7"]. A slide (256), layout (L2), master (M0) or all (Apply to All; graphics kept) sets its background: fill or gradient only.
    #[arg(refs, sent_required, single_as_list)]
    pub targets: Option<Vec<String>>,
    /// One shape, as calls before `targets` was the only one shown gave it.
    #[arg(refs, not_sent)]
    pub target: Option<String>,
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
    /// Mirrored so, whatever it was.
    pub flip: Option<Flip>,
    /// As calls before `flip` gave it: the other direction stays.
    #[arg(not_sent)]
    pub flip_h: Option<bool>,
    /// As `flip_h`.
    #[arg(not_sent)]
    pub flip_v: Option<bool>,
    /// One of the deck's looks (describe), with its text format: replaces the shape's own and is followed when it changes. What you state goes over it. none: formatting stays, no longer followed.
    pub look: Option<String>,
    /// Colour, none, inherit, or image blob (b2): picture fill. A background: inherit follows the layout or master.
    pub fill: Option<String>,
    pub gradient: Option<Gradient>,
    pub line: Option<Line>,
    /// Outer shadow of a shape, picture, line or group.
    #[arg(text_as = "color")]
    pub shadow: Option<Shadow>,
    /// Edge faded over so many points; 0 removes.
    #[arg(minimum = 0, maximum = 1000)]
    pub soft_edge: Option<f64>,
    /// New geometry, e.g. roundRect.
    pub preset: Option<String>,
    /// Preset adjustments; one left out stays.
    pub adjustments: Option<Vec<Adjustment>>,
    pub name: Option<String>,
    /// Alt text; "" removes.
    #[arg(facts)]
    pub alt_text: Option<String>,
    /// Alt text title; "" removes.
    #[arg(facts)]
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
