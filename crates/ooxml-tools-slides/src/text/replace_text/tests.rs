#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, SeenIds};
use serde_json::json;
use std::sync::Arc;

/// pptx2svg's frozen sample: six slides on one master's layouts, no table or chart.
const SAMPLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";

fn package() -> Package {
    Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()
}

fn args(find: &str, replace: &str) -> ReplaceText {
    ReplaceText {
        doc: "d1".into(),
        find: find.into(),
        replace: replace.into(),
        expect: Expect::One,
        slides: None,
        range: None,
        stories: None,
        regex: None,
    }
}

/// The edit's answer (or its refusal, as a reply's `error`) and the parts it wrote.
fn run(args: &ReplaceText, scope: Scope) -> (Value, Vec<(String, ooxml_xml::Tree)>) {
    run_on(package(), args, scope)
}

/// As [`run`], on `package`.
fn run_on(package: Package, args: &ReplaceText, scope: Scope) -> (Value, Vec<(String, ooxml_xml::Tree)>) {
    let pattern = Pattern::of(args).unwrap();
    let mut working = Working::new(
        Deck::read(package.clone()).unwrap(),
        SeenIds::opened(package),
        repo_office_tables(),
    );
    let edit = ReplaceEdit {
        args,
        pattern: &pattern,
        scope,
        language: "en-US",
        written: &[],
    };
    match edit.prepare(&mut working) {
        Ok(out) => (out, working.finish(crate::recorder::still()).unwrap().trees()),
        Err(error) => (ToolResult::failed(error).to_json()["error"].clone(), Vec::new()),
    }
}

fn xml(tree: &ooxml_xml::Tree) -> String {
    String::from_utf8(tree.write()).unwrap()
}

