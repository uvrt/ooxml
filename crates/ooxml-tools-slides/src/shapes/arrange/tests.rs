#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::edit::Content;
use crate::shapes::one_stamp_prefix;
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, SeenIds};
use ooxml_tools::ToolArgs;
use std::sync::Arc;

/// T3b's set_shape.pptx with a picture, a turned and flipped group filled, a member filled like
/// it, and a group holding a group, all made by 0.1 (ph4-t2/t3c1/ref/build.py).
const DECK: &[u8] = include_bytes!("arrange.pptx");
/// 0.1.27's `ppt_arrange` z-order, group, ungroup and delete on that deck
/// (ph4-t2/t3c1/ref/ref_arrange.py): each case's arguments, then the parts it changed as
/// written (from the root element on: the length kept from the start and from the end, and
/// what is between; a template's part whole; `null` for a part removed) and its reply, or its refusal.
const REFERENCE: &str = include_str!("arrange-0.1.json");
/// That deck with a chart on slide 258 and a source record (a tags part) on the table 256.22,
/// made by 0.1 (ph4-t2/t3c2/ref/build.py).
const COPIES: &[u8] = include_bytes!("duplicate.pptx");
/// 0.1.27's `ppt_arrange` duplicate, align, distribute, grid and flow on that deck
/// (ph4-t2/t3c2/ref/ref_t3c2.py, compact.py): as [`REFERENCE`], but a changed slide part as
/// hunks `[from, to, new text]` against the deck's (UTF-8 bytes), a new part whole, and a
/// binary part as the deck's part it copies.
const MOVES: &str = include_str!("duplicate-0.1.json");

/// The cases that depart from 0.1: sending the backmost shape to the back leaves it there
/// (0.1 put it in front of everything); stamped as 0.1 stamps it.
const DEPARTED: [&str; 1] = ["back_backmost"];

/// The cases whose curved connector 256.17 is routed to its turned end (256.5) as PowerPoint
/// routes it, not as 0.1 did: the last bend a quarter inch out of the end's site, not out of
/// its shape's box (`ooxml_drawingml::connectors`, probe connector-routing, T2). Compared
/// with every `adj3` masked.
const ROUTED: [&str; 6] = [
    "align_top",
    "align_middle",
    "align_bottom",
    "align_slide_bottom",
    "grid_rows",
    "flow_content",
];

/// `xml` with every `adj3` adjustment's value masked.
fn without_adj3(xml: &str) -> String {
    const ADJ3: &str = r#"name="adj3" fmla="val "#;
    let mut out = String::new();
    let mut rest = xml;
    while let Some(at) = rest.find(ADJ3) {
        out.push_str(&rest[..at + ADJ3.len()]);
        rest = &rest[at + ADJ3.len()..];
        rest = &rest[rest.find('"').unwrap_or(0)..];
        out.push('*');
    }
    out.push_str(rest);
    out
}

/// A part's XML from its root element on.
fn body(xml: &str) -> &str {
    let xml = xml.find("?>").map_or(xml, |at| &xml[at + 2..]);
    &xml[xml.find('<').unwrap()..]
}

/// `arguments` run on `deck`: the edit's reply, each part it wrote (`None`: removed; a binary
/// part as `copy_of:` the deck's part with its bytes), or the refusal.
#[allow(clippy::type_complexity)]
fn run(deck: &[u8], arguments: Value) -> Result<(Value, Vec<(String, Option<String>)>), ToolError> {
    run_on(Package::open(Arc::from(deck), &Limits::default()).unwrap(), arguments)
}

