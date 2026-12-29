//! A table's rows as tall as PowerPoint draws them where a text needs more than they state
//! (`powerpoint/observations/table-row-heights.json`): a cell merged over columns wraps in their
//! width together, and one merged over rows makes the last of them taller by what they lack.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::{
    BodyProperties, Paragraph, RunProperties, Table, TableCell, TableRow, TextBody, TextRun,
};
use ooxml_drawingml::layout::table::row_heights;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::{TableMeasurer, POWERPOINT};
use serde_json::Value;

const PT: f64 = 12_700.0;

/// The table of a case: its cells in Arial 12 pt, the marker column last.
fn table(case: &Value, stored: f64, marker: f64) -> Table {
    let run = |text: &str| TextRun {
        text: text.into(),
        properties: RunProperties {
            // as the probes' deck states it: kern 1200
            advances: ooxml_text::Advances::Eighths { kern_from: Some(12.0) },
            font_size: Some(12.0),
            font_family: Some("Arial".into()),
            ..RunProperties::default()
        },
    };
    let mut columns: Vec<f64> = case["widths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_f64().unwrap() * PT)
        .collect();
    columns.push(marker * PT);
    let given = case["rows"].as_array().unwrap();
    let mut rows = vec![
        TableRow {
            height: stored * PT,
            cells: vec![
                TableCell {
                    h_merge: true,
                    ..TableCell::default()
                };
                columns.len()
            ],
        };
        given.len()
    ];
    for (r, cells) in given.iter().enumerate() {
        for cell in cells.as_array().unwrap() {
            let (column, spans) = (
                cell[0].as_u64().unwrap() as usize,
                [&cell[2], &cell[3]].map(|v| v.as_i64().unwrap()),
            );
            rows[r].cells[column] = TableCell {
                text: Some(TextBody {
                    paragraphs: vec![Paragraph {
                        runs: vec![run(cell[1].as_str().unwrap())],
                        ..Paragraph::default()
                    }],
                    properties: BodyProperties::default(),
                }),
                grid_span: spans[0],
                row_span: spans[1],
                ..TableCell::default()
            };
        }
    }
    Table {
        columns,
        rows,
        ..Table::default()
    }
}

/// Every case's heights are the object model's, within a tenth of a point, and the window shows
/// the same rows taller.
#[test]
fn rows_are_as_tall_as_powerpoint_draws_them() {
    let observed: Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/table-row-heights.json")).unwrap();
    let stored = observed["stored"].as_f64().unwrap();
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let cases = observed["cases"].as_object().unwrap();
    for (name, case) in cases {
        let table = table(case, stored, observed["marker"].as_f64().unwrap());
        let drawn = row_heights(&table, POWERPOINT.layout(), &measure, (1.0, 1.0));
        let ours: Vec<f64> = drawn.iter().map(|h| h / PT).collect();
        let heights = |key: &str| -> Vec<f64> {
            case[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|h| h.as_f64().unwrap())
                .collect()
        };
        for (ours, theirs) in ours.iter().zip(heights("model")) {
            assert!((ours - theirs).abs() < 0.1, "{name}: {ours} is not {theirs}");
        }
        for (ours, shown) in ours.iter().zip(heights("screen")) {
            assert!(
                (ours - shown).abs() < 0.06 * ours,
                "{name}: {shown} on screen, not {ours}"
            );
        }
    }
    assert_eq!(cases.len(), 12);
}
