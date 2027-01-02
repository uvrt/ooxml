#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_slides_layout::fields::Clock;
use serde_json::json;
use std::sync::Arc;

/// pptx2svg's frozen sample: six slides on one master's layouts.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

fn deck() -> Deck {
    Deck::read(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()).unwrap()
}

#[test]
fn an_address_names_its_slide_or_its_layout_or_master() {
    for (address, slide) in [
        ("s:256", Some(256)),
        ("256.5", Some(256)),
        ("256/notes", Some(256)),
        ("257.3#5", Some(257)),
        ("L2.5", None),
        ("$x", None),
    ] {
        assert_eq!(slide_id_of(address), slide, "{address}");
    }
    for (address, key) in [
        ("L2", Some("L2")),
        ("L2.5", Some("L2")),
        ("M0.7/p0", Some("M0")),
        ("256.2", None),
        ("Lx.2", None),
    ] {
        assert_eq!(template_key_of(address), key, "{address}");
    }
}

#[test]
fn the_checks_measure_the_slides_touched_and_say_the_validation_delta() {
    let deck = deck();
    let checks = deck_checks(
        &deck,
        &["256.2".into()],
        Measuring::at(Clock::from_unix(0), repo_office()),
        &crate::TextMinimums::new(),
        (&Validation::default(), &[]),
    );
    assert_eq!(checks["slides"], json!(["s:256"]));
    assert_eq!(checks["overflows"], json!([]));
    assert_eq!(checks["off_slide"], json!([]));
    assert_eq!(checks["collisions"], json!([]));
    assert_eq!(checks["validate"], json!({"new": [], "fixed": [], "baseline": 0}));
    assert!(!checks.contains_key("affects"));
    // nothing touched: no slide measured, the keys still there
    let none = deck_checks(
        &deck,
        &[],
        Measuring::at(Clock::from_unix(0), repo_office()),
        &crate::TextMinimums::new(),
        (&Validation::default(), &[]),
    );
    assert_eq!(none["slides"], json!([]));
    assert_eq!(none["overflows"], json!([]));
}

#[test]
fn a_layout_touched_affects_the_slides_built_on_it() {
    let deck = deck();
    let checks = deck_checks(
        &deck,
        &["L1.2".into()],
        Measuring::at(Clock::from_unix(0), repo_office()),
        &crate::TextMinimums::new(),
        (&Validation::default(), &[]),
    );
    let on: Vec<String> = deck
        .slides()
        .iter()
        .filter(|s| s.layout.as_deref() == Some("ppt/slideLayouts/slideLayout1.xml"))
        .map(|s| format!("s:{}", s.id))
        .collect();
    assert!(!on.is_empty());
    assert_eq!(checks["affects"], json!({"L1": on}));
    assert_eq!(checks["slides"], json!(on));
}

#[test]
fn a_fit_states_the_allowance_where_it_matters() {
    let fit = FitFacts {
        needed: 254_000,
        available: 127_000,
        overflow: 127_000,
        slack: 2_540,
        lines: vec![2, 0],
        margin_to_wrap: Some(1_270),
        margin_to_break: Some(1_270),
        broken: Vec::new(),
        autofit: Autofit::Normal,
        room: None,
    };
    assert_eq!(
        fit_json(&fit),
        json!({"fits": false, "needed": 20.0, "available": 10.0, "lines": [2, 0], "overflow": 10.0,
               "near_wrap": 0.1, "autofit": "normal"})
    );
    let within = FitFacts {
        needed: 128_270,
        overflow: 1_270,
        margin_to_break: None,
        autofit: Autofit::None,
        ..fit
    };
    assert_eq!(
        fit_json(&within),
        json!({"fits": true, "needed": 10.1, "available": 10.0, "lines": [2, 0],
               "within_allowance": 0.1, "allowance": 0.2})
    );
}

