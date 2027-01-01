//! Owns: justified slide text as PowerPoint draws it (`powerpoint/observations/
//! text-justify.json`, `probes/justify_probe.py`): how far a line of a `just`, `justLow`,
//! `dist` or `thaiDist` paragraph is stretched, and where the extra width goes ([`Spread`]),
//! and where `bodyPr@anchor` `just` and `dist` put a body ([`vertical_anchor`]).
//!
//! Must not: place a line (the layout does) or draw one (the painter spreads its text as
//! [`Spread`] says).
//!
//! The rules, measured (decision ids `justify-just-2026-12-09`, `justify-dist-2026-12-09`,
//! `justify-anchor-2026-12-09`):
//! - only the line's text after its last tab is stretched; a tab and what comes before it
//!   stay where they are;
//! - `just` (and `justLow`, `thaiDist` on Latin text): every line but the paragraph's last,
//!   a line ended by a line break included, ends at the text area's right edge. The extra
//!   width is shared equally by the line's spaces; on a line with no space that holds an East
//!   Asian character, by every gap between its characters (not under `justLow`); a line with
//!   neither is not stretched;
//! - `dist`: every line, the last and a paragraph of one word included. Each space takes up
//!   to half an em less its own advance; what is left is shared equally by every gap between
//!   the line's characters, spaces counted;
//! - the letters' own spacing (`spc`) is the line's, its last letter's too: what is stretched is
//!   what that leaves (`text-spacing.json`: `prose-just@200`, `prose-dist@200`);
//! - a line is never squeezed: one that already reaches the edge stays as it is;
//! - `bodyPr@anchor` `just` and `dist` stand at the bottom, as `b`.
//!
//! Thai under `dist` and `thaiDist`, and `rtl` paragraphs, were measured and are not followed
//! (text-justify.json: `dist-thai`, `thaiDist-thai`, `just-rtl`).

use super::metrics::{setting, size_or};
use super::{Anchor, Dims};
use crate::drawable::Paragraph;
use ooxml_text::script::is_cjk;
use ooxml_text::{widths_on_line, DrawSegment, DrawingMeasure, TabStops};

/// Whether paragraphs are justified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Justify {
    /// As PowerPoint justifies them (the module's rules).
    Measured,
    /// Not at all: drawn from the left, `bodyPr@anchor` `just` and `dist` at the top (0.3.10's,
    /// Word's drawings as docx2svg draws them).
    Ragged,
}

/// How a justified line's text after its last tab is spread, px: what each space and each
/// gap between two characters gains. SVG's `word-spacing` and `letter-spacing`: a space's
/// advance grows by `space + letter`, every other character's by `letter`, the last
/// character's gain falling past the line's end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spread {
    /// What a space gains, px.
    pub space: f64,
    /// What each gap between two characters gains, px.
    pub letter: f64,
    /// How much wider the line's text stands, px: `space` times its spaces and `letter` times
    /// its characters less one.
    pub added: f64,
}

impl Spread {
    /// What `text` (part of the spread text) gains up to the end of its last character's
    /// gap: `letter` a character, `space` more a space.
    pub fn extra(&self, text: &str) -> f64 {
        let (chars, spaces) = counts(text);
        self.letter * chars as f64 + self.space * spaces as f64
    }
}

/// A character [`Spread::space`] widens: those SVG's `word-spacing` widens (U+0020, U+00A0).
pub fn is_space(ch: char) -> bool {
    matches!(ch, ' ' | '\u{a0}')
}

fn counts(text: &str) -> (usize, usize) {
    text.chars()
        .fold((0, 0), |(c, s), ch| (c + 1, s + usize::from(is_space(ch))))
}

/// The anchor point of a line aligned `alignment`, px from the box's left, `left` and `width` its
/// room.
pub(super) fn alignment(alignment: Option<&str>, left: f64, width: f64, d: &Dims) -> (f64, Anchor) {
    match alignment {
        Some("ctr") => (left + width / 2.0, Anchor::Middle),
        Some("r") => (d.width - d.right, Anchor::End),
        _ => (left, Anchor::Start),
    }
}

/// Where a body stands for its stated `anchor`: `just` and `dist` at the bottom under
/// [`Justify::Measured`], as stated otherwise.
pub fn vertical_anchor(anchor: &str, justify: Justify) -> &str {
    match (anchor, justify) {
        ("just" | "dist", Justify::Measured) => "b",
        _ => anchor,
    }
}

/// How a paragraph's alignment spreads its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// `just`, `thaiDist`: spaces, else the gaps of an East Asian line.
    Just,
    /// `justLow`: spaces only.
    Low,
    /// `dist`.
    Distributed,
}

