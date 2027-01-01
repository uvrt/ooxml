#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::super::{SetShape, SetShapeEdit};
use crate::edit::{Content, DeckEdit, Working};
use crate::shapes::one_stamp_prefix;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, SeenIds};
use ooxml_tools::{ToolArgs, ToolError};
use ooxml_tools_pictures::PictureInputs;
use ooxml_xml::view::child;
use ooxml_xml::{Element, Node, Tree};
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
    run_on(arguments, false)
}

/// As [`run`], where `shared` with slide 256's two pictures of one SVG (256.3, 256.4) one
/// node from their blip fill down, as the parser's sharing of equal subtrees may make them.
fn run_on(arguments: Value, shared: bool) -> Result<(Value, Vec<(String, Content)>), ToolError> {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let (args, _) = SetShape::accept(arguments, Some("pptx")).unwrap();
    let mut working = Working::new(deck, SeenIds::opened(package), repo_office_tables());
    if shared {
        let tree = working.tree(SLIDE).unwrap();
        working.put(SLIDE, tree.with_root(Arc::new(one_blip_fill(tree.root()))));
    }
    let targets = super::super::targets_of(&args.items, "ppt_set_shape", &serde_json::Map::new(), &mut Vec::new())?;
    let edit = SetShapeEdit {
        items: &args.items,
        targets: &targets,
        judged: std::sync::Mutex::default(),
        pictures: PictureInputs {
            assets: None,
            kept: None,
            fonts: None,
        },
        images: &[],
        tool: "ppt_set_shape",
        arguments: &serde_json::Map::new(),
        readable: None,
    };
    let out = edit.prepare(&mut working)?;
    Ok((out, working.finish(crate::recorder::still()).unwrap().parts))
}

/// Slide 256's part.
const SLIDE: &str = "ppt/slides/slide1.xml";

/// `root` (slide 256) with the picture 256.4 given the very blip fill node of 256.3 (their
/// XML is the same).
fn one_blip_fill(root: &Element) -> Element {
    let rebuilt = |e: &Element, children: Vec<Node>| {
        Element::new(
            e.name().clone(),
            e.namespaces().to_vec(),
            e.attributes().to_vec(),
            children,
        )
    };
    let common = child(root, "cSld").unwrap();
    let tree = child(common, "spTree").unwrap();
    let pic = |id: &str| {
        tree.child_elements()
            .find(|e| {
                child(e, "nvPicPr")
                    .and_then(|n| child(n, "cNvPr"))
                    .and_then(|c| c.attribute(None, "id"))
                    == Some(id)
            })
            .map(AsRef::as_ref)
            .unwrap()
    };
    let (from, to) = (pic("3"), pic("4"));
    let fill = from
        .children()
        .iter()
        .find(|n| n.as_element().is_some_and(|e| e.name().local() == "blipFill"))
        .unwrap();
    assert_eq!(
        String::from_utf8(Tree::new(None, Vec::new(), Arc::clone(fill.as_element().unwrap()), Vec::new()).write()),
        String::from_utf8(
            Tree::new(
                None,
                Vec::new(),
                Arc::new(child(to, "blipFill").unwrap().clone()),
                Vec::new()
            )
            .write()
        ),
        "256.3 and 256.4 show one SVG"
    );
    let to_shared = rebuilt(
        to,
        to.children()
            .iter()
            .map(|n| match n.as_element() {
                Some(e) if e.name().local() == "blipFill" => fill.clone(),
                _ => n.clone(),
            })
            .collect(),
    );
    let swap = |e: &Element, old: &Element, new: Element| {
        rebuilt(
            e,
            e.children()
                .iter()
                .map(|n| match n.as_element() {
                    Some(c) if std::ptr::eq(&**c, old) => Node::Element(Arc::new(new.clone())),
                    _ => n.clone(),
                })
                .collect(),
        )
    };
    swap(root, common, swap(common, tree, swap(tree, to, to_shared)))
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

/// `outcome` checked against 0.1's reference `case`: true where it changed the deck.
fn check(package: &Package, case: &Value, outcome: Result<(Value, Vec<(String, Content)>), ToolError>) -> bool {
    let name = case["case"].as_str().unwrap();
    match (outcome, case.get("error")) {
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
                            Some(hunks) => patched(package, part, hunks),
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
            true
        }
        (Err(error), Some(expected)) => {
            assert_eq!(error.message(), expected["message"].as_str().unwrap(), "{name}");
            assert_eq!(error.code().as_str(), expected["code"].as_str().unwrap(), "{name}");
            assert_eq!(error.field(), expected["field"].as_str(), "{name}");
            false
        }
        (outcome, expected) => panic!("{name}: {:?} where 0.1 {expected:?}", outcome.map(|o| o.0)),
    }
}

#[test]
fn an_svg_picture_is_recoloured_as_0_1_recolours_it() {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    let (mut changed, mut refused) = (0, 0);
    for case in cases {
        if check(&package, &case, run(case["arguments"].clone())) {
            changed += 1;
        } else {
            refused += 1;
        }
    }
    assert_eq!((changed, refused), (14, 3));
}

/// Two pictures of one SVG that the parser made one node (it shares equal small subtrees,
/// by chance of where they land in memory: CI saw it on 2026-12-18) are still told apart:
/// the one recoloured is given the media, the other a copy of the original.
#[test]
fn pictures_sharing_one_node_are_still_two_pictures() {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    for name in ["fill_shared_on_slide", "two_items"] {
        let case = cases.iter().find(|c| c["case"] == name).unwrap();
        assert!(check(&package, case, run_on(case["arguments"].clone(), true)), "{name}");
    }
}
