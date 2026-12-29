//! Owns: a table laid out again with its text made smaller ([`OneTable::smaller`]): every size down by
//! as much ([`Less`]), so that the differences in a cell stay, and with a text the space around its
//! paragraphs and its exact line spacing, where they are in points; a cell without text no taller than a
//! line of its row's; and the sizes its text is set in ([`OneTable::sizes`]).
//!
//! Must not: decide how much smaller, or write the file (the tools do).

use super::{OneTable, TableFit};
use crate::text_chain::DEFAULT_SIZE;
use ooxml_drawingml::drawable::{Paragraph, RunProperties, Table, TableRow, TextBody, TextRun};
use ooxml_drawingml::layout::metrics::{default_font_size, paragraph_font_size, size_or};
use ooxml_drawingml::layout::table::TableNeeds;
use ooxml_drawingml::text::Spacing;
use ooxml_render::POWERPOINT;

/// How much smaller a table's text is made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Less {
    /// By how much, points.
    pub by: f64,
    /// The least size, points: text goes no further down, and smaller text stays as it is.
    pub least: f64,
}

impl Less {
    /// What a text of `size` points becomes, to a hundredth.
    #[must_use]
    pub fn of(self, size: f64) -> f64 {
        if size < self.least {
            return size;
        }
        let less = ((size - self.by) * 100.0).round_ties_even() / 100.0;
        less.max(self.least)
    }
}

impl<'f> OneTable<'f> {
    /// This table with its text made smaller. Its needs are those its rows' heights depend on
    /// ([`TableNeeds::of_tallest`]).
    #[must_use]
    pub fn smaller(&self, less: Less) -> OneTable<'f> {
        let mut table = self.table.clone();
        for row in &mut table.rows {
            let texts = row.cells.iter_mut().filter_map(|cell| cell.text.as_mut());
            texts.for_each(|text| make_smaller(text, less));
            empty_as_row(row);
        }
        let rules = POWERPOINT.layout();
        let needs = TableNeeds::of_tallest(&table, rules, self.measure, self.scale, &self.fit.needs);
        let place = (self.fit.layer, self.fit.path.clone());
        OneTable {
            fit: TableFit::of(place, &self.stated(), needs),
            table,
            scale: self.scale,
            measure: self.measure,
        }
    }

    /// The sizes of the text it shows, points, each with its number of characters, the largest first; of
    /// a table without text those its cells give what is typed in them.
    #[must_use]
    pub fn sizes(&self) -> Vec<(f64, usize)> {
        let runs = shown(&self.table).flat_map(|text| {
            let default = default_font_size(&text.paragraphs);
            let runs = text.paragraphs.iter().flat_map(|p| &p.runs).filter(|run| visible(run));
            runs.map(move |run| (size_or(&run.properties, default), run.text.trim().chars().count()))
        });
        let sizes = counted(runs);
        if !sizes.is_empty() {
            return sizes;
        }
        let paragraphs = shown(&self.table).flat_map(|text| &text.paragraphs);
        counted(paragraphs.map(|p| (end_size(p), 1)))
    }
}

/// The texts `table` shows: those no other cell's merge covers.
fn shown(table: &Table) -> impl Iterator<Item = &TextBody> {
    let cells = table.rows.iter().flat_map(|row| &row.cells);
    cells
        .filter(|cell| !cell.h_merge && !cell.v_merge)
        .filter_map(|cell| cell.text.as_ref())
}

fn visible(run: &TextRun) -> bool {
    !run.text.trim().is_empty()
}

/// `sizes`, each once with all its characters, the largest first.
fn counted(sizes: impl Iterator<Item = (f64, usize)>) -> Vec<(f64, usize)> {
    let mut out: Vec<(f64, usize)> = Vec::new();
    for (size, characters) in sizes {
        match out.iter_mut().find(|(s, _)| *s == size) {
            Some((_, count)) => *count += characters,
            None => out.push((size, characters)),
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out
}

/// The size a paragraph's end gives a line without text, points: 18 where it says none.
fn end_size(paragraph: &Paragraph) -> f64 {
    let end = paragraph.end_properties.as_ref();
    end.map_or(DEFAULT_SIZE, |end| size_or(end, DEFAULT_SIZE))
}

/// Whether `text` holds none: as tall as its paragraphs' ends say (`layout::table`).
fn is_empty(text: &TextBody) -> bool {
    text.paragraphs
        .iter()
        .flat_map(|p| &p.runs)
        .all(|run| run.text.is_empty())
}

/// The size of a row's text, points: the largest of its paragraphs with text; of a row without any,
/// the largest its cells give what is typed in them.
pub(super) fn row_size(row: &TableRow) -> f64 {
    let paragraphs = || {
        let texts = row.cells.iter().filter_map(|cell| cell.text.as_ref());
        texts.flat_map(|text| &text.paragraphs)
    };
    let largest = |all: bool| {
        let sizes = paragraphs().filter(|p| all || p.runs.iter().any(visible));
        sizes.map(|p| paragraph_font_size(p, DEFAULT_SIZE)).reduce(f64::max)
    };
    largest(false).or_else(|| largest(true)).unwrap_or(DEFAULT_SIZE)
}

/// `text` with every size as `less` makes it, and the spacing of each paragraph in points in
/// proportion to its text's.
fn make_smaller(text: &mut TextBody, less: Less) {
    let default = default_font_size(&text.paragraphs);
    let set = |properties: &mut RunProperties| {
        let was = size_or(properties, default);
        let now = less.of(was);
        if now != was {
            properties.font_size = Some(now);
        }
    };
    for paragraph in &mut text.paragraphs {
        let was = paragraph_font_size(paragraph, default);
        let share = less.of(was) / was;
        paragraph.runs.iter_mut().for_each(|run| set(&mut run.properties));
        paragraph.end_properties.iter_mut().for_each(set);
        let properties = &mut paragraph.properties;
        for spacing in [&mut properties.space_before, &mut properties.space_after]
            .into_iter()
            .chain(&mut properties.line_spacing)
        {
            if let Spacing::Points(hundredths) = spacing {
                *hundredths = (*hundredths * share).round_ties_even();
            }
        }
    }
}

/// The cells of `row` without text no taller than a line of its text: PowerPoint keeps a line in them.
fn empty_as_row(row: &mut TableRow) {
    let size = row_size(row);
    let texts = row.cells.iter_mut().filter_map(|cell| cell.text.as_mut());
    for paragraph in texts
        .filter(|text| is_empty(text))
        .flat_map(|text| &mut text.paragraphs)
    {
        if end_size(paragraph) > size {
            let end = paragraph.end_properties.get_or_insert_with(RunProperties::default);
            end.font_size = Some(size);
        }
    }
}

#[cfg(test)]
mod tests;
