//! Records of where placed values came from, as every format keeps them (docx-agent's and
//! ooxml-edit's `provenance.py`: Word's text, table and chart records; later a deck's and a
//! workbook's).
//!
//! Owns: a record's text -- written as `ooxml_edit.provenance.dumps` writes it ([`dumps`])
//! and read as `loads` reads it ([`record`]) --, the record of a placement made of a
//! result's `data.from` ([`placement_record`]), and the rules a text's facts and labels
//! follow an edit by ([`facts`]), the one home of both for every format.
//!
//! Must not: know where a format keeps its records, or a format's types.
#![forbid(unsafe_code)]

pub mod facts;
mod json;

pub use json::dumps;

use serde_json::{Map, Value};

/// The version a record is written with (`ooxml_edit.provenance.VERSION`).
pub const VERSION: u64 = 1;

/// The record a text holds (`ooxml_edit.provenance.loads`): a JSON object with a whole
/// number `v` of at least 1; `None` for anything else.
#[must_use]
pub fn record(text: &str) -> Option<Map<String, Value>> {
    let Ok(Value::Object(found)) = serde_json::from_str::<Value>(text) else {
        return None;
    };
    found.get("v").and_then(Value::as_u64).filter(|v| *v >= 1)?;
    Some(found)
}

/// The record a document keeps of a placement (`ooxml_edit.provenance.record`): `placed`
/// (a result's `data.from`) without the session's document handle, its source without one,
/// and the name of the document the values came from where there is one (`document`); keys
/// whose value is `null` left out.
#[must_use]
pub fn placement_record(placed: &Map<String, Value>, document: Option<&str>) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("v".into(), Value::from(VERSION));
    let source = placed.get("source").and_then(Value::as_str).unwrap_or_default();
    let unqualified = source
        .split_once('/')
        .filter(|(d, _)| d.len() > 1 && d.starts_with('d') && d[1..].bytes().all(|c| c.is_ascii_digit()))
        .map_or(source, |(_, rest)| rest);
    out.insert("source".into(), Value::from(unqualified));
    if let Some(name) = document.filter(|n| !n.is_empty()) {
        out.insert("document".into(), Value::from(name));
    }
    for (key, value) in placed {
        if matches!(key.as_str(), "source" | "document" | "v" | "doc") || value.is_null() {
            continue;
        }
        out.insert(key.clone(), value.clone());
    }
    out
}
