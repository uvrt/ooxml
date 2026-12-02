use ooxml_tools_sheets::config::{declarations, policy, CleanOn, ConfigError, Declared, TableType};
use serde_json::{json, Value};
use std::path::Path;

fn error(e: &ConfigError) -> Value {
    json!({"code": e.code, "path": e.path, "message": e.message, "valid_options": e.valid_options})
}

fn declared(specs: &[Declared]) -> Value {
    let out: Vec<Value> = specs
        .iter()
        .map(|spec| match spec {
            Declared::Table(s) => json!({
                "table": s.path, "name": s.name, "sheets": s.sheets,
                "type": match s.kind { TableType::Rows => "rows", TableType::KeyValue => "key_value" },
                "header_row": s.header_row, "first_row": s.first_row, "last_row": s.last_row,
                "columns": s.columns.map(|(a, b)| vec![a, b]), "key": s.key, "description": s.description,
                "optional": s.optional, "header_match": s.header_match,
                "header_within": s.header_within.map(|(a, b)| vec![a, b]), "capacity": s.capacity,
                "fields": s.fields.iter().map(|x| json!({
                    "path": x.path, "header": x.header, "column": x.column, "id": x.id,
                    "description": x.description, "hidden": x.hidden, "from_field": x.from_field,
                    "clean": x.clean.as_ref().map(|c| json!({
                        "strip": c.strip, "extract": c.extract, "after": c.after, "split": c.split,
                        "collapse_space": c.collapse_space,
                        "on": match c.on { CleanOn::Text => "text", CleanOn::Shown => "shown" },
                    })),
                })).collect::<Vec<_>>(),
            }),
            Declared::Hidden(h) => json!({"hidden": h.path, "sheets": h.sheets, "optional": h.optional}),
            Declared::Redact(r) => json!({
                "redact": r.path, "terms": r.terms, "with": r.with, "whole_words": r.whole_words,
            }),
        })
        .collect();
    Value::Array(out)
}

#[test]
fn every_form_is_answered_as_xlsx_agent_answers_it() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/config.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut differ = Vec::new();
    for case in &cases {
        let have = if let Some(given) = case.get("declarations") {
            match declarations(given) {
                Ok(specs) => json!({"declarations": given, "ok": declared(&specs)}),
                Err(e) => json!({"declarations": given, "error": error(&e)}),
            }
        } else {
            let given = &case["policy"];
            match policy(given) {
                Ok(p) => json!({"policy": given, "ok": {
                    "cells": p.cells,
                    "tables": p.tables.iter().map(|t| {
                        let mut out = json!({"table": t.table});
                        if let Some(columns) = &t.columns { out["columns"] = json!(columns); }
                        if t.new_rows { out["new_rows"] = json!(true); }
                        out
                    }).collect::<Vec<_>>(),
                    "formulas": p.formulas, "replace_formulas": p.replace_formulas,
                }}),
                Err(e) => json!({"policy": given, "error": error(&e)}),
            }
        };
        if &have != case {
            differ.push(format!("want {case}\nhave {have}"));
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {} differ:\n{}",
        differ.len(),
        cases.len(),
        differ.join("\n\n")
    );
    assert!(cases.len() > 150);
}