#[test]
fn the_checks_list_small_text_and_size_overrides_with_where_the_size_comes_from() {
    let deck = deck();
    let minimums: crate::TextMinimums = [("body".to_owned(), 40.0)].into_iter().collect();
    let checks = deck_checks(
        &deck,
        &["256.2".into()],
        Measuring::at(Clock::from_unix(0), repo_office()),
        &minimums,
        (&Validation::default(), &[]),
    );
    // the title's paragraph sets 28 pt where the master's titleStyle gives 44; the subtitle
    // takes the master's bodyStyle (the sample's master has no name)
    assert_eq!(
        checks["small_text"],
        json!([
            {"shape": "256.2", "size": 28.0, "from": "the paragraph"},
            {"shape": "256.3", "size": 32.0, "from": "the master's bodyStyle"},
        ])
    );
    assert!(checks["small_text_note"].as_str().unwrap().contains("(body 40 pt)"));
    assert_eq!(
        checks["overrides"],
        json!([{"shape": "256.2", "overrides": "size", "set": 28, "layout": 44, "fix": {"target": "256.2", "size": 0}}])
    );
    // no minimum: no small text; the overrides are a fact either way
    let none = deck_checks(
        &deck,
        &["256.2".into()],
        Measuring::at(Clock::from_unix(0), repo_office()),
        &crate::TextMinimums::new(),
        (&Validation::default(), &[]),
    );
    assert!(none.get("small_text").is_none());
    assert!(none.get("overrides").is_some());
    assert!(none.get("layout").is_none());
}

/// The checks of every slide of a frozen pptx2svg deck with `minimums`: the small text and
/// chart title facts.
fn facts_of(deck: &[u8], minimums: &Value) -> Map<String, Value> {
    let deck = Deck::read(Package::open(Arc::from(deck), &Limits::default()).unwrap()).unwrap();
    let touched: Vec<String> = deck.slides().iter().map(|s| format!("s:{}", s.id)).collect();
    let minimums = crate::minimum::text_minimums(minimums).unwrap();
    let checks = deck_checks(
        &deck,
        &touched,
        Measuring::at(Clock::from_unix(0), repo_office()),
        &minimums,
        (&Validation::default(), &[]),
    );
    checks
        .into_iter()
        .filter(|(k, _)| {
            [
                "small_text",
                "small_text_note",
                "chart_title_font",
                "row_slack",
                "overrides",
            ]
            .contains(&k.as_str())
        })
        .collect()
}

#[test]
fn a_table_is_one_small_text_entry_as_0_1_lists_it() {
    // recorded from pptx-agent 0.1.27 (ph4-t2/scripts/ref_checks.py)
    let expected: Map<String, Value> = serde_json::from_str(include_str!("table-test-0.1.json")).unwrap();
    let found = facts_of(
        include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/table test.pptx"),
        &json!({"body": 30, "table": 30}),
    );
    assert_eq!(Value::Object(found), Value::Object(expected));
}

#[test]
fn a_chart_s_text_is_listed_per_part_as_0_1_lists_it() {
    // recorded from pptx-agent 0.1.27 (ph4-t2/scripts/ref_checks.py)
    let expected: Map<String, Value> = serde_json::from_str(include_str!("chart-gallery-0.1.json")).unwrap();
    let found = facts_of(
        include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/chart-gallery.pptx"),
        &json!({"body": 8, "table": 10, "chart": 30}),
    );
    assert_eq!(Value::Object(found), Value::Object(expected));
}

#[test]
fn a_changing_call_lists_the_typed_faces_of_the_shapes_it_touched() {
    let shape = |id: u32| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="{y}"/><a:ext cx="3657600" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"><a:latin typeface="Verdana"/></a:rPr><a:t>Typed</a:t></a:r></a:p></p:txBody></p:sp>"#,
            y = 914_400 * id
        )
    };
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}{}</p:spTree></p:cSld></p:sld>"#,
        shape(2),
        shape(3)
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    let deck = Deck::read(package).unwrap();
    let checks_of = |touched: &[String]| {
        deck_checks(
            &deck,
            touched,
            Measuring::at(Clock::from_unix(0), repo_office()),
            &crate::TextMinimums::new(),
            (&Validation::default(), &[]),
        )
    };
    // a paragraph's address names its shape; the other typed shape is not repeated
    let checks = checks_of(&["256.3/p0".into()]);
    assert_eq!(
        checks["non_theme_fonts"],
        json!([{"at": "256.3", "face": "Verdana", "source": "run", "replaces": "+mn-lt Calibri",
                "fix": {"target": "256.3", "font": "theme"}}])
    );
    assert!(checks["non_theme_fonts_note"].is_string());
    // a slide touched as a whole, no shape: no typed faces said
    let slide = checks_of(&["s:256".into()]);
    assert!(!slide.contains_key("non_theme_fonts"), "{slide:?}");
}

