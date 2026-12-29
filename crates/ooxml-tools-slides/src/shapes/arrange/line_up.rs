//! Owns: `ppt_arrange`'s align and distribute (pptx-agent 0.1's `_line_up` over
//! `edit/arrange.py`'s `align` and `distribute`): the targets lined up on an edge or centre of
//! their bounds, the slide, the content area or a table's cell or row ([`super::to_cell`]), or
//! spaced evenly (or a fixed gap apart) along one axis between the outermost two or across the content area; by what they draw, a group
//! as one. The answer names the shapes moved and the drawn boxes of the first twenty.
//!
//! Must not: check the deck after the edit or commit.

use super::boxes::{content_area, library, one_slide, outermost, Mover};
use super::to_cell::To;
use super::{address, Answer};
use crate::args::{Arrange, ArrangeAxis, ArrangeEdge, ArrangeWithin};
use crate::edit::Working;
use crate::read::sheet::{box_pt, Frame};
use crate::shapes::emu;
use crate::text::Found;
use ooxml_tools::news::News;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};

/// How many shapes the answer gives the drawn box of.
pub(super) const BOXES: usize = 20;
/// EMU per point.
const PT: f64 = 12_700.0;

/// The edges and centres align lines up on (0.1's `EDGES`).
const EDGES: [&str; 6] = ["left", "center", "right", "top", "middle", "bottom"];

/// Where to line up against (0.1's `RELATIVE`, as the tool maps it).
enum Reference {
    /// The targets' bounds.
    Selection,
    /// The slide.
    Slide,
    /// A box: the content area, a table's cell or row.
    Box(Frame),
}

/// align: the targets lined up on `args.edge` (0.1's `align`); in a table's cell or row in the middle
/// without one, and tied to it. `arguments`: the call's, as it gave them.
///
/// # Errors
/// No edge (`invalid_arguments`, at `edge`, the edges its options); targets on more than one
/// slide; one target against its own bounds; a shape with no position; as [`To::of`].
pub(super) fn align(
    working: &mut Working,
    mover: &Mover,
    (args, arguments): (&Arrange, &Map<String, Value>),
    targets: &[Found],
) -> Result<Answer, ToolError> {
    let host = one_slide(targets)?;
    let to = To::of(working, mover, (args, arguments), host)?;
    if args.edge.is_none() && !matches!(to, To::Cells(_)) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "align needs an edge",
            WayOut::names(EDGES).unwrap_or_else(|| WayOut::one(Value::from("left"))),
        )
        .at("edge"));
    }
    let reference = match &to {
        To::Shapes => Reference::Selection,
        To::Slide => Reference::Slide,
        To::ContentArea => Reference::Box(content_area(working, host)?),
        To::Cells(cells) => Reference::Box(cells.area()),
    };
    let shapes = outermost(working, targets)?;
    if let To::Cells(cells) = &to {
        cells.refuse_own(working, &shapes)?;
    }
    let mut moved = Vec::new();
    if !shapes.is_empty() {
        if matches!(reference, Reference::Selection) && shapes.len() < 2 {
            return Err(library(
                "aligning to the selection needs two shapes or more; give to='slide' or to='box' to align one",
                "to slide",
            ));
        }
        let at = bounds(working, mover, &shapes, &reference)?;
        for shape in &shapes {
            let drawn = mover.drawn(working, shape)?;
            let (left, top) = match (&to, args.edge) {
                (To::Cells(cells), edge) => cells.stand(edge, at, drawn),
                (_, edge) => edge.map_or((None, None), |edge| at_edge(edge, at, (drawn.2, drawn.3))),
            };
            if mover.move_to(working, shape, left, top)? {
                moved.push(address(shape));
            }
        }
    }
    let how = format!("{} of {}", args.edge.map_or("middle", edge_name), to.name());
    let mut answer = answer(working, mover, "align", &shapes, moved, &how)?;
    if let To::Cells(cells) = &to {
        cells.tie_all(working, &shapes, &mut answer)?;
    }
    Ok(answer)
}

