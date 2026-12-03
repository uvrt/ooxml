#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use ooxml_slides::SeenIds;
use serde_json::json;

/// pptx2svg's frozen sample: six slides on one master's layouts, no table or chart.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const LAYOUT: &str = "ppt/slideLayouts/slideLayout1.xml";

fn package() -> Package {
    Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()
}

fn deck() -> Deck {
    Deck::read(package()).unwrap()
}

fn call<'a>(deck: &'a Deck, arguments: &'a Map<String, Value>) -> DeckCall<'a> {
    DeckCall {
        deck,
        doc: "d1",
        tool: "ppt_set_text",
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

static DEFAULT_LIMITS: std::sync::LazyLock<ooxml_tools::Limits> =
    std::sync::LazyLock::new(ooxml_tools::Limits::default);

fn given(target: &str, text: Option<&str>) -> SetTextItem {
    SetTextItem {
        target: target.into(),
        text: text.map(str::to_owned),
        paragraphs: None,
        frame: None,
    }
}

fn run(items: &[Item], fits: bool) -> (Value, Vec<(String, ooxml_xml::Tree)>) {
    let deck = deck();
    let mut working = Working::new(deck, SeenIds::opened(package()));
    let edit = SetTextEdit {
        items,
        fits,
        clock: ooxml_slides_layout::fields::Clock::from_unix(0),
    };
    let out = edit.prepare(&mut working).unwrap();
    (out, working.into_writes().parts)
}

fn made(target: &str, text: &str) -> Item {
    Item {
        field: "items[0]".into(),
        target: target.into(),
        text: text.into(),
    }
}

fn xml(tree: &ooxml_xml::Tree) -> String {
    String::from_utf8(tree.write()).unwrap()
}

#[test]
fn the_text_is_replaced_the_shape_stamped_and_its_fit_given() {
    let (out, parts) = run(&[made("256.2", "New title")], true);
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].0, SLIDE);
    let written = xml(&parts[0].1);
    assert!(written.contains("<a:t>New title</a:t>"), "{written}");
    assert!(written.contains(r#"val="2"/></a:ext>"#), "stamped: {written}");
    let fit = &out["fits"]["256.2"];
    assert_eq!(fit["fits"], json!(true));
    assert_eq!(fit["lines"], json!([1]));
    // in a batch, or for more than three items, no fit
    let (out, _) = run(&[made("256.2", "New title")], false);
    assert_eq!(out, json!({"fits": {}}));
}

#[test]
fn a_shape_emptied_still_gets_its_fit() {
    // 0.1's `_fit_of` fits the shape whatever it holds; an emptied placeholder shows no
    // prompt, so it is drawn with no body: no lines, its (inherited) height, its autofit
    let (out, _) = run(&[made("256.2", "")], true);
    assert_eq!(
        out["fits"]["256.2"],
        json!({"fits": true, "needed": 0.0, "available": 115.75, "lines": [], "autofit": "normal"}),
        "{out}"
    );
}

#[test]
fn the_same_text_writes_only_the_stamp() {
    let before = deck();
    let tree = before.package().tree(SLIDE).unwrap().unwrap();
    let (_, parts) = run(&[made("256.2", "md-pptx サンプル")], false);
    let written = xml(&parts[0].1);
    assert!(written.contains("md-pptx サンプル"));
    assert!(written.contains(r#"val="2"/></a:ext>"#), "stamped: {written}");
    assert_ne!(xml(&tree), written);
}

#[test]
fn a_layout_placeholder_written_marks_its_text_as_the_prompt() {
    let (_, parts) = run(&[made("L1.2", "Agenda")], false);
    let written = xml(&parts.iter().find(|(p, _)| p == LAYOUT).unwrap().1);
    assert!(
        written.contains(r#"<p:ph type="ctrTitle" hasCustomPrompt="1"/>"#),
        "{written}"
    );
    // the date placeholder holds content, not a prompt
    let (_, parts) = run(&[made("L1.4", "1 May")], false);
    let written = xml(&parts.iter().find(|(p, _)| p == LAYOUT).unwrap().1);
    assert!(!written.contains("hasCustomPrompt"));
}

#[test]
fn a_target_not_there_is_not_found_with_what_is_there() {
    let deck = deck();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let mut warnings = Vec::new();
    let error = item_of(&call, &given("L99.3", Some("x")), &mut warnings);
    assert_eq!(error["code"], "not_found");
    assert_eq!(error["field"], "items[0].target");
    assert!(error["message"]
        .as_str()
        .unwrap()
        .starts_with("'L99.3': no layout L99; the deck has ['M0', 'L1', "));
    assert!(error["valid_options"][0].as_str().unwrap().starts_with("M0 ("));
    let error = item_of(&call, &given("256.99", Some("x")), &mut warnings);
    assert_eq!(error["message"], "'256.99': no shape 256.99 on slide 256");
    assert_eq!(error["valid_options"][0], "256.2 (shape: Title 1)");
}

fn item_of(call: &DeckCall<'_>, given: &SetTextItem, warnings: &mut Vec<String>) -> Value {
    match item(call, given, "items[0]", warnings) {
        Ok(_) => Value::Null,
        Err(error) => ToolResult::<Value>::failed(error).to_json()["error"].clone(),
    }
}

#[test]
fn text_and_paragraphs_that_differ_are_refused_saying_where() {
    assert_eq!(
        parting("Plan A\nNext", "Plan B\nNext"),
        "paragraph 1: text has 'Plan A', paragraphs[0] 'Plan B'"
    );
    assert_eq!(
        parting("One\nTwo", "One"),
        "text has 2 paragraph(s) split at \\n, paragraphs 1"
    );
    let long: Vec<char> = "abcdefghij".repeat(6).chars().collect();
    assert_eq!(near(&long, 30), format!("...{}...", "abcdefghij".repeat(4)));
}

#[test]
fn the_forms_not_ported_yet_are_waiting() {
    let deck = deck();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let mut warnings = Vec::new();
    for target in ["256/notes", "256.2/cell1,1", "256.2/p0"] {
        let error = item_of(&call, &given(target, Some("x")), &mut warnings);
        assert!(error["details"]["not_supported"].is_string(), "{target}: {error}");
    }
    let mut spec = given("256.2", None);
    spec.paragraphs = Some(Vec::new());
    let error = item_of(&call, &spec, &mut warnings);
    assert!(error["details"]["not_supported"].is_string(), "{error}");
    // an empty paragraphs list beside text is left out
    spec.text = Some("x".into());
    assert_eq!(item_of(&call, &spec, &mut warnings), Value::Null);
}
