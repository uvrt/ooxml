//! Owns: a chart title's or an axis title's text in lines ([`fill_title`]): broken at its own
//! breaks and to the room of its box, each line as high as the faces on it, and cut with an
//! ellipsis where the box holds no more. Measured in PowerPoint for Windows
//! (`powerpoint/observations/windows/chart-titles.json`, chart-titles-2026-12-30).
//!
//! Must not: say how wide or high the box is, or where it stands (the builder does).

use super::consts::{LABEL_ELLIPSIS, SPACED_TITLE_LINE_ABOVE};
use super::lines::{pieces, MOST_LINES};
use super::text::{font_box, FontBox, Pen, Ruler};
use ooxml_base::pynum::py_max;
use ooxml_drawingml::drawable::{Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun};
use ooxml_drawingml::text::Spacing;
use ooxml_fonts::OfficeTables;
use std::ops::Range;

/// A title's lines, from the top of its text.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Filled {
    pub lines: Vec<TitleLine>,
    /// The widest line's width, points.
    pub width: f64,
    /// All the lines' height with the space between them.
    pub height: f64,
}

/// One line of a title.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TitleLine {
    /// Its text: one paragraph.
    pub body: TextBody,
    /// Its tallest letters' box.
    pub box_: FontBox,
    /// How far its baseline is below the text's top.
    pub baseline: f64,
}

impl Filled {
    /// `body` in one piece, however many lines the renderer makes of it (Word's).
    pub fn whole(body: TextBody, box_: FontBox) -> Filled {
        let line = TitleLine {
            body,
            box_,
            baseline: box_.gap + box_.ascent,
        };
        Filled {
            lines: vec![line],
            width: 0.0,
            height: box_.pitch(),
        }
    }
}

/// The room a title's box has for its text, points.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Room {
    pub width: f64,
    pub height: f64,
}

/// A run's stretch of its paragraph's text, and its letters' box.
struct Stretch<'b> {
    at: Range<usize>,
    run: &'b TextRun,
    box_: FontBox,
}

/// A character's start in its paragraph's text, the width before it, and how much of that is the kerning
/// between it and the character before it, which a line that ends or starts there does not have.
#[derive(Debug, Clone, Copy)]
struct Before {
    at: usize,
    width: f64,
    kern: f64,
}

/// A paragraph's text measured: each character's start and the width before it.
struct Measured<'b> {
    paragraph: &'b Paragraph,
    text: String,
    runs: Vec<Stretch<'b>>,
    before: Vec<Before>,
    /// The box of a line without letters.
    empty: FontBox,
}

/// Where a line lies in its paragraph's text.
#[derive(Debug, Clone, Copy)]
struct Span {
    paragraph: usize,
    start: usize,
    end: usize,
    /// Where the text up to the next break ends.
    whole: usize,
}

fn is_break(c: char) -> bool {
    matches!(c, '\n' | '\u{b}')
}

/// The box of letters that look as `look` says, `usual`'s where it states no face or size.
fn look_box(office: &OfficeTables, look: &RunProperties, usual: FontBox) -> FontBox {
    let size = look.font_size.filter(|s| *s > 0.0).unwrap_or(usual.size);
    if look.font_family.is_some() || usual.size <= 0.0 {
        return font_box(office, look.font_family.as_deref(), size);
    }
    let times = size / usual.size;
    FontBox {
        size,
        ascent: usual.ascent * times,
        descent: usual.descent * times,
        gap: usual.gap * times,
    }
}

