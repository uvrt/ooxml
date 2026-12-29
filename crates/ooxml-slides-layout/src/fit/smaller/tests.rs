#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::resolve::Layer;
use ooxml_drawingml::drawable::{BodyProperties, TableCell};
use ooxml_text::{DrawingMeasure, Faces, Style};

const PT: f64 = 12_700.0;

/// Letters half as wide as they are high, a line 1.2 times as high.
struct Even;

impl DrawingMeasure for Even {
    fn width(&self, text: &str, size: f64, _: Style, _: Faces<'_>) -> f64 {
        text.chars().count() as f64 * size * 0.5 * 96.0 / 72.0
    }
    fn kern_between(&self, _: &str, _: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
        0.0
    }
    fn line_height_ratio(&self, _: Faces<'_>) -> f64 {
        1.2
    }
    fn ascender_ratio(&self, _: Faces<'_>) -> f64 {
        0.95
    }
}

fn at(size: f64) -> RunProperties {
    RunProperties {
        font_size: Some(size),
        ..RunProperties::default()
    }
}

/// A cell of paragraphs, each of texts with their sizes; without any, its end's.
fn cell(paragraphs: &[&[(&str, f64)]]) -> TableCell {
    let paragraph = |runs: &&[(&str, f64)]| Paragraph {
        runs: (runs.iter().filter(|(text, _)| !text.is_empty()))
            .map(|(text, size)| TextRun {
                text: (*text).to_owned(),
                properties: at(*size),
            })
            .collect(),
        end_properties: runs.last().map(|(_, size)| at(*size)),
        ..Paragraph::default()
    };
    TableCell {
        text: Some(TextBody {
            paragraphs: paragraphs.iter().map(paragraph).collect(),
            properties: BodyProperties::default(),
        }),
        grid_span: 1,
        row_span: 1,
        ..TableCell::default()
    }
}

/// `rows` in columns of 100 pt, laid out by `measure`.
fn laid<'f>(rows: Vec<Vec<TableCell>>, measure: &'f dyn DrawingMeasure) -> OneTable<'f> {
    let table = Table {
        columns: vec![100.0 * PT; rows[0].len()],
        rows: rows.into_iter().map(|cells| TableRow { height: 0.0, cells }).collect(),
        ..Table::default()
    };
    let needs = TableNeeds::of(&table, POWERPOINT.layout(), measure, (1.0, 1.0));
    let stated = vec![0.0; table.rows.len()];
    OneTable {
        fit: TableFit::of((Layer::Slide, vec![0]), &stated, needs),
        table,
        scale: (1.0, 1.0),
        measure,
    }
}

fn heights(table: &OneTable<'_>) -> Vec<f64> {
    let points = table.fit.row_heights.iter().map(|h| (h / PT * 100.0).round() / 100.0);
    points.collect()
}

#[test]
fn every_size_goes_down_by_as_much_and_none_below_the_least() {
    let table = laid(
        vec![
            vec![cell(&[&[("Point", 13.0)]]), cell(&[&[("What we saw", 13.0)]])],
            vec![
                cell(&[&[("Late", 12.0), (" note", 7.5)]]),
                cell(&[&[("two", 10.5)], &[("lines", 10.5)]]),
            ],
        ],
        &Even,
    );
    assert_eq!(
        table.sizes().iter().map(|(size, _)| *size).collect::<Vec<_>>(),
        [13.0, 12.0, 10.5, 7.5]
    );
    let less = table.smaller(Less { by: 1.5, least: 8.0 });
    // (7.5 was below the least already: it stays)
    assert_eq!(less.sizes(), [(11.5, 16), (10.5, 4), (9.0, 8), (7.5, 4)]);
    assert_eq!(heights(&less), [21.0, 28.8]);
    let bottom = table.smaller(Less { by: 4.0, least: 8.0 });
    assert_eq!(bottom.sizes().first(), Some(&(9.0, 16)));
    assert_eq!(bottom.sizes().last(), Some(&(7.5, 4)));
}

/// The text of the cell at `row` and `column`.
fn text<'t>(table: &'t OneTable<'_>, row: usize, column: usize) -> &'t TextBody {
    table.table.rows[row].cells[column].text.as_ref().unwrap()
}

#[test]
fn a_cell_without_text_is_no_taller_than_a_line_of_its_row() {
    let mut bare = cell(&[&[("", 18.0)]]);
    bare.text.as_mut().unwrap().paragraphs[0].end_properties = None;
    let table = laid(
        vec![
            vec![cell(&[&[("North", 12.0)]]), cell(&[&[("", 18.0)]]), bare],
            vec![cell(&[&[("", 18.0)]]), cell(&[&[("", 9.0)]]), cell(&[&[("", 18.0)]])],
        ],
        &Even,
    );
    assert_eq!(heights(&table), [28.8, 28.8]);
    let same = table.smaller(Less { by: 0.0, least: 8.0 });
    // a row without any text keeps the sizes its cells give
    assert_eq!(heights(&same), [21.6, 28.8]);
    let end = |row, column| {
        text(&same, row, column).paragraphs[0]
            .end_properties
            .as_ref()
            .unwrap()
            .font_size
    };
    assert_eq!([end(0, 1), end(0, 2), end(1, 1)], [Some(12.0), Some(12.0), Some(9.0)]);
    assert_eq!(heights(&table.smaller(Less { by: 2.0, least: 8.0 })), [19.2, 26.4]);
    // a table without any goes by the sizes its cells give what is typed in them
    let bare = laid(vec![vec![cell(&[&[("", 18.0)]])]], &Even);
    assert_eq!(bare.smaller(Less { by: 4.0, least: 8.0 }).sizes(), [(14.0, 1)]);
}

/// Rows of a long text and three short ones: only the long ones are laid out again.
#[test]
fn only_the_cells_that_can_be_a_rows_tallest_are_laid_out_again() {
    let row = || {
        let short = || cell(&[&[("keys, doors", 12.0)]]);
        let long = "keys and doors and lamps and bins and vans, and what is left of the ladders";
        vec![short(), cell(&[&[(long, 12.0)]]), short(), short()]
    };
    let table = laid((0..20).map(|_| row()).collect(), &Even);
    assert_eq!(table.fit.needs.cells.len(), 80);
    let less = table.smaller(Less { by: 1.0, least: 8.0 });
    assert_eq!(less.fit.needs.cells.len(), 20);
    let all = TableNeeds::of(&less.table, POWERPOINT.layout(), &Even, (1.0, 1.0));
    assert_eq!(all.heights(&[0.0; 20]), less.fit.needs.heights(&[0.0; 20]));
}
