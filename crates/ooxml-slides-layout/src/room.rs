//! Owns: how much of a laid-out text fits its room ([`Room`]): the last of its lines that fits,
//! read off the lines already laid out (nothing is measured or wrapped again), and how many
//! characters of the text end there; or why no such number holds ([`NoRoom`]).
//!
//! What is promised: the text cut at or before `characters`, between any two letters, fits (an
//! end of a paragraph or a line break left last cut too). A line
//! breaks where it does whatever text follows it, so the lines of a text cut short are the first
//! lines of the whole, and never taller. Not promised: that other words of as many characters fit.
//!
//! **Characters** are counted as a caller of the tools counts the text it gives: each Unicode
//! character of the text as typed (not as capitals draw it), one for a paragraph's end (`\n`) and
//! one for a line break (`\v`). A letter with its combining marks, or an emoji of several
//! characters, is never counted in part ([`whole`]).
//!
//! Must not: lay out or measure widths (the fitting did), or word a reply (the tool layer's).

use crate::checks::TOLERANCE;
use ooxml_drawingml::drawable::Paragraph;
use ooxml_drawingml::layout::metrics::{
    default_font_size, default_line_ratio, line_natural_height, paragraph_natural_height, size_or, spacing_px,
};
use ooxml_drawingml::layout::{LineContent, TextLayout};
use ooxml_drawingml::units::px_to_emu;
use ooxml_text::script::takes_no_space;
use ooxml_text::DrawingMeasure;

/// How much of a text fits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// The characters that fit: the text cut at or before here fits.
    pub characters: usize,
    /// The lines that fit.
    pub lines: usize,
    /// The size most of those characters are drawn at, points.
    pub at: f64,
    /// The characters past the room: the text's less `characters`.
    pub cut: usize,
}

/// Why no number is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRoom {
    /// The shape grows with its text (`spAutoFit`): to this height, EMU, where its text area is
    /// the whole shape.
    Grows(Option<i64>),
    /// The characters are stacked (`wordArtVert`).
    Stacked,
    /// A cell's text is turned: its lines run along the row's height.
    Turned,
    /// Not even the first line fits: one needs this height, EMU, with the insets.
    NotOneLine(i64),
}

/// The height a text has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Height {
    /// The box's height the lines are stacked along, insets included, EMU.
    pub available: i64,
    /// Its insets along it, px.
    pub insets: f64,
    /// Whether the empty bottom of the last line box may pass it ([`crate::checks::FitFacts`]'s
    /// `slack`).
    pub allowance: bool,
}

fn emu(px: f64) -> i64 {
    px_to_emu(px).round_ties_even() as i64
}

/// `end` moved before a letter or an emoji it falls inside of.
pub(crate) fn whole(text: &[char], mut end: usize) -> usize {
    let regional = |c: &char| ('\u{1F1E6}'..='\u{1F1FF}').contains(c);
    let inside = |end: usize| {
        let (Some(before), Some(&next)) = (text.get(..end), text.get(end)) else {
            return false;
        };
        takes_no_space(next)
            || matches!(next, '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}')
            || before.last() == Some(&'\u{200D}')
            || (regional(&next) && before.iter().rev().take_while(|c| regional(c)).count() % 2 == 1)
    };
    while end > 0 && inside(end) {
        end -= 1;
    }
    end
}

/// What the space between paragraphs is, as the layout has it (`estimate_height`).
struct Gaps<'l> {
    layout: &'l TextLayout<'l>,
    default: f64,
    ratio: f64,
    scale: f64,
    measure: &'l dyn DrawingMeasure,
}

impl<'l> Gaps<'l> {
    fn of(layout: &'l TextLayout<'l>, measure: &'l dyn DrawingMeasure) -> Self {
        let paragraphs = &layout.body.paragraphs;
        Gaps {
            layout,
            default: default_font_size(paragraphs),
            ratio: default_line_ratio(paragraphs, measure),
            scale: layout.columns.first().map_or(1.0, |c| c.scale),
            measure,
        }
    }

    /// The space between the first line of paragraph `index`, cut after `at` characters, and the
    /// paragraph before, px.
    fn before(&self, index: usize, at: usize) -> f64 {
        let paragraphs = &self.layout.body.paragraphs;
        let above = index.checked_sub(1).and_then(|i| paragraphs.get(i));
        let (Some(above), Some(paragraph)) = (above, paragraphs.get(index)) else {
            return 0.0;
        };
        let natural = |p: &Paragraph| paragraph_natural_height(p, self.default, self.scale, self.ratio, self.measure);
        let mut before = 0;
        let kept = paragraph.runs.iter().take_while(|run| {
            let from = before;
            before += run.text.chars().count();
            from < at
        });
        let tall = match line_natural_height(kept.map(|r| &r.properties), self.default, self.scale, self.measure) {
            tall if at > 0 => tall,
            _ => natural(paragraph),
        };
        spacing_px(above.properties.space_after, natural(above)) + spacing_px(paragraph.properties.space_before, tall)
    }
}

fn letters(paragraph: Option<&Paragraph>) -> Vec<char> {
    paragraph
        .into_iter()
        .flat_map(|p| &p.runs)
        .flat_map(|r| r.text.chars())
        .collect()
}

/// A line's place in the text: its paragraph, and how many characters of it stand before the
/// line's end; and its height, px.
struct End {
    paragraph: usize,
    at: usize,
    height: f64,
    /// Whether nothing is on it.
    blank: bool,
}

