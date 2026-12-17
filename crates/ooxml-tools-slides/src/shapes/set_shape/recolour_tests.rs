#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::super::{SetShape, SetShapeEdit};
use crate::edit::{Content, DeckEdit, Working};
use crate::shapes::one_stamp_prefix;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, SeenIds};
use ooxml_tools::{ToolArgs, ToolError};
use ooxml_tools_pictures::PictureInputs;
use serde_json::Value;
use std::fmt::Write as _;
use std::sync::Arc;

/// A deck made by 0.1 (ph4-t2/t3e2/ref/build.py): on slide 256 an SVG picture whose media
/// slide 257 shows too (256.2), two pictures of one SVG (256.3, 256.4), an SVG with a style
/// sheet and a `style` (256.5) and a bitmap (256.6); on slide 257 the first SVG again.
const DECK: &[u8] = include_bytes!("recolour.pptx");
/// 0.1.27's `ppt_set_shape` fill and line on that deck (ph4-t2/t3e2/ref/ref_recolour_shape.py,
/// compact.py): each case's arguments, its reply or refusal, and the parts it changed -- a
/// slide's as hunks `[from, to, new text]` against the deck's, other XML `{"whole"}`, a PNG
/// as its size and the SHA-256 of its premultiplied pixels (the encoder's bytes may differ:
/// main's ruling for T3e-1), a removed part null.
const REFERENCE: &str = include_str!("recolour-0.1.json");

/// A part's XML from its root element on.
fn body(xml: &str) -> &str {
    let xml = xml.find("?>").map_or(xml, |at| &xml[at + 2..]);
    &xml[xml.find('<').unwrap()..]
}

/// The edit run on the deck: its reply and each part it wrote, or its refusal.
fn run(arguments: Value) -> Result<(Value, Vec<(String, Content)>), ToolError> {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let (args, _) = SetShape::accept(arguments, Some("pptx")).unwrap();
    let mut working = Working::new(deck, SeenIds::opened(package), repo_office_tables());
    let edit = SetShapeEdit {
        items: &args.items,
        pictures: PictureInputs {
            assets: None,
            kept: None,
            fonts: None,
        },
        images: &[],
        tool: "ppt_set_shape",
        arguments: &serde_json::Map::new(),
    };
    let out = edit.prepare(&mut working)?;
    Ok((out, working.finish().unwrap().parts))
}

/// What 0.1 wrote of the slide part `part`: its `hunks` applied to the deck's part.
fn patched(package: &Package, part: &str, hunks: &Value) -> String {
    let base = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let base = body(&base).as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    for hunk in hunks.as_array().unwrap() {
        let (from, to) = (hunk[0].as_u64().unwrap() as usize, hunk[1].as_u64().unwrap() as usize);
        out.extend_from_slice(&base[at..from]);
        out.extend_from_slice(hunk[2].as_str().unwrap().as_bytes());
        at = to;
    }
    out.extend_from_slice(&base[at..]);
    String::from_utf8(out).unwrap()
}

/// A PNG's size and the SHA-256 of its premultiplied pixels, in hex.
fn pixels(png: &[u8]) -> Value {
    let pixmap = tiny_skia::Pixmap::decode_png(png).unwrap();
    let mut hex = String::new();
    for byte in ooxml_base::sha256::sha256(pixmap.data()) {
        write!(hex, "{byte:02x}").unwrap();
    }
    serde_json::json!({"size": [pixmap.width(), pixmap.height()], "pixels": hex})
}

#[test]
fn an_svg_picture_is_recoloured_as_0_1_recolours_it() {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    let (mut changed, mut refused) = (0, 0);
    for case in cases {
        let name = case["case"].as_str().unwrap();
        match (run(case["arguments"].clone()), case.get("error")) {
            (Ok((out, parts)), None) => {
                assert_eq!(out["changed"], case["changed"], "{name}");
                assert_eq!(out["warnings"], case["warnings"], "{name}");
                let expected = case["parts"].as_object().unwrap();
                for (part, content) in &parts {
                    let wanted = expected.get(part).unwrap_or_else(|| panic!("{name}: {part} written"));
                    match content {
                        Content::Tree(tree) => {
                            let ours = String::from_utf8(tree.write()).unwrap();
                            let theirs = match wanted.get("hunks") {
                                Some(hunks) => patched(&package, part, hunks),
                                None => wanted["whole"].as_str().unwrap().to_owned(),
                            };
                            assert_eq!(
                                one_stamp_prefix(body(&ours)),
                                one_stamp_prefix(&theirs),
                                "{name} {part}"
                            );
                        }
                        Content::Bytes(bytes) if part.ends_with(".png") => {
                            assert_eq!(&pixels(bytes), wanted, "{name} {part}");
                        }
                        Content::Bytes(bytes) => {
                            assert_eq!(
                                std::str::from_utf8(bytes).unwrap(),
                                wanted["whole"].as_str().unwrap(),
                                "{name} {part}"
                            );
                        }
                        Content::Removed => assert!(wanted.is_null(), "{name}: {part} removed"),
                    }
                }
                for part in expected.keys() {
                    assert!(parts.iter().any(|(p, _)| p == part), "{name}: {part} not written");
                }
                changed += 1;
            }
            (Err(error), Some(expected)) => {
                assert_eq!(error.message(), expected["message"].as_str().unwrap(), "{name}");
                assert_eq!(error.code().as_str(), expected["code"].as_str().unwrap(), "{name}");
                assert_eq!(error.field(), expected["field"].as_str(), "{name}");
                refused += 1;
            }
            (outcome, expected) => panic!("{name}: {:?} where 0.1 {expected:?}", outcome.map(|o| o.0)),
        }
    }
    assert_eq!((changed, refused), (14, 3));
}
