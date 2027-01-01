#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::shapes::one_stamp_prefix;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, SeenIds};
use ooxml_tools::ToolArgs;
use std::sync::Arc;

/// T3d's connect.pptx with glued connectors (elbow, curved, straight; one end free; one in a
/// group) and a table, all made by 0.1 (ph4-t2/t3b/ref/ref_set_shape.py).
const DECK: &[u8] = include_bytes!("set_shape.pptx");
/// 0.1.27's `ppt_set_shape` on that deck: each case's arguments, the parts it changed as
/// written (from the root element on: the length kept from the start and from the end, and
/// what is between; a layout's whole, as the deck holds it as the template wrote it) and its reply, or its refusal (recorded by the same script, with T3d's
/// routing departure; `as_0_1` says whether 0.1 itself wrote the same).
const REFERENCE: &str = include_str!("set_shape-0.1.json");

/// The cases that depart from 0.1, and what the shape's transform is instead: a placeholder
/// turned that inherits its frame states it whole, as a flip makes it (0.1 wrote the
/// rotation alone, which PowerPoint reads as a frame at the origin).
const DEPARTED: [(&str, &str); 1] = [(
    "placeholder_rotate",
    r#"<p:spPr><a:xfrm rot="300000"><a:off x="838200" y="365125"/><a:ext cx="10515600" cy="1325563"/></a:xfrm></p:spPr>"#,
)];

/// A part's XML from its root element on (lxml and the writer spell the declaration apart).
fn body(xml: &str) -> &str {
    &xml[xml.find("<p:").unwrap()..]
}

/// `arguments` run on the deck: the edit's reply, each part it wrote, or the refusal.
fn run(arguments: Value) -> Result<(Value, Vec<(String, String)>), ToolError> {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let (args, _) = SetShape::accept(arguments, Some("pptx")).unwrap();
    let mut working = Working::new(deck, SeenIds::opened(package), repo_office_tables());
    let targets = targets_of(&args.items, "ppt_set_shape", &Map::new(), &mut Vec::new())?;
    let edit = SetShapeEdit {
        items: &args.items,
        targets: &targets,
        judged: Mutex::default(),
        pictures: ooxml_tools_pictures::PictureInputs {
            assets: None,
            kept: None,
            fonts: None,
        },
        images: &[],
        tool: "ppt_set_shape",
        arguments: &Map::new(),
        readable: None,
    };
    let mut out = edit.prepare(&mut working)?;
    // (0.1 listed a shape it left as it was too)
    let kept = edit.judged.into_inner().unwrap().split().1;
    out["changed"]
        .as_array_mut()
        .unwrap()
        .extend(kept.into_iter().map(Value::from));
    let parts = working
        .finish(crate::recorder::still())
        .unwrap()
        .trees()
        .into_iter()
        .map(|(name, tree)| (name, String::from_utf8(tree.write()).unwrap()))
        .collect();
    Ok((out, parts))
}

#[test]
fn shapes_are_changed_as_0_1_changes_them() {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let original = |part: &str| String::from_utf8(package.tree(part).unwrap().unwrap().write()).unwrap();
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    let (mut changed, mut refused) = (0, 0);
    for case in cases {
        let name = case["case"].as_str().unwrap();
        match (run(case["arguments"].clone()), case.get("error")) {
            (Ok((out, parts)), None) => {
                assert_eq!(out["changed"], case["changed"], "{name}");
                assert_eq!(out["warnings"], case["warnings"], "{name}");
                assert_eq!(out["boxes"], case["data"]["boxes"], "{name}");
                if let Some((_, own)) = DEPARTED.iter().find(|(n, _)| *n == name) {
                    assert!(parts.iter().any(|(_, xml)| xml.contains(own)), "{name}");
                    changed += 1;
                    continue;
                }
                let expected = case["parts"].as_object().unwrap();
                for (part, xml) in &parts {
                    let base = original(part);
                    let base = body(&base);
                    let wanted = expected.get(part).map_or_else(
                        || base.to_owned(),
                        |diff| {
                            let (start, end) = (diff[0].as_u64().unwrap() as usize, diff[1].as_u64().unwrap() as usize);
                            let middle = diff[2].as_str().unwrap();
                            if start == 0 && end == 0 {
                                return middle.to_owned();
                            }
                            format!("{}{middle}{}", &base[..start], &base[base.len() - end..])
                        },
                    );
                    let (ours, theirs) = (one_stamp_prefix(body(xml)), one_stamp_prefix(&wanted));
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
                for part in expected.keys() {
                    assert!(parts.iter().any(|(p, _)| p == part), "{name}: {part} not written");
                }
                changed += 1;
            }
            (Err(error), Some(expected)) => {
                assert_eq!(error.message(), expected["message"].as_str().unwrap(), "{name}");
                assert_eq!(error.code().as_str(), expected["code"].as_str().unwrap(), "{name}");
                if let Some(field) = expected["field"].as_str() {
                    // 0.1 named `line` where it meant the item's
                    let field = if field == "line" { "items[0].line" } else { field };
                    assert_eq!(error.field(), Some(field), "{name}");
                }
                refused += 1;
            }
            (outcome, expected) => panic!("{name}: {:?} where 0.1 {expected:?}", outcome.map(|o| o.0)),
        }
    }
    assert_eq!((changed, refused), (58, 13));
}