/// Where each line ends (a letter drawn is one letter typed: `layout::capitals`), the white
/// space a line's end drops standing before the next line.
fn ends(layout: &TextLayout<'_>) -> Vec<End> {
    let (mut paragraph, mut at, mut text) = (usize::MAX, 0, Vec::new());
    let lines = layout.columns.iter().flat_map(|c| &c.lines);
    lines
        .map(|line| {
            if line.paragraph != paragraph {
                (paragraph, at) = (line.paragraph, 0);
                text = letters(layout.body.paragraphs.get(paragraph));
            }
            let blank = line.content == LineContent::Blank;
            if blank {
                // it stands after the line break that ends the line before it
                let ended = text.iter().skip(at).position(|c| *c == '\n');
                at = ended.map_or(at, |n| at + n + 1);
            }
            if let LineContent::Text { segments, .. } = &line.content {
                let on_line: Vec<char> = segments.iter().flat_map(|s| s.text.chars()).collect();
                let from = (at..=text.len()).find(|&i| text.get(i..).is_some_and(|rest| rest.starts_with(&on_line)));
                at = from.map_or(at, |i| i + on_line.len());
            }
            End {
                paragraph,
                at,
                height: line.height,
                blank,
            }
        })
        .collect()
}

/// How many of the lines at `ends` fit `height`, in a body of `columns` columns filled one after
/// the other with whole lines; `None` where the first does not.
fn fitting(ends: &[End], gaps: &Gaps<'_>, height: Height, columns: usize) -> Option<usize> {
    let fits = |used: f64, tallest: f64| {
        // (`FitFacts::slack`, of the lines so far; a column's lines are shared out within it)
        let slack = if height.allowance && columns == 1 {
            TOLERANCE.max(emu(0.2 * tallest) as f64)
        } else {
            2.0 // (what rounding two sums to whole EMU can differ by)
        };
        (emu(used + height.insets) - height.available) as f64 <= slack
    };
    // the paragraphs above the line's in its column, the line's own lines so far there, the space
    // between them, and the tallest line with text
    let (mut above, mut lines, mut gap, mut tallest) = (0.0, 0.0, 0.0, 0.0_f64);
    let (mut column, mut paragraph) = (1, None);
    let mut count = 0;
    for end in ends {
        if paragraph != Some(end.paragraph) {
            above += gap + lines;
            (paragraph, lines) = (Some(end.paragraph), 0.0);
        }
        gap = gaps.before(end.paragraph, end.at);
        lines += end.height;
        tallest = tallest.max(if end.blank { 0.0 } else { end.height });
        if !fits(above + gap + lines, tallest) {
            if column == columns || !fits(gap + end.height, end.height) {
                break;
            }
            column += 1;
            (above, lines) = (0.0, end.height);
        }
        count += 1;
    }
    (count > 0).then_some(count)
}

/// The size most characters of the first `lines` lines are drawn at, points.
fn drawn_size(layout: &TextLayout<'_>, lines: usize) -> f64 {
    let default = default_font_size(&layout.body.paragraphs);
    let scale = layout.columns.first().map_or(1.0, |c| c.scale);
    let mut sizes: Vec<(f64, usize)> = Vec::new();
    for line in layout.columns.iter().flat_map(|c| &c.lines).take(lines) {
        let LineContent::Text { segments, .. } = &line.content else {
            continue;
        };
        for segment in segments {
            let Some(run) = layout.run(line.paragraph, segment.run) else {
                continue;
            };
            let (size, length) = (size_or(run, default) * scale, segment.text.chars().count());
            match sizes.iter_mut().find(|(s, _)| *s == size) {
                Some((_, count)) => *count += length,
                None => sizes.push((size, length)),
            }
        }
    }
    let most = sizes.iter().map(|(_, count)| *count).max();
    sizes
        .iter()
        .find(|(_, count)| Some(*count) == most)
        .map_or(default * scale, |(size, _)| *size)
}

/// How many characters a full line of `layout` holds: the mean of its lines, the last one left
/// out where there are more.
pub(crate) fn per_line(layout: &TextLayout<'_>) -> usize {
    let ends = ends(layout);
    let full = ends.len().saturating_sub(1).max(1);
    ends.get(full - 1).map_or(0, |end| end.at / full)
}

/// How much of the text of `layout` fits `height`.
pub(crate) fn text_room(layout: &TextLayout<'_>, height: Height, measure: &dyn DrawingMeasure) -> Result<Room, NoRoom> {
    if layout.stacked.is_some() {
        return Err(NoRoom::Stacked);
    }
    let properties = &layout.body.properties;
    let columns = if properties.vert == "horz" {
        usize::try_from(properties.columns).unwrap_or(1).max(1)
    } else {
        1
    };
    let ends = ends(layout);
    let Some(lines) = fitting(&ends, &Gaps::of(layout, measure), height, columns) else {
        let first = ends.first().map_or(0.0, |end| end.height);
        return Err(NoRoom::NotOneLine(emu(first + height.insets)));
    };
    let typed = if layout.typed.is_empty() {
        &layout.body.paragraphs
    } else {
        &layout.typed
    };
    let lengths: Vec<usize> = typed.iter().map(|p| letters(Some(p)).len()).collect();
    let total = lengths.iter().sum::<usize>() + lengths.len().saturating_sub(1);
    let characters = if lines == ends.len() {
        total
    } else {
        ends.get(lines - 1).map_or(0, |end| {
            let before: usize = lengths.iter().take(end.paragraph).map(|n| n + 1).sum();
            before + whole(&letters(typed.get(end.paragraph)), end.at)
        })
    };
    Ok(Room {
        characters,
        lines,
        at: drawn_size(layout, lines),
        cut: total - characters,
    })
}

mod estimate;
pub use estimate::{filled, filler, Filler};

#[cfg(test)]
mod tests;
