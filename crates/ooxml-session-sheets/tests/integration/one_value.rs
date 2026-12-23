//! One version of a workbook gives one value of a formula cell, whichever tool reads it: a
//! query, a derive, a profile, a comparison, a trace, a check, a catalogue, a recorded column,
//! the rows another document takes and what an edit expects, all as `xlsx_read` gives it; and
//! none of them tells anything of a cell hidden from the model. Every name and figure is made up.

use crate::common::{call_as, opened, read, session, sheet, values};
use ooxml_session::{CallContext, CancelToken, DocId, DocKind, Session};
use ooxml_tools::datasets::{Dataset, DatasetAccess, Definition, NamedDataset};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_tools_sheets::config::{declarations, SessionConfig};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The datasets a session keeps, by id.
#[derive(Default)]
struct Kept(Mutex<HashMap<String, Arc<Dataset>>>);

impl DatasetAccess for Kept {
    fn dataset(&self, address: &str, _: Option<&str>) -> Result<NamedDataset, ToolError> {
        let id = address.trim_start_matches("d:").split(['/', '[']).next().unwrap();
        let none = || ToolError::refusal(Refusal::NotFound, "no such dataset", WayOut::one(json!("d:x")));
        let dataset = self.0.lock().unwrap().get(id).cloned().ok_or_else(none)?;
        Ok(NamedDataset {
            id: id.to_owned(),
            dataset,
            doc: None,
            version: None,
            origin: None,
            defined_at: None,
            closed: false,
            stale: false,
        })
    }

    fn define(&self, made: Definition, _: &str) -> Result<String, ToolError> {
        self.0.lock().unwrap().insert(made.id.clone(), made.dataset);
        Ok(format!("d:{}", made.id))
    }
}

/// The reply of `tool`, datasets kept.
fn reply(s: &Session, tool: &str, arguments: Value) -> Value {
    let context = CallContext {
        datasets: Some(Arc::new(Kept::default())),
        ..CallContext::default()
    };
    call_as(s, tool, arguments, &context)
}

/// Its data, done.
fn data(s: &Session, tool: &str, arguments: Value) -> Value {
    let out = reply(s, tool, arguments);
    assert_eq!(out["ok"], json!(true), "{tool}: {out}");
    out["data"].clone()
}

/// Four rows: a code, a quantity, ten times it (its saved values wrong), a text of it, and a
/// formula not calculated, with an old value and with none.
fn stock() -> String {
    sheet(&[
        &["Code", "Qty", "Total", "Label", "Odd"],
        &["c-1", "3", "=B2*10|7", "=\"n\"&amp;B2|1", "=NOPE(1)|5"],
        &["c-2", "1", "=B3*10|8", "=\"n\"&amp;B3|1", "=NOPE(1)"],
        &["c-3", "2", "=B4*10|9", "=\"n\"&amp;B4|1", "=NOPE(1)|6"],
        &["c-4", "4", "=B5*10|1", "=\"n\"&amp;B5|1", "9"],
    ])
}

/// `stock` open in a session, its first quantity written over so that no saved value stays.
fn edited(s: &Session) -> String {
    let d = opened(s, &[("S", stock())], "");
    let edit = json!({"doc": d, "cells": [{"address": "S!B2", "number": 5}]});
    assert_eq!(reply(s, "xlsx_set_cells", edit)["ok"], json!(true));
    d
}

const TABLE: &str = "t:S!A1";

