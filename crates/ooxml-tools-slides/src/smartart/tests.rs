#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::edit_smartart;
use crate::call::DeckCall;
use crate::recorder::Recorder;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_tools::{Outcome, ToolArgs, ToolError};
use ooxml_tools_shared::EditSmartArt;
use serde_json::{json, Value};
use std::sync::Arc;

/// test_chart_cases' smartart.pptx: a three-node list (256.3) and a two-level list (257.3),
/// each with its cached drawing.
const SMARTART: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/e1258408478858ac17395b476a206a3b81bc83a2f77531076c4e5cd3a9009fe5.pptx"
);
/// 0.1.27's `edit_smartart` on smartart.pptx and variants of it (ph4-t2/t6d/ref/ref_smartart.py,
/// compacted by compact.py): each case's steps and replies, and the parts its last step left
/// -- the part names, the slides' relationships, the diagram content types, each diagram part
/// as its sha256 and length.
const REFERENCE: &str = include_str!("smartart-0.1.json");

const DATA: &str = "ppt/diagrams/data1.xml";
const PLAN: &str =
    r#"<dgm:prSet phldrT="[Text]"/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Plan"#;

/// The deck `name` of the reference script (`DECKS`): smartart.pptx, or a variant of it.
fn deck(name: &str) -> Package {
    let package = Package::open(Arc::from(SMARTART), &Limits::default()).unwrap();
    let text = |part: &str| String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let changed = |part: &str, old: &str, new: &str| {
        let before = text(part);
        assert!(before.contains(old), "{part}: {old}");
        package.with_bytes(part, Arc::from(before.replacen(old, new, 1).into_bytes()))
    };
    match name {
        "deck" => package,
        "stale" => changed("ppt/diagrams/drawing1.xml", ">Plan<", ">Plan!<"),
        "bare" => changed(
            DATA,
            &format!("{PLAN}</a:t></a:r></a:p></dgm:t>"),
            r#"<dgm:prSet phldrT="[Text]" phldr="1"/><dgm:spPr/>"#,
        ),
        "unrelated" => changed(
            "ppt/slides/_rels/slide1.xml.rels",
            r#"<Relationship Id="rId6" Type="http://schemas.microsoft.com/office/2007/relationships/diagramDrawing" Target="../diagrams/drawing1.xml"/>"#,
            "",
        ),
        "undrawn" => {
            let data = text(DATA);
            let start = data.find("<dgm:extLst>").unwrap();
            let end = data.find("</dgm:extLst>").unwrap() + "</dgm:extLst>".len();
            changed(DATA, &data[start..end], "")
        }
        "placeholder" => changed(
            DATA,
            PLAN,
            &PLAN.replace(r#"phldrT="[Text]""#, r#"phldrT="[Text]" phldr="1""#),
        ),
        other => panic!("no deck {other}"),
    }
}

/// One step on `package`: its reply as 0.1's to_json gives the fields compared, and the
/// package as the step left it.
fn step(package: &Package, arguments: &Value) -> (Result<Value, ToolError>, Package) {
    let deck = Deck::read(package.clone()).unwrap();
    let recorder = Recorder::new(package.clone());
    let given = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        editor: Some(&recorder),
        ..DeckCall::bare(&deck, "edit_smartart", &given)
    };
    let reply = EditSmartArt::accept(arguments.clone(), Some("pptx")).and_then(|(args, _)| {
        let result = edit_smartart(&args, &call);
        match result.outcome {
            Outcome::Done(done) => Ok(
                json!({"summary": done.summary, "data": done.data, "changed": done.changed,
                      "created": done.created, "warnings": result.warnings}),
            ),
            Outcome::Failed(error) => Err(error),
        }
    });
    let mut after = package.clone();
    if reply.is_ok() {
        for (name, bytes) in recorder.parts() {
            after = match bytes {
                Some(bytes) => after.with_bytes(&name, Arc::from(bytes)),
                None => after.without(&name).unwrap(),
            };
        }
    }
    (reply, after)
}

fn sha(bytes: &[u8]) -> Value {
    let hex: String = ooxml_base::sha256::sha256(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    json!({"sha256": hex, "len": bytes.len()})
}

#[test]
fn smartart_is_edited_on_a_deck_as_0_1_does() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let mut package = deck(case["deck"].as_str().unwrap());
        for (index, (arguments, expected)) in case["steps"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["replies"].as_array().unwrap())
            .enumerate()
        {
            let at = format!("{name} step {index}");
            let (reply, after) = step(&package, arguments);
            package = after;
            if expected["ok"] == json!(false) {
                let error = reply.err().unwrap_or_else(|| panic!("{at}: not refused"));
                let want = &expected["error"];
                assert_eq!(error.message(), want["message"].as_str().unwrap(), "{at}");
                assert_eq!(error.code().as_str(), want["code"].as_str().unwrap(), "{at}");
                assert_eq!(error.field(), want["field"].as_str(), "{at}");
                let options = error.way_out().map(|w| w.valid_options().to_vec()).unwrap_or_default();
                let wanted = want["valid_options"].as_array().unwrap();
                // where 0.1 offered none, the way out is the Rust host's (rule 2)
                if !wanted.is_empty() {
                    assert_eq!(&options, wanted, "{at}");
                }
                continue;
            }
            let reply = reply.unwrap_or_else(|e| panic!("{at}: {}", e.message()));
            for key in ["summary", "data", "changed", "created", "warnings"] {
                assert_eq!(reply[key], expected[key], "{at}: {key}");
            }
        }
        parts_as_0_1_left_them(name, &package, &case["parts"]);
    }
}

/// The cases that empty a text the drawing shows.
const EMPTIED: [&str; 3] = ["set_text_empty", "set_text_none", "placeholder_empty"];

/// The parts a case's last step left, as the reference lists them.
fn parts_as_0_1_left_them(name: &str, package: &Package, parts: &Value) {
    for (part, want) in parts.as_object().unwrap() {
        let at = format!("{name}: {part}");
        match part.as_str() {
            "names" => {
                let mut names = package.part_names();
                names.sort();
                assert_eq!(json!(names), *want, "{at}");
            }
            "[Content_Types].xml" => {
                let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
                let mut found: Vec<&str> = text
                    .split(r#"<Override PartName=""#)
                    .skip(1)
                    .filter_map(|t| t.split('"').next())
                    .filter(|t| t.starts_with("/ppt/diagrams/"))
                    .collect();
                found.sort_unstable();
                assert_eq!(json!(found), *want, "{at}");
            }
            p if p.ends_with(".rels") => {
                let source = p.replace("/_rels/", "/").trim_end_matches(".rels").to_owned();
                let rels = package.relationships(&source).unwrap();
                let mut listed: Vec<Value> = rels.iter().map(|r| json!([r.id, r.rel_type, r.target])).collect();
                listed.sort_by_key(ToString::to_string);
                assert_eq!(Value::from(listed), *want, "{at}");
            }
            p => {
                let mut bytes = package.read(p).unwrap().unwrap().to_vec();
                if EMPTIED.contains(&name) && p == "ppt/diagrams/drawing1.xml" {
                    // it keeps its size on its end, which 0.1 left out; the rest is 0.1's
                    let end = r#"<a:endParaRPr lang="en-US" sz="6500" kern="1200"/>"#;
                    let text = String::from_utf8(bytes).unwrap();
                    assert_eq!(text.matches(end).count(), 1, "{at}");
                    bytes = text.replace(end, "").into_bytes();
                }
                if sha(&bytes) != *want {
                    panic!("{at}: {}", String::from_utf8_lossy(&bytes));
                }
            }
        }
    }
}
