//! Owns: whether a chart shows something where letters lie in its frame ([`shows`]): a bar, a slice, an
//! area, the letters of a title, a label or the legend, or the room its gridlines and axes span. The
//! rest of its frame is empty: a text of the layout is read there as before.
//!
//! Must not: lay a chart out (`ooxml_slides_render::laid_charts`), or know where it stands on its slide.

use crate::check::contrast::covers::Outline;
use ooxml_chart::layout::parts::text_ink;
use ooxml_chart::rules::POWERPOINT;
use ooxml_drawingml::drawable::{Element, Fill, Shape, Transform};
use ooxml_fonts::OfficeTables;
use ooxml_slides_layout::checks::CROSSING;
use ooxml_slides_layout::items::Rect;
use ooxml_slides_render::LaidChart;

/// A line that spans this part of the chart's width or height is an axis or a gridline.
const SPANS: f64 = 0.25;
/// How far apart the points of the letters are that a fill is looked for at, EMU.
const STEP: f64 = 2.0 * CROSSING;

fn boxed(t: &Transform) -> Rect {
    (
        t.offset_x,
        t.offset_y,
        t.offset_x + t.extent_width,
        t.offset_y + t.extent_height,
    )
}

fn filled(shape: &Shape) -> bool {
    shape.fill.as_ref().is_some_and(|fill| !matches!(fill, Fill::None))
}

/// The points of `letters` a fill is looked for at.
fn points((left, top, right, bottom): Rect) -> impl Iterator<Item = (f64, f64)> {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a slide's points"
    )]
    let count = |length: f64| (length / STEP).ceil().clamp(1.0, 500.0) as u32;
    let (across, down) = (count(right - left), count(bottom - top));
    let at = move |k: u32, count: u32, from: f64, to: f64| from + (f64::from(k) + 0.5) / f64::from(count) * (to - from);
    (0..across).flat_map(move |x| (0..down).map(move |y| (at(x, across, left, right), at(y, down, top, bottom))))
}

/// Whether `chart`, in a frame of `size`, shows something in `letters`, all EMU in that frame.
pub(super) fn shows(chart: &LaidChart, size: (f64, f64), letters: Rect, office: &OfficeTables) -> bool {
    let over = |(left, top, right, bottom): Rect| {
        right.min(letters.2) - left.max(letters.0) > CROSSING && bottom.min(letters.3) - top.max(letters.1) > CROSSING
    };
    let mut room: Option<Rect> = None;
    for element in &chart.laid.elements {
        let line = match element {
            Element::Shape(shape) => {
                let under = || {
                    let outline = Outline::of(shape);
                    points(letters).any(|p| outline.holds(p))
                };
                let text = || text_ink(office, &POWERPOINT, shape).is_some_and(over);
                if filled(shape) && Outline::meets(shape, letters) && under() || text() {
                    return true;
                }
                (!filled(shape) && shape.outline.is_some()).then_some(&shape.transform)
            }
            Element::Connector(line) => Some(&line.transform),
            _ => None,
        };
        let spans = |t: &&Transform| t.extent_width >= SPANS * size.0 || t.extent_height >= SPANS * size.1;
        if let Some((left, top, right, bottom)) = line.filter(spans).map(boxed) {
            let all = room.unwrap_or((left, top, right, bottom));
            room = Some((all.0.min(left), all.1.min(top), all.2.max(right), all.3.max(bottom)));
        }
    }
    room.is_some_and(over)
}