/// As [`run`], on `package`.
#[allow(clippy::type_complexity)]
fn run_on(package: Package, arguments: Value) -> Result<(Value, Vec<(String, Option<String>)>), ToolError> {
    let opened = Deck::read(package.clone()).unwrap();
    let (args, _) = Arrange::accept(arguments, Some("pptx")).unwrap();
    let mut working = Working::new(opened, SeenIds::opened(package.clone()), repo_office_tables());
    let out = ArrangeEdit {
        judged: Mutex::default(),
        args: &args,
        arguments: &Map::new(),
        measuring: crate::checks::Measuring::at(crate::call::clock_at("2026-10-07"), repo_office()),
    }
    .prepare(&mut working)?;
    let parts = working
        .finish(crate::recorder::still())
        .unwrap()
        .parts
        .into_iter()
        .map(|(name, content)| {
            let text = match content {
                Content::Tree(tree) => Some(String::from_utf8(tree.write()).unwrap()),
                Content::Bytes(bytes) => Some(String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| {
                    let same = package
                        .part_names()
                        .into_iter()
                        .find(|n| package.read(n).ok().flatten().is_some_and(|b| *b == *bytes));
                    format!("copy_of:{}", same.unwrap_or_default())
                })),
                Content::Removed => None,
            };
            (name, text)
        })
        .collect();
    Ok((out, parts))
}

#[test]
fn shapes_are_arranged_as_0_1_arranges_them() {
    assert_eq!(cases(DECK, REFERENCE, &DEPARTED), (40, 14));
}

