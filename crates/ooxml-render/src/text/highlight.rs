//! Owns: the rectangles behind a line's highlighted runs ([`line_highlights`]): each from where its
//! run starts to where the next does, kerned over their edge, as high as its letters' line box.
//!
//! Must not: draw the text, or say where it stands (the layout does).

use super::line::Segment;
use crate::context::Painter;
use ooxml_drawingml::drawable::{Colour, RunProperties};
use ooxml_drawingml::layout::line_box::split;
use ooxml_drawingml::layout::metrics::{faces, size_or};
use ooxml_drawingml::layout::Spread;
use ooxml_drawingml::units::PX_PER_PT;
use ooxml_scene::markup::{Element, Tag};
use ooxml_text::widths_on_line;

/// A run's highlight, positioned against the body's first baseline.
#[derive(Debug, Clone)]
pub struct Highlight {
    x: f64,
    baseline: f64,
    width: f64,
    ascent: f64,
    descent: f64,
    colour: Colour,
}

impl Highlight {
    /// The highlight as a rectangle.
    pub fn element(&self, y_start: f64) -> Element {
        let y = y_start + self.baseline - self.ascent;
        let mut r = Element::empty(Tag::Rect)
            .num("x", self.x)
            .num("y", y)
            .num("width", self.width)
            .num("height", self.ascent + self.descent)
            .word("fill", &self.colour.hex);
        if self.colour.alpha < 1.0 {
            r = r.num("fill-opacity", self.colour.alpha);
        }
        r
    }
}

/// Rectangles behind the highlighted runs of a line anchored at `x`, `spread` widening its
/// text after its last tab (the last character's gap, past the line's end, left out).
pub fn line_highlights(
    segments: &[Segment<'_>],
    (x, anchor): (f64, &str),
    baseline: f64,
    sizes: (f64, f64),
    spread: Option<Spread>,
    painter: &Painter<'_>,
) -> Vec<Highlight> {
    if !segments.iter().any(|s| s.properties.highlight.is_some()) {
        return Vec::new();
    }
    let (default, scale) = sizes;
    let parts = spread_parts(segments);
    let last = segments.len().saturating_sub(1);
    let on_line = segments.iter().map(|s| (s.setting(default, scale), s.text.as_str()));
    let widths: Vec<f64> = widths_on_line(on_line, painter.measurer)
        .into_iter()
        .zip(&parts)
        .enumerate()
        .map(|(i, (width, part))| {
            let extra = spread.map_or(0.0, |spread| {
                let trailing = if i == last && !part.is_empty() {
                    spread.letter
                } else {
                    0.0
                };
                spread.extra(part) - trailing
            });
            width + extra
        })
        .collect();
    let total: f64 = widths.iter().sum();
    let mut left = match anchor {
        "middle" => x - total / 2.0,
        "end" => x - total,
        _ => x,
    };
    let extent = |p: &RunProperties| {
        let size = p.line_size(size_or(p, default)) * scale * PX_PER_PT;
        let (above, below) = split(
            faces(p),
            p.style(),
            painter.rules.line_heights.share(),
            painter.measurer,
        );
        (size * above, size * below)
    };
    let mut out = Vec::new();
    for (s, width) in segments.iter().zip(widths) {
        if let (Some(colour), true) = (&s.properties.highlight, width > 0.0) {
            // superscript's and subscript's is as high as the line, where it is
            // (powerpoint/observations/text-superscript.json, `mark-highlight-30000`)
            let (ascent, descent) = if s.properties.raised().is_some() {
                segments
                    .iter()
                    .map(|s| extent(s.properties))
                    .fold((0.0, 0.0), |(a, d), (b, e)| (f64::max(a, b), f64::max(d, e)))
            } else {
                extent(s.properties)
            };
            out.push(Highlight {
                x: left,
                baseline,
                width,
                ascent,
                descent,
                colour: colour.clone(),
            });
        }
        left += width;
    }
    out
}

/// Each segment's text after the line's last tab: what a spread widens.
fn spread_parts<'s>(segments: &'s [Segment<'_>]) -> Vec<&'s str> {
    let mut out = vec![""; segments.len()];
    for (i, s) in segments.iter().enumerate().rev() {
        if let Some(k) = s.text.rfind('\t') {
            if let Some(part) = out.get_mut(i) {
                *part = s.text.get(k + 1..).unwrap_or("");
            }
            break;
        }
        if let Some(part) = out.get_mut(i) {
            *part = &s.text;
        }
    }
    out
}