#[test]
fn every_tool_gives_the_value_a_read_gives() {
    let s = session();
    let d = edited(&s);
    let shown = read(&s, &d, TABLE, json!({}));
    let expected = json!([
        ["c-1", 5, 50, "n5", 5],
        ["c-2", 1, 10, "n1", null],
        ["c-3", 2, 20, "n2", 6],
        ["c-4", 4, 40, "n4", 9]
    ]);
    assert_eq!(values(&shown), expected);
    let why = json!([{"reason": "unknown_function", "name": "NOPE", "at": "S!E2", "count": 3, "old_values": 2}]);

    // sorted and filtered by calculated values, each cell as the read marks it
    let query = json!({"doc": d, "table": TABLE, "sort": [{"column": "Total"}],
        "where": [{"column": "Total", "op": "gte", "value": "20"}, {"column": "Label", "op": "contains", "value": "n"}]});
    let found = data(&s, "xlsx_query", query);
    assert_eq!(
        values(&found),
        json!([
            ["c-3", 2, 20, "n2", 6],
            ["c-4", 4, 40, "n4", 9],
            ["c-1", 5, 50, "n5", 5]
        ])
    );
    assert_eq!(found["rows"][2], shown["rows"][0]);
    assert_eq!(found["not_calculated"][0]["count"], json!(2), "{found}");
    // a column filtered by: said of every row, on a page of one too
    let query = json!({"doc": d, "table": TABLE, "columns": ["Code", "Odd"], "limit": 1,
        "where": [{"column": "Odd", "op": "not_blank"}]});
    let found = data(&s, "xlsx_query", query);
    assert_eq!(
        (&values(&found), &found["not_calculated"]),
        (&json!([["c-1", 5]]), &why)
    );

    let derive = json!({"doc": d, "from": TABLE, "id": "sums", "measures": [
        {"fn": "sum", "column": "Total"}, {"fn": "first", "column": "Label"}, {"fn": "sum", "column": "Odd"}]});
    let derived = data(&s, "xlsx_derive", derive);
    assert_eq!(values(&derived), json!([[120.0, "n5", 20.0]]), "{derived}");
    assert_eq!(
        derived["cache"],
        json!({"calculated": 8, "invalidated": 2, "absent": 1}),
        "{derived}"
    );
    assert_eq!(derived["not_calculated"], why);
    let kept =
        json!({"doc": d, "from": TABLE, "id": "kept", "where": [{"column": "Total", "op": "lte", "value": "20"}]});
    assert_eq!(
        values(&data(&s, "xlsx_derive", kept)),
        json!([["c-2", 1, 10, "n1", null], ["c-3", 2, 20, "n2", 6]])
    );
    let joined = json!({"doc": d, "from": TABLE, "id": "joined", "top": 1, "sort": [{"column": "Total", "desc": true}],
        "group_by": ["Total"], "measures": [{"fn": "count"}], "join": {"from": TABLE, "on": ["Code", "Code"], "columns": ["Label"]}});
    assert_eq!(values(&data(&s, "xlsx_derive", joined)), json!([[50, 1]]));

    let profile = data(&s, "xlsx_profile", json!({"doc": d, "target": TABLE}));
    let column = |k: usize| profile["columns"][k].clone();
    assert_eq!(
        (&column(2)["max"], &column(2)["min"]),
        (&json!(50), &json!(10)),
        "{profile}"
    );
    assert_eq!(column(2)["cache"], json!({"calculated": 4}));
    assert_eq!(column(4)["cache"], json!({"invalidated": 2, "absent": 1}));
    assert_eq!(profile["not_calculated"], why);

    let described = data(&s, "describe", json!({"doc": d}));
    let region = &described["regions"][0];
    assert_eq!(region["sample"][0][2], json!(50), "{described}");
    assert_eq!(region["not_calculated"], why);

    let schema = json!([{"table": TABLE, "columns": [{"name": "Total", "type": "number", "min": "10", "max": "40"}]}]);
    let checked = data(
        &s,
        "xlsx_validate_data",
        json!({"doc": d, "schema": {"tables": schema}}),
    );
    assert_eq!(checked["problems"][0]["at"], json!("S!C2"), "{checked}");
    assert_eq!(
        (&checked["counts"], &checked["cache"]),
        (&json!({"out_of_range": 1}), &json!({"calculated": 4}))
    );
}

/// The rows another document's call takes.
fn taken(s: &Session, d: &str, address: &str) -> Dataset {
    let d = DocId::parse(d).unwrap();
    let (doc, at) = (s.format_doc(&d).unwrap(), s.snapshot(&d).unwrap());
    doc.source(at.any(), address, &ooxml_base::NeverCancel)
        .unwrap()
        .unwrap()
}

