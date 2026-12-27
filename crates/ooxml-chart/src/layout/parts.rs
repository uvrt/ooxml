//! Owns: which part of a chart each text of its layout is ([`TextPart`], noted beside the
//! elements as they are drawn: a number, no text copied), and where a text's ink lies in the
//! chart's frame ([`text_ink`], worked out only for a caller that asks).
//!
//! Must not: name a part as a tool does, or place a text (the builder does).

use super::text::{font_box, text_width};
use crate::rules::{ChartRules, FirstBaseline};
use ooxml_drawingml::drawable::{Fill, Shape};
use ooxml_fonts::OfficeTables;
use std::sync::Arc;

/// EMU a point.
const EMU_PER_POINT: f64 = 12_700.0;

/// A part of a chart's text. A series is told by its `c:idx`, an axis by its place among the
/// chart's axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartPart {
    /// The title.
    Title,
    /// An axis' title.
    AxisTitle(Option<usize>),
    /// One of an axis' labels.
    AxisLabel {
        /// The axis.
        axis: Option<usize>,
        /// Which of its labels, in the order drawn.
        label: usize,
    },
    /// A legend's entry: of a series, of a point of the only one, or of neither (a band).
    Legend {
        /// Its series.
        series: Option<i64>,
        /// Its point.
        point: Option<usize>,
    },
    /// A point's data label.
    Label {
        /// Its series.
        series: Option<i64>,
        /// Its point.
        point: usize,
    },
}

/// What a text among a layout's elements is; a text of several lines is one of these a line.
#[derive(Debug, Clone, PartialEq)]
pub struct TextPart {
    /// Its place among the elements.
    pub element: usize,
    /// The part it is of.
    pub part: ChartPart,
    /// The fill its own box states, which PowerPoint draws beneath it and the layout does not.
    pub fill: Option<Arc<Fill>>,
}

/// The box round the ink of the text `shape` of a chart laid out by `rules`, EMU in the chart's
/// frame (left, top, right, bottom): as wide as its line, from its baseline to its capitals' top;
/// `None` for a shape without text.
#[must_use]
pub fn text_ink(office: &OfficeTables, rules: &ChartRules, shape: &Shape) -> Option<(f64, f64, f64, f64)> {
    let body = shape.text.as_ref()?;
    let paragraph = body.paragraphs.first()?;
    let (mut width, mut size, mut family) = (0.0, 0.0, None);
    for run in paragraph.runs.iter() {
        let look = &run.properties;
        let own = look.font_size.unwrap_or(0.0);
        let ea = look.font_family_ea.as_deref();
        width += text_width(office, &run.text, look.font_family.as_deref(), own, ea);
        if own > size {
            (size, family) = (own, look.font_family.as_deref());
        }
    }
    if size <= 0.0 {
        return None;
    }
    let font = font_box(office, family, size);
    let t = &shape.transform;
    let (left, top) = (t.offset_x / EMU_PER_POINT, t.offset_y / EMU_PER_POINT);
    let (across, down) = (t.extent_width / EMU_PER_POINT, t.extent_height / EMU_PER_POINT);
    let mut lines = 1.0;
    if body.properties.wrap == "square" && across > 0.0 && width > across {
        lines = (width / across).ceil();
        width = across;
    }
    let from = match paragraph.properties.alignment.as_deref() {
        Some("ctr") => left + (across - width) / 2.0,
        Some("r") => left + across - width,
        _ => left,
    };
    let baseline = top
        + match rules.first_baseline {
            FirstBaseline::Descent => font.ascent,
            FirstBaseline::Box => font.first_baseline(),
        };
    let (above, below) = (
        baseline - 2.0 * font.ink_centre(),
        baseline + (lines - 1.0) * font.pitch(),
    );
    let centre = (left + across / 2.0, top + down / 2.0);
    let (sin, cos) = t.rotation.to_radians().sin_cos();
    let corners = [
        (from, above),
        (from + width, above),
        (from + width, below),
        (from, below),
    ]
    .map(|(x, y)| {
        let (dx, dy) = (x - centre.0, y - centre.1);
        (centre.0 + dx * cos - dy * sin, centre.1 + dx * sin + dy * cos)
    });
    let start = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let (x0, y0, x1, y1) = corners
        .iter()
        .fold(start, |(l, t, r, b), &(x, y)| (l.min(x), t.min(y), r.max(x), b.max(y)));
    Some((
        x0 * EMU_PER_POINT,
        y0 * EMU_PER_POINT,
        x1 * EMU_PER_POINT,
        y1 * EMU_PER_POINT,
    ))
}
