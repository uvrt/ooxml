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
    assert!(theme_of(&s).get("default_text").is_none());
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
