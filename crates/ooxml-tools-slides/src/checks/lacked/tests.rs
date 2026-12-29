//! What the fonts of made-up slides lack, as a check and a changing call tell it.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::super::{deck_checks_of, facts, Measuring, Minimums, Wanted};
use super::*;
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::Clock;
use ooxml_tools::problems::Validation;
use serde_json::json;
use std::sync::Arc;

const SAMPLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

/// The sample, each of `slides` one of its first slides, which holds text boxes 2, 3 ... of these
/// texts, each in its font.
fn deck(slides: &[&[(&str, &str)]]) -> Deck {
    let boxed = |(i, (font, text)): (usize, &(&str, &str))| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{}" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="600000" y="{}"/><a:ext cx="7000000" cy="400000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1200"><a:latin typeface="{font}"/></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#,
            i + 2,
            400_000 * i
        )
    };
    let mut package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    for (n, texts) in slides.iter().enumerate() {
        let shapes: String = texts.iter().enumerate().map(boxed).collect();
        let xml = format!(
            r#"<p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
        );
        package = package.with_bytes(&format!("ppt/slides/slide{}.xml", n + 1), Arc::from(xml.into_bytes()));
    }
    Deck::read(package).unwrap()
}

fn measuring() -> Measuring<'static> {
    Measuring::at(Clock::from_unix(0), repo_office())
}

/// What a check of the first `slides` slides of `deck` tells (the sample's others hold Japanese).
fn checked(deck: &Deck, slides: usize) -> Map<String, Value> {
    let ids: Vec<u32> = deck.slides().iter().take(slides).map(|s| s.id).collect();
    facts(deck, &ids, measuring(), &crate::TextMinimums::new(), Wanted::CHECKS)
}

/// What the checks of a call that wrote `wrote` tell.
fn written(deck: &Deck, wrote: &str) -> Map<String, Value> {
    let wrote = [wrote.to_owned()];
    let minimums = Minimums {
        text: &crate::TextMinimums::new(),
        contrast: None,
        before: None,
        told: &[],
    };
    let validation = Validation::default();
    deck_checks_of(deck, (&wrote, &wrote), measuring(), minimums, (&validation, &[]))
}

/// Hundreds of word joiners in Open Sans, on two slides, are one entry, and no fault of a write.
#[test]
fn a_character_is_told_once_for_its_font_with_what_powerpoint_does() {
    let joined = "0\u{2060}–\u{2060}3 months ".repeat(60);
    let deck = deck(&[
        &[("Open Sans", &joined), ("Open Sans", "non\u{2011}stop → yes")],
        &[("Open Sans", &joined), ("Calibri", "a\u{2060}b → c")],
    ]);
    let found = checked(&deck, 2);
    assert_eq!(
        found[NAME],
        json!([
            {"at": "256.3", "char": "U+2192", "font": "Open Sans", "powerpoint": "drawn in Times New Roman"},
            {"at": "256.2", "char": "U+2060", "font": "Open Sans", "count": 240, "powerpoint": "shows nothing, takes no room"},
            {"at": "256.3", "char": "U+2011", "font": "Open Sans", "powerpoint": "draws the font's own hyphen"},
            {"at": "257.3", "char": "U+2060", "font": "Calibri", "powerpoint": "shows nothing, takes no room"},
        ])
    );
    assert!(found[NOTE_NAME].as_str().unwrap().contains("write U+2011"));
    assert!(!written(&deck, "s:256").contains_key(NAME));
}

/// A script is one entry, whatever its characters; a joiner in its words is its own.
#[test]
fn a_script_and_emoji_are_told_once() {
    let deck = deck(&[&[
        ("Open Sans", "漢字 仮名 and 中文"),
        ("Open Sans", "क\u{200D}ष"),
        ("Open Sans", "😀 ✅ 🇳🇱"),
        ("Nosuch Sans", "→ ж \u{2060}"),
    ]]);
    let found = checked(&deck, 1);
    let told = |what: &str| -> Vec<Value> {
        let entries = found[NAME].as_array().unwrap().iter();
        entries.map(|e| e.get(what).cloned().unwrap_or_default()).collect()
    };
    assert_eq!(
        told("script"),
        [json!("Han"), json!("Devanagari"), json!("emoji")],
        "{found:?}"
    );
    assert_eq!(told("count"), [json!(6), json!(2), json!(3)]);
    assert_eq!(told("at"), [json!("256.2"), json!("256.3"), json!("256.4")]);
    assert!(!found[NOTE_NAME].as_str().unwrap().contains("U+2060"));
}

/// A call tells what shows and should not, where it wrote.
#[test]
fn a_call_tells_only_what_shows_in_what_it_wrote() {
    let deck = deck(&[&[
        ("Aptos", "x\u{FEFF}y \u{2060}→"),
        ("Open Sans", "a\u{200D}b \u{FEFF}"),
        ("Calibri", "a\u{200D}b \u{2060}\u{FEFF}"),
    ]]);
    let told = |wrote: &str| written(&deck, wrote).get(NAME).cloned();
    assert_eq!(
        told("256.2"),
        Some(json!([{"at": "256.2", "char": "U+FEFF", "font": "Aptos",
                     "powerpoint": "draws a small dot of Courier New, 0.6 em wide"}]))
    );
    assert_eq!(
        told("256.3/p0"),
        Some(json!([{"at": "256.3", "char": "U+200D", "font": "Open Sans",
                     "powerpoint": "shows nothing for it, but draws the next letter in Times New Roman"}]))
    );
    assert_eq!(told("256.4"), None);
}

/// What an agent should act on comes first: a dot does not fall behind twelve arrows.
#[test]
fn what_shows_and_should_not_is_told_first() {
    let texts = [
        ("Open Sans", "non\u{2011}stop"),
        ("Open Sans", "⇐⇑⇒⇓⇔⇕⇖⇗⇘⇙⇚⇛"),
        ("Aptos", "a\u{2009}b"),
        ("Aptos", "a\u{FEFF}b"),
    ];
    let found = checked(&deck(&[&texts]), 1);
    let listed = found[NAME].as_array().unwrap();
    let char = |at: usize| listed[at]["char"].as_str().unwrap();
    assert_eq!(
        (char(0), char(1), char(2)),
        ("U+FEFF", "U+2009", "U+21D0"),
        "{listed:?}"
    );
    assert!(listed[1].get("powerpoint").is_none());
    assert_eq!((listed.len(), &found[LEFT_OUT]), (LISTED, &json!(3)));
}

/// At most twelve, the rest counted.
#[test]
fn a_long_list_is_cut_and_says_so() {
    let arrows = "⇐⇑⇒⇓⇔⇕⇖⇗⇘⇙⇚⇛⇜⇝";
    let found = checked(&deck(&[&[("Open Sans", arrows)]]), 1);
    assert_eq!(found[NAME].as_array().unwrap().len(), LISTED);
    assert_eq!(found[LEFT_OUT], json!(arrows.chars().count() - LISTED));
}
