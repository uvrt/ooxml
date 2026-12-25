//! `TODAY` and `NOW` in a session's tools: every tool of one call takes its moment, and what a
//! tool keeps between calls (its answers, its indexes) is taken again once a new day or moment
//! is behind it. The clock is given. Every name and figure is made up.

use crate::common::{opened, session, sheet, values, KEPT};
use crate::one_value::{declared, reader_at, reply_at, taken_at, typed, STALE};
use ooxml_base::LocalMoment;
use ooxml_session::{DocId, Session};
use ooxml_tools::rows::RowsForm;
use serde_json::{json, Value};
use std::sync::Arc;

/// 24 December 2026, in the morning; the evening of that day; the day after.
const DAY: LocalMoment = LocalMoment {
    day: 20_811,
    hundredths: 3_600_000,
};
const EVENING: LocalMoment = LocalMoment {
    hundredths: 7_200_000,
    ..DAY
};
const NEXT: LocalMoment = LocalMoment {
    day: 20_812,
    hundredths: 1,
};

/// Bills: how many days each is due after a day, and what that makes of it.
fn bills(mark: &str) -> String {
    let total = |r: u32| format!("={mark}{r}+TODAY()-46380|9");
    let state = |r: u32| format!("={mark}IF(B{r}&gt;4,\"late\",\"open\")|old");
    sheet(&[
        &["Bill", "Days", "State", "Left"],
        &["b-1", &total(2), &state(2), "=A2&amp;\"!\"|b-1!"],
        &["b-2", &total(3), &state(3), "=A3&amp;\"!\"|b-2!"],
        &["b-3", &total(4), &state(4), "=A4&amp;\"!\"|b-3!"],
    ])
}

const TABLE: &str = "t:S!A1";

fn data(s: &Session, tool: &str, arguments: Value, now: Option<LocalMoment>) -> Value {
    let out = reply_at(s, tool, arguments, now);
    assert_eq!(out["ok"], json!(true), "{tool}: {out}");
    out["data"].clone()
}

/// The same questions of every reader at `now`, their answers.
fn asked(s: &Session, d: &str, other: &str, now: Option<LocalMoment>) -> Vec<Value> {
    let schema = json!({"tables": [{"table": TABLE, "columns": [{"name": "Days", "type": "number", "max": "4"}]}]});
    let calls = [
        ("xlsx_read", json!({"doc": d, "target": TABLE})),
        (
            "xlsx_query",
            json!({"doc": d, "table": TABLE, "where": [{"column": "State", "op": "eq", "value": "late"}]}),
        ),
        (
            "xlsx_derive",
            json!({"doc": d, "from": TABLE, "id": "sum", "measures": [{"fn": "sum", "column": "Days"}]}),
        ),
        ("xlsx_profile", json!({"doc": d, "target": TABLE})),
        ("xlsx_validate_data", json!({"doc": d, "schema": schema})),
        ("xlsx_compare", json!({"a": d, "b": other, "cells": true, "tables": []})),
        ("find_text", json!({"doc": d, "text": "late"})),
        ("describe", json!({"doc": d})),
    ];
    let mut out: Vec<Value> = calls.into_iter().map(|(tool, a)| data(s, tool, a, now)).collect();
    let mut reader = reader_at(s, d, (TABLE, json!({})), (RowsForm::Values, 10), now);
    let pages: Vec<_> = std::iter::from_fn(|| reader.next_page()).map(Result::unwrap).collect();
    out.push(typed(&pages));
    out.push(json!(format!("{:?}", taken_at(s, d, TABLE, now).rows())));
    out
}

#[test]
fn every_tool_takes_the_day_of_its_call_whatever_was_kept_of_another() {
    // where every read calculates, and in a workbook Excel saved last
    for (mark, calc) in [("", STALE), ("!", KEPT)] {
        let book = || [("S", bills(mark))];
        let other = [("S", bills(mark).replace("46380", "46379"))];
        let fresh = |now| {
            let s = session();
            let (d, o) = (opened(&s, &book(), calc), opened(&s, &other, calc));
            asked(&s, &d, &o, now)
        };
        let s = session();
        let (d, o) = (opened(&s, &book(), calc), opened(&s, &other, calc));
        let shown = json!([
            ["b-1", 2, "open", "b-1!"],
            ["b-2", 3, "open", "b-2!"],
            ["b-3", 4, "open", "b-3!"]
        ]);
        let days = asked(&s, &d, &o, Some(DAY));
        assert_eq!(values(&days[0]), shown);
        for now in [Some(DAY), Some(NEXT), Some(EVENING), None, Some(NEXT), Some(DAY)] {
            assert_eq!(asked(&s, &d, &o, now), fresh(now), "{calc} {now:?}");
        }
        let next = asked(&s, &d, &o, Some(NEXT));
        assert_ne!(next[1], days[1], "a row is late the day after");
        for (k, (one, two)) in days.iter().zip(&next).enumerate() {
            assert!(k == 5 || one != two, "{k}: {one}");
        }
        // without a zone: the reason, and no guess
        let without = asked(&s, &d, &o, None);
        assert_eq!(
            without[0]["not_calculated"][0]["reason"],
            json!("time_zone"),
            "{}",
            without[0]
        );
        assert_eq!(values(&without[0])[0][1], json!(9));
    }
}

