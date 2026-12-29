//! Owns: where pptx2svg 0.3.10 would have stood the lines of a text laid out here (decision
//! text-baselines-2026-12-29), so that all else of its layout is still compared with ours
//! ([`crate::slides_text`]): its first baseline by the first run that names a face, on the size of
//! the first run with text, and each line after it the line's own height below the one before.
//! And a drawn slide's text without how far down its lines stand ([`undropped`]), for the drawings
//! ([`crate::slides_svg`]).
//!
//! Must not: be used by any library; it is a test instrument.

use ooxml_drawingml::layout::metrics::{default_ascender_ratio, line_height_px, paragraph_font_size};
use ooxml_drawingml::layout::{Column, Dy, LaidLine, LineContent, TextLayout};
use ooxml_drawingml::units::PX_PER_PT;
use ooxml_text::DrawingMeasure;
use regex::{Captures, Regex};
use std::sync::OnceLock;

/// The lines of a column as 0.3.10 stood them.
pub(crate) struct Stood {
    /// Its first baseline, px below the box's top.
    pub first: f64,
    /// Each line's step and its baseline below the first.
    pub lines: Vec<(Dy, f64)>,
}

/// The first baseline of `layout`'s body below its text's top, px, as 0.3.10 had it.
fn first_ascent(layout: &TextLayout<'_>, column: &Column, line: &LaidLine, m: &dyn DrawingMeasure) -> f64 {
    let paragraphs = &layout.body.paragraphs;
    let Some(first) = paragraphs.first() else {
        return 0.0;
    };
    let mut size = paragraph_font_size(first, column.default_size) * column.scale;
    // (ours of text-superscript-2026-12-25: superscript alone stands as text of its size)
    if let LineContent::Text { segments, .. } = &line.content {
        let mut runs = segments.iter().filter_map(|s| layout.run(line.paragraph, s.run));
        if let Some(small) = runs
            .next()
            .filter(|p| p.raised().is_some() && runs.all(|p| p.raised().is_some()))
        {
            size = small.set_size(size);
        }
    }
    let ascent = size * default_ascender_ratio(paragraphs, m) * PX_PER_PT;
    let natural = size * 1.2;
    let line = line_height_px(first, natural, layout.body.properties.line_reduction);
    match line / (natural * PX_PER_PT) {
        factor if factor > 1.0 => 0.75 * line,
        factor => ascent * factor,
    }
}

/// `column` of `layout` with its lines where 0.3.10 stood them.
pub(crate) fn as_0_3_10(layout: &TextLayout<'_>, column: &Column, m: &dyn DrawingMeasure) -> Stood {
    let mut lines: Vec<(Dy, f64)> = Vec::new();
    let mut above: Option<&LaidLine> = None;
    for line in &column.lines {
        let step = match (line.dy, above) {
            (Dy::Step(step), Some(above)) => {
                Dy::Step(step - (above.height - above.ascent) + (line.height - line.ascent))
            }
            (dy, _) => dy,
        };
        let from = lines.last().map_or(0.0, |(_, baseline)| *baseline);
        lines.push((step, from + step.value()));
        above = Some(line);
    }
    let first = column.lines.first();
    let whole = layout.columns.first().and_then(|c| c.lines.first());
    let ascent = whole.map_or(0.0, |line| first_ascent(layout, column, line, m));
    Stood {
        first: column.y_start - first.map_or(0.0, |line| line.ascent) + ascent,
        lines,
    }
}

/// What a text of a slide says of how far down it stands: the whole's `y`, a line's step, the place
/// a slanted run is sheared about, and a picture bullet's `y`.
struct Patterns {
    text: Regex,
    y: Regex,
    step: Regex,
    about: Regex,
    bullet: Regex,
}

fn patterns() -> &'static Patterns {
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let re = |p: &str| Regex::new(p).unwrap_or_else(|e| unreachable!("{e}"));
        Patterns {
            // (a body's text begins at x 0; a chart's label does not, nor is it sheared)
            text: re(r#"(?s)<text x="(0"|[^"]*" y="[^"]*" transform="[^"]*skewX).*?</text>"#),
            y: re(r#"^(<text x="[^"]*") y="[^"]*""#),
            step: re(r#" dy="(?:[^"0]|0\.)[^"]*""#),
            about: re(r"translate\(([^,()]*),[^()]*\)"),
            // (any other picture fills its box: preserveAspectRatio none)
            bullet: re(
                r#"(<image x="[^"]*") y="[^"]*"( width="[^"]*" height="[^"]*" preserveAspectRatio="xMidYMid meet")"#,
            ),
        }
    })
}

/// `unit`, of a drawn slide, without how far down the lines of its texts stand: where a line starts
/// across, and that one starts, stay. (The entry that names it stands first in `svg-known.json`: the
/// erasers of places leave out the `x` it knows a slide's text by.)
pub(crate) fn undropped(unit: &str) -> String {
    let p = patterns();
    let unit = p.text.replace_all(unit, |m: &Captures<'_>| {
        let text = p.y.replace(&m[0], "$1");
        let text = p.step.replace_all(&text, " dy=\"\"");
        p.about.replace_all(&text, "translate($1,)").into_owned()
    });
    p.bullet.replace_all(&unit, "$1$2").into_owned()
}

#[cfg(test)]
mod tests {
    use super::undropped;

    /// How far down a slide's text stands is left out; where its lines start and what they say stay,
    /// and so does a chart's text at an x of its own.
    #[test]
    fn only_how_far_down_is_left_out() {
        let text = |y: &str, dy: &str, x: &str| {
            format!(
                r#"<g><text x="0" y="{y}"><tspan x="{x}" dy="0">a</tspan><tspan x="{x}" dy="{dy}">b</tspan></text></g>"#
            )
        };
        assert_eq!(
            undropped(&text("12.5", "24.00", "3")),
            undropped(&text("13.1", "0.50", "3"))
        );
        assert_ne!(
            undropped(&text("12.5", "24.00", "3")),
            undropped(&text("12.5", "24.00", "4"))
        );
        assert_ne!(
            undropped(&text("12.5", "24.00", "3")),
            undropped(&text("12.5", "0", "3"))
        );
        let slanted = |y: &str| {
            format!(r#"<text x="7" y="{y}" transform="translate(7,{y}) skewX(-18.77) translate(-7,-{y})">a</text>"#)
        };
        assert_eq!(undropped(&slanted("12.5")), undropped(&slanted("13.1")));
        let picture = |y: &str, fit: &str| {
            format!(r#"<image x="9" y="{y}" width="21" height="21" preserveAspectRatio="{fit}"/>"#).repeat(2)
        };
        let bullets = |y: &str| undropped(&picture(y, "xMidYMid meet"));
        assert_eq!(bullets("4.5"), bullets("4.2"));
        assert_eq!(undropped(&picture("4.5", "none")), picture("4.5", "none"));
        let label = r#"<text x="7" y="12.5">a</text>"#;
        assert_eq!(undropped(label), label);
    }
}
