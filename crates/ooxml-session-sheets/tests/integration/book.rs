use crate::common::{call, minimal, session, session_of};
use crate::frozen::opened;
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_session::{DocKind, Format};
use ooxml_session_sheets::{exports, SheetsFormat};
use ooxml_tools_sheets::config::{declarations, policy, FormatConfig, SessionConfig};
use serde_json::{json, Value};
use std::sync::Arc;

/// Every part of `saved` is the part of `given`, byte for byte, in the same order.
fn same_parts(given: &[u8], saved: &[u8]) {
    let given = Package::open(Arc::from(given), &Limits::default()).unwrap();
    let again = Package::open(Arc::from(saved), &Limits::default()).unwrap();
    assert_eq!(again.part_names(), given.part_names());
    for part in given.part_names() {
        assert_eq!(
            again.read_saved(&part).unwrap(),
            given.read_saved(&part).unwrap(),
            "{part}"
        );
    }
}

#[test]
fn every_frozen_workbook_opens_summarised_as_0_1_did_saves_byte_for_byte_and_closes() {
    let mut opened_here = 0;
    let mut refused = 0;
    for frozen in opened() {
        if declarations(&frozen.config["tables"]).unwrap().is_empty() && frozen.result["ok"] == json!(true) {
            let format = SheetsFormat::default();
            assert!(format.detect(&frozen.bytes, &frozen.name), "{}", frozen.case);
            let s = session();
            let d = s
                .open(Arc::from(frozen.bytes.as_slice()), DocKind::Xlsx, &frozen.name)
                .unwrap();
            let at = s.snapshot(&d).unwrap();
            let summary = s.format_doc(&d).unwrap().summary(at.any()).unwrap();
            assert_eq!(
                Value::Object(summary),
                frozen.result["data"]["summary"],
                "{}",
                frozen.case
            );
            same_parts(&frozen.bytes, &s.save(&d).unwrap());
            s.close(&d).unwrap();
            opened_here += 1;
        } else if frozen.result["error"]["code"] == json!("invalid_arguments") && frozen.name.contains(".xls") {
            let format = SheetsFormat::default();
            let words = match format.refused(&frozen.bytes, &frozen.name) {
                Some(words) => words,
                None => {
                    assert!(format.detect(&frozen.bytes, &frozen.name), "{}", frozen.case);
                    let s = session();
                    s.open(Arc::from(frozen.bytes.as_slice()), DocKind::Xlsx, &frozen.name)
                        .err()
                        .unwrap()
                        .to_string()
                }
            };
            assert_eq!(json!(words), frozen.result["error"]["message"], "{}", frozen.case);
            refused += 1;
        }
    }
    assert!(opened_here > 200, "{opened_here}");
    assert_eq!(refused, 3);
}

/// The forms open_document refuses until their ports: redacted terms (e2a-2).
const WAITING: [&str; 1] = ["open_document of a workbook with redacted terms"];

#[test]
fn every_frozen_configuration_opens_or_is_refused_as_0_1_did() {
    let (mut opened_here, mut refused, mut waiting) = (0, 0, 0);
    for frozen in opened() {
        let declared = declarations(&frozen.config["tables"]).unwrap();
        if declared.is_empty() {
            continue;
        }
        let s = session_of(SheetsFormat {
            config: FormatConfig {
                tables: declared,
                ..FormatConfig::default()
            },
        });
        let error = match s.open(Arc::from(frozen.bytes.as_slice()), DocKind::Xlsx, &frozen.name) {
            Ok(_) => {
                assert_eq!(frozen.result["ok"], json!(true), "{}", frozen.case);
                opened_here += 1;
                continue;
            }
            Err(error) => error.to_tool_error(),
        };
        if let Some(form) = error.not_supported_form() {
            assert!(WAITING.contains(&form), "{}: {form}", frozen.case);
            waiting += 1;
            continue;
        }
        let json = error.to_json();
        let expected = &frozen.result["error"];
        assert_eq!(json["code"], expected["code"], "{}", frozen.case);
        assert_eq!(json["message"], expected["message"], "{}", frozen.case);
        assert_eq!(json["details"]["code"], expected["details"]["code"], "{}", frozen.case);
        assert_eq!(json["details"]["path"], expected["details"]["path"], "{}", frozen.case);
        assert_eq!(json["valid_options"], expected["valid_options"], "{}", frozen.case);
        refused += 1;
    }
    assert!(
        opened_here + refused > 10,
        "{opened_here} opened, {refused} refused, {waiting} waiting"
    );
    assert!(refused >= 1, "{refused}");
}

#[test]
fn every_tool_is_refused_not_supported_and_changes_nothing() {
    let frozen = opened()
        .into_iter()
        .find(|o| o.result["ok"] == json!(true) && o.config.is_null())
        .unwrap();
    let s = session();
    let d = s
        .open(Arc::from(frozen.bytes.as_slice()), DocKind::Xlsx, &frozen.name)
        .unwrap();
    let mut asked = 0;
    for export in exports() {
        let name = export["name"].as_str().unwrap();
        if matches!(name, "undo" | "read_batch") {
            continue;
        }
        let reply = call(&s, name, minimal(&export, &d.to_string()));
        assert_eq!(reply["ok"], json!(false), "{name}: {reply}");
        let form = reply["error"]["details"]["not_supported"].as_str().unwrap_or_default();
        assert!(
            form.starts_with(name) && form.ends_with(" on a workbook"),
            "{name}: {reply}"
        );
        asked += 1;
    }
    assert_eq!(asked, 15);
    assert_eq!(s.snapshot(&d).unwrap().number(), 0);
    let undone = call(&s, "undo", json!({"doc": d.to_string()}));
    assert_eq!(undone["ok"], json!(false), "{undone}");
}

