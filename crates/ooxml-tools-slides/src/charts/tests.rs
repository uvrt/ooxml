#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{edit_chart, edit_chart_read};
use crate::call::DeckCall;
use crate::recorder::Recorder;
use crate::shapes::one_stamp_prefix;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_tools::{Outcome, ToolArgs, ToolError};
use ooxml_tools_chart::{ChartAction, EditChart};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// test_touched's plan.pptx (three slides).
const PLAN: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);
/// 0.1.27's `edit_chart` on plan.pptx (ph4-t2/t6/ref/ref_edit_chart.py, compacted by
/// compact.py): each case's steps and replies, and the parts its last step left -- the frames
/// added, the relationships, the chart content types, each chart part and workbook sheet as
/// its sha256 and length.
const REFERENCE: &str = include_str!("edit_chart-0.1.json");

struct Never;
impl ooxml_base::Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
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
        ..DeckCall::bare(&deck, "edit_chart", &given)
    };
    let reply = EditChart::accept(arguments.clone(), Some("pptx")).and_then(|(args, _)| {
        if args.action == ChartAction::Read {
            return edit_chart_read(&args, &call, &Never).map(|done| {
                json!({"summary": done.summary, "data": done.data, "changed": done.changed,
                       "created": done.created, "warnings": [], "refs": {}})
            });
        }
        let result = edit_chart(&args, &call);
        match result.outcome {
            Outcome::Done(done) => {
                let refs: Map<String, Value> = done.refs.into_iter().map(|(k, v)| (k, Value::from(v))).collect();
                Ok(
                    json!({"summary": done.summary, "data": done.data, "changed": done.changed,
                          "created": done.created, "warnings": result.warnings, "refs": refs}),
                )
            }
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

/// `$name` in a target as the host resolves it, from the refs the steps before made.
fn resolved(arguments: &Value, refs: &Map<String, Value>) -> Value {
    let mut arguments = arguments.clone();
    if let Some(name) = arguments["target"].as_str().and_then(|t| t.strip_prefix('$')) {
        arguments["target"] = refs[name].clone();
    }
    arguments
}

fn sha(bytes: &[u8]) -> Value {
    let hex: String = ooxml_base::sha256::sha256(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    json!({"sha256": hex, "len": bytes.len()})
}

/// A workbook's first sheet as the reference lists it: `{cell: value}`, each shared string
/// resolved, a number as its text. (0.1 keeps the shared strings no cell uses any more; the
/// Rust writer drops them, as Excel's save does: compared by what the cells hold.)
fn cells(book: &[u8]) -> Value {
    let inner = Package::open(Arc::from(book), &Limits::default()).unwrap();
    let strings: Vec<String> = inner
        .tree("xl/sharedStrings.xml")
        .unwrap()
        .map(|tree| {
            tree.root()
                .child_elements()
                .map(|si| {
                    // its text, or its runs' texts
                    let runs = std::iter::once(si.as_ref()).chain(si.child_elements().map(AsRef::as_ref));
                    runs.filter_map(|r| ooxml_xml::view::child(r, "t"))
                        .map(ooxml_xml::view::text)
                        .collect()
                })
                .collect()
        })
        .unwrap_or_default();
    let sheet = inner.tree("xl/worksheets/sheet1.xml").unwrap().unwrap();
    let mut out = Map::new();
    let data = ooxml_xml::view::child(sheet.root(), "sheetData").unwrap();
    for row in data.child_elements() {
        for cell in row.child_elements() {
            let Some(value) = ooxml_xml::view::child(cell, "v").map(ooxml_xml::view::text) else {
                continue;
            };
            let shown = if ooxml_xml::view::attr(cell, "t") == Some("s") {
                strings[value.parse::<usize>().unwrap()].clone()
            } else {
                value
            };
            out.insert(ooxml_xml::view::attr(cell, "r").unwrap().to_owned(), Value::from(shown));
        }
    }
    Value::Object(out)
}

/// The relationships of `part` as the reference lists them: (id, type, target), sorted.
fn relationships(package: &Package, part: &str) -> Value {
    let Ok(rels) = package.relationships(part) else {
        return Value::Null;
    };
    let mut listed: Vec<Value> = rels.iter().map(|r| json!([r.id, r.rel_type, r.target])).collect();
    listed.sort_by_key(ToString::to_string);
    Value::from(listed)
}

#[test]
fn charts_are_added_and_edited_on_a_deck_as_0_1_does() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let mut package = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
        let mut refs = Map::new();
        for (index, (arguments, expected)) in case["steps"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["replies"].as_array().unwrap())
            .enumerate()
        {
            let at = format!("{name} step {index}");
            let (reply, after) = step(&package, &resolved(arguments, &refs));
            package = after;
            if expected["ok"] == json!(false) {
                let error = reply.err().unwrap_or_else(|| panic!("{at}: not refused"));
                assert_eq!(error.message(), expected["error"]["message"].as_str().unwrap(), "{at}");
                assert_eq!(
                    error.code().as_str(),
                    expected["error"]["code"].as_str().unwrap(),
                    "{at}"
                );
                assert_eq!(error.field(), expected["error"]["field"].as_str(), "{at}");
                continue;
            }
            let reply = reply.unwrap_or_else(|e| panic!("{at}: {}", e.message()));
            for key in ["summary", "data", "changed", "created", "warnings", "refs"] {
                let want = expected.get(key).cloned().unwrap_or_else(|| json!({}));
                assert_eq!(reply[key], want, "{at}: {key}");
            }
            if let Some(made) = reply["refs"].as_object() {
                refs.extend(made.clone());
            }
        }
        parts_as_0_1_left_them(name, &package, &case["parts"]);
    }
}

/// The parts a case's last step leaves otherwise than 0.1 left them, by decision: (case, part,
/// what the part holds instead, the decision id).
const DECIDED: &[(&str, &str, &str, &str)] = &[
    // 0.1's set_legend left a shown legend where it was (and said changed): moved to the left
    (
        "legend",
        "ppt/charts/chart1.xml",
        r#"<c:legend><c:legendPos val="l"/>"#,
        "chart-legend-moves-2026-12-10",
    ),
];

/// The parts a case's last step left, as the reference lists them.
fn parts_as_0_1_left_them(name: &str, package: &Package, parts: &Value) {
    for (part, want) in parts.as_object().unwrap() {
        let at = format!("{name}: {part}");
        match part.as_str() {
            "names" => {
                let names: Vec<String> = package
                    .part_names()
                    .into_iter()
                    .filter(|n| n.starts_with("ppt/charts/") || n.starts_with("ppt/embeddings/"))
                    .collect();
                assert_eq!(json!(names), *want, "{at}");
            }
            "[Content_Types].xml" => {
                let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
                let mut found: Vec<&str> = text
                    .split('<')
                    .filter(|t| t.starts_with("Default ") || t.starts_with("Override "))
                    .filter(|t| t.contains("chart") || t.contains("spreadsheetml") || t.contains("xlsx"))
                    .collect();
                found.sort_unstable();
                let found: Vec<String> = found.iter().map(|t| format!("<{}", t.trim_end())).collect();
                assert_eq!(json!(found), *want, "{at}");
            }
            p if p.ends_with(".rels") => {
                let source = p.replace("/_rels/", "/").trim_end_matches(".rels").to_owned();
                assert_eq!(relationships(package, &source), *want, "{at}");
            }
            p if p.starts_with("ppt/slides/") => {
                let text = String::from_utf8(package.read(p).unwrap().unwrap().to_vec()).unwrap();
                let frames = text
                    .find("<p:graphicFrame")
                    .map(|at| one_stamp_prefix(&text[at..text.find("</p:spTree>").unwrap()]));
                assert_eq!(
                    frames.as_deref(),
                    want.as_str().map(one_stamp_prefix).as_deref(),
                    "{at}"
                );
            }
            p if p.starts_with("ppt/embeddings/") => {
                let book = package.read(p).unwrap().unwrap();
                assert_eq!(cells(&book), *want, "{at}");
            }
            p => {
                let bytes = package.read(p).unwrap().unwrap();
                if let Some((_, _, holds, _)) = DECIDED.iter().find(|(case, part, ..)| *case == name && *part == p) {
                    // a part 0.1 left otherwise, by decision: what it holds instead
                    let text = String::from_utf8(bytes.to_vec()).unwrap();
                    assert!(text.contains(holds), "{at}: {text}");
                    continue;
                }
                assert_eq!(sha(&bytes), *want, "{at}");
            }
        }
    }
}
