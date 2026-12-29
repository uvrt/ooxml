//! Owns: `ppt_arrange`'s grid and flow (pptx-agent 0.1's `_grid` over `edit/layout.py`'s
//! `grid(fit="fill")` and `flow`): the targets, in the order given, in a box or the slide's
//! content area -- in equal cells filled row by row, each shape sized to its cell (a picture
//! scaled to fit it, keeping its aspect, centred); or kept at their size, centred in cells as
//! large as the largest, wrapping where the box ends. Shapes that do not fit are refused
//! with the area. The answer gives the area and each shape's drawn box.
//!
//! Must not: check the deck after the edit or commit.

use super::boxes::{content_area, one_slide, outermost, Mover};
use super::{address, Answer};
use crate::args::{Arrange, ArrangeAction};
use crate::edit::Working;
use crate::read::sheet::{box_pt, pt, Frame};
use crate::shapes::emu;
use crate::shapes::frames::whole;
use crate::text::Found;
use ooxml_base::pyfmt::general;
use ooxml_tools::news::News;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};

/// EMU per point.
const PT: f64 = 12_700.0;
/// What a box may be short by and still fit (0.1's `_PT / 100`).
const SLACK: f64 = PT / 100.0;

/// The shapes laid out, in their order.
struct Laid {
    /// Each one's drawn box, and whether it fills its cell.
    placed: Vec<(Frame, bool)>,
    /// The cells, as far as the call does not say them.
    cells: News,
}

/// The area, the gutters and the cells' sizes being laid out in.
struct Cells {
    /// The box, EMU.
    area: Frame,
    /// Between columns and between rows, EMU.
    gutter: (i64, i64),
    /// Whether the call gave the box (else the content area).
    given: bool,
}

impl Cells {
    /// A layout that does not fit (0.1's `LayoutError`): refused with the area, at `box` where
    /// the call gave one, else at `gap`.
    fn refused(&self, message: String) -> ToolError {
        let way_out = if self.given {
            WayOut::names(["box", "gap", "columns"])
        } else {
            WayOut::names(["gap", "columns", "box"])
        }
        .unwrap_or_else(|| WayOut::one(Value::from("box")));
        ToolError::refusal(Refusal::Refused, message, way_out)
            .at(if self.given { "box" } else { "gap" })
            .with_detail("area", box_pt(Some(self.area)))
    }
}

/// One of `count` equal cells' size in `whole` EMU, `gaps` of it between them (also
/// `ppt_tiles`' grid's); 0 or less where they leave no room.
#[allow(clippy::cast_precision_loss, reason = "EMU and counts are far below 2^52")]
pub(crate) fn share(whole: i64, gaps: i64, count: i64) -> f64 {
    (whole - gaps) as f64 / count as f64
}

/// Where the cell `index` (from 0) of a grid starts, cells of `size` and `gap` between them.
#[allow(clippy::cast_precision_loss, reason = "EMU and counts are far below 2^52")]
pub(crate) fn start(origin: i64, index: i64, size: f64, gap: i64) -> f64 {
    origin as f64 + index as f64 * (size + gap as f64)
}

/// grid or flow: the targets laid out in `args.box_` or the content area (0.1's `_grid`).
///
/// # Errors
/// Targets on more than one slide; a layout that does not fit (`refused`, its area in the
/// details); a shape with no position or that cannot be sized to a cell.
pub(super) fn lay_out(
    working: &mut Working,
    mover: &Mover,
    args: &Arrange,
    targets: &[Found],
) -> Result<Answer, ToolError> {
    let host = one_slide(targets)?;
    let area = match &args.box_ {
        Some(b) => (emu(b.x), emu(b.y), emu(b.w), emu(b.h)),
        None => content_area(working, host)?,
    };
    let gap = emu(args.gap.unwrap_or(0.0));
    let cells = Cells {
        area,
        gutter: (gap, args.gap_y.map_or(gap, emu)),
        given: args.box_.is_some(),
    };
    let shapes = outermost(working, targets)?;
    let laid = if args.action == ArrangeAction::Grid {
        grid(working, mover, &cells, &shapes, args)?
    } else {
        flow(working, mover, &cells, &shapes, args)?
    };
    let changed: Vec<String> = shapes.iter().map(address).collect();
    let (mut boxes, mut unlike) = (Map::new(), Map::new());
    for (shape, (frame, fills)) in shapes.iter().zip(laid.placed) {
        boxes.insert(address(shape), box_pt(Some(frame)));
        if !fills {
            unlike.insert(address(shape), box_pt(Some(frame)));
        }
    }
    let news = laid.cells.with("boxes", unlike);
    let news = news.with("area", (!cells.given).then(|| box_pt(Some(area))));
    let action = if args.action == ArrangeAction::Grid {
        "grid"
    } else {
        "flow"
    };
    let where_ = if cells.given { "box" } else { "content area" };
    Ok(Answer {
        summary: Some(format!("{action}: {} shape(s) laid out in the {where_}", changed.len())),
        data: Some(json!({ "area": box_pt(Some(area)), "boxes": boxes })),
        told: news.data,
        changed,
        ..Answer::default()
    })
}

