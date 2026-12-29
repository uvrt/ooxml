//! Owns: `ppt_arrange`'s definition (pptx-agent 0.1.27's; `move` and `count`: decision
//! one-change-many-shapes-2026-12-23; a cell or a row as `to`: align-to-cell-2026-12-29).
//!
//! Must not: hold a handler.

use super::common::Bounds;
use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrangeAction {
    Front,
    Back,
    Forward,
    Backward,
    Move,
    Group,
    Ungroup,
    Duplicate,
    Delete,
    Align,
    Distribute,
    Grid,
    Flow,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrangeEdge {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrangeAxis {
    Horizontal,
    Vertical,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrangeWithin {
    Shapes,
    ContentArea,
}

/// `ppt_arrange`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_arrange",
    description = include_str!("arrange.md"),
    group = "ppt_graphics",
    mutates
)]
pub struct Arrange {
    /// Document id.
    pub doc: String,
    /// Shapes, or $refs.
    #[arg(min_items = 1, refs)]
    pub targets: Vec<String>,
    /// What to do.
    pub action: ArrangeAction,
    /// move, duplicate: offset. Default 0.
    #[arg(minimum = -10000, maximum = 10000)]
    pub dx: Option<f64>,
    /// move, duplicate: offset. Default 0.
    #[arg(minimum = -10000, maximum = 10000)]
    pub dy: Option<f64>,
    /// duplicate: copies of each, each offset from the last. Default 1.
    #[arg(minimum = 1, maximum = 200)]
    pub count: Option<i64>,
    /// group, or duplicate of one shape: ref name for the new shape.
    #[arg(rename = "ref")]
    pub ref_: Option<String>,
    /// align.
    pub edge: Option<ArrangeEdge>,
    /// align: shapes (their bounds, default), slide, content_area, or a table's cell or row, $t/cell2,0 or $t/row2: in its middle without edge; the shape then moves with its cell.
    #[arg(refs)]
    pub to: Option<String>,
    /// distribute.
    pub axis: Option<ArrangeAxis>,
    /// distribute: between the outermost targets (default) or across the content area.
    pub within: Option<ArrangeWithin>,
    /// distribute: a fixed gap instead; grid, flow: between cells.
    #[arg(minimum = 0, maximum = 10000)]
    pub gap: Option<f64>,
    /// Between rows, if not gap.
    #[arg(minimum = 0, maximum = 10000)]
    pub gap_y: Option<f64>,
    /// grid; flow: at most.
    #[arg(minimum = 1, maximum = 200)]
    pub columns: Option<i64>,
    /// grid.
    #[arg(minimum = 1, maximum = 200)]
    pub rows: Option<i64>,
    /// grid, flow. Default the content area.
    #[arg(rename = "box")]
    pub box_: Option<Bounds>,
}
