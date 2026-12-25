use crate::common::{call, minimal, session, session_of};
use crate::frozen::opened;
use ooxml_base::Limits;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::Package;
use ooxml_session::{DocKind, Format};
use ooxml_session_sheets::{exports, SheetsFormat};
use ooxml_tools_sheets::config::{declarations, policy, Declared, FormatConfig, SessionConfig};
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
            let format = SheetsFormat::new(repo_office_tables());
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
            let format = SheetsFormat::new(repo_office_tables());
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

#[test]
fn every_frozen_configuration_opens_or_is_refused_as_0_1_did() {
    let (mut opened_here, mut refused, mut redacting) = (0, 0, 0);
    for frozen in opened() {
        let declared = declarations(&frozen.config["tables"]).unwrap();
        if declared.is_empty() {
            continue;
        }
        redacting += usize::from(declared.iter().any(|d| matches!(d, Declared::Redact(_))));
        let s = session_of(SheetsFormat {
            config: FormatConfig {
                tables: declared,
                ..FormatConfig::default()
            },
            office: repo_office_tables(),
        });
        let error = match s.open(Arc::from(frozen.bytes.as_slice()), DocKind::Xlsx, &frozen.name) {
            Ok(_) => {
                assert_eq!(frozen.result["ok"], json!(true), "{}", frozen.case);
                opened_here += 1;
                continue;
            }
            Err(error) => error.to_tool_error(),
        };
        assert_eq!(error.not_supported_form(), None, "{}", frozen.case);
        let json = error.to_json();
        let expected = &frozen.result["error"];
        assert_eq!(json["code"], expected["code"], "{}", frozen.case);
        assert_eq!(json["message"], expected["message"], "{}", frozen.case);
        assert_eq!(json["details"]["code"], expected["details"]["code"], "{}", frozen.case);
        assert_eq!(json["details"]["path"], expected["details"]["path"], "{}", frozen.case);
        assert_eq!(json["valid_options"], expected["valid_options"], "{}", frozen.case);
        refused += 1;
    }
    assert!(opened_here + refused > 10, "{opened_here} opened, {refused} refused");
    assert!(refused >= 1, "{refused}");
    assert!(redacting >= 3, "{redacting}");
}