#[test]
fn symbols_typed_as_latin_text_are_listed_with_their_symbol_font_fix() {
    // 256.2: all its text Wingdings as its latin face; 256.3: a word, then a Wingdings run;
    // 256.4: Wingdings with a:sym (Insert Symbol's form), not listed
    let shape = |id: u32, runs: &str| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="{y}"/><a:ext cx="3657600" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p>{runs}</a:p></p:txBody></p:sp>"#,
            y = 914_400 * id
        )
    };
    let wingdings = |text: &str| {
        format!(r#"<a:r><a:rPr lang="en-US"><a:latin typeface="Wingdings"/></a:rPr><a:t>{text}</a:t></a:r>"#)
    };
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}{}{}</p:spTree></p:cSld></p:sld>"#,
        shape(2, &wingdings("J \u{f0fc}J")),
        shape(
            3,
            &format!(
                r#"<a:r><a:rPr lang="en-US"/><a:t>Status </a:t></a:r><a:br/>{}"#,
                wingdings("\u{fc}")
            )
        ),
        shape(
            4,
            r#"<a:r><a:rPr lang="en-US"><a:latin typeface="Wingdings"/><a:sym typeface="Wingdings" charset="2"/></a:rPr><a:t>&#xF0FC;</a:t></a:r>"#
        ),
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    let deck = Deck::read(package).unwrap();
    let whole = json!({"at": "256.2", "face": "Wingdings", "text": "J\u{f0fc}", "as": "\u{263a}\u{2713}",
                       "fix": [{"target": "256.2", "symbol_font": "Wingdings"}]});
    let run = json!({"at": "256.3", "face": "Wingdings", "text": "\u{fc}", "as": "\u{2713}",
                     "fix": [{"target": "256.3/p0/r1", "symbol_font": "Wingdings"}]});
    // check: every shape of the slide
    let checked = facts(
        &deck,
        &[256],
        Measuring::at(Clock::from_unix(0), repo_office()),
        &crate::TextMinimums::new(),
        Wanted::CHECKS,
    );
    assert_eq!(checked["latin_symbols"], json!([whole, run]));
    assert!(checked["latin_symbols_note"].is_string());
    // a changing call: the shapes it touched only
    let changed = deck_checks(
        &deck,
        &["256.3/p0".into()],
        Measuring::at(Clock::from_unix(0), repo_office()),
        &crate::TextMinimums::new(),
        (&Validation::default(), &[]),
    );
    assert_eq!(changed["latin_symbols"], json!([run]));
    let slide = deck_checks(
        &deck,
        &["s:256".into()],
        Measuring::at(Clock::from_unix(0), repo_office()),
        &crate::TextMinimums::new(),
        (&Validation::default(), &[]),
    );
    assert!(!slide.contains_key("latin_symbols"), "{slide:?}");
}

/// A text box `id` 80 points wide without insets (or a table of two such columns), its text broken
/// where `text` holds a word wider than that.
fn narrow(id: u32, text: &str) -> String {
    let run = |text: &str| format!(r#"<a:p><a:r><a:rPr lang="en-US" sz="2000"/><a:t>{text}</a:t></a:r></a:p>"#);
    let off = format!(r#"<a:off x="{}" y="914400"/>"#, 1_300_000 * u64::from(id));
    if let Some((left, right)) = text.split_once('|') {
        let cell = |text: &str| {
            format!(
                "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{}</a:txBody><a:tcPr/></a:tc>",
                run(text)
            )
        };
        return format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="T"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm>{off}<a:ext cx="2032000" cy="800000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="1016000"/><a:gridCol w="1016000"/></a:tblGrid><a:tr h="800000">{}{}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
            cell(left),
            cell(right)
        );
    }
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="B"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>{off}<a:ext cx="1016000" cy="3000000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{}</p:txBody></p:sp>"#,
        run(text)
    )
}