#[test]
fn another_documents_rows_are_calculated_without_a_warning_and_say_why_one_is_not() {
    let s = session();
    let d = edited(&s);
    let rows = taken(&s, &d, "t:S!A1[Total]");
    assert_eq!(format!("{:?}", rows.rows()[0]), "[Int(\"50\")]");
    assert!(rows.warnings().is_empty(), "{:?}", rows.warnings());
    let rows = taken(&s, &d, "t:S!A1[Odd]");
    assert_eq!(
        rows.warnings(),
        [
            "t:S!A1[Odd]: 3 formula cells served unverified saved values (2 invalidated, 1 absent, placed blank): \
          S!E2 invalidated, S!E3 absent, S!E4 invalidated; not calculated: unknown_function NOPE at S!E2 (3 cells); \
          xlsx_read t:S!A1[Odd] shows each cell's cache"
        ]
    );
}

#[test]
fn a_calculated_key_names_the_same_row_everywhere() {
    let s = session();
    let rows = sheet(&[
        &["Key", "Qty"],
        &["=\"k-\"&amp;1|old", "1"],
        &["=\"k-\"&amp;2|old", "1"],
        &["=\"k-\"&amp;3|old", "3"],
    ]);
    let d = opened(&s, &[("S", rows)], r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#);
    assert_eq!(
        values(&read(&s, &d, "t:S!A1/k-2", json!({}))),
        json!([["k-2", 1]])
    );
    let derived = data(
        &s,
        "xlsx_derive",
        json!({"doc": d, "from": TABLE, "id": "m", "measures": [{"fn": "max", "column": "Qty"}]}),
    );
    assert_eq!(
        derived["rows"][0][0]["sources"],
        json!(["t:S!A1/{k-1,k-2,k-3}/Qty"]),
        "{derived}"
    );
    assert_eq!(derived["cache"], json!({"calculated": 3}));
    assert_eq!(
        data(&s, "describe", json!({"doc": d}))["regions"][0]["key"],
        json!("Key")
    );
    assert_eq!(
        format!("{:?}", taken(&s, &d, "t:S!A1/k-3").rows()[0]),
        "[Text(\"k-3\"), Int(\"3\")]"
    );
}

/// A session with the table `lines` of `fields` declared over the sheet `S`.
fn declared(fields: &Value) -> Session {
    let s = session();
    let tables = declarations(
        &json!({"name": "lines", "sheets": "S", "header_row": 1, "key": fields[0]["id"], "fields": fields}),
    );
    let config = SessionConfig {
        tables: Some(tables.unwrap()),
        policies: Vec::new(),
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(config));
    s
}

#[test]
fn a_trace_follows_the_keys_calculated_values_name_and_shows_them() {
    let s =
        declared(&json!([{"column": "A", "id": "key"}, {"column": "B", "id": "qty"}, {"column": "C", "id": "note"}]));
    let rows = sheet(&[
        &["Key", "Qty", "Note"],
        &["K-101", "=2*3|1", "=\"see K-\"&amp;102|old"],
        &["K-102", "=2*4|1", "=NOPE()|old"],
    ]);
    let d = opened(&s, &[("S", rows)], r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#);
    let traced = data(&s, "xlsx_trace", json!({"doc": d, "rows": ["t:lines/K-101"]}));
    assert_eq!(
        traced["rows"],
        json!({"t:lines/K-102": {"key": "K-102", "qty": 8, "note": "old"}, "t:lines/K-101": {"key": "K-101", "qty": 6, "note": "see K-102"}}),
        "{traced}"
    );
    assert_eq!(traced["not_calculated"][0]["old_values"], json!(1), "{traced}");
}

/// A key two rows have after an edit, by their calculated values, is a double key in every
/// tool, never the first row's; and the saved key that no row has any more names none.
#[test]
fn a_key_calculated_for_two_rows_is_a_double_key() {
    let fields = json!([{"column": "A", "id": "key"}, {"column": "B", "id": "no"}, {"column": "C", "id": "qty"}]);
    let s = declared(&fields);
    let keyed = |first: &str, second: &str| {
        let (first, second) = (format!("=\"k-\"&amp;B2|{first}"), format!("=\"k-\"&amp;B3|{second}"));
        sheet(&[&["Key", "No", "Qty"], &[&first, "1", "10"], &[&second, "2", "20"]])
    };
    let calc = r#"<calcPr calcId="191029"/>"#;
    let d = opened(&s, &[("S", keyed("k-1", "k-2"))], calc);
    let before = opened(&s, &[("S", keyed("k-1", "k-2"))], calc);
    let cells = json!([{"address": "S!B3", "number": 1}]);
    data(&s, "xlsx_set_cells", json!({"doc": d, "cells": cells}));

    let code = |tool: &str, arguments: Value| {
        let out = reply(&s, tool, arguments);
        assert_eq!(out["ok"], json!(false), "{tool}: {out}");
        (out["error"]["code"].clone(), out["error"]["details"]["code"].clone())
    };
    let double = (json!("ambiguous"), json!("duplicate_key"));
    for column in ["", "/qty"] {
        let target = format!("t:lines/k-1{column}");
        assert_eq!(code("xlsx_read", json!({"doc": d, "target": target})), double);
    }
    assert_eq!(
        code("xlsx_read", json!({"doc": d, "target": "t:lines/k-2"})).0,
        json!("not_found")
    );
    let traced = reply(&s, "xlsx_trace", json!({"doc": d, "rows": ["t:lines/k-1"]}));
    assert_eq!(traced["ok"], json!(false), "{traced}");
    let checked = data(
        &s,
        "xlsx_validate_data",
        json!({"doc": d, "schema": {"tables": [{"table": "t:lines", "key": ["key"], "columns": []}]}}),
    );
    assert!(checked.to_string().contains("duplicate_key"), "{checked}");
    let compared = data(&s, "xlsx_compare", json!({"a": before, "b": d, "tables": ["t:lines"]}));
    assert_eq!(compared["totals"]["duplicate_key"], json!(1), "{compared}");
    let id = DocId::parse(&d).unwrap();
    let (doc, at) = (s.format_doc(&id).unwrap(), s.snapshot(&id).unwrap());
    let refused = doc.source(at.any(), "t:lines/k-1", &ooxml_base::NeverCancel).unwrap();
    assert_eq!(
        refused.unwrap_err().to_json()["details"]["code"],
        json!("duplicate_key")
    );

    // the reverse, in a table not declared (a double saved key refuses the declaration)
    let s = session();
    let d = opened(&s, &[("S", keyed("k-1", "k-1"))], calc);
    let by_key = |target: &str| json!({"doc": d, "target": target, "key": "Key"});
    let first = reply(&s, "xlsx_read", by_key("t:S!A1/k-1"));
    assert_eq!(first["error"]["details"]["code"], json!("duplicate_key"), "{first}");
    data(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "S!B3", "number": 2}, {"address": "S!B2", "number": 3}]}),
    );
    assert_eq!(
        values(&data(&s, "xlsx_read", by_key("t:S!A1/k-2"))),
        json!([["k-2", 2, 20]])
    );
}

