//! What a date, a footer and a slide number are drawn in (`powerpoint/observations/field-face.json`,
//! decision footer-text-style-2026-12-29): the probe's decks resolved, each shape's text beside the
//! face, size, weight, slant and colour PowerPoint drew it in.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_slides_layout::resolve::{resolve_slide, Kind, Layer};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

const SAMPLE: &[u8] = include_bytes!("../../frozen/pptx2svg/decks/vrt/sample.pptx");
const PRESENTATION: &str = "ppt/presentation.xml";
const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const SLIDE: &str = "ppt/slides/slide1.xml";

/// `text` with what stands between `open` and the next `close` after `from` replaced by `with`.
fn replaced(text: &str, from: usize, (open, close): (&str, &str), with: &str) -> String {
    let start = from + text[from..].find(open).unwrap() + open.len();
    let end = start + text[start..].find(close).unwrap();
    format!("{}{with}{}", &text[..start], &text[end..])
}

/// The sample with the probe's slide and the styles its deck states (`DECKS` in
/// `field_face_probe.py`).
fn deck(slide: &str, relationships: &str, styles: &BTreeMap<String, String>) -> Deck {
    let mut package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let read = |part: &str| String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let (mut presentation, mut master) = (read(PRESENTATION), read(MASTER));
    for (style, levels) in styles {
        match style.as_str() {
            "bare" => {
                for kind in ["dt", "ftr", "sldNum"] {
                    let from = master.find(&format!(r#"type="{kind}""#)).unwrap();
                    master = replaced(&master, from, ("<a:lstStyle>", "</a:lstStyle>"), "");
                }
            }
            "placeholder" => {
                let from = master.find(r#"type="sldNum""#).unwrap();
                let at = from + master[from..].find("</a:defRPr>").unwrap();
                master.insert_str(at, levels);
            }
            style => {
                let tags = (&*format!("<p:{style}>"), &*format!("</p:{style}>"));
                let part = if style == "defaultTextStyle" {
                    &mut presentation
                } else {
                    &mut master
                };
                *part = replaced(part, 0, tags, levels);
            }
        }
    }
    for (part, text) in [
        (PRESENTATION, presentation.as_str()),
        (MASTER, master.as_str()),
        (SLIDE, slide),
        ("ppt/slides/_rels/slide1.xml.rels", relationships),
    ] {
        package = package.with_bytes(part, Arc::from(text.as_bytes()));
    }
    Deck::read(package).unwrap()
}

/// What a stretch of text is drawn in: the face, its size, bold, italic and its colour.
type Look = (String, f64, bool, bool, String);

/// As PowerPoint's PDF names it (`Georgia-BoldItalic`, `ArialMT`).
fn drawn(stretch: &Value) -> Look {
    let name = stretch["face"].as_str().unwrap();
    let (face, cut) = name.split_once('-').unwrap_or((name, ""));
    (
        face.trim_end_matches("MT").to_owned(),
        stretch["size"].as_f64().unwrap(),
        cut.contains("Bold"),
        cut.contains("Italic"),
        format!("#{}", stretch["colour"].as_str().unwrap()),
    )
}

/// Seen beside it, not changed: a title and a body take bold and italic of `defaultTextStyle` in
/// ours where the master's own style states neither, and in PowerPoint they do not.
const KNOWN: [(&str, &str); 2] = [("loud-presentation", "title"), ("loud-presentation", "body")];

/// Every shape of the slide in every deck, but the table's cell: `a:sym` stated anywhere leaves the
/// digits in their Latin face, and a date, a footer and a number, fields and typed text alike, take
/// the presentation's `defaultTextStyle` after their placeholders, and nothing of `otherStyle`.
#[test]
fn a_date_a_footer_and_a_number_take_the_presentations_style() {
    let observed: Value = serde_json::from_str(include_str!("../../powerpoint/observations/field-face.json")).unwrap();
    let text = |key: &str| observed[key].as_str().unwrap();
    let mut checked = 0;
    let mut wrong = Vec::new();
    for (name, styles) in observed["decks"].as_object().unwrap() {
        let styles: BTreeMap<String, String> = serde_json::from_value(styles.clone()).unwrap();
        let deck = deck(text("slide"), text("relationships"), &styles);
        let slide = resolve_slide(&deck, ooxml_fonts::testing::repo_office(), &deck.slides()[0]);
        for element in slide.unwrap().unwrap().elements {
            let (Layer::Slide, Kind::Shape(shape)) = (element.layer, &element.kind) else {
                continue;
            };
            let id = element.info.name.clone().unwrap();
            let mut looks: Vec<Look> = Vec::new();
            for run in shape.text.iter().flat_map(|t| &t.paragraphs).flat_map(|p| &p.runs) {
                let p = &run.properties;
                let look = (
                    p.font_family.clone().unwrap(),
                    p.font_size.unwrap_or(18.0),
                    p.bold,
                    p.italic,
                    p.colour
                        .as_ref()
                        .map_or_else(|| "#000000".into(), |c| c.hex.to_uppercase()),
                );
                if looks.last() != Some(&look) {
                    looks.push(look);
                }
            }
            let stretches = observed["drawn"][name][&id].as_array().unwrap();
            let theirs: Vec<Look> = stretches.iter().filter(|s| s["text"] != "•").map(drawn).collect();
            if (looks == theirs) == KNOWN.contains(&(name.as_str(), id.as_str())) {
                wrong.push(format!("{name}, {id}: ours {looks:?}, PowerPoint {theirs:?}"));
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 22 * 23);
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}