/// Where a shape that draws `size` starts on `edge` of the box `at`: its left or its top, the other as it
/// is.
#[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
pub(super) fn at_edge(edge: ArrangeEdge, at: Frame, size: (i64, i64)) -> (Option<f64>, Option<f64>) {
    let (x, y, width, height) = (at.0 as f64, at.1 as f64, at.2 as f64, at.3 as f64);
    let (w, h) = (size.0 as f64, size.1 as f64);
    match edge {
        ArrangeEdge::Left => (Some(x), None),
        ArrangeEdge::Center => (Some(x + (width - w) / 2.0), None),
        ArrangeEdge::Right => (Some(x + width - w), None),
        ArrangeEdge::Top => (None, Some(y)),
        ArrangeEdge::Middle => (None, Some(y + (height - h) / 2.0)),
        ArrangeEdge::Bottom => (None, Some(y + height - h)),
    }
}

/// distribute: the targets spaced evenly along `args.axis` (0.1's `distribute`).
///
/// # Errors
/// No axis (`invalid_arguments`, at `axis`); targets on more than one slide; too few targets,
/// or ones longer than the room (`invalid_arguments`); a shape with no position.
pub(super) fn distribute(
    working: &mut Working,
    mover: &Mover,
    args: &Arrange,
    targets: &[Found],
) -> Result<Answer, ToolError> {
    let host = one_slide(targets)?;
    let Some(axis) = args.axis else {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "distribute needs an axis",
            WayOut::names(["horizontal", "vertical"]).unwrap_or_else(|| WayOut::one(Value::from("horizontal"))),
        )
        .at("axis"));
    };
    let within = args.within.unwrap_or(ArrangeWithin::Shapes);
    let reference = match within {
        ArrangeWithin::Shapes => Reference::Selection,
        ArrangeWithin::ContentArea => Reference::Box(content_area(working, host)?),
    };
    let gap = args.gap.map(emu);
    let shapes = outermost(working, targets)?;
    if shapes.len() < 2 || (shapes.len() < 3 && matches!(reference, Reference::Selection) && gap.is_none()) {
        return Err(library(
            "distributing needs three shapes or more (two with to='slide', to='box' or a gap)",
            "gap",
        ));
    }
    let vertical = axis == ArrangeAxis::Vertical;
    let mut ordered: Vec<(&Found, Span)> = Vec::new();
    for shape in &shapes {
        ordered.push((shape, Span::of(mover.drawn(working, shape)?, vertical)));
    }
    ordered.sort_by_key(|(_, span)| (span.start, span.across));
    let (start, end) = match &reference {
        Reference::Box(area) => {
            let area = Span::of(*area, vertical);
            (area.start, area.start + area.size)
        }
        _ => (
            ordered.first().map_or(0, |(_, s)| s.start),
            ordered.last().map_or(0, |(_, s)| s.start + s.size),
        ),
    };
    let step = spacing(gap, ordered.iter().map(|(_, s)| s.size), start, end)?;
    let mut moved = Vec::new();
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    let mut position = start as f64;
    for (shape, span) in ordered {
        let size = span.size;
        let changed = if axis == ArrangeAxis::Horizontal {
            mover.move_to(working, shape, Some(position), None)?
        } else {
            mover.move_to(working, shape, None, Some(position))?
        };
        if changed {
            moved.push(address(shape));
        }
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let advance = size as f64 + step;
        position += advance;
    }
    let (axis_name, where_) = (
        if axis == ArrangeAxis::Horizontal {
            "horizontal"
        } else {
            "vertical"
        },
        if matches!(reference, Reference::Selection) {
            "shapes"
        } else {
            "content area"
        },
    );
    answer(
        working,
        mover,
        "distribute",
        &shapes,
        moved,
        &format!("{axis_name}ly within the {where_}"),
    )
}

