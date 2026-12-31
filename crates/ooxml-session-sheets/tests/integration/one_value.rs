//! One version of a workbook gives one value of a formula cell, whichever tool reads it: a
//! query, a derive, a profile, a comparison, a trace, a check, a catalogue, a recorded column,
//! the rows another document takes and what an edit expects, all as `xlsx_read` gives it; and
//! none of them tells anything of a cell hidden from the model. Every name and figure is made up.

use crate::common::{call_as, opened, read, session, session_stopped_by, sheet, values, KEPT};
use ooxml_base::{Cancel, LocalMoment};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_session::{CallContext, CancelToken, DocId, DocKind, Session};
use ooxml_session_sheets::SheetsFormat;
use ooxml_tools::datasets::{Dataset, DatasetAccess, Definition, NamedDataset};
use ooxml_tools::rows::{PageRows, RowValue, RowsAsk, RowsForm, RowsPage, RowsReader};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_tools_sheets::config::{declarations, SessionConfig};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The datasets a session keeps, by id.
#[derive(Default)]
pub(super) struct Kept(Mutex<HashMap<String, Arc<Dataset>>>);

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
    reply_at(s, tool, arguments, None)
}

/// [`reply`] at a moment.
pub fn reply_at(s: &Session, tool: &str, arguments: Value, now: Option<LocalMoment>) -> Value {
    let context = CallContext {
        now,
        datasets: Some(Arc::new(Kept::default())),
        ..CallContext::default()
    };
    call_as(s, tool, arguments, &context)
}