/// `describe` calculates columns up to its limit, whatever was read before it; a column past
/// it, or partly not calculated, is described with its old values and said.
#[test]
fn describe_says_the_columns_past_its_limit_and_those_partly_calculated() {
    const ROWS: usize = 100_001;
    let row = ["=1+1|7", "=1+2|7"];
    let mut rows: Vec<&[&str]> = vec![&["First", "Second"]];
    rows.extend(std::iter::repeat_n(&row[..], ROWS));
    let s = session();
    let stale = r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#;
    let d = opened(&s, &[("S", sheet(&rows))], stale);
    let described = data(&s, "describe", json!({"doc": d}));
    let region = &described["regions"][0];
    assert_eq!(
        (&region["columns"][0]["max"], &region["columns"][1]["max"]),
        (&json!(2), &json!(7)),
        "{described}"
    );
    assert_eq!(
        region["not_calculated"],
        json!([{"reason": "limit", "at": "S!B2", "count": ROWS, "old_values": ROWS}]),
        "{described}"
    );
    data(&s, "xlsx_read", json!({"doc": d, "target": "S!B2:B50"}));
    assert_eq!(data(&s, "describe", json!({"doc": d})), described);
    // under its limit but with a formula that is not calculated, at every size of the answer
    let part = sheet(&[&["Name", "Qty"], &["a", "=1+1|7"], &["b", "=NOPE()|7"]]);
    let d = opened(&s, &[("S", part)], stale);
    let described = data(&s, "describe", json!({"doc": d}));
    let why = json!([{"reason": "unknown_function", "name": "NOPE", "at": "S!B3", "count": 1, "old_values": 1}]);
    assert_eq!(described["regions"][0]["not_calculated"], why, "{described}");
    let small = data(&s, "describe", json!({"doc": d, "max_tokens": 1000}));
    let said = small["regions"][0].get("not_calculated").is_some() || small["cut"]["not_calculated"] == json!(1);
    assert!(said, "{small}");
}