#[test]
fn a_word_cut_in_two_is_told_of_its_shape_or_cell_on_a_check_and_of_what_a_call_wrote() {
    let shapes = [
        narrow(2, "Our stakeholder map"),
        narrow(3, "Incomprehensibilities"),
        narrow(4, "Responsibilities|Our stakeholders"),
        narrow(5, "Short"),
    ];
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:spTree></p:cSld></p:sld>"#,
        shapes.concat()
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    let deck = Deck::read(package).unwrap();
    let measuring = Measuring::at(Clock::from_unix(0), repo_office());
    let minimums = crate::TextMinimums::new();
    let told = |checks: &Map<String, Value>| -> Vec<(String, String)> {
        let listed = checks.get("broken_word").and_then(Value::as_array);
        let text = |v: &Value| v.as_str().unwrap().to_owned();
        let entries = listed.into_iter().flatten();
        entries.map(|e| (text(&e["shape"]), text(&e["word"]))).collect()
    };
    let pair = |at: &str, word: &str| (at.to_owned(), word.to_owned());
    let checked = facts(&deck, &[256], measuring, &minimums, Wanted::CHECKS);
    let all = [
        pair("256.2", "stakeholder"),
        pair("256.3", "Incomprehensibilities"),
        pair("256.4/cell0,0", "Responsibilities"),
        pair("256.4/cell0,1", "stakeholders"),
    ];
    assert_eq!(told(&checked), all);
    assert!(checked["broken_word"][0]["over"].as_f64().unwrap() > 0.0);
    assert!(checked["broken_word_note"].is_string() && !checked.contains_key("broken_word_total"));
    let wrote = |wrote: &[&str]| {
        let wrote: Vec<String> = wrote.iter().map(|w| (*w).to_owned()).collect();
        let checked = (&Validation::default(), &[][..]);
        let touched = ["s:256".to_owned()];
        told(&deck_checks_of(
            &deck,
            (&touched, &wrote),
            measuring,
            Minimums {
                text: &minimums,
                contrast: None,
                before: None,
                told: &[],
            },
            checked,
        ))
    };
    // the slide touched, none of its shapes written; one with nothing cut; one by a paragraph's address
    assert_eq!(wrote(&[]), []);
    assert_eq!(wrote(&["256.5", "L2.3"]), []);
    assert_eq!(wrote(&["256.3/p0"]), all[1..2]);
    // a table, and one of its cells; a slide made
    assert_eq!(wrote(&["256.4"]), all[2..]);
    assert_eq!(wrote(&["256.4", "256.4/cell0,1"]), all[3..]);
    assert_eq!(wrote(&["s:256"]), all);
}

#[test]
fn many_broken_words_are_counted_and_a_long_one_shortened() {
    let long = "x".repeat(200);
    let shapes: String = (2..16).map(|id| narrow(id, &long)).collect();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    let deck = Deck::read(package).unwrap();
    let measuring = Measuring::at(Clock::from_unix(0), repo_office());
    let found = facts(&deck, &[256], measuring, &crate::TextMinimums::new(), Wanted::CHECKS);
    let listed = found["broken_word"].as_array().unwrap();
    assert_eq!((listed.len(), &found["broken_word_total"]), (12, &json!(14)));
    assert_eq!(listed[0]["word"], format!("{}\u{2026}", "x".repeat(60)));
    // a shape's own list says how many more
    let word = |k: i64| Broken {
        word: format!("word{k}"),
        over: 12_700 * k,
    };
    let own = broken_json(&(1..=14).map(word).collect::<Vec<_>>());
    assert_eq!((own.as_array().unwrap().len(), &own[12]), (13, &json!({"more": 2})));
}

