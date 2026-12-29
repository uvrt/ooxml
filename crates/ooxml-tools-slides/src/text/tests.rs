#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_opc::{Limits, Package};
use ooxml_slides::SeenIds;
use ooxml_tools::ToolArgs;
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
        limits: &DEFAULT_LIMITS,
        ..DeckCall::bare(deck, "ppt_set_text", arguments)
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
    let mut working = Working::new(deck, SeenIds::opened(package()), repo_office_tables());
    let edit = SetTextEdit {
        items,
        fits,
        measuring: crate::checks::Measuring::at(ooxml_slides_layout::fields::Clock::from_unix(0), repo_office()),
        language: "en-US",
        judged: Mutex::default(),
    };
    let out = edit.prepare(&mut working).unwrap();
    (out, working.finish(crate::recorder::still()).unwrap().trees())
}

fn made(target: &str, text: &str) -> Item {
    Item {
        field: "items[0]".into(),
        target: target.into(),
        shape: target.into(),
        cell: None,
        notes: None,
        text: text.into(),
        spec: Spec::of(None, None).unwrap(),
        placed: Vec::new(),
    }
}

/// pptx2svg's frozen table deck: slide 257, a 5 x 5 table (257.c8060F849-...) with a header row.
const TABLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/table test.pptx");

fn table_deck() -> (Deck, Package) {
    let package = Package::open(Arc::from(TABLE), &Limits::default()).unwrap();
    (Deck::read(package.clone()).unwrap(), package)
}