#[test]
fn an_edit_expects_the_value_a_read_gives() {
    let s = session();
    let d = edited(&s);
    let write = |address: &str, expected: &str| {
        let cells = json!([{"address": address, "number": 1, "expect_value": expected}]);
        let out = reply(
            &s,
            "xlsx_set_cells",
            json!({"doc": d, "cells": cells, "replace_formulas": true}),
        );
        if out["ok"] == json!(true) {
            reply(&s, "undo", json!({"doc": d}));
        }
        out
    };
    for (address, expected, holds) in [
        ("S!C2", "50", true),
        ("S!C2", "7", false),
        ("S!D2", "n5", true),
        ("S!E2", "5", true), // not calculated: the old one, as the read gives it
    ] {
        assert_eq!(
            write(address, expected)["ok"],
            json!(holds),
            "{address} {expected}: {}",
            write(address, expected)
        );
    }
}

#[test]
fn a_comparison_takes_calculated_values_and_counts_what_it_cannot_compare() {
    let s = session();
    let rows = |third: &str, odd: &str| {
        sheet(&[
            &["Code", "A", "B", "C"],
            &["x", "0.1", third, "=NOPE(1)"],
            &["y", "0.2", "3", odd],
        ])
    };
    // one third as Excel saves it and one bit off; what no side has a value of
    let one = opened(&s, &[("S", rows("0.3333333333333333", "2"))], "");
    let two = opened(
        &s,
        &[("S", rows("=1/3+1E-17*B2", "=NOPE(1)|2"))],
        r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#,
    );
    let asked = |a: &str, b: &str| json!({"a": a, "b": b, "tables": [TABLE], "key": "Code"});
    let compared = data(&s, "xlsx_compare", asked(&one, &two));
    let table = &compared["tables"][0];
    assert_eq!(
        (&table["not_compared"], &table["old_values"], &compared["totals"]),
        (&json!(1), &json!(1), &json!({})),
        "{compared}"
    );
    assert_eq!(compared["not_calculated"]["b"][0]["count"], json!(2), "{compared}");
    // two saved values are compared as they are, to the last bit
    let three = opened(&s, &[("S", rows("0.33333333333333337", "2"))], "");
    let compared = data(&s, "xlsx_compare", asked(&one, &three));
    assert_eq!(compared["totals"], json!({"cells_changed": 1}), "{compared}");
}