#[test]
fn one_match_is_replaced_in_its_shape_keeping_its_formatting_and_stamping_it() {
    let (out, parts) = run(&args("md-pptx サンプル", "Sample deck"), Scope::Slides);
    assert_eq!(out, json!({"count": 1, "changed": ["256.2"], "warnings": []}));
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].0, SLIDE);
    let written = xml(&parts[0].1);
    assert!(written.contains("Sample deck"), "{written}");
    assert!(written.contains(r#"val="2"/></a:ext>"#), "stamped: {written}");
}

#[test]
fn several_matches_with_one_expected_are_ambiguous_with_each_block_listed() {
    let (out, parts) = run(&args("e", "E"), Scope::Slides);
    assert!(parts.is_empty());
    assert_eq!(out["code"], "ambiguous");
    assert_eq!(out["field"], "find");
    let message = out["message"].as_str().unwrap();
    assert!(message.starts_with("'e' occurs "), "{message}");
    assert!(message.ends_with(" times; expect=one needs exactly one: narrow it, or use expect=all"));
    assert!(out["valid_options"][0].as_str().unwrap().contains(": "), "{out}");
}

#[test]
fn every_match_is_replaced_when_all_are_expected() {
    let mut all = args("md-pptx", "deck");
    all.expect = Expect::All;
    let (out, parts) = run(&all, Scope::Slides);
    assert!(out["count"].as_u64().unwrap() >= 1, "{out}");
    let changed = out["changed"].as_array().unwrap();
    assert!(!changed.is_empty());
    assert!(!parts.is_empty());
    assert!(parts.iter().all(|(_, tree)| !xml(tree).contains("md-pptx")));
}

#[test]
fn nothing_found_is_not_found_and_nothing_written() {
    let (out, parts) = run(&args("no such text anywhere", "x"), Scope::Slides);
    assert!(parts.is_empty());
    assert_eq!(out["code"], "not_found");
    assert_eq!(out["field"], "find");
    assert_eq!(out["message"], "'no such text anywhere' is not in the deck");
    // expecting all, nothing found is a no-op
    let mut all = args("no such text anywhere", "x");
    all.expect = Expect::All;
    let (out, parts) = run(&all, Scope::Slides);
    assert_eq!(out, json!({"count": 0, "changed": [], "warnings": []}));
    assert!(parts.is_empty());
}

#[test]
fn text_only_on_a_layout_or_master_is_named_with_stories_as_the_way_out() {
    // a layout's prompt text the slides do not show
    let (blocks, slides) = {
        let deck = Deck::read(package()).unwrap();
        let templates = text_blocks(&deck, &[], Scope::All).unwrap();
        let all: Vec<usize> = (1..=deck.slides().len()).collect();
        (templates, text_blocks(&deck, &all, Scope::Slides).unwrap())
    };
    let only = blocks
        .iter()
        .find(|b| !b.text.contains('\u{b}') && !slides.iter().any(|s| s.text.contains(&b.text)))
        .expect("a template text the slides do not have");
    let (out, _) = run(&args(&only.text, "x"), Scope::Slides);
    assert_eq!(out["code"], "not_found", "{out}");
    assert_eq!(out["field"], "stories");
    assert_eq!(out["valid_options"], json!(["all", "layouts", "masters"]));
    let mut all = args(&only.text, "x");
    all.expect = Expect::All;
    let (out, _) = run(&all, Scope::Slides);
    assert_eq!(out["count"], 0);
    assert!(
        out["warnings"][0].as_str().unwrap().ends_with("stories=all reaches it"),
        "{out}"
    );
}

#[test]
fn a_regular_expression_replaces_with_its_groups_expanded() {
    let mut regex = args(r"md-(pptx) (サンプル)", r"\2 of \1");
    regex.regex = Some(true);
    let pattern = Pattern::of(&regex).unwrap();
    let replaced =
        |pattern: &Pattern, args: &ReplaceText, text: &str| edited(text, &pattern.edits(args, text).unwrap());
    assert_eq!(
        replaced(&pattern, &regex, "A md-pptx サンプル B"),
        "A サンプル of pptx B"
    );
    let literal = args("a.b", "x");
    let pattern = Pattern::of(&literal).unwrap();
    assert_eq!(pattern.spans(&literal, "a.b aXb a.b").unwrap(), vec![(0, 3), (8, 11)]);
    assert_eq!(replaced(&pattern, &literal, "a.b aXb a.b"), "x aXb x");
    // a pattern not matched as Python matches it is refused, with the literal call
    let mut empty = args("a*", "x");
    empty.regex = Some(true);
    let error = Pattern::of(&empty).err().unwrap();
    let error = ToolResult::failed(error).to_json()["error"].clone();
    assert_eq!(error["code"], "refused");
    assert_eq!(error["field"], "regex");
}

#[test]
fn a_match_in_the_speaker_notes_is_replaced_there() {
    let deck = Deck::read(package()).unwrap();
    let all: Vec<usize> = (1..=deck.slides().len()).collect();
    let notes = text_blocks(&deck, &all, Scope::Slides)
        .unwrap()
        .into_iter()
        .find(|b| b.kind == "notes")
        .expect("the sample's first slide has notes");
    let first_line = notes.text.split(['\n', '\u{b}']).next().unwrap().to_owned();
    let mut all_of = args(&first_line, "x");
    all_of.expect = Expect::All;
    let (out, parts) = run(&all_of, Scope::Slides);
    assert!(
        out["changed"].as_array().unwrap().contains(&json!(notes.address)),
        "{out}"
    );
    let deck_notes = deck.slides()[notes.slide - 1].notes.clone().unwrap();
    let written = parts
        .iter()
        .find(|(name, _)| *name == deck_notes)
        .map(|(_, tree)| xml(tree))
        .unwrap();
    assert!(written.contains("<a:t>x"), "{written}");
    assert!(!written.contains(&first_line), "{written}");
}

#[test]
fn a_match_in_a_table_cell_is_replaced_in_that_cell() {
    // pptx2svg's frozen table deck: slide 257's table holds "Hello" in its cell (1,0)
    let table: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/table test.pptx");
    let package = Package::open(Arc::from(table), &Limits::default()).unwrap();
    let (out, parts) = run_on(package, &args("Hello", "Goodbye"), Scope::Slides);
    assert_eq!(
        out,
        json!({"count": 1, "changed": ["257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell1,0"], "warnings": []})
    );
    let written = xml(&parts[0].1);
    assert!(
        written.contains(r#"<a:r><a:rPr lang="nl-BE" dirty="0"/><a:t>Goodbye</a:t></a:r>"#),
        "{written}"
    );
    assert!(!written.contains("Hello"));
}

/// test_chart_cases' smartart.pptx: a three-node list (256.3: Plan, Build, Ship) and a
/// two-level list (257.3), each with its cached drawing.
const SMARTART: &[u8] = include_bytes!(
    "../../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/e1258408478858ac17395b476a206a3b81bc83a2f77531076c4e5cd3a9009fe5.pptx"
);

#[test]
fn a_match_in_a_smartart_node_is_replaced_in_its_data_and_drawing() {
    let package = Package::open(Arc::from(SMARTART), &Limits::default()).unwrap();
    let mut given = args("Build", "Make");
    given.expect = Expect::All;
    let (out, trees) = run_on(package, &given, Scope::Slides);
    assert_eq!(out["count"], json!(1), "{out}");
    assert_eq!(out["changed"], json!(["256.3/node1"]), "{out}");
    let written: Vec<&str> = trees.iter().map(|(part, _)| part.as_str()).collect();
    assert!(written.contains(&"ppt/diagrams/data1.xml"), "{written:?}");
    assert!(written.contains(&"ppt/diagrams/drawing1.xml"), "{written:?}");
    for (part, tree) in &trees {
        let text = xml(tree);
        assert!(!text.contains(">Build<"), "{part}");
        if part.starts_with("ppt/diagrams/") {
            assert!(text.contains(">Make<"), "{part}");
        }
    }
}

#[test]
fn every_match_in_a_smartart_is_replaced_as_edit_smartart_sets_it() {
    let package = Package::open(Arc::from(SMARTART), &Limits::default()).unwrap();
    // the two-level list: several matches in one node, and in a parent's children
    let mut given = args("e", "E");
    given.expect = Expect::All;
    given.slides = Some(vec![IntOrStr::Int(2)]);
    let (out, trees) = run_on(package, &given, Scope::Slides);
    assert_eq!(out["count"], json!(6), "{out}");
    let data = trees
        .iter()
        .find(|(part, _)| part == "ppt/diagrams/data2.xml")
        .map(|(_, t)| xml(t))
        .unwrap();
    for text in ["Goals", "FastEr Edits", "FEwEr prompts", "StalE cachEs"] {
        assert!(data.contains(text), "{text}: {data}");
    }
}
