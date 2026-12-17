//! A new deck and its properties as pptx-agent 0.1.27 makes and sets them
//! (ph4-t2/t5e/ref/ref_new.py, new-0.1.json): `new_document` blank (16:9 and 4:3, en-US and
//! nl-NL) and from made-up templates (a deck, a template, sections, a custom show, a
//! thumbnail, properties of its own, resized, macro-enabled), then `set_properties`; each
//! reply, and every part of the deck made (or each part the steps changed), byte for byte.
//! This is also the check that `ooxml-slides/data/blank` still makes 0.1's deck.

use crate::common::{call, session};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};
use ooxml_session::{DocId, DocKind, Format, NewDocument, Session};
use ooxml_session_slides::SlidesFormat;
use ooxml_tools::TryCall;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const REFERENCE: &str = include_str!("new-0.1.json");
/// The reference's template blobs and starting decks.
const FILES: [(&str, &[u8]); 8] = [
    ("template.pptx", include_bytes!("new-template.pptx")),
    ("template.potx", include_bytes!("new-template.potx")),
    ("extras.potx", include_bytes!("new-extras.potx")),
    ("authored.pptx", include_bytes!("new-authored.pptx")),
    ("macro.potm", include_bytes!("new-macro.potm")),
    ("blank.potx", include_bytes!("new-blank.potx")),
    ("template", include_bytes!("new-template.pptx")),
    ("nocore", include_bytes!("new-nocore.pptx")),
];
/// The reference session's clock.
const CREATED: &str = "2026-01-05T09:00:00Z";

fn file(name: &str) -> &'static [u8] {
    FILES.iter().find(|(n, _)| *n == name).unwrap().1
}

/// `new_document` as the host runs it: the format's bytes opened, the format's reply.
fn new_document(s: &Session, arguments: &Value, case: &Value) -> Result<(DocId, Value), Value> {
    let text = |key: &str| arguments[key].as_str();
    let template = text("template_blob").map(|handle| match case["blobs"][handle].as_str() {
        Some(name) => file(name),
        None => panic!("{handle}: the host refuses a blob it does not have"),
    });
    let locale = case["locale"].as_str().map(|language| ooxml_numfmt::Locale {
        decimal_separator: ',',
        thousands_separator: '.',
        date_order: "dmy".into(),
        language: language.to_owned().into(),
        list_separator: ';',
    });
    let retry = TryCall {
        tool: "new_document".to_owned(),
        arguments: arguments.as_object().unwrap().clone(),
        fill: Vec::new(),
    };
    let made = NewDocument {
        size: text("size"),
        title: text("title"),
        author: text("author"),
        template,
        created: CREATED,
        locale: locale.as_ref(),
        retry: &retry,
    };
    let bytes = SlidesFormat::new(repo_office_tables())
        .new_document(&made, &s.open_env())
        .map_err(|e| e.to_json())?;
    let name = text("name").unwrap_or("new.pptx");
    let id = s.open(Arc::from(bytes), DocKind::Pptx, name).unwrap();
    let opened = s.snapshot(&id).unwrap();
    let (summary, data) = s
        .format_doc(&id)
        .unwrap()
        .made(opened.any(), &id.to_string(), &serde_json::Map::new())
        .unwrap();
    Ok((id, json!({"ok": true, "summary": summary, "data": data})))
}