/// The sample with a slide number on its first `slides` slides, 7 pt by hand on the last of
/// them, and a slide number at 6 pt in a text box of the first slide's layout.
fn numbered(slides: usize, body: &str) -> Deck {
    let mut package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let mut insert = |part: &str, shape: &str| {
        let xml = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        let xml = xml.replace("</p:spTree>", &format!("{shape}</p:spTree>"));
        package = package.with_bytes(part, Arc::from(xml.into_bytes()));
    };
    let field = |size: &str| {
        format!(
            r#"<p:spPr/><p:txBody>{body}<a:lstStyle/><a:p><a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="slidenum"><a:rPr lang="en-GB"{size}/><a:t>1</a:t></a:fld></a:p></p:txBody></p:sp>"#
        )
    };
    for n in 1..=slides {
        let size = if n == slides { r#" sz="700""# } else { "" };
        insert(
            &format!("ppt/slides/slide{n}.xml"),
            &format!(
                r#"<p:sp><p:nvSpPr><p:cNvPr id="90" name="No"/><p:cNvSpPr/><p:nvPr><p:ph type="sldNum" sz="quarter" idx="12"/></p:nvPr></p:nvSpPr>{}"#,
                field(size)
            ),
        );
    }
    insert(
        "ppt/slideLayouts/slideLayout1.xml",
        &format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="91" name="Own"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>{}"#,
            field(r#" sz="600""#)
        ),
    );
    Deck::read(package).unwrap()
}

#[test]
fn small_slide_numbers_of_the_template_are_one_line_and_no_slide_s_fault() {
    let deck = numbered(3, "<a:bodyPr/>");
    let minimums: crate::TextMinimums = [("body".to_owned(), 15.0)].into_iter().collect();
    let measuring = Measuring::at(Clock::from_unix(0), repo_office());
    let small = |found: &Map<String, Value>| -> Vec<String> {
        let listed = found.get("small_text").and_then(Value::as_array);
        let shapes = listed.into_iter().flatten().filter_map(|entry| entry["shape"].as_str());
        shapes
            .filter(|shape| shape.ends_with(".90"))
            .map(str::to_owned)
            .collect()
    };
    let (first, last) = (deck.slides()[0].id, deck.slides()[2].id);
    let ids: Vec<u32> = deck.slides().iter().map(|slide| slide.id).collect();

    let checked = facts(&deck, &ids, measuring, &minimums, Wanted::CHECKS);
    // (the size set on the slide is its own)
    assert_eq!(small(&checked), [format!("{last}.90")]);
    let lines = checked[TEMPLATE_SMALL_TEXT].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(
        (&lines[0]["type"], &lines[0]["slides"]),
        (&json!("sldNum"), &json!([1, 2]))
    );
    assert!(lines[0]["from"].as_str().unwrap().contains("master"), "{lines:?}");

    let changed = |touched: String| {
        let checked = (&Validation::default(), &[] as &[Value]);
        deck_checks(&deck, &[touched], measuring, &minimums, checked)
    };
    let slide = changed(format!("{first}.2"));
    assert_eq!((small(&slide), slide.get(TEMPLATE_SMALL_TEXT)), (Vec::new(), None));
    // whoever makes the template is told, its text box with a number too
    let layout = changed("L1.91".to_owned());
    let lines = layout[TEMPLATE_SMALL_TEXT].as_array().unwrap();
    assert!(
        lines
            .iter()
            .any(|line| line["size"] == 6.0 && line["from"].as_str().unwrap().ends_with("text box")),
        "{lines:?}"
    );
}

#[test]
fn a_slide_number_its_slide_shrinks_to_fit_is_the_slides() {
    let shrunk = r#"<a:bodyPr><a:normAutofit fontScale="50000"/></a:bodyPr>"#;
    let deck = numbered(2, shrunk);
    let minimums: crate::TextMinimums = [("body".to_owned(), 15.0)].into_iter().collect();
    let first = deck.slides()[0].id;
    let measuring = Measuring::at(Clock::from_unix(0), repo_office());
    let checked = facts(&deck, &[first], measuring, &minimums, Wanted::CHECKS);
    let listed = checked["small_text"].as_array().unwrap();
    assert!(
        listed.iter().any(|entry| entry["shape"] == format!("{first}.90")),
        "{listed:?}"
    );
    assert_eq!(checked.get(TEMPLATE_SMALL_TEXT), None);
}