#[test]
fn shapes_are_duplicated_lined_up_and_laid_out_as_0_1_does_it() {
    assert_eq!(cases(COPIES, MOVES, &[]), (44, 16));
    assert_eq!(
        without_adj3(r#"<a:gd name="adj3" fmla="val 172000"/>"#),
        r#"<a:gd name="adj3" fmla="val *"/>"#
    );
}

/// What 0.1 wrote of a part, from its entry `expected` against the deck's part `original`.
fn wanted(expected: Option<&Value>, original: Option<String>) -> Option<String> {
    match expected {
        None => original.map(|o| body(&o).to_owned()),
        Some(Value::Null) => None,
        Some(Value::Object(diff)) if diff.contains_key("copy_of") => {
            Some(format!("copy_of:{}", diff["copy_of"].as_str().unwrap()))
        }
        Some(Value::Object(diff)) => {
            let original = original.unwrap();
            let base = body(&original).as_bytes();
            let (mut out, mut at) = (Vec::new(), 0);
            for hunk in diff["hunks"].as_array().unwrap() {
                let (from, to) = (hunk[0].as_u64().unwrap() as usize, hunk[1].as_u64().unwrap() as usize);
                out.extend_from_slice(&base[at..from]);
                out.extend_from_slice(hunk[2].as_str().unwrap().as_bytes());
                at = to;
            }
            out.extend_from_slice(&base[at..]);
            Some(String::from_utf8(out).unwrap())
        }
        Some(diff) => {
            let (start, end) = (diff[0].as_u64().unwrap() as usize, diff[1].as_u64().unwrap() as usize);
            let middle = diff[2].as_str().unwrap();
            if (start, end) == (0, 0) {
                // a template's part or a new one, whole
                return Some(middle.to_owned());
            }
            let original = original.unwrap();
            let base = body(&original);
            Some(format!("{}{middle}{}", &base[..start], &base[base.len() - end..]))
        }
    }
}

/// Each case of `reference` run on `deck` and compared with 0.1's: its reply, the parts it
/// wrote (but for the cases `departed`), or its refusal; how many were done and refused.
fn cases(deck: &[u8], reference: &str, departed: &[&str]) -> (usize, usize) {
    let package = Package::open(Arc::from(deck), &Limits::default()).unwrap();
    let original = |part: &str| -> Option<String> {
        let bytes = package.read(part).ok().flatten()?;
        std::str::from_utf8(&bytes).ok()?;
        package
            .tree(part)
            .ok()
            .flatten()
            .map(|t| String::from_utf8(t.write()).unwrap())
    };
    let cases: Vec<Value> = serde_json::from_str(reference).unwrap();
    let (mut done, mut refused) = (0, 0);
    let mut differ: Vec<String> = Vec::new();
    for case in cases {
        let name = case["case"].as_str().unwrap();
        match (run(deck, case["arguments"].clone()), case.get("error")) {
            (Ok((out, parts)), None) => {
                for key in ["created", "removed", "changed"] {
                    assert_eq!(out[key], case[key], "{name}: {key}");
                }
                if let (Some(ours), Some(theirs)) = (out["summary"].as_str(), case.get("summary")) {
                    assert_eq!(ours, theirs, "{name}: summary");
                }
                if let Some(data) = case.get("data") {
                    assert_eq!(&out["data"], data, "{name}: data");
                }
                if departed.contains(&name) {
                    done += 1;
                    continue;
                }
                let expected = case["parts"].as_object().unwrap();
                for (part, xml) in &parts {
                    if let Some(difference) =
                        compared(name, part, xml.as_deref(), wanted(expected.get(part), original(part)))
                    {
                        differ.push(difference);
                    }
                }
                for part in expected.keys() {
                    assert!(parts.iter().any(|(p, _)| p == part), "{name}: {part} not written");
                }
                done += 1;
            }
            (Err(error), Some(expected)) => {
                assert_eq!(error.message(), expected["message"].as_str().unwrap(), "{name}");
                assert_eq!(error.code().as_str(), expected["code"].as_str().unwrap(), "{name}");
                if let Some(field) = expected["field"].as_str() {
                    assert!(
                        error.field().is_some_and(|f| f.starts_with(field)),
                        "{name}: {:?}",
                        error.field()
                    );
                }
                if let Some(details) = expected.get("details") {
                    assert_eq!(&Value::Object(error.details().clone()), details, "{name}: details");
                }
                refused += 1;
            }
            (outcome, expected) => panic!("{name}: {:?} where 0.1 {expected:?}", outcome.map(|o| o.0)),
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    (done, refused)
}

/// What 0.1 wrote of `part` in the case `name` (`theirs`) against what the edit wrote
/// (`ours`): where they differ, where, with a little of each around it.
fn compared(name: &str, part: &str, ours: Option<&str>, theirs: Option<String>) -> Option<String> {
    match (ours, theirs) {
        (None, None) => None,
        (Some(ours), Some(theirs)) => {
            let ours = if ours.starts_with("copy_of:") { ours } else { body(ours) };
            let (mut ours, mut theirs) = (one_stamp_prefix(ours), one_stamp_prefix(&theirs));
            if ROUTED.contains(&name) {
                (ours, theirs) = (without_adj3(&ours), without_adj3(&theirs));
            }
            if ours == theirs {
                return None;
            }
            let at = ours.bytes().zip(theirs.bytes()).position(|(a, b)| a != b).unwrap_or(0);
            let from = at.saturating_sub(200);
            Some(format!(
                "{name} {part}: differs at {at}\n ours {}\n 0.1  {}",
                &ours[from..(at + 200).min(ours.len())],
                &theirs[from..(at + 200).min(theirs.len())]
            ))
        }
        (ours, theirs) => Some(format!(
            "{name} {part}: ours {:?}, 0.1 {:?}",
            ours.is_some(),
            theirs.is_some()
        )),
    }
}

/// Two shapes of the same XML (one node under ooxml-xml's `share-all`) with another between
/// them grouped: each goes into the group once, by its place, and the group takes the
/// frontmost's place (in front of the one between). (The edit stamps the two apart before it
/// groups them, so this guards the tool's result; the places are found by place anyway.)
#[test]
fn two_equal_shapes_are_grouped_each_once() {
    use crate::identity_tests::{package, shared, sp, SLIDE};
    let package = package(&format!("{}{}{}", sp("", "Same"), sp("", "Other"), sp("", "Same")));
    let (_, locals) = shared(&package, 2, 4);
    let targets = [format!("256.{}", locals[0]), format!("256.{}", locals[2])];
    let (_, parts) = run_on(
        package,
        serde_json::json!({"doc": "d1", "targets": targets, "action": "group"}),
    )
    .unwrap();
    let slide = parts.iter().find(|(name, _)| name == SLIDE).unwrap().1.clone().unwrap();
    let root = ooxml_xml::parse(slide.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let tree = ooxml_xml::view::child(ooxml_xml::view::child(root.root(), "cSld").unwrap(), "spTree").unwrap();
    let shapes: Vec<&str> = tree.child_elements().map(|e| ooxml_xml::view::local(e)).collect();
    assert_eq!(shapes, ["nvGrpSpPr", "grpSpPr", "sp", "grpSp"]);
    assert!(tree.child_elements().nth(2).unwrap().text_content().contains("Other"));
    let group = tree.child_elements().nth(3).unwrap();
    assert_eq!(ooxml_xml::view::children(group, "sp").count(), 2);
}