#[test]
fn a_new_moment_of_the_same_day_leaves_what_rests_on_the_day() {
    let s = session();
    let rows = sheet(&[&["=TODAY()", "=NOW()", "=A1+1", "4"]]);
    let d = opened(&s, &[("S", rows)], STALE);
    let read = |now| {
        values(&data(
            &s,
            "xlsx_read",
            json!({"doc": d, "target": "S!A1:D1", "cells_only": true}),
            Some(now),
        ))
    };
    let (morning, evening) = (read(DAY), read(EVENING));
    assert_eq!((&morning[0][0], &morning[0][2]), (&evening[0][0], &evening[0][2]));
    assert_ne!(morning[0][1], evening[0][1]);
}

/// The index of keys a workbook keeps, and what a trace follows: each day's own.
#[test]
fn a_key_of_the_day_names_each_days_row() {
    let fields = json!([{"column": "A", "id": "key"}, {"column": "B", "id": "qty"}, {"column": "C", "id": "note"}]);
    let s = declared(&fields);
    let of = |text: &str, n: u32| format!("=\"{text}\"&amp;(TODAY()-46380+{n})|{text}{n}");
    let keys = [101, 102, 103].map(|n| of("K-", n));
    let rows = sheet(&[
        &["Key", "Qty", "Note"],
        &[&keys[0], "10", ""],
        &[&keys[1], "20", &of("see K-", 103)],
        &[&keys[2], "30", ""],
    ]);
    let d = opened(&s, &[("S", rows)], STALE);
    for (now, qty) in [(DAY, 20), (NEXT, 10), (EVENING, 20), (NEXT, 10), (DAY, 20)] {
        let found = data(&s, "xlsx_read", json!({"doc": d, "target": "t:lines/K-102"}), Some(now));
        assert_eq!(values(&found)[0][1], json!(qty), "{now:?}: {found}");
        let traced = data(
            &s,
            "xlsx_trace",
            json!({"doc": d, "rows": ["t:lines/K-103"]}),
            Some(now),
        );
        assert_eq!(
            traced["rows"]["t:lines/K-103"]["qty"],
            json!(qty + 10),
            "{now:?}: {traced}"
        );
    }
}

#[test]
fn every_page_of_a_bulk_read_is_of_the_moment_it_started() {
    let s = session();
    let rows: Vec<&[&str]> = vec![&["=NOW()"]; 9];
    let d = opened(&s, &[("S", sheet(&rows))], STALE);
    let ask = || (("S!A1:A9", json!({"cells_only": true})), (RowsForm::Cells, 2));
    let (target, form) = ask();
    let mut morning = reader_at(&s, &d, target, form, Some(DAY));
    let (target, form) = ask();
    let mut evening = reader_at(&s, &d, target, form, Some(EVENING));
    let mut told = [Vec::new(), Vec::new()];
    while let (Some(one), Some(two)) = (morning.next_page(), evening.next_page()) {
        for (page, told) in [one, two].into_iter().zip(&mut told) {
            for row in typed(&[page.unwrap()]).as_array().unwrap() {
                told.push(row[0]["v"].clone());
            }
        }
    }
    assert_eq!((told[0].len(), told[1].len()), (9, 9));
    for told in &told {
        assert!(told.iter().all(|v| *v == told[0]), "{told:?}");
    }
    assert_ne!(told[0][0], told[1][0]);
}

/// Excel's marks stay on the cells we do not change, through an edit and a save.
#[test]
fn an_edit_leaves_excels_marks() {
    let s = session();
    let d = opened(&s, &[("S", bills("!"))], KEPT);
    let edit = json!({"doc": d, "cells": [{"address": "S!A2", "text": "b-9"}, {"address": "S!F2", "number": 1}]});
    assert_eq!(reply_at(&s, "xlsx_set_cells", edit, None)["ok"], json!(true));
    let id = DocId::parse(&d).unwrap();
    let saved = s.save(&id).unwrap();
    let package = ooxml_opc::Package::open(Arc::from(&*saved), &ooxml_opc::Limits::default()).unwrap();
    let sheet = package.read("xl/worksheets/sheet1.xml").unwrap().unwrap();
    assert_eq!(String::from_utf8_lossy(&sheet).matches("ca=\"1\"").count(), 6);
}