#[test]
fn a_source_in_a_workbook_is_served_where_excel_keeps_its_values_and_an_unknown_one_not_found() {
    let frozen = opened()
        .into_iter()
        .find(|o| {
            o.result["ok"] == json!(true)
                && o.config.is_null()
                && o.result["data"]["summary"]["tables"].as_u64().unwrap_or(0) > 0
        })
        .unwrap();
    let book = ooxml_sheets::Workbook::open(Arc::from(frozen.bytes.as_slice()), &Limits::default()).unwrap();
    let table = book
        .tables()
        .unwrap()
        .iter()
        .find(|t| t.area.is_some())
        .unwrap()
        .name
        .clone();
    let s = session();
    let d = s
        .open(Arc::from(frozen.bytes.as_slice()), DocKind::Xlsx, &frozen.name)
        .unwrap();
    let at = s.snapshot(&d).unwrap();
    let doc = s.format_doc(&d).unwrap();
    // a table it has, in any case, and a row of it: its rows as the reader reads them, or,
    // where Excel would not keep a saved value it holds, refused with the way out
    for address in [format!("t:{table}"), format!("t:{}/#1", table.to_lowercase())] {
        let parsed = match ooxml_sheets::address::parse_address(&address).unwrap() {
            ooxml_sheets::address::Address::Table(t) => t,
            other => panic!("{other:?}"),
        };
        let read = ooxml_sheets::source::read_source(&book, &parsed, &Default::default(), None).unwrap();
        let served = doc.source(at.any(), &address).unwrap();
        match (read.trusted(), served) {
            (Ok(rows), Ok(dataset)) => {
                assert_eq!(dataset.columns(), rows.columns.as_slice());
                assert_eq!(dataset.rows().len(), rows.rows.len());
            }
            (Err(stale), Err(error)) => {
                let error = error.to_json();
                assert_eq!(error["code"], "refused", "{error}");
                assert_eq!(error["message"], stale.message.as_str());
                assert_eq!(error["details"]["code"], "stale_saved_values");
                assert_eq!(error["valid_options"], json!([ooxml_session_sheets::RESAVE]), "{error}");
            }
            (read, served) => panic!("{address}: read {read:?}, served {served:?}"),
        }
    }
    // a table it does not have: not_found, naming those it has, as 0.1 said it
    let error = doc.source(at.any(), "t:Nope/#1").unwrap().unwrap_err().to_json();
    assert_eq!(error["code"], "not_found", "{error}");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.starts_with("no table, name or region t:Nope; there are ['t:"),
        "{message}"
    );
    assert_eq!(error["details"]["what"], "table");
    let format = SheetsFormat::default();
    assert_eq!(format.source_prefixes(), vec!["t:".to_owned()]);
}

#[test]
fn a_sessions_own_declarations_and_policy_stand_in_for_the_formats() {
    let frozen = opened()
        .into_iter()
        .find(|o| o.result["ok"] == json!(true) && o.config.is_null())
        .unwrap();
    let open = |config: SessionConfig| {
        let s = session();
        s.format_settings().set(DocKind::Xlsx, Arc::new(config));
        s.open(Arc::from(frozen.bytes.as_slice()), DocKind::Xlsx, &frozen.name)
            .err()
            .map(|e| e.to_tool_error().not_supported_form().map(str::to_owned))
    };
    // the session declares none in place of the format's: opened
    let none = SessionConfig {
        tables: Some(Vec::new()),
        policies: Vec::new(),
    };
    assert_eq!(open(none), None);
    let declared = SessionConfig {
        tables: Some(declarations(&json!({"name": "sales", "sheets": "Sales"})).unwrap()),
        policies: Vec::new(),
    };
    assert_eq!(open(declared.clone()), None);
    // a declared table is a value source, after the Excel tables the workbook shows
    let s = session();
    s.format_settings().set(DocKind::Xlsx, Arc::new(declared));
    let d = s
        .open(Arc::from(frozen.bytes.as_slice()), DocKind::Xlsx, &frozen.name)
        .unwrap();
    let at = s.snapshot(&d).unwrap();
    let sources = s.format_doc(&d).unwrap().value_sources(at.any()).unwrap();
    assert_eq!(sources.last().map(String::as_str), Some("t:sales"), "{sources:?}");
    let redacted = SessionConfig {
        tables: Some(declarations(&json!([{"redact": ["Acme"], "with": "[redacted]"}])).unwrap()),
        policies: Vec::new(),
    };
    assert_eq!(open(redacted), Some(Some(WAITING[0].to_owned())));
    let cleaned = SessionConfig {
        tables: Some(
            declarations(&json!({"name": "sales", "sheets": "Sales",
                "fields": [{"column": "A", "clean": {"collapse_space": true}}]}))
            .unwrap(),
        ),
        policies: Vec::new(),
    };
    // cleaned columns open, and are served cleaned (e2a-1b)
    assert_eq!(open(cleaned), None);
    let written = SessionConfig {
        tables: None,
        policies: vec![policy(&json!({"cells": []})).unwrap()],
    };
    assert_eq!(
        open(written),
        Some(Some("open_document of a workbook with a write policy".to_owned()))
    );
}
