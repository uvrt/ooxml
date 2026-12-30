//! Owns: how wide a table's column has to be for the text of one of its cells ([`OneTable::across`]): on as
//! many lines as it was typed in, with its words whole, and with its words ended after their dashes. Read off
//! the text laid out in a column with room for all of it and in one with room for none, so an indent, a
//! bullet's margin and what each letter takes count as they do where the table is drawn.
//!
//! Must not: decide a column's width (the tools do), or add anything to be on the safe side.

use super::OneTable;
use ooxml_drawingml::drawable::{TextBody, Transform};
use ooxml_drawingml::layout::metrics::line_starts;
use ooxml_drawingml::layout::{lay_out, LayoutRules, LineContent};
use ooxml_drawingml::units::{emu_to_px, px_to_emu};
use ooxml_render::POWERPOINT;
use ooxml_text::{DrawingMeasure, WordBreaks};

/// A width no text of a cell fills, px.
const ENDLESS: f64 = 1e7;

/// What a cell asks of the width of its columns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Across {
    /// Nothing: it has no text.
    Empty,
    /// Nothing that can be told: its text is turned, stacked or in columns.
    Turned,
    /// So much, for its text.
    Text(Widths),
}

/// The widths a cell's text needs, its insets included, EMU of the table's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Widths {
    /// No line ends but where one was typed.
    pub whole: f64,
    /// Every line ends between two words.
    pub word: f64,
    /// No line ends inside a word but after a dash of it.
    pub least: f64,
}

impl OneTable<'_> {
    /// How many of the slide's EMU one of the table's own is across: its groups' scale. (Its text is as large
    /// as it says, whatever that is.)
    #[must_use]
    pub fn scale_across(&self) -> f64 {
        if self.scale.0 == 0.0 {
            1.0
        } else {
            self.scale.0
        }
    }

    /// What the cell at `at` asks of its columns; `None` where a merged cell covers it, or there is none.
    #[must_use]
    pub fn across(&self, at: (usize, usize)) -> Option<Across> {
        let cell = self.cell(at).filter(|cell| !cell.h_merge && !cell.v_merge)?;
        let typed = |text: &&TextBody| {
            text.paragraphs
                .iter()
                .flat_map(|p| &p.runs)
                .any(|r| !r.text.trim().is_empty())
        };
        let Some(text) = cell.text.as_ref().filter(typed) else {
            return Some(Across::Empty);
        };
        let body = &text.properties;
        if body.vert != "horz" || body.columns > 1 {
            return Some(Across::Turned);
        }
        let rules = POWERPOINT.layout();
        let undivided = LayoutRules {
            word_breaks: WordBreaks::Nowhere,
            ..rules
        };
        let need = |width: f64, rules| px_to_emu(needed(text, width, rules, self.measure)) / self.scale_across();
        let insets = emu_to_px(body.margin_left + body.margin_right);
        let start = |p| {
            let (first, rest) = line_starts(p, 0.0, rules.first_line).0;
            first.max(rest)
        };
        // a pixel for the text
        let none = insets + text.paragraphs.iter().map(start).fold(0.0, f64::max) + 1.0;
        let whole = need(ENDLESS, rules);
        let least = need(none, rules).min(whole);
        Some(Across::Text(Widths {
            whole,
            // (a word of several runs is one by the application's rules alone)
            word: need(none, undivided).max(least).min(whole),
            least,
        }))
    }
}

/// The width, px, at which every line `text` has in a column of `width` px has room, and every word broken
/// there is whole.
fn needed(text: &TextBody, width: f64, rules: LayoutRules, measure: &dyn DrawingMeasure) -> f64 {
    let frame = Transform {
        extent_width: px_to_emu(width),
        ..Transform::default()
    };
    let layout = lay_out(text, &frame, rules, measure);
    let mut widest = 0.0_f64;
    for column in &layout.columns {
        let d = &column.dims;
        let mut before = None;
        for line in &column.lines {
            let first = before.replace(line.paragraph) != Some(line.paragraph);
            let LineContent::Text { .. } = &line.content else {
                continue;
            };
            let Some(paragraph) = text.paragraphs.get(line.paragraph) else {
                continue;
            };
            let room = line_starts(paragraph, d.width - d.left - d.right, rules.first_line).1;
            let room = if first { room.first } else { room.rest };
            let over = line.broken.as_ref().map_or(line.width - room, |word| word.over);
            widest = widest.max(d.width + over);
        }
    }
    widest
}

#[cfg(test)]
mod tests;
