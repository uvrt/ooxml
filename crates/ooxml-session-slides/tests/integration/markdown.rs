//! Text written that holds the outline's Markdown (`**bold**`, `\*`, `1\.` at a line's
//! start), said in a warning as pptx-agent 0.1.27 says it (`MarkdownEscapeWarning`;
//! `markdown-0.1.json`, recorded from the frozen reference by
//! ph4-t2/scripts/ref_markdown_tools.py): `ppt_set_text` with text, a frame, paragraphs, on a
//! shape twice, on two shapes, in the notes (a notes page made too) and a cell;
//! `replace_text` in a shape, the notes and cells; real text (a Windows path, `x**a**y`)
//! passing; Markdown the replaced text already held passing. Each reply's warnings equal
//! 0.1's, in order.

use crate::common::{call, session};
use ooxml_session::DocKind;
use serde_json::{json, Value};
use std::sync::Arc;

const PLAN: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);
const NOTED: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/notes-by-pptx-agent-0.1.pptx");
const TABLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/table test.pptx");
const RECORDED: &str = include_str!("markdown-0.1.json");

#[test]
fn markdown_written_is_said_as_0_1_says_it() {
    let cases: Vec<Value> = serde_json::from_str(RECORDED).unwrap();
    assert_eq!(cases.len(), 16);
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
            assert_eq!(reply["ok"], json!(true), "{name} {tool}: {reply}");
            assert_eq!(reply["warnings"], given["warnings"], "{name} {tool}: {reply}");
        }
    }
}
