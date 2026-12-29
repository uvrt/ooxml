#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};
use ooxml_slides::SeenIds;
use ooxml_tools::ToolArgs;

/// plan.pptx with shapes made by 0.1 on slide 256: rotated, flipped, adjusted, grouped and
/// scaled ones, a placeholder, and a custom geometry with sites (ph4-t2/t3d/ref/
/// ref_add_connector.py).
const DECK: &[u8] = include_bytes!("connect.pptx");
/// 0.1.27's `ppt_add_connector` on that deck: each case's arguments, the connectors it added
/// as written and its reply, or its refusal (recorded by the same script) -- with the
/// departure: an end facing back at the start stepped out of from its site, not its shape's
/// box; `as_0_1` says whether 0.1 itself wrote the same.
const REFERENCE: &str = include_str!("add_connector-0.1.json");

fn package() -> Package {
    Package::open(Arc::from(DECK), &Limits::default()).unwrap()
}

fn part_of(address: &str) -> &'static str {
    match address.split('.').next().unwrap() {
        "L1" => "ppt/slideLayouts/slideLayout1.xml",
        "M0" => "ppt/slideMasters/slideMaster1.xml",
        _ => "ppt/slides/slide1.xml",
    }
}

/// `arguments` run on the deck: the addresses made and what they added to their part, or the
/// refusal.
fn run(arguments: Value) -> Result<(Vec<String>, String), ToolError> {
    let package = package();
    let deck = Deck::read(package.clone()).unwrap();
    let (args, _) = AddConnector::accept(arguments, Some("pptx")).unwrap();
    let mut working = Working::new(deck, SeenIds::opened(package.clone()), repo_office_tables());
    let out = AddConnectorEdit { args: &args }.prepare(&mut working)?;
    let created: Vec<String> = serde_json::from_value(out["created"].clone()).unwrap();
    let Some(first) = created.first() else {
        return Ok((created, String::new()));
    };
    let part = part_of(first);
    let trees = working.finish(crate::recorder::still()).unwrap().trees();
    let written = String::from_utf8(trees.iter().find(|(name, _)| name == part).unwrap().1.write()).unwrap();
    let before = String::from_utf8(package.tree(part).unwrap().unwrap().write()).unwrap();
    let from = before.find("</p:spTree>").unwrap();
    assert_eq!(written[..from], before[..from]);
    let added = written[from..written.find("</p:spTree>").unwrap()].to_owned();
    Ok((created, added))
}

#[test]
fn connectors_are_added_as_0_1_adds_them() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    let (mut made, mut departed) = (0, 0);
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let arguments = case["arguments"].clone();
        if arguments["items"].as_array().unwrap().is_empty() {
            continue; // the tool answers before an edit
        }
        if case["error"]["message"] == "256.15: a group has no connection sites" {
            // glued to a member of the group (decision arguments-as-meant-2026-12-26)
            let (_, added) = run(arguments).unwrap();
            assert!(
                added.contains("<a:stCxn ") && added.contains("<a:endCxn "),
                "{name}: {added}"
            );
            continue;
        }
        match (run(arguments), case.get("error")) {
            (Ok((created, added)), None) => {
                assert_eq!(Value::from(created), case["created"], "{name}");
                let expected = case["shapes"].as_str().unwrap();
                if added != expected {
                    let at = added
                        .bytes()
                        .zip(expected.bytes())
                        .position(|(a, b)| a != b)
                        .unwrap_or(0);
                    let from = at.saturating_sub(300);
                    panic!(
                        "{name}: differs at {at}\n ours {}\n 0.1  {}",
                        &added[from..(at + 200).min(added.len())],
                        &expected[from..(at + 200).min(expected.len())]
                    );
                }
                made += 1;
                departed += usize::from(case["as_0_1"] == Value::Bool(false));
            }
            (Err(error), Some(expected)) => {
                assert_eq!(error.message(), expected["message"].as_str().unwrap(), "{name}");
                assert_eq!(error.code().as_str(), expected["code"].as_str().unwrap(), "{name}");
                // 0.1 names no argument for a shape without sites or a bad colour
                if let Some(field) = expected["field"].as_str() {
                    assert_eq!(error.field(), Some(field), "{name}");
                }
            }
            (outcome, expected) => panic!("{name}: {:?} where 0.1 {expected:?}", outcome.map(|o| o.0)),
        }
    }
    assert_eq!((made, departed), (25, 5));
}

#[test]
fn a_shape_without_sites_is_refused_at_its_end_listing_those_with_some() {
    let error =
        run(json!({"doc": "d1", "items": [{"kind": "elbow", "from": {"shape": "256.3"}, "to": {"shape": "256.2"}}]}))
            .unwrap_err();
    assert_eq!(error.field(), Some("items[0].to.shape"));
    let options = error.way_out().unwrap().valid_options();
    assert!(options.contains(&Value::from("256.3")) && !options.contains(&Value::from("256.2")));
}

#[test]
fn an_id_twice_on_the_slide_cannot_be_glued_to() {
    let sited = |count| Sited::bare("256.3", Some("3"), count);
    assert!(sited(1).raw_id("f").is_ok());
    let error = sited(2).raw_id("f").unwrap_err();
    assert_eq!(
        error.message(),
        "256.3: its cNvPr id '3' is not unique on the slide, so a connector could not name it"
    );
}