/// `shapes` in `rows` x `columns` equal cells filling the area, row by row, each sized to its
/// cell, a picture scaled to fit it (0.1's `grid(fit="fill")`): their drawn boxes; one that is not
/// its cell (a picture, a table whose text needs more) told apart.
fn grid(
    working: &mut Working,
    mover: &Mover,
    cells: &Cells,
    shapes: &[Found],
    args: &Arrange,
) -> Result<Laid, ToolError> {
    let count = i64::try_from(shapes.len()).unwrap_or(i64::MAX);
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "counts are small"
    )]
    let (rows, columns) = match (args.rows, args.columns) {
        (None, None) => {
            let columns = (count as f64).sqrt().ceil() as i64;
            ((count + columns - 1) / columns, columns)
        }
        (Some(rows), None) => (rows, (count + rows - 1) / rows),
        (None, Some(columns)) => ((count + columns - 1) / columns, columns),
        (Some(rows), Some(columns)) => (rows, columns),
    };
    if rows * columns < count {
        return Err(cells.refused(format!(
            "{count} shapes do not fit {rows} x {columns} cells: give more rows or columns, or leave one out"
        )));
    }
    let (x0, y0, w0, h0) = cells.area;
    let (gx, gy) = cells.gutter;
    let (width, height) = (share(w0, gx * (columns - 1), columns), share(h0, gy * (rows - 1), rows));
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    if width <= 0.0 {
        return Err(cells.refused(format!(
            "{} gutters of {} pt leave no room for {columns} columns in {:.2} pt: give a smaller gap, fewer columns or a \
             wider box",
            columns - 1,
            general(gx as f64 / PT, 6),
            w0 as f64 / PT
        )));
    }
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    if height <= 0.0 {
        return Err(cells.refused(format!(
            "{} gutters of {} pt leave no room for {rows} rows in {:.2} pt: give a smaller gap, more columns or a taller \
             box",
            rows - 1,
            general(gy as f64 / PT, 6),
            h0 as f64 / PT
        )));
    }
    let mut placed = Vec::new();
    for (index, shape) in shapes.iter().enumerate() {
        let index = i64::try_from(index).unwrap_or(i64::MAX);
        let (row, column) = (index / columns, index % columns);
        let (x, y) = (start(x0, column, width, gx), start(y0, row, height, gy));
        if is_picture(working, shape)? {
            let (_, _, w, h) = mover.drawn(working, shape)?;
            #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
            let (w, h) = (w as f64, h as f64);
            let scale = if w > 0.0 && h > 0.0 {
                (width / w).min(height / h)
            } else {
                1.0
            };
            let (w, h) = (w * scale, h * scale);
            mover.place(working, shape, (x + (width - w) / 2.0, y + (height - h) / 2.0), (w, h))?;
        } else {
            mover.place(working, shape, (x, y), (width, height))?;
        }
        let drawn = mover.drawn(working, shape)?;
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let near = |drawn: i64, cell: f64| (drawn as f64 - cell).abs() <= SLACK;
        let fills = near(drawn.0, x) && near(drawn.1, y) && near(drawn.2, width) && near(drawn.3, height);
        placed.push((drawn, fills));
    }
    let cells = News::default()
        .with("cell", json!({"w": pt(whole(width)), "h": pt(whole(height))}))
        .with("columns", args.columns.is_none().then_some(columns))
        .with("rows", args.rows.is_none().then_some(rows));
    Ok(Laid { placed, cells })
}

/// `shapes` at their own size, left to right in cells as large as the largest, wrapping
/// after as many as fit across the area (at most `columns`), each centred in its cell
/// (0.1's `flow`): their drawn boxes.
fn flow(
    working: &mut Working,
    mover: &Mover,
    cells: &Cells,
    shapes: &[Found],
    args: &Arrange,
) -> Result<Laid, ToolError> {
    let (x0, y0, w0, h0) = cells.area;
    let (gx, gy) = cells.gutter;
    let mut sizes = Vec::new();
    for shape in shapes {
        let (_, _, w, h) = mover.drawn(working, shape)?;
        sizes.push((w, h));
    }
    let width = sizes.iter().map(|s| s.0).max().unwrap_or(0);
    let height = sizes.iter().map(|s| s.1).max().unwrap_or(0);
    let count = i64::try_from(shapes.len()).unwrap_or(i64::MAX);
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "EMU are far below 2^52"
    )]
    let across = if width + gx > 0 {
        ((w0 + gx) as f64 + SLACK).div_euclid((width + gx) as f64) as i64
    } else {
        count
    };
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    if across < 1 {
        return Err(cells.refused(format!(
            "the widest shape is {:.2} pt and the box {:.2} pt: give a wider box",
            width as f64 / PT,
            w0 as f64 / PT
        )));
    }
    let across = across.min(args.columns.unwrap_or(across)).min(count);
    let rows = (count + across - 1) / across;
    let needed = rows * height + (rows - 1) * gy;
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    if needed as f64 > h0 as f64 + SLACK {
        return Err(cells.refused(format!(
            "{count} shapes, {across} to a row, need {:.2} pt and the box is {:.2} pt tall: give a taller or wider box, or \
             a smaller gap",
            needed as f64 / PT,
            h0 as f64 / PT
        )));
    }
    let mut placed = Vec::new();
    for (index, (shape, (w, h))) in shapes.iter().zip(sizes).enumerate() {
        let index = i64::try_from(index).unwrap_or(i64::MAX);
        let (row, column) = (index / across, index % across);
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let (left, top) = (
            (x0 + column * (width + gx)) as f64 + (width - w) as f64 / 2.0,
            (y0 + row * (height + gy)) as f64 + (height - h) as f64 / 2.0,
        );
        mover.move_to(working, shape, Some(left), Some(top))?;
        placed.push((mover.drawn(working, shape)?, false));
    }
    let cells = News::default();
    Ok(Laid { placed, cells })
}

/// Whether `shape` is a picture (0.1's `kind == "picture"`).
fn is_picture(working: &mut Working, shape: &Found) -> Result<bool, ToolError> {
    let tree = working.tree(&shape.part)?;
    Ok(ooxml_slides::ShapeIndex::of_part(tree.root())
        .find(&shape.local)
        .and_then(|e| ooxml_slides::reshape::shape_at(tree.root(), &e.path))
        .is_some_and(|e| ooxml_xml::view::local(e) == "pic"))
}
