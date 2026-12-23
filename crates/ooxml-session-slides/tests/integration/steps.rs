//! Paragraphs and runs as targets, as pptx-agent 0.1.27 has them (`notes-steps-0.1.json`,
//! recorded from the frozen reference by ph4-t2/scripts/ref_notes_steps.py): each case's calls
//! run through a session; `ppt_format_text` on the speaker notes' paragraphs and runs compared
//! with 0.1's notes `p:txBody` bytes, and the refusals of `ppt_set_text` and
//! `ppt_format_text` on paragraph and run steps with 0.1's code, message, field and options.
//!
//! Cases marked `departs` depart on purpose, each with its reason: their code and field are
//! 0.1's, their message names the target and the whole text to write instead; where 0.1
//! failed inside (a table's paragraph), the step is refused as one the table does not know.

use crate::common::{call, session};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_session::DocKind;
use serde_json::{json, Value};
use std::sync::Arc;

const PLAN: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);
const NOTED: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/notes-by-pptx-agent-0.1.pptx");
const TABLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/table test.pptx");
/// 0.1's words for a paragraph that is not there, and today's: which are, counted from p0
/// (round 74).
const REWORDED: [(&str, &str); 6] = [
    ("has 0 paragraphs; no p0", "has no paragraphs, so no p0"),
    (
        "1 paragraphs; no p9",
        "1 paragraph, p0; no p9 (paragraphs count from p0)",
    ),
    (
        "1 paragraphs; no p7",
        "1 paragraph, p0; no p7 (paragraphs count from p0)",
    ),
    (
        "1 paragraphs; no p5",
        "1 paragraph, p0; no p5 (paragraphs count from p0)",
    ),
    ("1 runs; no r3", "1 run, r0; no r3 (runs count from r0)"),
    ("1 runs; no r4", "1 run, r0; no r4 (runs count from r0)"),
];
const RECORDED: &str = include_str!("notes-steps-0.1.json");

/// The notes placeholder's `p:txBody` in the saved deck.
fn notes_body(saved: &[u8]) -> String {
    let package = Package::open(Arc::from(saved), &Limits::default()).unwrap();
    let xml = package.read_saved("ppt/notesSlides/notesSlide1.xml").unwrap().unwrap();
    let xml = String::from_utf8(xml.to_vec()).unwrap();
    let shape = xml.split("<p:sp>").find(|s| s.contains(r#"type="body""#)).unwrap();
    let start = shape.find("<p:txBody>").unwrap();
    let end = shape.find("</p:txBody>").unwrap() + "</p:txBody>".len();
    shape[start..end].to_owned()
}

#[test]
fn paragraphs_and_runs_as_targets_are_as_0_1_has_them() {
    let recorded = REWORDED.iter().fold(RECORDED.to_owned(), |all, (said, now)| {
        assert!(all.contains(said), "{said}");
        all.replace(said, now)
    });
    let cases: Vec<Value> = serde_json::from_str(&recorded).unwrap();
    assert_eq!(cases.len(), 39);
    for case in &cases {
        let name = case["case"].as_str().unwrap();
        let bytes = match case["deck"].as_str().unwrap() {
            "noted" => NOTED,
            "table" => TABLE,
            _ => PLAN,
        };
        let s = session();
        let d = s.open(Arc::from(bytes), DocKind::Pptx, "plan.pptx").unwrap();
        let calls = case["calls"].as_array().unwrap();
        for (given, made) in case["replies"].as_array().unwrap().iter().zip(calls) {
            let tool = made[0].as_str().unwrap();
            let mut arguments = made[1].clone();
            arguments["doc"] = json!(d.to_string());
            let reply = call(&s, tool, arguments);
            assert_eq!(reply["ok"], given["ok"], "{name} {tool}: {reply}");
            if given["ok"] == json!(true) {
                assert_eq!(reply["changed"], given["changed"], "{name}: {reply}");
                continue;
            }
            let (mine, theirs) = (&reply["error"], &given["error"]);
            if theirs["code"] == json!("internal") {
                // 0.1 failed inside: refused as a step the table does not know
                assert_eq!(mine["code"], json!("not_found"), "{name}: {reply}");
                assert!(
                    mine["message"].as_str().unwrap().contains("cannot resolve 'p0'"),
                    "{name}: {reply}"
                );
                continue;
            }
            assert_eq!(mine["code"], theirs["code"], "{name}: {reply}");
            assert_eq!(mine["field"], theirs["field"], "{name}: {reply}");
            if case.get("departs").is_some() {
                let target = made[1]["items"][0]["target"].as_str().unwrap();
                let message = mine["message"].as_str().unwrap();
                assert!(message.starts_with(&format!("{target} is a ")), "{name}: {message}");
                assert!(!message.contains('<'), "{name}: {message}");
            } else {
                assert_eq!(mine["message"], theirs["message"], "{name}: {reply}");
                assert_eq!(mine["valid_options"], theirs["valid_options"], "{name}: {reply}");
            }
        }
        if let Some(body) = case.get("body") {
            assert_eq!(notes_body(&s.save(&d).unwrap()), body.as_str().unwrap(), "{name}");
        }
    }
}