#[test]
fn no_tool_tells_anything_of_a_hidden_cell() {
    let fields = json!([{"column": "A", "id": "code"}, {"column": "B", "id": "qty"}, {"column": "C", "id": "rests"},
        {"column": "D", "id": "secret", "hidden": true}]);
    // a hidden formula, number and blank; the formulas saved and unsaved, one not calculated
    let kinds = ["=B2*3", "=B2*3|6", "6", "", "=NOPE(2)", "=NOPE(2)|6", "a text"];
    let told = kinds.map(|hidden| {
        let s = declared(&fields);
        let rows = sheet(&[
            &["Code", "Qty", "Rests", "Secret"],
            &["l-1", "2", "=D2*2|12", hidden],
            &["l-2", "3", "=SUM(D2:D3)|1", "1"],
            &["l-3", "4", "=IFERROR(D2,1)|1", "2"],
            &["l-4", "5", "=B5*2|1", hidden],
        ]);
        let d = opened(&s, &[("S", rows)], r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#);
        let on = "t:lines";
        let schema = json!({"tables": [{"table": on, "columns": [{"name": "rests", "type": "number"}, {"name": "secret"}]}]});
        let calls = [
            ("xlsx_read", json!({"doc": d, "target": "S!A1:D5", "cells_only": true})),
            ("xlsx_query", json!({"doc": d, "table": on, "sort": [{"column": "rests"}]})),
            ("xlsx_query", json!({"doc": d, "table": on, "where": [{"column": "rests", "op": "gte", "value": "6"}]})),
            ("xlsx_query", json!({"doc": d, "table": on, "where": [{"column": "secret", "op": "blank"}]})),
            ("xlsx_derive", json!({"doc": d, "from": on, "id": "a", "measures": [{"fn": "sum", "column": "rests"}, {"fn": "count", "column": "rests"}]})),
            ("xlsx_derive", json!({"doc": d, "from": on, "id": "b", "where": [{"column": "qty", "op": "gte", "value": "2"}]})),
            ("xlsx_derive", json!({"doc": d, "from": on, "id": "c", "measures": [{"fn": "sum", "column": "secret"}]})),
            ("xlsx_profile", json!({"doc": d, "target": on})),
            ("describe", json!({"doc": d})),
            ("xlsx_trace", json!({"doc": d, "rows": [on]})),
            ("xlsx_validate_data", json!({"doc": d, "schema": schema})),
            ("xlsx_compare", json!({"a": d, "b": d, "tables": [on]})),
            ("xlsx_set_cells", json!({"doc": d, "replace_formulas": true, "cells": [{"address": "S!C2", "number": 1, "expect_value": "12"}]})),
        ];
        let rows = taken(&s, &d, on);
        let mut told = vec![format!("{:?} {:?} {:?}", rows.rows(), rows.warnings(), rows.cache())];
        told.extend(calls.into_iter().map(|(tool, a)| format!("{tool}: {}", reply(&s, tool, a))));
        told
    });
    for (kind, other) in kinds.iter().zip(&told) {
        for (one, two) in told[0].iter().zip(other) {
            assert_eq!(one, two, "{kind}");
        }
    }
    assert!(told[0][2].contains("\"reason\":\"withheld\""), "{}", told[0][2]);
}

#[test]
fn a_cancelled_call_of_every_tool_ends_in_its_error() {
    let s = session();
    let d = edited(&s);
    let token = CancelToken::new();
    token.cancel();
    let context = CallContext {
        cancel: Some(Arc::new(token)),
        datasets: Some(Arc::new(Kept::default())),
        ..CallContext::default()
    };
    for (tool, arguments) in [
        ("xlsx_query", json!({"doc": d, "table": TABLE})),
        (
            "xlsx_derive",
            json!({"doc": d, "from": TABLE, "id": "x", "measures": [{"fn": "sum", "column": "Total"}]}),
        ),
        ("xlsx_profile", json!({"doc": d, "target": TABLE})),
        ("xlsx_trace", json!({"doc": d, "rows": [TABLE]})),
        ("describe", json!({"doc": d})),
        (
            "xlsx_compare",
            json!({"a": d, "b": d, "tables": [TABLE], "key": "Code"}),
        ),
    ] {
        let out = call_as(&s, tool, arguments, &context);
        assert_eq!(
            (&out["ok"], &out["error"]["code"]),
            (&json!(false), &json!("timeout")),
            "{tool}: {out}"
        );
    } // the rows a Word table, a deck's table or a chart takes
    let d = DocId::parse(&d).unwrap();
    let (doc, at) = (s.format_doc(&d).unwrap(), s.snapshot(&d).unwrap());
    let stopped = CancelToken::new();
    stopped.cancel();
    for taken in [
        doc.source(at.any(), TABLE, &stopped),
        doc.source_within(at.any(), TABLE, 1_000, &stopped),
    ] {
        assert_eq!(taken.unwrap().unwrap_err().to_json()["code"], json!("timeout"));
    }
}
