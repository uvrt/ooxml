#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::deck_provenance;
use crate::read::sheet::Sheet;
use crate::text::facts::text_in;
use ooxml_opc::{Limits, Package};
use ooxml_slides::provenance::tags::{stored, FACTS_TAG, PROVENANCE_TAG};
use ooxml_slides::Deck;
use serde_json::{json, Value};
use std::sync::Arc;

/// pptx2svg's frozen table deck: slide 257, a 5 x 5 table.
const TABLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/table test.pptx");
const FRAME: &str = "257.c8060F849-39B1-F422-EA22-77B9CEA0B107";
const SLIDE: &str = "ppt/slides/slide1.xml";

fn table() -> Package {
    Package::open(Arc::from(TABLE), &Limits::default()).unwrap()
}

fn local() -> &'static str {
    FRAME.split_once('.').unwrap().1
}

/// `package` with the tag `name` on the table's frame holding `value`.
fn tagged(package: &Package, name: &str, value: &str) -> Package {
    stored(package, SLIDE, local(), name, Some(value))
        .unwrap()
        .package
        .unwrap()
}

/// The text of the table's cell `cell`.
fn cell_text(package: &Package, cell: (usize, usize)) -> String {
    let deck = Deck::read(package.clone()).unwrap();
    let sheet = Sheet::of(&deck, SLIDE).unwrap();
    let shapes = sheet.shapes();
    let frame = shapes.iter().find(|s| s.local.as_deref() == Some(local())).unwrap();
    text_in(frame.element, Some(cell)).unwrap()
}

fn records(package: &Package) -> Vec<(String, Value)> {
    deck_provenance(&Deck::read(package.clone()).unwrap())
        .unwrap()
        .into_iter()
        .map(|(at, record)| (at, Value::Object(record)))
        .collect()
}

#[test]
fn a_deck_without_records_has_none() {
    assert!(records(&table()).is_empty());
}

#[test]
fn a_table_frame_lists_its_source_record_and_the_facts_still_true() {
    let record = json!({"v": 1, "source": "t:scores", "document": "made-up.xlsx", "header_row": 0,
                        "first_row": 1, "columns": [{"col": 0, "rows": "1-2"}]});
    let package = tagged(&table(), PROVENANCE_TAG, &record.to_string());
    let text = cell_text(&package, (1, 0));
    let head: String = text.chars().take(2).collect();
    assert_eq!(head.chars().count(), 2, "the cell has text: {text:?}");
    let kept = json!({"source": "d:made/A1/Score", "text": head, "p": 0, "at": 0, "cell": [1, 0]});
    let gone = json!({"source": "d:made/B2/Score", "text": "\u{2603}\u{2603}", "p": 0, "at": 0, "cell": [1, 0]});
    let no_cell = json!({"source": "d:made/B2/Code", "text": head, "p": 0, "at": 0, "cell": [99, 0]});
    let facts = json!({"v": 1, "facts": [kept, gone, no_cell]});
    let package = tagged(&package, FACTS_TAG, &facts.to_string());
    let mut expected = record.as_object().unwrap().clone();
    expected.insert("facts".into(), json!([kept]));
    assert_eq!(records(&package), [(FRAME.to_owned(), Value::Object(expected))]);
}

#[test]
fn facts_alone_are_listed_under_a_record_of_their_own() {
    let text = cell_text(&table(), (0, 1));
    let head: String = text.chars().take(1).collect();
    let fact = json!({"source": "d:made/A1/Code", "text": head, "p": 0, "at": 0, "cell": [0, 1]});
    let package = tagged(&table(), FACTS_TAG, &json!({"v": 1, "facts": [fact]}).to_string());
    assert_eq!(
        records(&package),
        [(FRAME.to_owned(), json!({"v": 1, "facts": [fact]}))]
    );
}

#[test]
fn a_record_that_does_not_read_is_left_out() {
    let package = tagged(&table(), PROVENANCE_TAG, "not a record");
    assert!(records(&package).is_empty());
    let package = tagged(&table(), PROVENANCE_TAG, r#"{"source":"t:x"}"#); // no version
    assert!(records(&package).is_empty());
}