/// Its data, done.
pub fn data(s: &Session, tool: &str, arguments: Value) -> Value {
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
pub fn taken(s: &Session, d: &str, address: &str) -> Dataset {
    taken_at(s, d, address, None)
}

/// [`taken`] at a moment.
pub fn taken_at(s: &Session, d: &str, address: &str, now: Option<LocalMoment>) -> Dataset {
    let d = DocId::parse(d).unwrap();
    let (doc, at) = (s.format_doc(&d).unwrap(), s.snapshot(&d).unwrap());
    doc.source(
        at.any(),
        address,
        ooxml_session::SourceRead {
            cancel: &ooxml_base::NeverCancel,
            now,
        },
    )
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
    assert_eq!(values(&read(&s, &d, "t:S!A1/k-2", json!({}))), json!([["k-2", 1]]));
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
pub fn declared(fields: &Value) -> Session {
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
    let refused = doc
        .source(
            at.any(),
            "t:lines/k-1",
            ooxml_session::SourceRead {
                cancel: &ooxml_base::NeverCancel,
                now: None,
            },
        )
        .unwrap();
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
    // a hidden formula, number and blank; the formulas saved and unsaved, one not calculated
    let kinds = ["=B2*3", "=B2*3|6", "6", "", "=NOPE(2)", "=NOPE(2)|6", "a text"];
    nothing_told_of(&kinds, "", STALE, None);
    // and ones the day or the moment is behind, or Excel marked, where every read calculates
    // and where Excel saved last (each cell that rests on them marked, as Excel marks it)
    let clocks = [
        "=!TODAY()|6",
        "=!NOW()|6",
        "=!OFFSET(B2,0,0)|6",
        "=TODAY()|6",
        "=!B2+TODAY()",
        "6",
        "",
        "=!FILTER(B2,B2)|6",
    ];
    let now = LocalMoment {
        day: 20_811,
        hundredths: 0,
    };
    for now in [None, Some(now)] {
        nothing_told_of(&clocks, "", STALE, now);
        nothing_told_of(&clocks, "!", KEPT, now);
    }
}

/// Every tool says the same of each of `kinds` in a hidden column, read at `now`, the formulas
/// that rest on it written after `mark`, their workbook with `calc`.
fn nothing_told_of(kinds: &[&str], mark: &str, calc: &str, now: Option<LocalMoment>) {
    let reply = |s: &Session, tool: &str, arguments: Value| reply_at(s, tool, arguments, now);
    let rests = |formula: &str| format!("={mark}{formula}");
    let fields = json!([{"column": "A", "id": "code"}, {"column": "B", "id": "qty"}, {"column": "C", "id": "rests"},
        {"column": "D", "id": "secret", "hidden": true}]);
    let told: Vec<Vec<String>> = kinds.iter().map(|hidden| {
        let s = declared(&fields);
        let rows = sheet(&[
            &["Code", "Qty", "Rests", "Secret"],
            &["l-1", "2", &rests("D2*2|12"), hidden],
            &["l-2", "3", &rests("SUM(D2:D3)|1"), "1"],
            &["l-3", "4", &rests("IFERROR(D2,1)|1"), "2"],
            &["l-4", "5", &rests("B5*2|1"), hidden],
        ]);
        let d = opened(&s, &[("S", rows.clone())], calc);
        let on = "t:lines";
        let schema = json!({"tables": [{"table": on, "columns": [{"name": "rests", "type": "number"}, {"name": "secret"}]}]});
        // lists beside the table: of the hidden cells, and of cells that rest on them
        let listed = lists(&["S!$D$2:$D$5", "S!$C$2:$C$5"]);
        let l = opened(&s, &[("S", rows.clone() + &listed)], calc);
        // the same workbook with another quantity: what differs, of the shown cells alone
        let other = opened(&s, &[("S", rows.replace("<v>5</v>", "<v>6</v>"))], calc);
        let calls = [
            ("xlsx_compare", json!({"a": d, "b": d, "tables": [on], "cells": true})),
            ("xlsx_compare", json!({"a": d, "b": other, "cells": true, "formula_text": true})),
            ("find_text", json!({"doc": d, "text": "6"})),
            ("find_text", json!({"doc": d, "text": "text"})),
            ("find_text", json!({"doc": d, "text": "[a-z]+", "regex": true})),
            ("find_text", json!({"doc": d, "text": "text", "range": "S!C2:D5"})),
            ("xlsx_read", json!({"doc": l, "target": "S!A1:C5", "cells_only": true, "validations": true, "formulas": true})),
            ("xlsx_profile", json!({"doc": l, "target": on})),
            ("xlsx_validate_data", json!({"doc": l, "schema": {"tables": [{"table": on, "columns": [
                {"name": "code", "validation_list": true}, {"name": "qty", "validation_list": true}]}]}})),
            ("xlsx_set_cells", json!({"doc": l, "cells": [{"address": "S!A2", "text": "6"}, {"address": "S!B2", "number": 6}]})),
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
        let rows = taken_at(&s, &d, on, now);
        let mut told = vec![format!("{:?} {:?} {:?}", rows.rows(), rows.warnings(), rows.cache())];
        for (target, form) in [(on, RowsForm::Values), (on, RowsForm::Cells), ("S!A1:D5", RowsForm::Values), ("S!A1:D5", RowsForm::Cells)] {
            for size in [1, 10] {
                let mut reader = reader_at(&s, &d, (target, json!({"cells_only": true})), (form, size), now);
                let pages: Vec<RowsPage> = std::iter::from_fn(|| reader.next_page()).map(Result::unwrap).collect();
                assert!(pages.iter().any(|p| p.not_calculated.iter().any(|w| w["reason"] == json!("withheld"))), "{pages:?}");
                told.push(format!("{pages:?}"));
            }
        }
        told.extend(calls.into_iter().map(|(tool, a)| format!("{tool}: {}", reply(&s, tool, a))));
        told
    }).collect();
    for (kind, other) in kinds.iter().zip(&told) {
        for (one, two) in told[0].iter().zip(other) {
            assert_eq!(one, two, "{kind} {calc} {now:?}");
            assert!(!two.contains("time_zone"), "{kind} {calc}: {two}");
        }
    }
    let withheld = told[0].iter().filter(|t| t.contains("\"reason\":\"withheld\"")).count();
    assert!(withheld >= 12, "{:#?}", told[0]);
    // a write against a list of hidden cells, and one of cells that rest on them
    let written = told[0].iter().find(|t| t.contains("unchecked")).unwrap();
    assert!(written.contains("S!C") && !written.contains("S!D"), "{written}");
}

/// Validation lists over the columns A, B, ... of `S`, rows 2 to 5, each of a range.
fn lists(ranges: &[&str]) -> String {
    let rule = |(column, range): (char, &&str)| {
        format!(
            r#"<dataValidation type="list" sqref="{column}2:{column}5"><formula1>{range}</formula1></dataValidation>"#
        )
    };
    let rules: String = ('A'..).zip(ranges).map(rule).collect();
    format!("<dataValidations>{rules}</dataValidations>")
}

pub const STALE: &str = r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#;

/// Two workbooks compared cell by cell.
fn by_cell(s: &Session, a: &str, b: &str) -> Value {
    data(s, "xlsx_compare", json!({"a": a, "b": b, "cells": true, "tables": []}))["cells"].clone()
}

#[test]
fn a_cell_comparison_takes_each_sides_value_as_a_read_gives_it() {
    let s = session();
    let calc = r#"<calcPr calcId="191029"/>"#;
    let rows = |by: &str| {
        sheet(&[
            &["3", &format!("=A1*{by}|30"), "=1/3|0.3333333333333333", "{2}=A1+1|4"],
            &["=A1&gt;2|x", "=\"n\"&amp;A1|n3", "=NOPE(A1)|5", "=NOPE(A1)"],
        ])
    };
    let (a, b) = (
        opened(&s, &[("S", rows("10"))], calc),
        opened(&s, &[("S", rows("10"))], calc),
    );
    // what has no value on a side is not compared, the same workbook or not
    let same = by_cell(&s, &a, &b);
    let none = json!([{"reason": "unknown_function", "name": "NOPE", "at": "S!D2", "count": 1}]);
    assert_eq!(
        (&same["counts"], &same["not_compared"]),
        (&json!({}), &json!(1)),
        "{same}"
    );
    assert_eq!(same["not_calculated"], json!({"a": none, "b": none}), "{same}");
    assert_eq!(same.get("old_values"), None, "{same}");

    let set = |doc: &str, number: u32| {
        data(
            &s,
            "xlsx_set_cells",
            json!({"doc": doc, "cells": [{"address": "S!A1", "number": number}]}),
        );
    };
    set(&b, 4);
    let moved = by_cell(&s, &a, &b);
    assert_eq!(moved["cells"]["value_changed"], json!({"S": ["A1"]}), "{moved}");
    // C1 rests on nothing changed; A2 was saved as a text; C2's saved one is outdated, and not compared
    assert_eq!(
        moved["cells"]["cache_changed"],
        json!({"S": ["B1", "D1", "A2:B2"]}),
        "{moved}"
    );
    assert_eq!(
        (moved.get("old_values"), &moved["not_compared"]),
        (None, &json!(2)),
        "{moved}"
    );
    // put back: one side calculated, the other as saved, and nothing differs
    set(&b, 3);
    let back = by_cell(&s, &a, &b);
    assert_eq!(back["cells"]["cache_changed"], json!({"S": ["A2"]}), "{back}");
    let reply = reply(&s, "xlsx_compare", json!({"a": a, "b": b, "cells": true, "tables": []}));
    assert!(
        reply["summary"]
            .as_str()
            .unwrap()
            .contains("1 cells not compared (no value)"),
        "{reply}"
    );
    // another formula says nothing of its value
    let c = opened(&s, &[("S", rows("11"))], STALE);
    let other = by_cell(&s, &a, &c);
    assert_eq!(other["cells"]["formula_changed"], json!({"S": ["B1"]}), "{other}");
}

#[test]
fn a_text_is_found_where_a_read_shows_it() {
    let s = session();
    let d = edited(&s);
    let find = |text: &str, more: Value| {
        let mut arguments = json!({"doc": d, "text": text});
        arguments
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let out = reply(&s, "find_text", arguments);
        assert_eq!(out["ok"], json!(true), "{out}");
        let at = |m: &Value| m["address"].as_str().unwrap().to_owned();
        let found: Vec<String> = out["data"]["matches"].as_array().unwrap().iter().map(at).collect();
        (found, out)
    };
    let (found, out) = find("n5", json!({}));
    assert_eq!(found, ["S!D2"], "{out}");
    let why = json!([{"reason": "unknown_function", "name": "NOPE", "at": "S!E2", "count": 3, "old_values": 2}]);
    assert_eq!(out["data"]["not_calculated"], why);
    // the old text (`1`) of a calculated cell is found no more; no match is not said as certain
    let (found, out) = find("n0", json!({}));
    assert!(found.is_empty(), "{out}");
    let said = "0 matches; 3 formula cell(s) not calculated, searched by an old text or not at all";
    assert_eq!(out["summary"], json!(said));
    // in the order of the cells, the calculated with the others; the same page by page
    let all = ["S!A2", "S!D2", "S!A3", "S!D3", "S!A4", "S!D4", "S!A5", "S!D5"];
    let (found, out) = find("^[cn]", json!({"regex": true, "range": "S!A2:D5"}));
    assert_eq!(found, all);
    assert_eq!(out["data"].get("not_calculated"), None, "{out}");
    let (mut paged, mut cursor) = (Vec::new(), Value::Null);
    let few = CallContext {
        limits: ooxml_tools::Limits {
            list_items: 3,
            ..ooxml_tools::Limits::DEFAULT
        },
        ..CallContext::default()
    };
    loop {
        let mut arguments = json!({"doc": d, "text": "^[cn]", "regex": true, "range": "S!A2:D5"});
        if !cursor.is_null() {
            arguments["cursor"] = cursor;
        }
        let out = call_as(&s, "find_text", arguments, &few);
        paged.extend(
            out["data"]["matches"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["address"].clone()),
        );
        cursor = out["next_cursor"].clone();
        if cursor.is_null() {
            break;
        }
    }
    assert_eq!(json!(paged), json!(all));
    // one not calculated is found by its old text
    let old = sheet(&[&["Name"], &["=NOPE()|an old name"], &["=\"new\"|an old name"]]);
    let d = opened(&s, &[("S", old)], STALE);
    let out = data(&s, "find_text", json!({"doc": d, "text": "old"}));
    assert_eq!(
        (out["matches"].as_array().unwrap().len(), &out["matches"][0]["address"]),
        (1, &json!("S!A2"))
    );
}

/// A cell comparison and a search of a whole workbook calculate up to one limit, counted on what
/// asks for it: what was read before changes no answer.
#[test]
fn a_whole_workbook_is_calculated_up_to_a_limit_whatever_was_read_before() {
    const PAST: usize = 1_000;
    let rows = vec![&["=\"a\"&amp;1|old", "=1+1|7"][..]; 100_000 + PAST / 2];
    let s = session();
    let one = opened(&s, &[("S", sheet(&rows))], STALE);
    let two = opened(&s, &[("S", sheet(&rows))], r#"<calcPr calcId="191029"/>"#);
    let limit = json!([{"reason": "limit", "at": "S!A100001", "count": PAST, "old_values": PAST}]);
    let search = || data(&s, "find_text", json!({"doc": one, "text": "old"}));
    let compare = || by_cell(&s, &two, &one);
    let (found, compared) = (search(), compare());
    assert_eq!(
        (&found["kinds"]["cell"], &found["not_calculated"]),
        (&json!(PAST / 2), &limit),
        "{found}"
    );
    assert_eq!(compared["counts"]["cache_changed"], json!(200_000), "{compared}");
    assert_eq!(
        (&compared["old_values"], &compared["not_calculated"]["b"]),
        (&json!(PAST), &limit)
    );
    // a range is calculated whole, and changes neither
    let whole = data(&s, "find_text", json!({"doc": one, "text": "old", "range": "S!"}));
    assert_eq!(
        (whole["matches"].as_array().unwrap().len(), whole.get("not_calculated")),
        (0, None)
    );
    assert_eq!((search(), compare()), (found, compared));
}

#[test]
fn a_lists_values_are_those_a_read_gives() {
    let s = session();
    let rows = |odd: &str| {
        sheet(&[
            &["Code", "Size", "Codes", "Sizes"],
            &["n1", "4", "=\"n\"&amp;1|old", "=2*2|9"],
            &["old", "9", "=\"n\"&amp;2|old", odd],
        ])
    };
    let on = lists(&["S!$C$2:$C$3", "S!$D$2:$D$3"]);
    let read = |odd: &str| {
        let d = opened(&s, &[("S", rows(odd) + &on)], STALE);
        let schema = json!({"tables": [{"table": TABLE, "columns": [
            {"name": "Code", "validation_list": true}, {"name": "Size", "validation_list": true}]}]});
        let profile = data(&s, "xlsx_profile", json!({"doc": d, "target": TABLE}));
        let checked = data(&s, "xlsx_validate_data", json!({"doc": d, "schema": schema}));
        let rules = data(
            &s,
            "xlsx_read",
            json!({"doc": d, "target": "S!A1:D3", "validations": true}),
        );
        let cells = json!([{"address": "S!A2", "text": "n2"}, {"address": "S!A3", "text": "old"},
            {"address": "S!B2", "number": 4}, {"address": "S!B3", "number": 9}]);
        let written = data(&s, "xlsx_set_cells", json!({"doc": d, "cells": cells}));
        let allowed = |k: usize| profile["columns"][k]["validation"][0].clone();
        ([allowed(0), allowed(1)], checked, rules["validations"].clone(), written)
    };
    let ([codes, sizes], checked, rules, written) = read("=3*3|1");
    assert_eq!(
        (&codes["values"], &sizes["values"]),
        (&json!(["n1", "n2"]), &json!([4, 9]))
    );
    assert_eq!(checked["counts"], json!({"not_in_list": 1}), "{checked}");
    assert_eq!(
        (&rules[0]["count"], rules[1].get("not_calculated")),
        (&json!(2), None),
        "{rules}"
    );
    assert_eq!(
        (&written["invalid"], written.get("unchecked")),
        (&json!(["S!A3"]), None),
        "{written}"
    );

    // an old value is used and said; a write is not refused by it
    let why = |old: bool| {
        let mut one = json!({"reason": "unknown_function", "name": "NOPE", "at": "S!D3", "count": 1});
        if old {
            one["old_values"] = json!(1);
        }
        json!([one])
    };
    let ([_, sizes], checked, rules, written) = read("=NOPE()|1");
    assert_eq!(
        (&sizes["values"], &sizes["not_calculated"]),
        (&json!([4, 1]), &why(true))
    );
    assert_eq!(checked["counts"], json!({"not_in_list": 2}), "{checked}");
    assert_eq!(
        (&checked["not_calculated"], &rules[1]["not_calculated"]),
        (&why(true), &why(true))
    );
    assert_eq!(
        (&written["invalid"], &written["unchecked"]),
        (&json!(["S!A3"]), &json!(["S!B3"]))
    );
    assert_eq!(written["not_calculated"], why(true), "{written}");
    // one with no value: what the list allows is not known
    let ([_, sizes], checked, rules, written) = read("=NOPE()");
    assert_eq!((&sizes["values"], &sizes["not_calculated"]), (&json!([4]), &why(false)));
    assert_eq!(
        checked["counts"],
        json!({"not_in_list": 1, "no_validation_list": 1}),
        "{checked}"
    );
    assert_eq!(
        (&rules[1]["count"], &written["unchecked"]),
        (&json!(1), &json!(["S!B3"]))
    );
}

/// Ends a call at one of its looks at its cancellation.
#[derive(Default)]
pub struct AtLook(pub AtomicUsize);

impl Cancel for AtLook {
    fn is_cancelled(&self) -> bool {
        // 0: never; 1: from here on
        let left = self.0.load(Ordering::SeqCst);
        if left > 1 {
            self.0.store(left - 1, Ordering::SeqCst);
        }
        left == 1
    }
}

/// A write stopped anywhere, in the check of its value against a list too, writes nothing.
#[test]
fn a_write_stopped_while_a_list_is_calculated_leaves_the_workbook_as_it_was() {
    let stops = |rules: &str| {
        let at = Arc::new(AtLook::default());
        let s = session_stopped_by(
            SheetsFormat::new(repo_office_tables()),
            Arc::clone(&at) as Arc<dyn Cancel>,
        );
        for look in 1.. {
            // each time a workbook nothing is calculated of yet
            let d = opened(&s, &[("S", stock() + rules)], STALE);
            let shown = || data(&s, "xlsx_read", json!({"doc": d, "target": "S!A1:B5"}));
            let before = shown();
            at.0.store(look, Ordering::SeqCst);
            let out = reply(
                &s,
                "xlsx_set_cells",
                json!({"doc": d, "cells": [{"address": "S!A2", "text": "x"}]}),
            );
            at.0.store(0, Ordering::SeqCst);
            if out["ok"] == json!(true) {
                assert_ne!(shown(), before);
                return look;
            }
            assert_eq!(out["error"]["code"], json!("timeout"), "{out}");
            assert_eq!(shown(), before, "stopped at look {look}");
            assert_eq!(reply(&s, "undo", json!({"doc": d}))["ok"], json!(false));
        }
        unreachable!()
    };
    let (none, listed) = (stops(""), stops(&lists(&["S!$D$2:$D$5"])));
    assert!(listed > none, "{listed} looks with a list, {none} without");
}

#[test]
fn a_cancelled_call_of_every_tool_ends_in_its_error() {
    let s = session();
    let d = edited(&s);
    let listed = opened(&s, &[("S", stock() + &lists(&["S!$D$2:$D$5"]))], STALE);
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
        ("find_text", json!({"doc": d, "text": "n"})),
        ("xlsx_compare", json!({"a": d, "b": d, "tables": [], "cells": true})),
        (
            "xlsx_read",
            json!({"doc": listed, "target": "S!A1", "validations": true}),
        ),
        (
            "xlsx_set_cells",
            json!({"doc": listed, "cells": [{"address": "S!A2", "text": "n5"}]}),
        ),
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
    let stopping = ooxml_session::SourceRead {
        cancel: &stopped,
        now: None,
    };
    for taken in [
        doc.source(at.any(), TABLE, stopping),
        doc.source_within(at.any(), TABLE, 1_000, stopping),
    ] {
        assert_eq!(taken.unwrap().unwrap_err().to_json()["code"], json!("timeout"));
    }
}

/// An application's bulk read of `target` of `d`, with `xlsx_read`'s other arguments.
fn reader(
    s: &Session,
    d: &str,
    (target, more): (&str, Value),
    form: RowsForm,
    page_rows: usize,
) -> Box<dyn RowsReader> {
    reader_at(s, d, (target, more), (form, page_rows), None)
}

/// [`reader`] of a read that starts at a moment.
pub fn reader_at(
    s: &Session,
    d: &str,
    (target, more): (&str, Value),
    (form, page_rows): (RowsForm, usize),
    now: Option<LocalMoment>,
) -> Box<dyn RowsReader> {
    let mut arguments = json!({"doc": d, "target": target, "text_chars": 32_767});
    let more = more.as_object().unwrap().clone();
    arguments.as_object_mut().unwrap().extend(more);
    let ask = RowsAsk {
        now,
        arguments: arguments.as_object().unwrap().clone(),
        form,
        page_rows,
        limits: ooxml_tools::Limits::default(),
        doc: d.to_owned(),
        file: "made-up.xlsx".to_owned(),
        cancel: Arc::clone(&s.context().cancel),
    };
    let id = DocId::parse(d).unwrap();
    let (doc, at) = (s.format_doc(&id).unwrap(), s.snapshot(&id).unwrap());
    doc.rows(at.any(), ask).unwrap().unwrap()
}

/// Its pages.
pub fn bulk(s: &Session, d: &str, target: (&str, Value), form: RowsForm, page_rows: usize) -> Vec<RowsPage> {
    let mut reader = reader(s, d, target, form, page_rows);
    std::iter::from_fn(|| reader.next_page()).map(Result::unwrap).collect()
}

/// The values of `pages`, as a read's `v`.
pub fn typed(pages: &[RowsPage]) -> Value {
    let value = |v: &RowValue| match v {
        RowValue::Blank => Value::Null,
        RowValue::Int(n) => json!(n),
        RowValue::Text(t) => json!(t),
        other => panic!("{other:?}"),
    };
    let rows = pages.iter().flat_map(|p| match &p.rows {
        PageRows::Values(rows) => rows
            .iter()
            .map(|r| r.iter().map(value).collect::<Value>())
            .collect::<Vec<_>>(),
        PageRows::Cells(rows) => rows.iter().map(|r| json!(r)).collect(),
    });
    rows.collect()
}

#[test]
fn a_bulk_read_gives_the_values_a_read_gives_on_pages_of_any_size() {
    let s = session();
    let d = edited(&s);
    let versions = [d.clone(), opened(&s, &[("S", stock())], STALE)];
    for d in &versions {
        for (target, more) in [
            (TABLE, json!({})),
            (TABLE, json!({"columns": ["Odd", "Total"], "formulas": true})),
            ("S!A1:E5", json!({})),
            ("S!B2:E5", json!({"cells_only": true, "formulas": true})),
            ("S!C2", json!({"cells_only": true})),
        ] {
            let shown = read(&s, d, target, more.clone());
            let calculated = shown.to_string().matches("\"cache\":\"calculated\"").count();
            for size in [1, 3, 100] {
                let asked = || (target, more.clone());
                let pages = bulk(&s, d, asked(), RowsForm::Values, size);
                assert_eq!(typed(&pages), values(&shown), "{target} {more} by {size}");
                assert_eq!(pages.iter().map(|p| p.calculated.count).sum::<usize>(), calculated);
                let whole = bulk(&s, d, asked(), RowsForm::Cells, size);
                assert_eq!(typed(&whole), shown["rows"], "{target} {more} by {size}");
                for (page, cells) in pages.iter().zip(&whole) {
                    let said = cells.data.as_ref().unwrap().get("not_calculated").cloned();
                    assert_eq!(said.unwrap_or(json!([])), json!(page.not_calculated));
                    assert_eq!(
                        (&page.calculated, &page.not_calculated),
                        (&cells.calculated, &cells.not_calculated)
                    );
                }
                if size == 100 {
                    let why = shown.get("not_calculated").cloned().unwrap_or(json!([]));
                    assert_eq!(json!(pages[0].not_calculated), why, "{target}");
                }
            }
        }
    }
    // what Excel saved and would keep: nothing is calculated, or said of it
    let kept = opened(&s, &[("S", stock())], r#"<calcPr calcId="191029"/>"#);
    let pages = bulk(
        &s,
        &kept,
        ("S!C2:D5", json!({"cells_only": true})),
        RowsForm::Values,
        10,
    );
    assert_eq!(typed(&pages), json!([[7, 1], [8, 1], [9, 1], [1, 1]]));
    assert_eq!((pages[0].calculated.count, pages[0].not_calculated.len()), (0, 0));
}

/// Set once by a look, or from outside, a bulk read ends in its error: nothing half read is given.
#[test]
fn a_bulk_read_is_stopped_by_its_session_and_by_who_reads_it() {
    let rows = vec![&["=1+1", "=NOPE()|7"][..]; 10_000];
    for (target, form) in [("S!A1:B10000", RowsForm::Values), ("S!A1:B10000", RowsForm::Cells)] {
        let at = Arc::new(AtLook::default());
        let cancel = Arc::clone(&at) as Arc<dyn Cancel>;
        let s = session_stopped_by(SheetsFormat::new(repo_office_tables()), cancel);
        let d = opened(&s, &[("S", sheet(&rows))], STALE);
        let asked = || (target, json!({"cells_only": true}));
        at.0.store(2, Ordering::SeqCst);
        let mut stopped = reader(&s, &d, asked(), form, 5_000);
        let first = stopped.next_page().unwrap();
        assert_eq!(first.unwrap_err().to_json()["code"], json!("timeout"));
        assert!(stopped.next_page().is_none());
        at.0.store(0, Ordering::SeqCst);
        let mut closed = reader(&s, &d, asked(), form, 5_000);
        let stop = Arc::new(CancelToken::new());
        closed.stopped_by(Arc::clone(&stop) as Arc<dyn Cancel>);
        assert_eq!(closed.next_page().unwrap().unwrap().calculated.count, 5_000);
        stop.cancel();
        assert_eq!(
            closed.next_page().unwrap().unwrap_err().to_json()["code"],
            json!("timeout")
        );
    }
}