#[test]
fn a_cell_is_written_keeping_its_formatting_and_the_table_stamped() {
    let (deck, package) = table_deck();
    let mut working = Working::new(deck, SeenIds::opened(package), repo_office_tables());
    let item = Item {
        field: "items[0]".into(),
        target: "257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell1,0".into(),
        shape: "257.c8060F849-39B1-F422-EA22-77B9CEA0B107".into(),
        cell: Some((1, 0)),
        notes: None,
        text: "Title\nBody text".into(),
        spec: Spec::of(None, None).unwrap(),
        placed: Vec::new(),
    };
    let edit = SetTextEdit {
        items: std::slice::from_ref(&item),
        fits: true,
        measuring: crate::checks::Measuring::at(ooxml_slides_layout::fields::Clock::from_unix(0), repo_office()),
        language: "en-US",
        judged: Mutex::default(),
    };
    // a cell gets no fit of its own (0.1's `_fit_of` fits shapes only), its row its height
    let told = edit.prepare(&mut working).unwrap();
    assert_eq!((&told["fits"], &told["warnings"]), (&json!({}), &json!([])));
    let row = &told["row_changes"]["257.c8060F849-39B1-F422-EA22-77B9CEA0B107"][0];
    assert_eq!(
        (&row["row"], &row["set_by"], &row["was"]),
        (&json!(1), &json!("cell1,0"), &json!(29.2))
    );
    let parts = working.finish(crate::recorder::still()).unwrap().trees();
    let written = xml(&parts[0].1);
    assert!(
        written.contains(r#"<a:p><a:r><a:rPr lang="nl-BE" dirty="0"/><a:t>Title</a:t></a:r></a:p><a:p><a:r><a:rPr lang="nl-BE" dirty="0"/><a:t>Body text</a:t></a:r></a:p>"#),
        "{written}"
    );
    assert!(
        written.contains(r#"val="c8060F849-39B1-F422-EA22-77B9CEA0B107"/></a:ext>"#),
        "stamped: {written}"
    );
}

#[test]
fn a_cell_not_there_is_refused_with_the_table_s_shape() {
    let (deck, _) = table_deck();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let mut warnings = Vec::new();
    let error = item_of(
        &call,
        &given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell9,0", Some("x")),
        &mut warnings,
    );
    assert_eq!(error["code"], "not_found");
    assert_eq!(error["message"], "'257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell9,0': 257.c8060F849-39B1-F422-EA22-77B9CEA0B107: no row 9 in a 5-row table");
    let error = item_of(
        &call,
        &given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell0,7", Some("x")),
        &mut warnings,
    );
    assert_eq!(
        error["message"],
        "'257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell0,7': 257.c8060F849-39B1-F422-EA22-77B9CEA0B107: no cell (0,7)"
    );
    assert_eq!(
        error["valid_options"][0],
        "257.c071A880F-6F60-64B3-16D6-8D47BDC60468 (shape: Titel 1)"
    );
    let error = item_of(
        &call,
        &given("257.c071A880F-6F60-64B3-16D6-8D47BDC60468/cell0,0", Some("x")),
        &mut warnings,
    );
    assert_eq!(error["code"], "invalid_arguments");
    assert_eq!(
        error["message"],
        "257.c071A880F-6F60-64B3-16D6-8D47BDC60468 is not a table: a cell is <table>/cell1,2"
    );
    assert_eq!(
        item_of(
            &call,
            &given("257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell4,4", Some("x")),
            &mut warnings
        ),
        Value::Null
    );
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
    assert_eq!(out, json!({"fits": {}, "warnings": []}));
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

/// 0.1 stamped the shape all the same (decision set-text-already-so-2026-12-29); its fit is told as before.
#[test]
fn the_same_text_writes_nothing() {
    let (out, parts) = run(&[made("256.2", "md-pptx サンプル")], true);
    assert_eq!((&out["fits"]["256.2"]["fits"], parts.len()), (&json!(true), 0), "{out}");
    let (_, parts) = run(&[made("256.2", "md-pptx")], false);
    assert!(
        xml(&parts[0].1).contains(r#"val="2"/></a:ext>"#),
        "stamped where it is written"
    );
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
    match item(call, (given, None), 0, warnings) {
        Ok(_) => Value::Null,
        Err(error) => ToolResult::failed(error).to_json()["error"].clone(),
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
fn sub_targets_smartart_colours_and_links_are_read_as_0_1_reads_them() {
    let deck = deck();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let mut warnings = Vec::new();
    // a SmartArt node waits for edit_smartart
    let error = item_of(&call, &given("256.2/node1", Some("x")), &mut warnings);
    assert!(error["details"]["not_supported"].is_string(), "{error}");
    // a paragraph or a run is refused as 0.1 refuses it, the call on the whole text the way out
    for (target, what) in [("256.2/p0", "a paragraph"), ("256.2/p0/r0", "a run")] {
        let error = item_of(&call, &given(target, Some("x")), &mut warnings);
        assert_eq!(error["code"], json!("invalid_arguments"), "{error}");
        assert_eq!(error["field"], json!("items[0].target"), "{error}");
        let message = error["message"].as_str().unwrap();
        assert!(message.starts_with(&format!("{target} is {what}: ")), "{message}");
    }
    let mut spec = given("256.2", None);
    spec.paragraphs = Some(vec![paragraph_of(&[("x", None)])]);
    // a colour is read (not waiting); one that is not a colour is refused as 0.1 refuses it
    spec.paragraphs.as_mut().unwrap()[0].runs.as_mut().unwrap()[0].color = Some("accent1".into());
    assert_eq!(item_of(&call, &spec, &mut warnings), Value::Null);
    spec.paragraphs.as_mut().unwrap()[0].runs.as_mut().unwrap()[0].color = Some("blue".into());
    let error = item_of(&call, &spec, &mut warnings);
    assert_eq!(error["code"], json!("invalid_arguments"), "{error}");
    assert!(error["message"].as_str().unwrap().contains("phClr"), "{error}");
    spec.paragraphs.as_mut().unwrap()[0].runs.as_mut().unwrap()[0].color = None;
    // a link is related when written; an empty address is refused as 0.1 refuses it
    spec.paragraphs.as_mut().unwrap()[0].runs.as_mut().unwrap()[0].hyperlink = Some("https://example.com".into());
    assert_eq!(item_of(&call, &spec, &mut warnings), Value::Null);
    spec.paragraphs.as_mut().unwrap()[0].runs.as_mut().unwrap()[0].hyperlink = Some(String::new());
    let error = item_of(&call, &spec, &mut warnings);
    assert_eq!(error["message"], json!("a hyperlink needs an address"), "{error}");
    spec.paragraphs.as_mut().unwrap()[0].runs.as_mut().unwrap()[0].hyperlink = None;
    // an empty paragraphs list beside text is left out
    spec.paragraphs = Some(Vec::new());
    spec.text = Some("x".into());
    assert_eq!(item_of(&call, &spec, &mut warnings), Value::Null);
}

/// test_touched's plan.pptx (three slides, no notes), and it after 0.1.27's `ppt_set_text` of
/// `256/notes` ("Say it slowly"): its frozen state.
const PLAN: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);
const PLAN_NOTED: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/notes-by-pptx-agent-0.1.pptx");

fn notes_item(text: &str) -> Item {
    Item {
        field: "items[0]".into(),
        target: "256/notes".into(),
        shape: "256".into(),
        cell: None,
        notes: Some(256),
        text: text.into(),
        spec: Spec::of(None, None).unwrap(),
        placed: Vec::new(),
    }
}

fn run_on(package: &Package, items: &[Item]) -> (Value, crate::edit::Writes) {
    let mut working = Working::new(
        Deck::read(package.clone()).unwrap(),
        SeenIds::opened(package.clone()),
        repo_office_tables(),
    );
    let edit = SetTextEdit {
        items,
        fits: true,
        measuring: crate::checks::Measuring::at(ooxml_slides_layout::fields::Clock::from_unix(0), repo_office()),
        language: "en-US",
        judged: Mutex::default(),
    };
    let out = edit.prepare(&mut working).unwrap();
    (out, working.finish(crate::recorder::still()).unwrap())
}

#[test]
fn notes_are_written_into_a_notes_page_made_as_0_1_makes_it() {
    let package = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
    let (out, writes) = run_on(&package, &[notes_item("Say it slowly")]);
    // notes get no fit (0.1's `_fit_of` fits shapes only)
    assert_eq!(out, json!({"fits": {}, "warnings": []}));
    let reference = Package::open(Arc::from(PLAN_NOTED), &Limits::default()).unwrap();
    let names: Vec<&str> = writes.parts.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names.len(), 9, "{names:?}");
    for (name, tree) in writes.trees() {
        assert_eq!(
            String::from_utf8_lossy(&tree.write()),
            String::from_utf8_lossy(&reference.read(&name).unwrap().unwrap()),
            "{name}"
        );
    }
    // written again: the page is kept, its text replaced
    let (_, again) = run_on(&reference, &[notes_item("Say it slower")]);
    let trees = again.trees();
    assert_eq!(trees.len(), 1);
    assert_eq!(trees[0].0, "ppt/notesSlides/notesSlide1.xml");
    assert!(xml(&trees[0].1).contains("<a:t>Say it slower</a:t>"));
}

/// A paragraph argument of runs `(text, bold)`.
fn paragraph_of(runs: &[(&str, Option<bool>)]) -> crate::args::Paragraph {
    let items = runs
        .iter()
        .map(|(text, bold)| json!({"text": text, "bold": bold}))
        .collect::<Vec<_>>();
    let (args, _) = SetText::accept(
        json!({"doc": "d1", "items": [{"target": "256.2", "paragraphs": [{"runs": items}]}]}),
        Some("pptx"),
    )
    .unwrap();
    args.items[0].paragraphs.as_ref().unwrap()[0].clone()
}

/// `item` (a `ppt_set_text` item as JSON) written on plan.pptx: the target's `p:txBody`.
fn spec_written(item: Value) -> String {
    let package = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let (args, _) = SetText::accept(json!({"doc": "d1", "items": [item]}), Some("pptx")).unwrap();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let made = super::item(&call, (&args.items[0], args.styles.as_ref()), 0, &mut Vec::new()).unwrap();
    let (_, writes) = run_on(&package, std::slice::from_ref(&made));
    let trees = writes.trees();
    let part = if made.notes.is_some() {
        "ppt/notesSlides/notesSlide1.xml".to_owned()
    } else {
        let slide: u32 = made.shape.split('.').next().unwrap().parse().unwrap();
        deck.slide(slide).unwrap().part.clone()
    };
    let tree = &trees.iter().find(|(name, _)| *name == part).unwrap().1;
    let written = xml(tree);
    let local = made.shape.split('.').nth(1).unwrap_or_default().to_owned();
    let body = written
        .split("<p:sp>")
        .filter(|s| s.contains("<p:txBody>"))
        .find(|s| {
            if made.notes.is_some() {
                s.contains(r#"type="body""#)
            } else {
                s.contains(&format!(r#"<p:cNvPr id="{local}""#))
            }
        })
        .unwrap();
    let start = body.find("<p:txBody>").unwrap();
    let end = body.find("</p:txBody>").unwrap() + "</p:txBody>".len();
    body[start..end].to_owned()
}

/// 0.1.27's run colours in a text spec, on a shape and on notes (recorded from the reference
/// by ph4-t2/colour/spec_colour_ref.py).
#[test]
fn run_colours_are_written_as_0_1_writes_them() {
    let runs = json!({"target": "256.2", "paragraphs": [{"runs": [{"text": "Red ", "color": "FF0000"},
        {"text": "theme", "color": "Accent 1 lumMod=60% lumOff=40%", "bold": true}, {"text": " plain"}]}]});
    assert_eq!(
        spec_written(runs),
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:rPr><a:t>Red </a:t></a:r><a:r><a:rPr lang="en-US" b="1"><a:solidFill><a:schemeClr val="accent1"><a:lumMod val="60000"/><a:lumOff val="40000"/></a:schemeClr></a:solidFill></a:rPr><a:t>theme</a:t></a:r><a:r><a:rPr lang="en-US"/><a:t> plain</a:t></a:r><a:endParaRPr lang="en-US"/></a:p></p:txBody>"#
    );
    let notes =
        json!({"target": "256/notes", "paragraphs": [{"runs": [{"text": "Say ", "color": "tx2"}, {"text": "it"}]}]});
    assert_eq!(
        spec_written(notes),
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"><a:solidFill><a:schemeClr val="tx2"/></a:solidFill></a:rPr><a:t>Say </a:t></a:r><a:r><a:rPr lang="en-US"/><a:t>it</a:t></a:r><a:endParaRPr lang="en-US"/></a:p></p:txBody>"#
    );
}

/// 0.1.27's writes of the same items (recorded from the reference by
/// ph4-t2/spec-ref/spec_ref.py), but for a line break: it takes its run's format, which 0.1 left out.
#[test]
fn a_text_spec_is_written_as_0_1_writes_it() {
    let spec = json!({"target": "256.2", "paragraphs": [
        {"runs": [{"text": "Plan ", "bold": true}, {"text": "B\u{b}now", "italic": true, "size": 20}],
         "align": "center", "bullet": "bullet", "level": 1},
        {"runs": [{"text": "Next"}], "bullet": "number", "space_before": 6, "line_spacing": 1.2}],
        "frame": {"insets": {"left": 2, "top": 2, "right": 2, "bottom": 2}, "anchor": "middle", "wrap": false,
                  "autofit": "normal"}});
    assert_eq!(
        spec_written(spec),
        concat!(
            r#"<p:txBody><a:bodyPr lIns="25400" tIns="25400" rIns="25400" bIns="25400" anchor="ctr" wrap="none"><a:normAutofit/></a:bodyPr><a:lstStyle/>"#,
            r#"<a:p><a:pPr algn="ctr" lvl="1" marL="285750" indent="-285750"><a:buChar char="•"/></a:pPr><a:r><a:rPr lang="en-US" b="1"/><a:t>Plan </a:t></a:r><a:r><a:rPr lang="en-US" i="1" sz="2000"/><a:t>B</a:t></a:r><a:br><a:rPr lang="en-US" i="1" sz="2000"/></a:br><a:r><a:rPr lang="en-US" i="1" sz="2000"/><a:t>now</a:t></a:r><a:endParaRPr lang="en-US"/></a:p>"#,
            r#"<a:p><a:pPr><a:lnSpc><a:spcPct val="120000"/></a:lnSpc><a:spcBef><a:spcPts val="600"/></a:spcBef><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:rPr lang="en-US"/><a:t>Next</a:t></a:r><a:endParaRPr lang="en-US"/></a:p></p:txBody>"#
        )
    );
    assert_eq!(
        spec_written(json!({"target": "256.2", "paragraphs": []})),
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody>"#
    );
    assert_eq!(
        spec_written(
            json!({"target": "257.3", "paragraphs": [{"runs": [], "bullet": "bullet"}, {"runs": [{"text": "b"}], "bullet": "bullet"}]})
        ),
        concat!(
            r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:buChar char="•"/></a:pPr><a:endParaRPr lang="en-US"/></a:p>"#,
            r#"<a:p><a:pPr><a:buChar char="•"/></a:pPr><a:r><a:rPr lang="en-US"/><a:t>b</a:t></a:r><a:endParaRPr lang="en-US"/></a:p></p:txBody>"#
        )
    );
    assert_eq!(
        spec_written(json!({"target": "256.2", "text": "Hello", "frame": {"anchor": "bottom"}})),
        r#"<p:txBody><a:bodyPr anchor="b"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Hello</a:t></a:r><a:endParaRPr lang="en-US"/></a:p></p:txBody>"#
    );
    assert_eq!(
        spec_written(
            json!({"target": "256/notes", "paragraphs": [{"runs": [{"text": "Say ", "bold": true}, {"text": "it"}]}]})
        ),
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" b="1"/><a:t>Say </a:t></a:r><a:r><a:rPr lang="en-US"/><a:t>it</a:t></a:r><a:endParaRPr lang="en-US"/></a:p></p:txBody>"#
    );
}

/// `package` after a call of one `item` with `styles`, and what it answers.
fn written_on(package: &Package, styles: Value, item: Value) -> (Value, Package) {
    let deck = Deck::read(package.clone()).unwrap();
    let (args, _) = SetText::accept(json!({"doc": "d1", "styles": styles, "items": [item]}), Some("pptx")).unwrap();
    let arguments = Map::new();
    let call = call(&deck, &arguments);
    let made = super::item(&call, (&args.items[0], args.styles.as_ref()), 0, &mut Vec::new()).unwrap();
    let (out, writes) = run_on(package, std::slice::from_ref(&made));
    let put = |p: Package, (name, tree): (String, ooxml_xml::Tree)| p.with_bytes(&name, Arc::from(tree.write()));
    (out, writes.trees().into_iter().fold(package.clone(), put))
}

#[test]
fn what_the_old_text_does_not_settle_is_a_warning_and_a_break_is_no_taller_than_its_text() {
    let package = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
    let written = |package: &Package, item: Value| written_on(package, Value::Null, item);
    let line = |text: &str| json!([{"runs": [{"text": text, "size": 12}]}]);
    let label = json!([{"runs": [{"text": "Open points:", "bold": true}, {"text": " two keys"}]}]);
    let (out, labelled) = written(&package, json!({"target": "257.3", "paragraphs": label}));
    assert_eq!(out["warnings"], json!([]));
    let (out, _) = written(
        &labelled,
        json!({"target": "257.3", "text": "Next steps: order the lamps"}),
    );
    assert_eq!(out["warnings"], json!([]));
    let (out, _) = written(&labelled, json!({"target": "257.3", "text": "Everything is ready"}));
    let told = "257.3: nothing is bold now ('Open points:' was); send paragraphs to set it";
    assert_eq!(out["warnings"], json!([told]));
    let height = |item: Value| written(&package, item).0["fits"]["257.3"]["needed"].clone();
    let broken = height(json!({"target": "257.3", "paragraphs": line("one\u{b}two\u{b}three")}));
    let apart = [line("one"), line("two"), line("three")].map(|p| p[0].clone());
    let zero = |mut p: Value| {
        p["space_before"] = json!(0);
        p
    };
    assert_eq!(
        broken,
        height(json!({"target": "257.3", "paragraphs": apart.map(zero)}))
    );
}

/// The body of 257.3 on plan.pptx after each of `calls` (`styles`, `paragraphs`), one on the other.
fn body_after(calls: &[(Value, Value)]) -> String {
    let mut package = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
    for (styles, paragraphs) in calls {
        let item = json!({"target": "257.3", "paragraphs": paragraphs});
        package = written_on(&package, styles.clone(), item).1;
    }
    let deck = Deck::read(package).unwrap();
    let found = resolve(&deck, "257.3", "items[0]").unwrap();
    let shape = found.element(&deck).unwrap();
    let body = child(&shape, "txBody").unwrap();
    body.child_elements()
        .filter(|p| local(p) == "p")
        .map(|p| {
            let looks = p.child_elements().map(|e| {
                let look = if local(e) == "endParaRPr" {
                    Some(&**e)
                } else {
                    child(e, "rPr")
                };
                let of = |name| look.and_then(|l| attr(l, name)).unwrap_or("-");
                let text = child(e, "t").map(|t| t.text_content());
                format!(
                    "{}[{} b={} sz={}]",
                    local(e),
                    text.unwrap_or_default(),
                    of("b"),
                    of("sz")
                )
            });
            looks.collect::<Vec<_>>().join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_named_format_counts_as_stated_for_the_runs_that_say_nothing() {
    let old = || {
        (
            Value::Null,
            json!([{"runs": [{"text": "Two keys", "bold": true, "size": 14}]}]),
        )
    };
    let head = json!({"head": {"bold": true}});
    let runs = |first: Value| json!([{"runs": [first, {"text": " one lock"}]}]);
    let named = body_after(&[old(), (head, runs(json!({"style": "head", "text": "Three keys"})))]);
    let plain = body_after(&[old(), (Value::Null, runs(json!({"text": "Three keys", "bold": true})))]);
    assert_eq!(named, plain);
    assert!(
        named.contains("r[Three keys b=1 sz=1400] r[ one lock b=- sz=1400]"),
        "{named}"
    );
    // where nothing states it, all of it stays bold
    let silent = body_after(&[old(), (Value::Null, runs(json!({"text": "Three keys"})))]);
    assert!(silent.contains("one lock b=1 sz=1400]"), "{silent}");
}

#[test]
fn a_paragraph_repeat_leaves_empty_keeps_its_line_and_its_size() {
    let note = json!({"note": {"size": 10.5}});
    let paragraphs = json!([
        {"style": "note", "runs": [{"symbol": "Wingdings F06E", "repeat": 0}]},
        {"style": "note", "runs": [{"symbol": "Wingdings F06E", "repeat": 3}]},
        {"style": "note"}
    ]);
    let body = body_after(&[(note, paragraphs)]);
    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(lines.len(), 3, "{body}");
    for empty in [lines[0], lines[2]] {
        assert!(
            empty.contains("endParaRPr[ b=- sz=1050]") && !empty.contains("r[\u{f06e}"),
            "{body}"
        );
    }
    assert!(lines[1].contains("r[\u{f06e}\u{f06e}\u{f06e} b=- sz=1050]"), "{body}");
}

/// Until round 84 the paragraph after a line feed took the format of the one before.
#[test]
fn a_line_feed_in_a_run_starts_a_paragraph_and_the_next_ones_keep_their_format() {
    let body = body_after(&[(
        Value::Null,
        json!([{"runs": [{"text": "one\ntwo", "bold": true}, {"text": " and"}]}, {"text": "three\nfour", "size": 9}, {"text": "five"}]),
    )]);
    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(lines.len(), 5, "{body}");
    for (line, look) in lines.iter().zip([
        "r[one b=1 sz=-]",
        "r[two b=1 sz=-] r[ and b=- sz=-]",
        "r[three b=- sz=900]",
        "r[four b=- sz=900]",
        "r[five b=- sz=-]",
    ]) {
        assert!(line.contains(look), "{look}: {body}");
    }
}

#[test]
fn a_value_in_a_paragraphs_text_or_a_repeated_run_is_found_in_what_is_written() {
    let arguments = json!({"doc": "d1", "items": [{"target": "257.3", "paragraphs": [
        {"runs": [{"text": "ab", "repeat": 3}, {"text": "42"}]}, {"text": "42 vans"}]}]});
    let (args, _) = SetText::accept(arguments, Some("pptx")).unwrap();
    let given = args.items[0].paragraphs.as_deref();
    let (_, read) = one_text(None, repo_office(), (given, None), "items[0]", &mut Vec::new()).unwrap();
    let fact = |field: &str| {
        Written::list_from_json(&json!([
        {"field": field, "start": 0, "end": 2, "text": "42", "record": {}, "brief": {}}]))
        .unwrap()
        .remove(0)
    };
    let written = [
        fact("items[0].paragraphs[0].runs[1].text"),
        fact("items[0].paragraphs[1].text"),
    ];
    let places: Vec<usize> = placed(&written, "items[0]", read.as_deref())
        .iter()
        .map(|(at, _)| *at)
        .collect();
    // "ababab42", a paragraph's end, "42 vans"
    assert_eq!(places, [6, 9]);
}

/// An item that states the text that is there writes nothing, not even the shape's id; one that
/// states another format of it does.
#[test]
fn an_item_that_states_what_is_there_writes_nothing() {
    let (deck, _) = table_deck();
    let found = resolve(&deck, "257.c8060F849-39B1-F422-EA22-77B9CEA0B107", "items[0]").unwrap();
    let frame = found.element(&deck).unwrap();
    let body = holder::cell_text_body(cells::table_of(&frame).unwrap(), (1, 0)).unwrap();
    let said = as_written::Said::read(
        ooxml_drawingml::text_edit::stated(&body),
        &ooxml_opc::Relationships::default(),
    );
    let mut given: Vec<Paragraph> = said.lines.iter().map(as_written::Line::given).collect();
    let mut written = || {
        let (deck, package) = table_deck();
        let item = Item {
            cell: Some((1, 0)),
            shape: "257.c8060F849-39B1-F422-EA22-77B9CEA0B107".into(),
            spec: Spec::of(Some(&given), None).unwrap(),
            ..made(
                "257.c8060F849-39B1-F422-EA22-77B9CEA0B107/cell1,0",
                &facts::body_text(Some(&body)),
            )
        };
        given[0].align = Some(crate::args::Align::Right);
        let edit = SetTextEdit {
            items: std::slice::from_ref(&item),
            fits: false,
            measuring: crate::checks::Measuring::at(ooxml_slides_layout::fields::Clock::from_unix(0), repo_office()),
            language: "en-US",
            judged: Mutex::default(),
        };
        let mut working = Working::new(deck, SeenIds::opened(package), repo_office_tables());
        edit.prepare(&mut working).unwrap();
        working.finish(edit.measuring).unwrap().trees().len()
    };
    assert_eq!((written(), written()), (0, 1));
}
