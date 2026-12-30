#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::resolve::Layer;
use ooxml_drawingml::drawable::{
    BodyProperties, Bullet, Paragraph, ParagraphProperties, RunProperties, Table, TableCell, TableRow, TextRun,
};
use ooxml_text::{Faces, Style};

const PT: f64 = 12_700.0;
/// A cell's insets, points.
const INSETS: f64 = 14.4;

/// Letters half as wide as they are high.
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

/// A cell of one paragraph of `runs` of 10 pt: 5 pt a letter.
fn cell(runs: &[&str], properties: ParagraphProperties) -> TableCell {
    let run = |text: &&str| TextRun {
        text: (*text).to_owned(),
        properties: RunProperties {
            font_size: Some(10.0),
            ..RunProperties::default()
        },
    };
    TableCell {
        text: Some(TextBody {
            paragraphs: vec![Paragraph {
                runs: runs.iter().map(run).collect(),
                properties,
                ..Paragraph::default()
            }],
            properties: BodyProperties::default(),
        }),
        grid_span: 1,
        row_span: 1,
        ..TableCell::default()
    }
}

/// `cell` as the one of a table `width` points wide in a group of `scale`.
fn laid(cell: TableCell, width: f64, scale: f64) -> OneTable<'static> {
    let table = Table {
        columns: vec![width * PT],
        rows: vec![TableRow {
            height: 0.0,
            cells: vec![cell],
        }],
        ..Table::default()
    };
    OneTable::new((Layer::Slide, vec![0]), table, (scale, scale), &Even)
}

/// What `cell` needs without its insets, points to a hundredth: whole, word, least.
fn asked(cell: TableCell) -> [f64; 3] {
    let Some(Across::Text(widths)) = laid(cell, 50.0, 1.0).across((0, 0)) else {
        panic!("no text")
    };
    [widths.whole, widths.word, widths.least].map(|width| ((width / PT - INSETS) * 100.0).round() / 100.0)
}

fn plain(runs: &[&str]) -> [f64; 3] {
    asked(cell(runs, ParagraphProperties::default()))
}

#[test]
fn a_text_needs_its_line_its_longest_word_or_the_longest_part_of_one() {
    assert_eq!(plain(&["aa bbbb c\u{2013}ddddd"]), [75.0, 35.0, 25.0]);
    assert_eq!(plain(&["0\u{2013}3 months"]), [50.0, 30.0, 30.0]);
    // typed line breaks stay; a letter alone is a word; so are two runs without a space between
    assert_eq!(plain(&["one\ntwo three"]), [45.0, 25.0, 25.0]);
    assert_eq!(plain(&["7"]), [5.0, 5.0, 5.0]);
    assert_eq!(plain(&["a ", "pi", "lot"]), [35.0, 25.0, 25.0]);
}

#[test]
fn what_is_kept_free_at_a_line_s_start_counts() {
    let indented = |bullet: Option<Bullet>| {
        let properties = ParagraphProperties {
            margin_left: Some(20.0 * PT),
            indent: Some(-15.0 * PT),
            bullet,
            ..ParagraphProperties::default()
        };
        asked(cell(&["aa bbbb"], properties))
    };
    // the first line starts at 5, those after it at 20
    assert_eq!(indented(None), [40.0, 40.0, 40.0]);
    // after a bullet it starts at 20 too
    assert_eq!(indented(Some(Bullet::Char("\u{2022}".into()))), [55.0, 40.0, 40.0]);
}

#[test]
fn a_column_so_wide_has_the_lines_it_is_said_to_and_a_hair_less_has_more() {
    let text = || cell(&["aa bbbb c\u{2013}ddddd ee"], ParagraphProperties::default());
    let height = |width: f64| laid(text(), width, 1.0).fit.row_heights[0];
    let [whole, ..] = asked(text());
    assert!(height(whole + INSETS + 0.001) < height(whole + INSETS - 0.01));
}

#[test]
fn a_table_in_a_group_is_told_in_its_own_measure() {
    let widths = laid(cell(&["aaaa"], ParagraphProperties::default()), 50.0, 0.5).across((0, 0));
    let Some(Across::Text(widths)) = widths else {
        panic!("no text")
    };
    assert!((widths.whole / PT - 2.0 * (20.0 + INSETS)).abs() < 0.01, "{widths:?}");
}

#[test]
fn a_cell_without_text_or_with_turned_text_asks_for_nothing() {
    let of = |cell: TableCell| laid(cell, 50.0, 1.0).across((0, 0));
    assert_eq!(of(cell(&[" "], ParagraphProperties::default())), Some(Across::Empty));
    let mut turned = cell(&["aa"], ParagraphProperties::default());
    turned.text.as_mut().unwrap().properties.vert = "vert270".into();
    assert_eq!(of(turned), Some(Across::Turned));
    let covered = TableCell {
        h_merge: true,
        ..cell(&["aa"], ParagraphProperties::default())
    };
    assert_eq!(of(covered), None);
}
