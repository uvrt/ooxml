#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::edit::Content;
use crate::shapes::one_stamp_prefix;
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

/// The cases that depart from 0.1: sending the backmost shape to the back leaves it there
/// (0.1 put it in front of everything); stamped as 0.1 stamps it.
const DEPARTED: [&str; 1] = ["back_backmost"];

/// A part's XML from its root element on.
fn body(xml: &str) -> &str {
    let xml = xml.find("?>").map_or(xml, |at| &xml[at + 2..]);
    &xml[xml.find('<').unwrap()..]
}

/// `arguments` run on the deck: the edit's reply, each part it wrote (`None`: removed), or
/// the refusal.
#[allow(clippy::type_complexity)]
fn run(arguments: Value) -> Result<(Value, Vec<(String, Option<String>)>), ToolError> {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let (args, _) = Arrange::accept(arguments, Some("pptx")).unwrap();
    let mut working = Working::new(deck, SeenIds::opened(package));
    let out = ArrangeEdit { args: &args }.prepare(&mut working)?;
    let parts = working
        .finish()
        .unwrap()
        .parts
        .into_iter()
        .map(|(name, content)| {
            let text = match content {
                Content::Tree(tree) => Some(String::from_utf8(tree.write()).unwrap()),
                Content::Bytes(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
                Content::Removed => None,
            };
            (name, text)
        })
        .collect();
    Ok((out, parts))
}

#[test]
fn shapes_are_arranged_as_0_1_arranges_them() {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let original = |part: &str| String::from_utf8(package.tree(part).unwrap().unwrap().write()).unwrap();
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    let (mut done, mut refused) = (0, 0);
    for case in cases {
        let name = case["case"].as_str().unwrap();
        match (run(case["arguments"].clone()), case.get("error")) {
            (Ok((out, parts)), None) => {
                for key in ["created", "removed", "changed"] {
                    assert_eq!(out[key], case[key], "{name}: {key}");
                }
                if DEPARTED.contains(&name) {
                    done += 1;
                    continue;
                }
                let expected = case["parts"].as_object().unwrap();
                for (part, xml) in &parts {
                    let wanted = match expected.get(part) {
                        Some(Value::Null) => None,
                        Some(diff) => {
                            let (start, end) = (diff[0].as_u64().unwrap() as usize, diff[1].as_u64().unwrap() as usize);
                            let middle = diff[2].as_str().unwrap();
                            if (start, end) == (0, 0) {
                                // a template's part, whole
                                Some(middle.to_owned())
                            } else {
                                let base = original(part);
                                let base = body(&base);
                                Some(format!("{}{middle}{}", &base[..start], &base[base.len() - end..]))
                            }
                        }
                        None => package
                            .tree(part)
                            .ok()
                            .flatten()
                            .map(|_| body(&original(part)).to_owned()),
                    };
                    match (xml, wanted) {
                        (None, None) => {}
                        (Some(ours), Some(theirs)) => {
                            let (ours, theirs) = (one_stamp_prefix(body(ours)), one_stamp_prefix(&theirs));
                            let (ours, theirs) = (ours.as_str(), theirs.as_str());
                            if ours != theirs {
                                let at = ours.bytes().zip(theirs.bytes()).position(|(a, b)| a != b).unwrap_or(0);
                                let from = at.saturating_sub(300);
                                panic!(
                                    "{name} {part}: differs at {at}\n ours {}\n 0.1  {}",
                                    &ours[from..(at + 300).min(ours.len())],
                                    &theirs[from..(at + 300).min(theirs.len())]
                                );
                            }
                        }
                        (ours, theirs) => {
                            panic!("{name} {part}: ours {:?}, 0.1 {:?}", ours.is_some(), theirs.is_some())
                        }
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
                refused += 1;
            }
            (outcome, expected) => panic!("{name}: {:?} where 0.1 {expected:?}", outcome.map(|o| o.0)),
        }
    }
    assert_eq!((done, refused), (40, 14));
}

#[test]
fn the_actions_that_wait_are_refused_as_not_supported() {
    for action in ["duplicate", "align", "distribute", "grid", "flow"] {
        let error = run(json!({"doc": "d1", "targets": ["256.3"], "action": action})).unwrap_err();
        assert_eq!(error.code().as_str(), "refused", "{action}");
        assert!(
            error.message().contains(&format!("ppt_arrange {action} on a deck")),
            "{action}: {}",
            error.message()
        );
    }
}