#[test]
fn a_new_deck_and_its_properties_are_made_as_0_1_makes_them() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    assert_eq!(cases.len(), 32);
    for case in &cases {
        let name = case["case"].as_str().unwrap();
        if name == "template of no blob" {
            continue; // the host's refusal (crates/ooxml-host), before a format is asked
        }
        let s = session();
        let mut doc: Option<DocId> = None;
        let mut start: Option<Vec<u8>> = None;
        if let Some(deck) = case["deck"].as_str() {
            let id = s.open(Arc::from(file(deck)), DocKind::Pptx, "target.pptx").unwrap();
            start = Some(s.save(&id).unwrap());
            doc = Some(id);
        }
        let steps = case["steps"].as_array().unwrap();
        for (index, (step, want)) in steps.iter().zip(case["replies"].as_array().unwrap()).enumerate() {
            let at = format!("{name} step {index}");
            let arguments = &step["arguments"];
            let got = if step["tool"] == "new_document" {
                match new_document(&s, arguments, case) {
                    Ok((id, reply)) => {
                        doc = Some(id);
                        reply
                    }
                    Err(error) => json!({"ok": false, "error": error}),
                }
            } else {
                call(&s, step["tool"].as_str().unwrap(), arguments.clone())
            };
            assert_eq!(got["ok"], want["ok"], "{at}: {got}");
            if want["ok"] == json!(false) {
                for key in ["code", "message", "field"] {
                    assert_eq!(got["error"].get(key), want["error"].get(key), "{at}: {key}");
                }
                // where 0.1 offered none, the way out is the Rust host's (rule 2)
                if want["error"]["valid_options"] != json!([]) {
                    assert_eq!(got["error"]["valid_options"], want["error"]["valid_options"], "{at}");
                }
                continue;
            }
            for key in ["summary", "data"] {
                assert_eq!(got[key], want[key], "{at}: {key}");
            }
        }
        let end = doc.map(|d| s.save(&d).unwrap()).or_else(|| start.clone());
        assert_eq!(
            compact(end.as_deref(), start.as_deref()),
            case["parts"],
            "{name}: parts"
        );
    }
}

/// A package's parts by name.
fn parts_of(bytes: Option<&[u8]>) -> BTreeMap<String, Vec<u8>> {
    let Some(bytes) = bytes else {
        return BTreeMap::new();
    };
    let package = Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    package
        .part_names()
        .into_iter()
        .map(|p| {
            let data = package.read(&p).unwrap().unwrap().to_vec();
            (p, data)
        })
        .collect()
}

/// The parts of `end` against `start`, as ref_new.py's `compact` lists them.
fn compact(end: Option<&[u8]>, start: Option<&[u8]>) -> Value {
    let (before, after) = (parts_of(start), parts_of(end));
    let names = |m: &BTreeMap<String, Vec<u8>>| m.keys().cloned().collect::<BTreeSet<String>>();
    let mut out = Map::new();
    out.insert(
        "added".into(),
        json!(names(&after).difference(&names(&before)).collect::<Vec<_>>()),
    );
    out.insert(
        "removed".into(),
        json!(names(&before).difference(&names(&after)).collect::<Vec<_>>()),
    );
    for (name, data) in &after {
        if before.get(name) == Some(data) {
            continue;
        }
        let text = String::from_utf8_lossy(data).into_owned();
        let value = if name == "[Content_Types].xml" {
            let then = before
                .get(name)
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            let (now, had) = (
                pieces(&text, "<Override PartName=\""),
                pieces(&then, "<Override PartName=\""),
            );
            let pair = |s: &String| {
                let mut p = s.split('"');
                let part = p.next().unwrap_or_default().to_owned();
                json!([part, p.nth(1).unwrap_or_default()])
            };
            let mut got = json!({
                "added": now.difference(&had).map(pair).collect::<Vec<_>>(),
                "removed": had.difference(&now).map(pair).collect::<Vec<_>>(),
            });
            let defaults = |t: &str| -> Vec<String> {
                t.split("<Default ")
                    .skip(1)
                    .map(|d| format!("<Default {}/>", d.split("/>").next().unwrap()))
                    .collect()
            };
            let old = defaults(&then);
            let new = defaults(&text);
            if new != old {
                got["defaults"] = json!(new.into_iter().filter(|d| !old.contains(d)).collect::<Vec<_>>());
            }
            got
        } else if name.ends_with(".rels") {
            let mut rels: Vec<Value> = text
                .split("<Relationship Id=\"")
                .skip(1)
                .map(|r| {
                    let mut f = r.split('"');
                    let id = f.next().unwrap();
                    json!([id, f.nth(1).unwrap(), f.nth(1).unwrap()])
                })
                .collect();
            rels.sort_by_key(ToString::to_string);
            Value::from(rels)
        } else {
            let hex: String = ooxml_base::sha256::sha256(data)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            json!({"sha256": hex, "len": data.len()})
        };
        out.insert(name.clone(), value);
    }
    Value::Object(out)
}

/// What follows each `marker` in `text` up to the element's end, as a set.
fn pieces(text: &str, marker: &str) -> BTreeSet<String> {
    text.split(marker)
        .skip(1)
        .map(|p| p.split("/>").next().unwrap_or_default().to_owned())
        .collect()
}