/// The box `reference` names, as `(left, top, width, height)` (0.1's `_reference`).
fn bounds(working: &Working, mover: &Mover, shapes: &[Found], reference: &Reference) -> Result<Frame, ToolError> {
    Ok(match reference {
        Reference::Box(area) => *area,
        Reference::Slide => {
            let (width, height) = working.deck().size();
            (0, 0, width, height)
        }
        Reference::Selection => {
            let mut boxes = Vec::new();
            for shape in shapes {
                boxes.push(mover.drawn(working, shape)?);
            }
            let left = boxes.iter().map(|b| b.0).min().unwrap_or(0);
            let top = boxes.iter().map(|b| b.1).min().unwrap_or(0);
            let right = boxes.iter().map(|b| b.0 + b.2).max().unwrap_or(0);
            let bottom = boxes.iter().map(|b| b.1 + b.3).max().unwrap_or(0);
            (left, top, right - left, bottom - top)
        }
    })
}

/// A box along one axis: where it starts, where it starts across, and its size.
struct Span {
    start: i64,
    across: i64,
    size: i64,
}

impl Span {
    /// `frame` along the vertical axis, or the horizontal one.
    fn of((x, y, w, h): Frame, vertical: bool) -> Span {
        if vertical {
            Span {
                start: y,
                across: x,
                size: h,
            }
        } else {
            Span {
                start: x,
                across: y,
                size: w,
            }
        }
    }
}

/// The step between shapes of `sizes` spread from `start` to `end`: `gap`, else equal gaps.
///
/// # Errors
/// Equal gaps that would be negative (`invalid_arguments`).
fn spacing(gap: Option<i64>, sizes: impl Iterator<Item = i64>, start: i64, end: i64) -> Result<f64, ToolError> {
    let (mut total, mut count) = (0_i64, 0_i64);
    for size in sizes {
        total += size;
        count += 1;
    }
    #[allow(clippy::cast_precision_loss, reason = "EMU and counts are far below 2^52")]
    let step = match gap {
        Some(gap) => gap as f64,
        None => (end - start - total) as f64 / (count - 1) as f64,
    };
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    if gap.is_none() && step < 0.0 {
        return Err(library(
            format!(
                "the shapes are {:.2} pt long and the room is {:.2} pt: they cannot be spread without overlapping",
                total as f64 / PT,
                (end - start) as f64 / PT
            ),
            "gap",
        ));
    }
    Ok(step)
}

/// An edge as the arguments spell it.
fn edge_name(edge: ArrangeEdge) -> &'static str {
    match edge {
        ArrangeEdge::Left => "left",
        ArrangeEdge::Center => "center",
        ArrangeEdge::Right => "right",
        ArrangeEdge::Top => "top",
        ArrangeEdge::Middle => "middle",
        ArrangeEdge::Bottom => "bottom",
    }
}

/// The answer of align or distribute: the shapes moved, and the drawn boxes of the first
/// twenty of `shapes` as they now are.
fn answer(
    working: &Working,
    mover: &Mover,
    action: &str,
    shapes: &[Found],
    moved: Vec<String>,
    how: &str,
) -> Result<Answer, ToolError> {
    let mut boxes = Map::new();
    for shape in shapes.iter().take(BOXES) {
        boxes.insert(address(shape), box_pt(Some(mover.drawn(working, shape)?)));
    }
    let news: Map<String, Value> = boxes
        .iter()
        .filter(|(shape, _)| moved.contains(shape))
        .map(|(shape, place)| (shape.clone(), place.clone()))
        .collect();
    let more = moved.len() - news.len();
    let news = News::default()
        .with("boxes", news)
        .with("boxes_left_out", (more > 0).then_some(more));
    Ok(Answer {
        told: news.data,
        summary: Some(format!(
            "{action}: {} of {} shape(s) moved, {how}",
            moved.len(),
            boxes.len()
        )),
        data: Some(json!({ "moved": moved.clone(), "boxes": boxes })),
        changed: moved,
        ..Answer::default()
    })
}