impl<'b> Measured<'b> {
    fn of(paragraph: &'b Paragraph, office: &OfficeTables, usual: FontBox) -> Measured<'b> {
        let (mut text, mut runs, mut before, mut width) = (String::new(), Vec::new(), Vec::new(), 0.0);
        let mut pen = Pen::default();
        for run in &paragraph.runs {
            let look = &run.properties;
            let box_ = look_box(office, look, usual);
            let ruler = Ruler::of_run(office, look, box_.size);
            let from = text.len();
            for (at, c) in run.text.char_indices() {
                let at = from + at;
                if is_break(c) {
                    pen.lift();
                    before.push(Before { at, width, kern: 0.0 });
                    continue;
                }
                let (kern, advance) = pen.step(&ruler, c);
                width += kern;
                before.push(Before { at, width, kern });
                width += advance + look.spacing;
            }
            text.push_str(&run.text);
            let at = from..text.len();
            runs.push(Stretch { at, run, box_ });
        }
        before.push(Before {
            at: text.len(),
            width,
            kern: 0.0,
        });
        let end = paragraph.end_properties.as_ref();
        let empty = end.map_or(usual, |look| look_box(office, look, usual));
        Measured {
            paragraph,
            text,
            runs,
            before,
            empty,
        }
    }

    fn width(&self, from: usize, to: usize) -> f64 {
        let before = |at: usize| self.before.get(self.before.partition_point(|b| b.at < at));
        before(to).map_or(0.0, |b| b.width - b.kern) - before(from).map_or(0.0, |b| b.width)
    }

    fn slice(&self, from: usize, to: usize) -> &str {
        self.text.get(from..to).unwrap_or("")
    }

    /// The end of the longest start of `from..whole` that is at most `room` wide: after a word, and
    /// where what follows it starts; else after a letter, at least one.
    fn fitting(&self, from: usize, whole: usize, room: f64) -> (usize, usize) {
        let (mut at, mut found) = (from, None);
        for piece in pieces(self.slice(from, whole), true) {
            let end = at + piece.word.len();
            if self.width(from, end) > room {
                break;
            }
            at = end + piece.gap.len();
            found = Some((end, at));
        }
        found.unwrap_or_else(|| {
            let starts = self.slice(from, whole).char_indices().skip(1).map(|(at, _)| from + at);
            let ends = starts.chain([whole]);
            let mut kept = None;
            for end in ends {
                if kept.is_some() && self.width(from, end) > room {
                    break;
                }
                kept = Some(end);
            }
            let end = kept.unwrap_or(whole);
            (end, end)
        })
    }

    /// The lines of paragraph `index`, at most `most`.
    fn spans(&self, index: usize, room: f64, most: usize) -> Vec<Span> {
        let mut spans = Vec::new();
        let mut from = 0;
        for part in self.text.split(is_break) {
            let whole = from + part.len();
            let mut start = from;
            while spans.len() < most {
                let (mut end, next) = self.fitting(start, whole, room);
                if next >= whole {
                    end = whole;
                }
                spans.push(Span {
                    paragraph: index,
                    start,
                    end,
                    whole,
                });
                start = next;
                if start >= whole {
                    break;
                }
            }
            // (a break is one byte)
            from = whole + 1;
        }
        spans
    }

    /// How far the letters of `span` reach above their baseline, leading and all, and below it, and
    /// the box of the largest.
    fn extent(&self, span: Span) -> (f64, f64, FontBox) {
        let on = |s: &&Stretch<'_>| s.at.start < span.end && s.at.end > span.start;
        let mut boxes: Vec<FontBox> = self.runs.iter().filter(on).map(|s| s.box_).collect();
        if boxes.is_empty() {
            let near = self.runs.iter().rev().find(|s| s.at.start <= span.start);
            boxes.push(near.map_or(self.empty, |s| s.box_));
        }
        let mut largest = self.empty;
        largest.size = 0.0;
        let (mut above, mut below) = (0.0, 0.0);
        for box_ in boxes {
            above = py_max(above, box_.gap + box_.ascent);
            below = py_max(below, box_.descent);
            if box_.size > largest.size {
                largest = box_;
            }
        }
        largest.descent = below;
        (above, below, largest)
    }

    /// The runs of `span`, then `more` in the last one's look.
    fn body(&self, span: Span, more: &str, usual: &TextBody) -> TextBody {
        let mut runs: Vec<TextRun> = Vec::new();
        for stretch in &self.runs {
            let (from, to) = (stretch.at.start.max(span.start), stretch.at.end.min(span.end));
            if from < to {
                runs.push(TextRun {
                    text: self.slice(from, to).to_owned(),
                    properties: stretch.run.properties.clone(),
                });
            }
        }
        if !more.is_empty() {
            match runs.last_mut() {
                Some(last) => last.text.push_str(more),
                None => runs.extend(self.runs.first().map(|s| TextRun {
                    text: more.to_owned(),
                    properties: s.run.properties.clone(),
                })),
            }
        }
        // (the lines are placed one by one: nothing is left for the renderer to space)
        let properties = ParagraphProperties {
            line_spacing: None,
            space_before: Spacing::Points(0.0),
            space_after: Spacing::Points(0.0),
            ..self.paragraph.properties.clone()
        };
        TextBody {
            paragraphs: vec![Paragraph {
                runs,
                properties,
                end_properties: self.paragraph.end_properties.clone(),
            }],
            properties: usual.properties.clone(),
        }
    }
}

/// A space between paragraphs, points, over or under a line `line` high.
fn space(stated: Spacing, line: f64) -> f64 {
    match stated {
        Spacing::Points(hundredths) => hundredths / 100.0,
        Spacing::Percent(percent) => line * percent / 100_000.0,
    }
}

/// `body`, whose letters are `usual`'s where they state nothing, in lines `room.width` wide at
/// most: as many as are `room.height` high together, at least one, the last of them cut where text
/// is left over.
pub(crate) fn fill_title(office: &OfficeTables, body: &TextBody, usual: FontBox, room: Room) -> Filled {
    let measured: Vec<Measured<'_>> = body.paragraphs.iter().map(|p| Measured::of(p, office, usual)).collect();
    let mut spans: Vec<Span> = Vec::new();
    for (index, paragraph) in measured.iter().enumerate() {
        let left = (MOST_LINES + 1).saturating_sub(spans.len());
        spans.extend(paragraph.spans(index, room.width, left));
    }
    let mut filled = Filled {
        lines: Vec::new(),
        width: 0.0,
        height: 0.0,
    };
    let mut last: Option<(usize, f64)> = None;
    let mut kept: Vec<(Span, FontBox, f64)> = Vec::new();
    for span in &spans {
        let Some(paragraph) = measured.get(span.paragraph) else {
            continue;
        };
        let (above, below, box_) = paragraph.extent(*span);
        let natural = above + below;
        let look = &paragraph.paragraph.properties;
        let height = match look.line_spacing {
            None => natural,
            Some(Spacing::Points(hundredths)) => hundredths / 100.0,
            Some(Spacing::Percent(percent)) => natural * percent / 100_000.0,
        };
        let mut gap = 0.0;
        if last.is_none_or(|(index, _)| index != span.paragraph) {
            let after = last.and_then(|(index, line)| Some((measured.get(index)?, line)));
            gap = after.map_or(0.0, |(p, line)| space(p.paragraph.properties.space_after, line));
            gap += space(look.space_before, natural);
        }
        let bottom = filled.height + gap + height;
        if !kept.is_empty() && (bottom > room.height || kept.len() == MOST_LINES) {
            break;
        }
        let baseline = filled.height + gap + (height - natural) * SPACED_TITLE_LINE_ABOVE + above;
        kept.push((*span, box_, baseline));
        filled.height = bottom;
        last = Some((span.paragraph, natural));
    }
    let (count, cut) = (kept.len(), kept.len() < spans.len());
    for (index, (mut span, box_, baseline)) in kept.into_iter().enumerate() {
        let Some(paragraph) = measured.get(span.paragraph) else {
            continue;
        };
        let (mut more, mut dots) = ("", 0.0);
        if cut && index + 1 == count {
            more = LABEL_ELLIPSIS;
            let run = paragraph.runs.iter().rev().find(|s| s.at.start <= span.start);
            let unsaid = RunProperties::default();
            let look = run.map_or(&unsaid, |s| &s.run.properties);
            dots = Ruler::of_run(office, look, box_.size).width(more);
            span.end = paragraph.fitting(span.start, span.whole, room.width - dots).0;
        }
        filled.width = py_max(filled.width, paragraph.width(span.start, span.end) + dots);
        filled.lines.push(TitleLine {
            body: paragraph.body(span, more, body),
            box_,
            baseline,
        });
    }
    filled
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    const ARIAL: f64 = 1.149_9;

    fn run(text: &str, size: f64) -> TextRun {
        TextRun {
            text: text.to_owned(),
            properties: RunProperties {
                font_size: Some(size),
                font_family: Some("Arial".into()),
                ..RunProperties::default()
            },
        }
    }

    fn body(paragraphs: Vec<Vec<TextRun>>) -> TextBody {
        let paragraph = |runs| Paragraph {
            runs,
            ..Paragraph::default()
        };
        TextBody {
            paragraphs: paragraphs.into_iter().map(paragraph).collect(),
            ..TextBody::default()
        }
    }

    fn filled(body: &TextBody, width: f64, height: f64) -> Filled {
        let office = ooxml_fonts::testing::repo_office();
        fill_title(
            office,
            body,
            font_box(office, Some("Arial"), 12.0),
            Room { width, height },
        )
    }

    fn texts(filled: &Filled) -> Vec<String> {
        let runs = |line: &TitleLine| line.body.paragraphs[0].runs.iter().map(|r| r.text.clone()).collect();
        filled.lines.iter().map(runs).collect()
    }

    #[test]
    fn a_title_breaks_at_its_breaks_between_words_and_inside_a_word_too_wide() {
        let title = body(vec![
            vec![run("Old barges\nand", 12.0), run(" locks", 12.0)],
            vec![run("Heronheronheron", 12.0)],
            vec![],
        ]);
        let found = filled(&title, 60.0, 500.0);
        assert_eq!(texts(&found), ["Old barges", "and locks", "Heronhero", "nheron", ""]);
        assert!((found.height - 5.0 * 12.0 * ARIAL).abs() < 0.01, "{}", found.height);
        assert!(found.width <= 60.0);
    }

    #[test]
    fn a_line_is_as_high_as_the_largest_letters_on_it() {
        let title = body(vec![
            vec![run("Old ", 12.0), run("barge", 24.0)],
            vec![run("lock", 12.0)],
        ]);
        let found = filled(&title, 500.0, 500.0);
        assert!((found.height - 36.0 * ARIAL).abs() < 0.01, "{}", found.height);
        assert!(
            (found.lines[0].baseline - 22.5).abs() < 0.05,
            "{}",
            found.lines[0].baseline
        );
        assert!((found.lines[0].box_.size - 24.0).abs() < 0.01);
        assert!(
            (found.lines[1].baseline - 38.85).abs() < 0.05,
            "{}",
            found.lines[1].baseline
        );
    }

    #[test]
    fn what_does_not_fit_is_cut_at_a_word_and_a_line_always_shows() {
        let title = body(vec![vec![run("Old barges and locks and canals", 12.0)]]);
        assert_eq!(texts(&filled(&title, 60.0, 28.0)), ["Old barges", "and\u{2026}"]);
        assert_eq!(texts(&filled(&title, 60.0, 1.0)), ["Old\u{2026}"]);
        assert_eq!(texts(&filled(&title, 25.0, 1.0)), ["Ol\u{2026}"]);
        assert_eq!(texts(&filled(&title, -5.0, -5.0)).len(), 1);
    }
}
