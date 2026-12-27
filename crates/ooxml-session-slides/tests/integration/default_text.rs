//! A deck's default text (production round 80, request 10; decision default-text-2026-12-27):
//! `ppt_set_theme`'s `default_text` in every master's theme, once in a theme two share; new
//! text boxes and shapes take it on every run, however their text comes, unless they say
//! otherwise; nothing already there is drawn otherwise, here or in a deck it is copied to;
//! `describe` and `check` know it; one undo takes it back.

use crate::common::{call, new_deck, session, DECK};
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_session::{DocId, DocKind, Session};
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts};
use serde_json::{json, Value};
use std::sync::Arc;

/// Three slides, two masters, each with a theme of its own; the third slide on the second.
const TWO_MASTERS: &[u8] =
    include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");
const THEMES: [&str; 2] = ["ppt/theme/theme1.xml", "ppt/theme/theme2.xml"];

fn ok(s: &Session, tool: &str, arguments: Value) -> Value {
    let reply = call(s, tool, arguments);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

fn open(s: &Session, bytes: &[u8]) -> String {
    s.open(Arc::from(bytes), DocKind::Pptx, "deck.pptx")
        .unwrap()
        .to_string()
}

fn package(s: &Session, doc: &str) -> Package {
    let id = DocId::parse(doc).unwrap();
    Package::open(Arc::from(s.save(&id).unwrap()), &Limits::default()).unwrap()
}

fn part(package: &Package, name: &str) -> String {
    String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap()
}

/// Every slide of `package` drawn.
fn drawn(package: &Package) -> Vec<String> {
    let deck = Deck::read(package.clone()).unwrap();
    let fonts = SlideFonts::of_deck(&deck, repo_office());
    let options = RenderOptions::at(Clock::from_unix(0));
    deck.slides()
        .iter()
        .map(|slide| render_slide(&deck, slide, &fonts, &options).unwrap().unwrap().svg)
        .collect()
}

/// The shape `address` as its slide's part has it.
fn shape(s: &Session, doc: &str, address: &str) -> String {
    let package = package(s, doc);
    let (slide, local) = address.split_once('.').unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let entry = deck.slides().iter().find(|e| e.id.to_string() == slide).unwrap();
    let xml = part(&package, &entry.part);
    let at = xml.find(&format!(r#"<p:cNvPr id="{local}""#)).unwrap();
    let from = xml[..at].rfind("<p:sp>").unwrap();
    xml[from..from + xml[from..].find("</p:sp>").unwrap()].to_owned()
}

/// `item` added to `slide`: its address.
fn add(s: &Session, doc: &str, slide: &str, mut item: Value) -> String {
    item["box"] = json!({"x": 40, "y": 300, "w": 300, "h": 60});
    let reply = ok(s, "ppt_add_shape", json!({"doc": doc, "slide": slide, "items": [item]}));
    reply["created"][0].as_str().unwrap().to_owned()
}

/// Every `a:rPr` and `a:endParaRPr` of `xml` states `size` and `face` once.
#[track_caller]
fn every_run(xml: &str, runs: usize, size: &str, face: &str) {
    assert_eq!(xml.matches("<a:t>").count(), runs, "{xml}");
    let properties: Vec<&str> = xml
        .match_indices("<a:rPr")
        .chain(xml.match_indices("<a:endParaRPr"))
        .map(|(at, _)| {
            let ends = ["<a:t>", "</a:p>"].map(|end| xml[at..].find(end));
            let to = ends.into_iter().flatten().min().unwrap();
            &xml[at..at + to]
        })
        .collect();
    assert!(properties.len() >= runs, "{xml}");
    for one in properties {
        assert_eq!(one.matches(&format!(r#" sz="{size}""#)).count(), 1, "{one}");
        assert_eq!(one.matches(" sz=").count(), 1, "{one}");
        assert_eq!(
            one.matches(&format!(r#"<a:latin typeface="{face}""#)).count(),
            1,
            "{one}"
        );
        assert_eq!(one.matches("<a:latin").count(), 1, "{one}");
    }
}

#[test]
fn every_masters_theme_gets_it_and_no_slide_is_drawn_otherwise() {
    let s = session();
    let doc = open(&s, TWO_MASTERS);
    let before = package(&s, &doc);
    let given = json!({"doc": doc, "default_text": {"font": "theme", "size": 12}});
    let reply = ok(&s, "ppt_set_theme", given);
    let said = json!({"font": "theme", "size": 12, "masters": 2});
    assert_eq!(reply["data"]["default_text"], said);
    let after = package(&s, &doc);
    for name in THEMES {
        let theme = part(&after, name);
        assert_eq!(
            theme
                .matches(r#"<a:defRPr sz="1200"><a:latin typeface="+mn-lt"/>"#)
                .count(),
            2
        );
    }
    // the themes alone changed, and nothing on the slides is drawn otherwise
    for name in before.part_names() {
        if !THEMES.contains(&name.as_str()) {
            assert_eq!(before.read(&name).unwrap(), after.read(&name).unwrap(), "{name}");
        }
    }
    assert_eq!(drawn(&before), drawn(&after));
    // on a slide of either master
    let slides = ok(&s, "describe", json!({"doc": doc}))["data"]["slides"].clone();
    for slide in [0, 2] {
        let slide = slides[slide]["id"].as_str().unwrap();
        let made = add(&s, &doc, slide, json!({"preset": "textbox", "text": "New"}));
        every_run(&shape(&s, &doc, &made), 1, "1200", "+mn-lt");
        ok(&s, "undo", json!({"doc": doc}));
    }
    // one step back
    ok(&s, "undo", json!({"doc": doc}));
    let undone = package(&s, &doc);
    for name in THEMES {
        assert_eq!(part(&undone, name), part(&before, name));
    }
}

#[test]
fn a_theme_two_masters_share_is_written_once() {
    let rels = "ppt/slideMasters/_rels/slideMaster2.xml.rels";
    let two = Package::open(Arc::from(TWO_MASTERS), &Limits::default()).unwrap();
    let shared = part(&two, rels).replace("theme2.xml", "theme1.xml");
    let bytes = two
        .with_bytes(rels, Arc::from(shared.into_bytes()))
        .without(THEMES[1])
        .unwrap()
        .save()
        .unwrap();
    let s = session();
    let doc = open(&s, &bytes);
    let reply = ok(&s, "ppt_set_theme", json!({"doc": doc, "default_text": {"size": 10.5}}));
    assert_eq!(reply["data"]["default_text"], json!({"size": 10.5, "masters": 2}));
    let theme = part(&package(&s, &doc), THEMES[0]);
    assert_eq!(theme.matches(r#"sz="1050""#).count(), 2, "one text box's, one shape's");
    assert_eq!(theme.matches("<a:txDef>").count(), 1);
}

#[test]
fn every_run_of_a_new_shape_takes_it_however_its_text_comes() {
    let s = session();
    let doc = open(&s, DECK);
    ok(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "default_text": {"font": "Georgia", "size": 11}}),
    );
    let two = json!([
        {"runs": [{"text": "Plain "}, {"text": "bold", "bold": true}]},
        {"runs": [{"text": "Second"}]},
    ]);
    for preset in ["textbox", "rect", "roundRect"] {
        // plain text of two paragraphs, and a text spec's
        let plain = add(&s, &doc, "s:256", json!({"preset": preset, "text": "One\nTwo"}));
        every_run(&shape(&s, &doc, &plain), 2, "1100", "Georgia");
        let spec = add(&s, &doc, "s:256", json!({"preset": preset, "paragraphs": two}));
        every_run(&shape(&s, &doc, &spec), 3, "1100", "Georgia");
        // text put in an empty one later, as words, as a spec, and replaced
        for text in [json!({"text": "Later\nMore"}), json!({"paragraphs": two})] {
            let later = add(&s, &doc, "s:256", json!({"preset": preset}));
            let mut item = text.clone();
            item["target"] = json!(later);
            ok(&s, "ppt_set_text", json!({"doc": doc, "items": [item]}));
            let runs = if text.get("text").is_some() { 2 } else { 3 };
            every_run(&shape(&s, &doc, &later), runs, "1100", "Georgia");
        }
        let find = json!({"doc": doc, "find": "Two", "replace": "Three"});
        ok(&s, "replace_text", find);
        every_run(&shape(&s, &doc, &plain), 2, "1100", "Georgia");
    }
    let path =
        json!({"doc": doc, "slide": "s:256", "items": [{"path": "M 60 200 L 200 200 L 200 280 Z", "text": "Path"}]});
    let made = ok(&s, "ppt_add_shape", path)["created"][0].as_str().unwrap().to_owned();
    every_run(&shape(&s, &doc, &made), 1, "1100", "Georgia");
    // what PowerPoint inserts as a line has none there either (measured: an arc)
    let arc = json!({"preset": "other", "preset_name": "arc", "text": "Arc"});
    let made = shape(&s, &doc, &add(&s, &doc, "s:256", arc));
    assert!(!made.contains(" sz=") && !made.contains("<a:latin"), "{made}");
}

#[test]
fn what_a_call_states_wins_and_either_can_be_taken_away() {
    let s = session();
    let doc = open(&s, DECK);
    // (written once, the XML declaration is ours)
    let theme = |s: &Session| {
        let xml = part(&package(s, &doc), "ppt/theme/theme1.xml");
        xml[xml.find("<a:theme ").unwrap()..].to_owned()
    };
    let bare = theme(&s);
    ok(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "default_text": {"font": "Georgia", "size": 11}}),
    );
    let own = json!([{"runs": [{"text": "Own", "size": 20, "font": "Arial"}, {"text": " not"}]}]);
    let made = shape(
        &s,
        &doc,
        &add(&s, &doc, "s:256", json!({"preset": "rect", "paragraphs": own})),
    );
    assert_eq!(
        made.matches(r#"sz="2000"><a:latin typeface="Arial"/>"#).count(),
        1,
        "{made}"
    );
    assert_eq!(
        made.matches(r#"<a:latin typeface="Georgia"/></a:rPr><a:t> not"#)
            .count(),
        1,
        "{made}"
    );
    // one left out stays; "" is not given
    ok(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "default_text": {"font": "", "size": 9}}),
    );
    let theme_of = |s: &Session| ok(s, "describe", json!({"doc": doc}))["data"]["theme"].clone();
    assert_eq!(theme_of(&s)["default_text"], json!({"size": 9, "font": "Georgia"}));
    ok(&s, "ppt_set_theme", json!({"doc": doc, "default_text": {"size": 0}}));
    assert_eq!(theme_of(&s)["default_text"], json!({"font": "Georgia"}));
    let reply = ok(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "default_text": {"font": "none"}}),
    );
    assert_eq!(reply["data"]["default_text"], json!({"font": "none", "masters": 1}));
    // (its presentation names no face, and PowerPoint then draws a text box in Arial)
    let given = json!({"font": "Arial", "shapes": null, "from": "presentation"});
    assert_eq!(theme_of(&s)["default_text"], given);
    assert_eq!(theme(&s), bare);
    let plain = shape(
        &s,
        &doc,
        &add(&s, &doc, "s:256", json!({"preset": "rect", "text": "Plain"})),
    );
    assert!(!plain.contains(" sz=") && !plain.contains("<a:latin"), "{plain}");
    // nothing said, or a size too small: refused with a call that works
    for (given, said) in [
        (json!({"doc": doc}), "give colors, fonts or default_text"),
        (
            json!({"doc": doc, "default_text": {"font": ""}}),
            "give colors, fonts or default_text",
        ),
        (
            json!({"doc": doc, "default_text": {"size": 0.5}}),
            "size 0.5 is below 1 pt",
        ),
    ] {
        let refused = call(&s, "ppt_set_theme", given);
        assert_eq!(refused["ok"], json!(false));
        assert!(
            refused["error"]["message"].as_str().unwrap().contains(said),
            "{refused}"
        );
    }
}

#[test]
fn describe_says_where_shapes_and_other_masters_differ() {
    // the first theme: text boxes 12 pt and bold, no text setting for shapes; the second none
    let two = Package::open(Arc::from(TWO_MASTERS), &Limits::default()).unwrap();
    let stated = part(&two, THEMES[0]).replace(
        "</a:lnDef>",
        r#"</a:lnDef><a:txDef><a:spPr/><a:bodyPr/><a:lstStyle><a:defPPr><a:defRPr sz="1200" b="1"/></a:defPPr></a:lstStyle></a:txDef>"#,
    );
    let bytes = two
        .with_bytes(THEMES[0], Arc::from(stated.into_bytes()))
        .save()
        .unwrap();
    let s = session();
    let doc = open(&s, &bytes);
    let data = ok(&s, "describe", json!({"doc": doc}))["data"].clone();
    assert_eq!(data["theme"]["default_text"], json!({"size": 12, "shapes": null}));
    assert!(data["masters"][0].get("default_text").is_none());
    assert_eq!(data["masters"][1].get("default_text"), Some(&Value::Null));
    // a template's default is followed as ours is, in its size alone
    let slide = data["slides"][0]["id"].as_str().unwrap();
    let made = shape(
        &s,
        &doc,
        &add(&s, &doc, slide, json!({"preset": "textbox", "text": "A"})),
    );
    assert!(made.contains(r#" sz="1200""#) && !made.contains(r#" b="1""#), "{made}");
    let made = shape(&s, &doc, &add(&s, &doc, slide, json!({"preset": "rect", "text": "A"})));
    assert!(!made.contains(" sz="), "{made}");
}

/// A made-up company template: its theme names the regular face, its presentation's default
/// text style the light one, at 7 pt.
fn light_template() -> Vec<u8> {
    let two = Package::open(Arc::from(TWO_MASTERS), &Limits::default()).unwrap();
    let presentation = part(&two, "ppt/presentation.xml");
    let from = presentation.find("<p:defaultTextStyle>").unwrap();
    let to = presentation.find("</p:defaultTextStyle>").unwrap();
    let light = r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="700"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="Acme Light"/></a:defRPr></a:lvl1pPr>"#;
    let changed = [&presentation[..from], light, &presentation[to..]].concat();
    two.with_bytes("ppt/presentation.xml", Arc::from(changed.into_bytes()))
        .save()
        .unwrap()
}

#[test]
fn a_light_and_tiny_default_of_the_presentation_is_said_and_overcome() {
    let s = session();
    let doc = open(&s, &light_template());
    let describe = |s: &Session| ok(s, "describe", json!({"doc": doc}))["data"].clone();
    // what new text really gets: a shape's style names the theme's font, not its size
    let light = json!({"size": 7, "font": "Acme Light", "shapes": {"size": 7}, "from": "presentation"});
    let data = describe(&s);
    assert_eq!(data["theme"]["default_text"], light);
    assert!(data["masters"]
        .as_array()
        .unwrap()
        .iter()
        .all(|m| m.get("default_text").is_none()));
    let slide = data["slides"][0]["id"].as_str().unwrap();
    let text = json!({"preset": "textbox", "text": "Old words"});
    let old = add(&s, &doc, slide, text);
    let before = package(&s, &doc);

    let given = json!({"doc": doc, "default_text": {"font": "theme", "size": 12}});
    ok(&s, "ppt_set_theme", given);
    assert_eq!(describe(&s)["theme"]["default_text"], json!({"size": 12}));
    let after = package(&s, &doc);
    assert_eq!(
        part(&after, "ppt/presentation.xml"),
        part(&before, "ppt/presentation.xml")
    );
    assert_eq!(drawn(&before), drawn(&after), "the old box stays light and small");
    assert!(!shape(&s, &doc, &old).contains(" sz="));
    for preset in ["textbox", "rect"] {
        let new = add(&s, &doc, slide, json!({"preset": preset, "text": "New words"}));
        every_run(&shape(&s, &doc, &new), 1, "1200", "+mn-lt");
    }
    // one of the two: the presentation gives the other
    ok(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "default_text": {"font": "none"}}),
    );
    let sized = json!({"size": 12, "font": "Acme Light", "shapes": {"size": 12}});
    assert_eq!(describe(&s)["theme"]["default_text"], sized);
    // neither: as it was
    ok(&s, "ppt_set_theme", json!({"doc": doc, "default_text": {"size": 0}}));
    assert_eq!(describe(&s)["theme"]["default_text"], light);
}

/// `inner` drawn on `slide`: the reply's data, and the slide's part.
fn svg(s: &Session, doc: &str, slide: &str, inner: &str) -> (Value, String) {
    let markup = format!("<svg viewBox='0 0 960 540'>{inner}</svg>");
    let reply = ok(s, "ppt_add_svg", json!({"doc": doc, "slide": slide, "svg": markup}));
    let package = package(s, doc);
    let deck = Deck::read(package.clone()).unwrap();
    let entry = deck.slides().iter().find(|e| format!("s:{}", e.id) == slide).unwrap();
    (reply["data"].clone(), part(&package, &entry.part))
}

/// The run of `xml` that says `words`: its properties.
fn run_of<'x>(xml: &'x str, words: &str) -> &'x str {
    let to = xml
        .find(&format!("<a:t>{words}</a:t>"))
        .unwrap_or_else(|| panic!("{words}: {xml}"));
    &xml[xml[..to].rfind("<a:r>").unwrap()..to]
}

#[test]
fn svg_text_that_names_no_family_takes_the_default_font() {
    let s = session();
    let doc = open(&s, &light_template());
    let slide = ok(&s, "describe", json!({"doc": doc}))["data"]["slides"][0]["id"].clone();
    let slide = slide.as_str().unwrap();
    let inner = "<text x='40' y='60' font-size='20'>Bare</text><text x='40' y='100' font-size='20' \
        font-family='system-ui, sans-serif'>Generic</text><text x='40' y='140' font-size='20' font-family='Arial'>Named</text>\
        <text x='40' y='180' font-size='20' font-family='serif'>Serif</text>\
        <rect x='400' y='200' width='240' height='90' fill='#336699'/>\
        <text x='520' y='251' text-anchor='middle' font-size='18'>Inside</text>";
    // before: the presentation's light face shows through
    let (data, xml) = svg(&s, &doc, slide, inner);
    for words in ["Bare", "Generic", "Serif", "Inside"] {
        assert!(!run_of(&xml, words).contains("<a:latin"), "{words}");
    }
    assert_eq!(data["fonts"]["serif"], json!("the text boxes' own font"));
    ok(&s, "undo", json!({"doc": doc}));
    ok(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "default_text": {"font": "theme", "size": 12}}),
    );
    let (data, xml) = svg(&s, &doc, slide, inner);
    for (words, size) in [("Bare", 2000), ("Generic", 2000), ("Serif", 2000), ("Inside", 1800)] {
        let run = run_of(&xml, words);
        assert_eq!(run.matches(r#"<a:latin typeface="+mn-lt"/>"#).count(), 1, "{run}");
        assert!(run.contains(&format!(r#" sz="{size}""#)), "the SVG's size: {run}");
    }
    assert!(run_of(&xml, "Named").contains(r#"typeface="Arial""#));
    assert_eq!(data["fonts"]["serif"], json!("the deck's default font"));
    // the text in the middle of the rectangle went into it
    let at = xml.find("<a:t>Inside</a:t>").unwrap();
    let from = xml[..at].rfind("<p:sp>").unwrap();
    assert!(!xml[from..at].contains("txBox"), "{}", &xml[from..at]);
}

#[test]
fn svg_text_is_measured_in_the_default_font() {
    let s = session();
    let doc = open(&s, &light_template());
    let slide = ok(&s, "describe", json!({"doc": doc}))["data"]["slides"][0]["id"].clone();
    let slide = slide.as_str().unwrap();
    let drawing = |family: &str| {
        format!(
            "<rect x='30' y='30' width='500' height='300' fill='none' stroke='#000'/><text x='40' y='60' font-size='16' \
             {family} style='inline-size:260px'>In illinois little lilies fill till ill willing little hills will tilt \
             in the light of still little inlets</text><text x='40' y='300' font-size='16' {family}>Illicit little lines</text>"
        )
    };
    // boxes and lines of what is made, the ids left out
    let measured = |data: &Value| -> Vec<Value> {
        let rows = data["made"].as_array().unwrap();
        rows.iter().map(|row| json!([row[3], row[4], row.get(5)])).collect()
    };
    let draw = |family: &str| {
        let (data, _) = svg(&s, &doc, slide, &drawing(family));
        ok(&s, "undo", json!({"doc": doc}));
        (measured(&data), data["edges"].clone())
    };
    let inherited = draw("");
    let named = draw("font-family='Courier New'");
    assert_ne!(inherited.0, named.0, "the two faces measure differently");
    ok(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "default_text": {"font": "Courier New"}}),
    );
    assert_eq!(draw(""), named);
}

#[test]
#[ignore = "TEMPORARY: writes the deck for PowerPoint"]
fn dtext_deck_for_powerpoint() {
    let s = session();
    let doc = open(&s, &light_template());
    let slide = ok(&s, "describe", json!({"doc": doc}))["data"]["slides"][0]["id"].clone();
    let slide = slide.as_str().unwrap();
    add(
        &s,
        &doc,
        slide,
        json!({"preset": "textbox", "name": "old box", "text": "Old words"}),
    );
    ok(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "default_text": {"font": "theme", "size": 12}}),
    );
    add(
        &s,
        &doc,
        slide,
        json!({"preset": "textbox", "name": "our box", "text": "Our words"}),
    );
    let id = DocId::parse(&doc).unwrap();
    std::fs::write(std::env::var("DTEXT_OUT").unwrap(), s.save(&id).unwrap()).unwrap();
}

#[test]
fn a_slide_copied_to_another_deck_and_the_notes_keep_their_text() {
    let s = session();
    let from = open(&s, DECK);
    ok(
        &s,
        "ppt_set_text",
        json!({"doc": from, "items": [{"target": "256/notes", "text": "Said"}]}),
    );
    let before = package(&s, &from);
    ok(
        &s,
        "ppt_set_theme",
        json!({"doc": from, "default_text": {"font": "Georgia", "size": 11}}),
    );
    let after = package(&s, &from);
    let changed: Vec<String> = after
        .part_names()
        .into_iter()
        .filter(|name| before.read(name).unwrap() != after.read(name).unwrap())
        .collect();
    assert_eq!(changed, ["ppt/theme/theme1.xml"], "the notes master's theme stays");
    let made = add(&s, &from, "s:256", json!({"preset": "rect", "text": "Copied"}));
    let to = new_deck(&s).to_string();
    let copied = ok(
        &s,
        "ppt_manage_slides",
        json!({"doc": to, "action": "import", "source_doc": from, "slide": "s:256", "layout": "source"}),
    );
    let slide = copied["created"][0]
        .as_str()
        .unwrap()
        .trim_start_matches("s:")
        .to_owned();
    let local = made.split_once('.').unwrap().1;
    every_run(&shape(&s, &to, &format!("{slide}.{local}")), 1, "1100", "Georgia");
}

#[test]
fn check_takes_the_default_font_for_the_decks_choice() {
    let s = session();
    let doc = open(&s, DECK);
    let listed = |s: &Session| {
        let data = ok(s, "check", json!({"doc": doc, "include": ["facts"]}))["data"].clone();
        let note = data["non_theme_fonts_note"].as_str().unwrap_or_default().to_owned();
        (data["facts"][0]["non_theme_fonts"].as_array().unwrap().clone(), note)
    };
    ok(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "default_text": {"font": "Georgia"}}),
    );
    let made = add(&s, &doc, "s:256", json!({"preset": "textbox", "text": "Default"}));
    assert_eq!(listed(&s).0, Vec::<Value>::new());
    // another face typed on it is listed, and its fix gives the default's
    let typed = json!([{"runs": [{"text": "Typed", "font": "Verdana"}]}]);
    let other = add(&s, &doc, "s:256", json!({"preset": "rect", "paragraphs": typed}));
    let (found, note) = listed(&s);
    let fix = json!({"target": other, "font": "Georgia"});
    assert_eq!(
        found,
        [json!({"at": other, "face": "Verdana", "source": "run", "replaces": "Georgia", "fix": fix})]
    );
    assert!(note.contains("theme.default_text"), "{note}");
    ok(&s, "ppt_format_text", json!({"doc": doc, "items": [fix]}));
    assert_eq!(listed(&s).0, Vec::<Value>::new());
    // without the default both are typed off the theme again
    ok(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "default_text": {"font": "none"}}),
    );
    let (found, note) = listed(&s);
    let at: Vec<&Value> = found.iter().map(|f| &f["at"]).collect();
    assert_eq!(at, [&json!(made), &json!(other)]);
    assert!(found.iter().all(|f| f["fix"]["font"] == json!("theme")));
    assert!(!note.contains("theme.default_text"), "{note}");
}