fn mode(alignment: Option<&str>) -> Option<Mode> {
    Some(match alignment? {
        "just" | "thaiDist" => Mode::Just,
        "justLow" => Mode::Low,
        "dist" => Mode::Distributed,
        _ => return None,
    })
}

/// A wrapped line of a paragraph, as [`spread`] reads it.
pub struct Line<'s> {
    /// Its segments (white space at its end trimmed).
    pub segments: &'s [DrawSegment],
    /// Whether it is the paragraph's first line (its tabs count from the first line's start).
    pub first: bool,
    /// Whether it is the paragraph's last.
    pub last: bool,
    /// The width it fills from its start, px.
    pub available: f64,
}

/// What a run's text is measured at: its size (the default where it states none) times the
/// scale, in points.
#[derive(Clone, Copy)]
pub struct Sizing {
    /// The body's default size, points.
    pub default: f64,
    /// The scale.
    pub scale: f64,
}

/// How `line` of `paragraph` is spread under `justify`; `None` where it is not.
pub fn spread(
    paragraph: &Paragraph,
    line: &Line<'_>,
    justify: Justify,
    tabs: Option<&dyn TabStops>,
    sizing: Sizing,
    m: &dyn DrawingMeasure,
) -> Option<Spread> {
    if justify == Justify::Ragged {
        return None;
    }
    let mode = mode(paragraph.properties.alignment.as_deref())?;
    if line.last && mode != Mode::Distributed {
        return None;
    }
    let width = |pieces: &[(usize, &str)]| -> f64 {
        let set = pieces.iter().filter_map(|&(run, text)| {
            let p = &paragraph.runs.get(run)?.properties;
            Some((setting(p, size_or(p, sizing.default) * sizing.scale), text))
        });
        widths_on_line(set, m).iter().sum()
    };
    // Where its text after its last tab begins, and that text (by segment).
    let mut from = 0.0;
    let mut after: Vec<(usize, &str)> = Vec::new();
    for segment in line.segments {
        let mut parts = segment.text.split('\t').peekable();
        while let Some(part) = parts.next() {
            after.push((segment.run, part));
            if parts.peek().is_some() {
                let end = from + width(&after);
                from = tabs
                    .and_then(|t| t.next(end, line.first))
                    .unwrap_or_else(|| end + width(&[(segment.run, "\t")]));
                after.clear();
            }
        }
    }
    let slack = line.available - (from + width(&after));
    if slack <= 1e-9 {
        return None;
    }
    let (chars, spaces) = after
        .iter()
        .map(|(_, text)| counts(text))
        .fold((0, 0), |(c, s), (a, b)| (c + a, s + b));
    let gaps = chars.saturating_sub(1) as f64;
    let spaces_f = spaces as f64;
    let (space, letter) = match mode {
        Mode::Just | Mode::Low if spaces > 0 => (slack / spaces_f, 0.0),
        Mode::Just if gaps > 0.0 && after.iter().any(|(_, t)| t.chars().any(is_cjk)) => (0.0, slack / gaps),
        Mode::Just | Mode::Low => return None,
        Mode::Distributed => {
            // Each space up to half an em less its advance, the least of the line's.
            let cap = after
                .iter()
                .filter(|(_, t)| t.chars().any(is_space))
                .filter_map(|&(run, _)| paragraph.runs.get(run).map(|r| (run, r)))
                .map(|(run, r)| {
                    let size = size_or(&r.properties, sizing.default) * sizing.scale;
                    let em = r.properties.set_size(size) * crate::units::PX_PER_PT;
                    (em / 2.0 - width(&[(run, " ")])).max(0.0)
                })
                .fold(f64::INFINITY, f64::min);
            let space = if spaces > 0 { (slack / spaces_f).min(cap) } else { 0.0 };
            let rest = slack - space * spaces_f;
            let letter = if gaps > 0.0 && rest > 1e-9 { rest / gaps } else { 0.0 };
            if space == 0.0 && letter == 0.0 {
                return None;
            }
            (space, letter)
        }
    };
    Some(Spread {
        space,
        letter,
        added: space * spaces_f + letter * gaps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawable::{ParagraphProperties, RunProperties, TextRun};
    use ooxml_text::{Faces, Style};

    /// Every character 10 px wide, a space 4 px.
    struct Fixed;

    impl DrawingMeasure for Fixed {
        fn width(&self, text: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
            text.chars().map(|c| if is_space(c) { 4.0 } else { 10.0 }).sum()
        }
        fn kern_between(&self, _: &str, _: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
            0.0
        }
        fn line_height_ratio(&self, _: Faces<'_>) -> f64 {
            1.2
        }
        fn ascender_ratio(&self, _: Faces<'_>) -> f64 {
            0.9
        }
    }

    /// Tabs every 100 px.
    struct Grid;

    impl TabStops for Grid {
        fn next(&self, x: f64, _: bool) -> Option<f64> {
            Some(((x / 100.0).trunc() + 1.0) * 100.0)
        }
    }

    fn paragraph(alignment: &str, text: &str) -> Paragraph {
        Paragraph {
            runs: vec![TextRun {
                text: text.into(),
                properties: RunProperties {
                    // 18 pt: 24 px, half an em 12 px
                    font_size: Some(18.0),
                    ..RunProperties::default()
                },
            }],
            properties: ParagraphProperties {
                alignment: Some(alignment.into()),
                ..ParagraphProperties::default()
            },
            ..Paragraph::default()
        }
    }

    fn laid(alignment: &str, text: &str, last: bool, available: f64) -> Option<(f64, f64)> {
        let p = paragraph(alignment, text);
        let segments = [DrawSegment {
            run: 0,
            text: text.into(),
        }];
        let line = Line {
            segments: &segments,
            first: true,
            last,
            available,
        };
        let sizing = Sizing {
            default: 18.0,
            scale: 1.0,
        };
        spread(&p, &line, Justify::Measured, Some(&Grid), sizing, &Fixed).map(|s| {
            (
                (s.space * 1000.0).round() / 1000.0,
                (s.letter * 1000.0).round() / 1000.0,
            )
        })
    }

    /// just-plain: the slack shared by the spaces, with no cap; the last line left alone.
    #[test]
    fn just_shares_the_slack_among_the_spaces() {
        // "aa bb cc": 68 px, 2 spaces
        assert_eq!(laid("just", "aa bb cc", false, 100.0), Some((16.0, 0.0)));
        assert_eq!(laid("just", "aa bb cc", true, 100.0), None);
        assert_eq!(laid("justLow", "aa bb cc", false, 100.0), Some((16.0, 0.0)));
        assert_eq!(laid("thaiDist", "aa bb cc", false, 100.0), Some((16.0, 0.0)));
        assert_eq!(laid("l", "aa bb cc", false, 100.0), None);
        // never squeezed
        assert_eq!(laid("just", "aa bb cc", false, 60.0), None);
    }

    /// just-nospace, just-ea, justLow-ea: a line with no space is stretched between its
    /// characters only where it holds an East Asian one, and not under justLow.
    #[test]
    fn a_line_without_spaces() {
        assert_eq!(laid("just", "abcde", false, 100.0), None);
        assert_eq!(laid("just", "日本ab語", false, 100.0), Some((0.0, 12.5)));
        assert_eq!(laid("justLow", "日本語", false, 100.0), None);
    }

    /// just-tab-second: only the text after the last tab is spread; the tab ends at its stop.
    #[test]
    fn only_the_text_after_the_last_tab() {
        // "a b\tcc dd": the tab ends at 100, then "cc dd" (44 px) to 144; 1 space after it
        assert_eq!(laid("just", "a b\tcc dd", false, 200.0), Some((56.0, 0.0)));
        assert_eq!(laid("dist", "a b\tcc", false, 200.0), Some((0.0, 80.0)));
    }

    /// dist-cap-*: each space takes up to half an em less its advance (12 - 4 = 8 px), the rest
    /// shared by every gap between characters; the last line and one word stretched too.
    #[test]
    fn dist_caps_the_spaces_then_spreads_the_letters() {
        // "aa bb": 44 px, 1 space, 4 gaps
        assert_eq!(laid("dist", "aa bb", false, 50.0), Some((6.0, 0.0)));
        assert_eq!(laid("dist", "aa bb", true, 100.0), Some((8.0, 12.0)));
        assert_eq!(laid("dist", "Word", true, 100.0), Some((0.0, 20.0)));
        assert_eq!(laid("dist", "W", true, 100.0), None);
    }

    #[test]
    fn anchors() {
        assert_eq!(vertical_anchor("just", Justify::Measured), "b");
        assert_eq!(vertical_anchor("dist", Justify::Measured), "b");
        assert_eq!(vertical_anchor("just", Justify::Ragged), "just");
        assert_eq!(vertical_anchor("ctr", Justify::Measured), "ctr");
    }

    #[test]
    fn extra_counts_spaces_and_characters() {
        let s = Spread {
            space: 3.0,
            letter: 1.0,
            added: 0.0,
        };
        assert_eq!(s.extra("ab c"), 4.0 + 3.0);
    }
}
