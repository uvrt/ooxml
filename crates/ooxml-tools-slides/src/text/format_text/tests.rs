#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::args::Insets;
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, SeenIds};
use serde_json::json;

/// pptx2svg's frozen sample: six slides on one master's layouts, no table or chart.
const SAMPLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";

fn package() -> Package {
    Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()
}

fn deck() -> Deck {
    Deck::read(package()).unwrap()
}

static DEFAULT_LIMITS: std::sync::LazyLock<ooxml_tools::Limits> =
    std::sync::LazyLock::new(ooxml_tools::Limits::default);

fn call<'a>(deck: &'a Deck, arguments: &'a Map<String, Value>) -> DeckCall<'a> {
    DeckCall {
        deck,
        doc: "d1",
        tool: "ppt_format_text",
        arguments,
        baseline: &[],
        language: "en-US",
        limits: &DEFAULT_LIMITS,
        date: "2026-01-05T09:00:00Z",
        editor: None,
        batch: false,
        written: &[],
    }
}

fn given(target: &str) -> FormatTextItem {
    FormatTextItem {
        target: target.into(),
        bold: None,
        italic: None,
        underline: None,
        strike: None,
        size: None,
        font: None,
        color: None,
        hyperlink: None,
        align: None,
        level: None,
        bullet: None,
        space_before: None,
        space_after: None,
        line_spacing: None,
        autofit: None,
        font_scale: None,
        insets: None,
        anchor: None,
        wrap: None,
    }
}

/// The slide as `items` leave it.
fn formatted(items: &[FormatTextItem]) -> String {
    let deck = deck();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let checked: Vec<Item<'_>> = items
        .iter()
        .enumerate()
        .map(|(i, g)| item(&call, g, i).unwrap())
        .collect();
    let mut working = Working::new(deck.clone(), SeenIds::opened(package()));
    FormatTextEdit { items: &checked }.prepare(&mut working).unwrap();
    let parts = working.into_writes().parts;
    let (_, tree) = parts.iter().find(|(p, _)| p == SLIDE).unwrap();
    String::from_utf8(tree.write()).unwrap()
}

fn refused(item_given: FormatTextItem) -> Value {
    let deck = deck();
    let arguments = json!({"doc": "d1", "items": [{"target": item_given.target.clone(), "size": 0.5}]});
    let arguments = arguments.as_object().unwrap().clone();
    let call = call(&deck, &arguments);
    match item(&call, &item_given, 0) {
        Ok(_) => panic!("not refused"),
        Err(error) => error.to_json(),
    }
}

#[test]
fn a_shape_formats_every_run_and_its_frame() {
    let mut one = given("256.3");
    one.bold = Some(true);
    one.size = Some(20.0);
    one.align = Some(Align::Center);
    one.insets = Some(Insets {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    });
    one.anchor = Some(Anchor::Middle);
    let written = formatted(&[one]);
    assert!(
        written.contains(r#"<p:txBody><a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0" anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr b="1" sz="2000"/><a:t>VS Code"#),
        "{written}"
    );
}

#[test]
fn size_0_removes_the_sizes_set_and_a_bullet_hangs_by_the_size_drawn() {
    let mut one = given("256.2");
    one.size = Some(0.0);
    let written = formatted(&[one]);
    assert!(written.contains(r#"<a:pPr><a:defRPr b="1"/></a:pPr>"#), "{written}");
    let mut bullet = given("256.2/p0");
    bullet.bullet = Some(Bullet::Bullet);
    let written = formatted(&[bullet]);
    // the title's 28 pt: 0.5 in
    assert!(
        written.contains(
            r#"<a:pPr marL="457200" indent="-457200"><a:buChar char="•"/><a:defRPr b="1" sz="2800"/></a:pPr>"#
        ),
        "{written}"
    );
}

#[test]
fn a_run_takes_only_run_formatting() {
    let mut one = given("256.2/p0/r0");
    one.italic = Some(true);
    one.align = Some(Align::Right);
    let written = formatted(&[one]);
    assert!(written.contains(r#"<a:r><a:rPr i="1"/><a:t>md-pptx"#), "{written}");
    assert!(!written.contains("algn"), "{written}");
}

#[test]
fn refusals_say_what_0_1_said_with_the_call_made_again() {
    let error = refused({
        let mut g = given("256.2");
        g.size = Some(0.5);
        g
    });
    assert_eq!(error["field"], json!("items[0].size"));
    assert_eq!(
        error["message"],
        json!("size 0.5 is below 1 pt; give points from 1 to 400, or 0 to remove the size set here so the layout's applies")
    );
    assert_eq!(error["try_call"]["arguments"]["items"], json!([{"target": "256.2"}]));
    let error = refused(given("256.2/col0"));
    assert_eq!(error["field"], json!("items[0].target"));
    assert_eq!(
        error["message"],
        json!("256.2 is not a table: /row and /col name a table's row or column; a cell is <table>/cell1,2")
    );
    let error = refused({
        let mut g = given("256.2/p0");
        g.wrap = Some(false);
        g
    });
    assert_eq!(error["field"], json!("items[0].wrap"));
    let error = refused(given("256.2/p3"));
    assert_eq!(error["code"], json!("not_found"));
    assert_eq!(error["message"], json!("'256.2/p3': 256.2 has 1 paragraphs; no p3"));
    let error = refused(given("256.2/p0/r1"));
    assert_eq!(error["message"], json!("'256.2/p0/r1': 256.2/p0 has 1 runs; no r1"));
    let error = refused({
        let mut g = given("256.2");
        g.color = Some("accent1".into());
        g
    });
    assert_eq!(
        error["details"]["not_supported"],
        json!("ppt_format_text with a colour on a deck"),
        "{error}"
    );
}