#[test]
fn every_tool_not_ported_is_refused_not_supported_and_changes_nothing() {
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
        // xlsx_read (E2b-2), xlsx_profile (E2b-4), describe (E2b-5), find_text (E2b-6),
        // xlsx_trace (E2b-7), xlsx_query (E3-1), xlsx_derive (E3-3b), xlsx_record_values (E3-3c), xlsx_validate_data (E4a), xlsx_compare (E4b-1), xlsx_set_cells (E5-1a), save_document (E5-2a), xlsx_manage_sheets (E5-3a,
        // E5-3b), xlsx_write_table (E5-4b) and xlsx_format (ph4-xf PR1, PR2) are ported: the frozen streams and the differentials prove it;
        // set_properties is served since round 61 (sheet_ops.rs), xlsx_rows_columns since r61-rows
        // (rows_columns.rs).
        if matches!(
            name,
            "undo"
                | "read_batch"
                | "xlsx_read"
                | "xlsx_profile"
                | "describe"
                | "find_text"
                | "xlsx_trace"
                | "xlsx_query"
                | "xlsx_derive"
                | "xlsx_record_values"
                | "xlsx_validate_data"
                | "xlsx_compare"
                | "xlsx_set_cells"
                | "save_document"
                | "xlsx_manage_sheets"
                | "xlsx_write_table"
                | "xlsx_format"
                | "set_properties"
                | "xlsx_rows_columns"
        ) {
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
    assert_eq!(asked, 0);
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
    // a table it has, in any case, and a row of it: its rows as the reader reads them, saved
    // values Excel would not keep served and said once (`stale-saved-values-served-2026-12-12`)
    for address in [format!("t:{table}"), format!("t:{}/#1", table.to_lowercase())] {
        let parsed = match ooxml_sheets::address::parse_address(&address).unwrap() {
            ooxml_sheets::address::Address::Table(t) => t,
            other => panic!("{other:?}"),
        };
        let read = ooxml_sheets::source::read_source(&book, &parsed, &Default::default(), None).unwrap();
        let dataset = doc
            .source(
                at.any(),
                &address,
                ooxml_session::SourceRead {
                    cancel: &ooxml_base::NeverCancel,
                    now: None,
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(dataset.columns(), read.columns.as_slice());
        assert_eq!(dataset.rows().len(), read.rows.len());
        let said = dataset
            .warnings()
            .iter()
            .filter(|w| w.contains("served unverified saved values"))
            .count();
        assert_eq!(
            said,
            usize::from(read.unverified.is_some()),
            "{address}: {:?}",
            dataset.warnings()
        );
    }
    // a table it does not have: not_found, naming those it has, as 0.1 said it
    let error = doc
        .source(
            at.any(),
            "t:Nope/#1",
            ooxml_session::SourceRead {
                cancel: &ooxml_base::NeverCancel,
                now: None,
            },
        )
        .unwrap()
        .unwrap_err()
        .to_json();
    assert_eq!(error["code"], "not_found", "{error}");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.starts_with("no table, name or region t:Nope; there are ['t:"),
        "{message}"
    );
    assert_eq!(error["details"]["what"], "table");
    let format = SheetsFormat::new(repo_office_tables());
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
    // terms redacted open, every text the workbook gives redacted (e2a-2)
    assert_eq!(open(redacted), None);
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
    // a write policy is checked against the workbook as it opens (e2a-2): one that lets
    // nothing be written opens; one naming a sheet the workbook lacks is refused
    let written = SessionConfig {
        tables: None,
        policies: vec![policy(&json!({"cells": []})).unwrap()],
    };
    assert_eq!(open(written), None);
    let s = session();
    let elsewhere = SessionConfig {
        tables: None,
        policies: vec![policy(&json!(["Nowhere!A1"])).unwrap()],
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(elsewhere));
    let error = s
        .open(Arc::from(frozen.bytes.as_slice()), DocKind::Xlsx, &frozen.name)
        .unwrap_err()
        .to_tool_error()
        .to_json();
    assert_eq!(error["code"], "refused", "{error}");
    assert_eq!(
        error["message"],
        "write policy cells[0]: names no sheet of the workbook"
    );
    assert_eq!(error["details"], json!({"code": "bad_policy", "path": "cells[0]"}));
}

/// The frozen stream's read of `t:ClientTable` under the application's redaction: what 0.1
/// gave, value by value.
fn frozen_client_table() -> Value {
    let text = std::fs::read_to_string(crate::frozen::streams().join("tests/test_redact.jsonl")).unwrap();
    text.lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|e| e["tool"] == "xlsx_read" && e["arguments"]["target"] == "t:ClientTable")
        .unwrap()["result"]["data"]
        .clone()
}

#[test]
fn a_redacted_workbook_gives_every_text_redacted_and_lists_no_table_named_by_a_term() {
    let frozen = opened()
        .into_iter()
        .find(|o| o.case.starts_with("test_redact::test_no_tool_shows_a_term") && o.name == "one.xlsx")
        .unwrap();
    let s = session_of(SheetsFormat {
        config: FormatConfig {
            tables: declarations(&frozen.config["tables"]).unwrap(),
            ..FormatConfig::default()
        },
        office: repo_office_tables(),
    });
    let d = s
        .open(Arc::from(frozen.bytes.as_slice()), DocKind::Xlsx, &frozen.name)
        .unwrap();
    let at = s.snapshot(&d).unwrap();
    let doc = s.format_doc(&d).unwrap();
    // the summary counts the tables the model may name: none named by a term
    let summary = doc.summary(at.any()).unwrap();
    assert_eq!(Value::Object(summary), frozen.result["data"]["summary"]);
    let sources = doc.value_sources(at.any()).unwrap();
    assert_eq!(sources, vec!["t:ClientTable".to_owned()]);
    // a table's column names, values and their addresses, redacted as 0.1 gave them
    let expected = frozen_client_table();
    let dataset = doc
        .source(
            at.any(),
            "t:ClientTable",
            ooxml_session::SourceRead {
                cancel: &ooxml_base::NeverCancel,
                now: None,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(json!(dataset.columns()), expected["columns"]);
    let rows: Vec<Value> = expected["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            json!(row
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["v"].clone())
                .collect::<Vec<_>>())
        })
        .collect();
    let served: Vec<Value> = dataset
        .rows()
        .iter()
        .map(|row| json!(row.iter().map(|c| c.to_json()).collect::<Vec<_>>()))
        .collect();
    assert_eq!(served, rows);
    let text = format!("{:?}", dataset.sources());
    assert!(text.contains("Clients!B3") && !text.contains("Acme"), "{text}");
}
