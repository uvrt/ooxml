//! A formula typed with a table's own row (`[@Qty]`), written by each tool that takes one, is
//! stored as Excel stores it and calculated as Excel calculates it
//! (excel/observations/typed-formulas-excel.json: each text typed in Excel). Every name is made up.

use crate::common::{self, call, session, zipped};
use ooxml_session::{DocId, DocKind, Session};
use ooxml_tools_sheets::config::{declarations, SessionConfig};
use serde_json::{json, Value};
use std::sync::Arc;

const EXCEL: &str = include_str!("../../../ooxml-oracle/excel/observations/typed-formulas-excel.json");

/// The table `name`'s workbook as Excel had it before, opened: `Sales` over T!A1:D5 (Item, Qty,
/// Unit #'x], Total, a totals row), `Odd` and `Signs` of names with signs.
fn opened(s: &Session, name: &str) -> DocId {
    let excel: Value = serde_json::from_str(EXCEL).unwrap();
    let parts = excel["books"][name].as_object().unwrap();
    let parts = parts
        .iter()
        .map(|(part, text)| (part.clone(), text.as_str().unwrap().to_owned()));
    let id = s.open(Arc::from(zipped(parts.collect())), DocKind::Xlsx, "made-up.xlsx");
    id.unwrap()
}

fn set(s: &Session, doc: &DocId, at: &str, formula: &str) -> Value {
    let cells = json!([{"address": at, "formula": formula}]);
    call(
        s,
        "xlsx_set_cells",
        json!({"doc": doc.to_string(), "cells": cells, "replace_formulas": true}),
    )
}

/// The cell's formula and value as `xlsx_read` gives them.
fn read(s: &Session, doc: &DocId, at: &str) -> (String, Value) {
    let asked = json!({"formulas": true, "cells_only": true});
    let cell = common::read(s, &doc.to_string(), at, asked)["rows"][0][0].clone();
    (cell["f"].as_str().unwrap_or_default().to_owned(), cell["v"].clone())
}

fn saved(s: &Session, doc: &DocId) -> Vec<u8> {
    s.snapshot(doc).unwrap().package().save().unwrap()
}

/// The workbook as saved, kept for Excel to open.
fn keep(s: &Session, doc: &DocId, name: &str) {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("f10-{name}.xlsx"));
    std::fs::write(path, saved(s, doc)).unwrap();
}

/// The detail of a refusal of code `bad_formula`.
fn refused(done: &Value) -> String {
    assert_eq!(done["error"]["details"]["code"], json!("bad_formula"), "{done}");
    done["error"].to_string()
}

/// Where a text is stored otherwise than Excel stored it, and as what: Excel took none of the first
/// ones, which can mean one thing alone, or left one whose column is not there (`#REF!`) out; the
/// others say the same. (The probe's Excel reads `[Qty]` as one cell, as a file's `Sales[Qty]` does.)
const OTHERWISE: [(&str, &str); 7] = [
    ("Odd[@Net, gross]", "Odd[[#This Row],[Net, gross]]"),
    ("Odd[@x:y]", "Odd[[#This Row],[x:y]]"),
    ("SUM(Signs[a@b])", "SUM(Signs[a@b])"),
    ("SUM(Sales[Nope])", "SUM(Sales[Nope])"),
    ("SUM(Signs[a'@b])", "SUM(Signs[a'@b])"),
    ("[Qty]", "Sales[Qty]"),
    ("COUNTA(Sales[[#This Row]])", "COUNTA(Sales[[#This Row]])"),
];

#[test]
fn a_typed_formula_is_stored_and_calculated_as_excel_does() {
    let s = session();
    let excel: Value = serde_json::from_str(EXCEL).unwrap();
    let mut wrong = Vec::new();
    for case in excel["cases"].as_array().unwrap() {
        let text = |key: &str| case[key].as_str().unwrap_or_default();
        let (typed, stored) = (text("typed"), case["stored"].as_str());
        if !typed.contains('[') {
            continue; // not of a table
        }
        let doc = opened(&s, text("table"));
        let done = set(&s, &doc, text("cell"), &format!("={typed}"));
        let ours = (done["ok"] == json!(true)).then(|| read(&s, &doc, text("cell")));
        let formula = ours.as_ref().map(|(f, _)| f.replace(' ', ""));
        let other = OTHERWISE.iter().find(|(t, _)| *t == typed).map(|(_, f)| *f);
        let same = formula == other.or(stored).map(|f| f.replace(' ', ""));
        let value = match (&ours, &case["value"]) {
            // not calculated: over its own cell, which is a circle
            (Some((f, Value::Null)), _) => text("cell") == "T!D3" && !f.contains("Qty"),
            (Some((_, Value::Number(n))), Value::Array(told)) => {
                told[1].as_str().unwrap().parse() == Ok(n.as_f64().unwrap())
            }
            (Some((_, v)), Value::Array(told)) => v == &told[1],
            (_, _) => stored.is_none(),
        };
        if !(same && value) {
            wrong.push(format!(
                "{} {typed}: Excel {stored:?} {}, here {ours:?}",
                text("cell"),
                case["value"]
            ));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn a_new_table_and_rows_appended_take_formulas_with_their_own_row() {
    let s = session();
    let doc = opened(&s, "Sales");
    let ok = |done: Value| assert_eq!(done["ok"], json!(true), "{done}");
    // the table is made with the call, its name given or not
    let row = |item: &str, qty: i32| json!([{"text": item}, {"number": qty}, {"formula": "=[@Qty]*2+SUM([Qty])"}]);
    let block = |at: &str| json!({"doc": doc.to_string(), "at": at, "headers": ["Item", "Qty", "Double"], "rows": [row("Lamp", 3), row("Rug", 5)], "table": true});
    let mut named = block("R!C1");
    named["name"] = json!("Stock");
    ok(call(&s, "xlsx_write_table", named));
    ok(call(&s, "xlsx_write_table", block("R!H1")));
    // a row's cells typed as text would be, one with the table's name; the table grows over them
    let more = json!([row("Vase", 1), [{"text": "Mat"}, {"number": 4}, {"formula": "=stock[@[Qty]]+1"}]]);
    ok(call(
        &s,
        "xlsx_write_table",
        json!({"doc": doc.to_string(), "at": "t:Stock", "rows": more}),
    ));
    let own = "Stock[[#This Row],[Qty]]";
    let expected = [
        ("R!E2", format!("{own}*2+SUM(Stock[Qty])"), 19),
        ("R!E4", format!("{own}*2+SUM(Stock[Qty])"), 15),
        ("R!E5", format!("{own}+1"), 5),
        ("R!J3", "Table1[[#This Row],[Qty]]*2+SUM(Table1[Qty])".to_owned(), 18),
    ];
    for (at, formula, value) in expected {
        let (f, v) = read(&s, &doc, at);
        assert_eq!((f.as_str(), v.as_f64()), (&*formula, Some(value.into())), "{at}");
        // what a read gives is written back as it is
        ok(set(&s, &doc, at, &f));
        assert_eq!(read(&s, &doc, at), (f, v), "{at}");
    }
    ok(set(&s, &doc, "T!D2", "=[@Qty]*[@[Unit '#''x']]]"));
    ok(set(&s, &doc, "T!F3", "=SUM(Sales[@[Qty]:[Unit '#''x']]])"));
    ok(set(&s, &doc, "T!F4", "=COUNTA(Sales[@])"));
    ok(set(
        &s,
        &doc,
        "T!F2",
        "=IF([Book.xlsx]Sheet1!A1+[1]!Other[Qty]=1,\"[@Qty]\",SUM(INDIRECT(\"Sales[@Qty]\")))",
    ));
    assert!(read(&s, &doc, "T!F2")
        .0
        .ends_with("IF([Book.xlsx]Sheet1!A1+[1]!Other[Qty]=1,\"[@Qty]\",SUM(INDIRECT(\"Sales[@Qty]\")))"));
    ok(call(
        &s,
        "xlsx_set_cells",
        json!({"doc": doc.to_string(), "cells": [{"address": "T!F2", "blank": true}], "replace_formulas": true}),
    ));
    keep(&s, &doc, "typed");
}

#[test]
fn a_reference_that_cannot_be_written_is_refused_with_what_can() {
    let s = session();
    let doc = opened(&s, "Sales");
    let before = saved(&s, &doc);
    let told = |at: &str, formula: &str| refused(&set(&s, &doc, at, formula));
    assert!(told("T!F3", "=[@Qty]*2").contains("name the table, as Sales[[#This Row],[Qty]]"));
    assert!(told("T!D3", "=[@Colour]")
        .contains(r#"no such column that you see; its columns are ['Item', 'Qty', \"Unit #'x]\", 'Total']"#));
    assert!(told("T!F3", "=Stock[@Qty]").contains("no table of that name; the tables are ['Sales']"));
    assert!(told("T!D3", "=[@Unit #'x]]").contains("Sales[@[Qty]]"));
    for formula in ["=R!Sales[@Qty]", "=T![@Qty]", "=Sales [@Qty]"] {
        assert!(told("T!D3", formula).contains("Sales[@[Qty]]"), "{formula}");
    }
    for formula in ["=[@Colour]", "=Stock[@Qty]"] {
        assert!(
            !told("T!D3", formula).contains(formula.trim_start_matches('=')),
            "{formula}"
        );
    }
    assert_eq!(saved(&s, &doc), before);
}

/// A column hidden from the model and one that is not there are refused in the same words, and
/// neither the hidden one nor a withheld sheet's table is named.
#[test]
fn a_refusal_tells_nothing_of_what_is_hidden() {
    let s = session();
    let hides = json!([{"name": "lines", "sheets": "T", "header_row": 1, "last_row": 4, "key": "item",
        "fields": [{"column": "A", "id": "item"}, {"column": "B", "id": "qty", "hidden": true}]}]);
    let config = SessionConfig {
        tables: Some(declarations(&hides).unwrap()),
        policies: Vec::new(),
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(config));
    let doc = opened(&s, "Sales");
    let told = |formula: &str| refused(&set(&s, &doc, "T!F3", formula));
    let there = told("=Sales[@Qty]");
    assert_eq!(there, told("=Sales[@Nope]"));
    assert!(there.contains("'Item'") && !there.contains("Qty"), "{there}");
}

/// A function newer than the file format is stored with its prefix by each way a formula is
/// written, and calculated where this library calculates it.
#[test]
fn a_newer_function_is_stored_with_its_prefix() {
    let s = session();
    let doc = opened(&s, "Sales");
    let ok = |done: Value| {
        assert_eq!(done["ok"], json!(true), "{done}");
        assert_eq!(done["warnings"].as_array().map_or(0, Vec::len), 0, "{done}");
    };
    let written = [
        ("T!F2", "=XLOOKUP(\"Rug\",Sales[Item],Sales[Qty])", "_xlfn.XLOOKUP(\"Rug\",Sales[Item],Sales[Qty])"),
        ("T!F3", "=ifna(NA(),[Qty])", ""),
        ("T!F3", "=ifna(NA(),7)", "_xlfn.IFNA(NA(),7)"),
        ("T!F4", "=_xlfn.STDEV.S(B2:B4)", "_xlfn.STDEV.S(B2:B4)"),
        ("T!D2", "=LET(q,[@Qty],IFS(q>1,\"IFS(\"&q,TRUE,CONCAT(q)))",
            "_xlfn.LET(_xlpm.q,Sales[[#This Row],[Qty]],_xlfn.IFS(_xlpm.q>1,\"IFS(\"&_xlpm.q,TRUE,_xlfn.CONCAT(_xlpm.q)))"),
    ];
    for (at, typed, stored) in written {
        let done = set(&s, &doc, at, typed);
        if stored.is_empty() {
            refused(&done);
            continue;
        }
        ok(done);
        let (f, _) = read(&s, &doc, at);
        assert_eq!(f.trim_start_matches('='), stored);
        // what a read gives is written back as it is
        ok(set(&s, &doc, at, &f));
        assert_eq!(read(&s, &doc, at).0, f);
    }
    assert_eq!(read(&s, &doc, "T!F3").1, json!(7));
    let rows = json!([[{"text": "a"}, {"number": 1}, {"formula": "=TEXTJOIN(\"-\",TRUE,[@Name],[@N])"}]]);
    let block =
        json!({"doc": doc.to_string(), "at": "R!C1", "headers": ["Name", "N", "Text"], "rows": rows, "name": "Made"});
    ok(call(&s, "xlsx_write_table", block));
    ok(call(
        &s,
        "xlsx_write_table",
        json!({"doc": doc.to_string(), "at": "t:Made", "rows": rows}),
    ));
    for at in ["R!E2", "R!E3"] {
        let own = "Made[[#This Row],[Name]],Made[[#This Row],[N]]";
        let stored = format!("_xlfn.TEXTJOIN(\"-\",TRUE,{own})");
        assert_eq!(read(&s, &doc, at).0.trim_start_matches('='), stored);
    }
    keep(&s, &doc, "newer");
}

/// A formula that shows less in one cell than typed in Excel is written, with a warning.
#[test]
fn a_formula_that_shows_less_in_one_cell_is_told() {
    let s = session();
    let doc = opened(&s, "Sales");
    let cell = |at: &str, formula: &str| json!({"address": at, "formula": formula});
    let cells = [
        cell("T!F2", "=SORT(B2:B4)"),
        cell("T!F3", "=SUM(B2:B4*2)"),
        cell("T!F4", "=SUMPRODUCT(B2:B4*2)"),
        cell("T!G2", "=INDEX(SORT(B2:B4),2)"),
    ];
    let done = call(&s, "xlsx_set_cells", json!({"doc": doc.to_string(), "cells": cells}));
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["one_of_many"], json!(["T!F2"]), "{done}");
    assert_eq!(done["data"]["other_value"], json!(["T!F3"]), "{done}");
    let said = done["warnings"].to_string();
    assert!(
        said.contains("INDEX(SORT(A2:A9),2)") && said.contains("SUMPRODUCT(A2:A9*B2:B9)"),
        "{said}"
    );
    let rows = json!({"doc": doc.to_string(), "at": "R!C1", "rows": [[{"formula": "=UNIQUE(T!A2:A4)"}]]});
    let done = call(&s, "xlsx_write_table", rows);
    assert!(done["warnings"].to_string().contains("one_of_many"), "{done}");
    keep(&s, &doc, "one-cell");
}

/// What a workbook holds already stays: a function without its prefix that is moved or filled down,
/// and a `LAMBDA` of its own with the name of a function, also where a formula is written again.
#[test]
fn a_workbooks_own_formulas_and_names_stay() {
    let excel: Value = serde_json::from_str(EXCEL).unwrap();
    let parts = excel["books"]["Odd"].as_object().unwrap();
    let names = "</sheets><definedNames><definedName name=\"TAKE\">_xlfn.LAMBDA(_xlpm.x,_xlpm.x*100)</definedName>\
                 <definedName name=\"SUM\">T!$A$2</definedName></definedNames>";
    let parts = parts.iter().map(|(part, text)| {
        let text = text.as_str().unwrap().replace("</sheets>", names);
        let text = text.replace(
            "<c r=\"H2\"><v>128</v></c>",
            "<c r=\"H2\"><f>CONCAT(1)</f></c><c r=\"K2\"><f>TAKE(A2)</f></c>",
        );
        let own = "name=\"#no\"><calculatedColumnFormula>CONCAT(1)</calculatedColumnFormula></tableColumn>";
        (part.clone(), text.replace("name=\"#no\"/>", own))
    });
    let s = session();
    let doc = s
        .open(Arc::from(zipped(parts.collect())), DocKind::Xlsx, "made-up.xlsx")
        .unwrap();
    let ok = |done: &Value| assert_eq!(done["ok"], json!(true), "{done}");
    let number = |n: i32| json!({"number": n});
    let row: Vec<Value> = (1..8).map(number).collect();
    ok(&call(
        &s,
        "xlsx_write_table",
        json!({"doc": doc.to_string(), "at": "t:Odd", "rows": [row]}),
    ));
    let formula = |at: &str| read(&s, &doc, at).0.trim_start_matches('=').to_owned();
    assert_eq!(
        (formula("T!H2").as_str(), formula("T!H3").as_str()),
        ("CONCAT(1)", "CONCAT(1)")
    );
    for (typed, stored) in [
        ("=TAKE(A2)", "TAKE(A2)"),
        ("=BYROW(A2:B3,SUM)", "_xlfn.BYROW(A2:B3,SUM)"),
        ("=BYROW(A2:B3,MAX)", "_xlfn.BYROW(A2:B3,_xleta.MAX)"),
        ("=SUM(A2)", "SUM(A2)"),
    ] {
        let done = set(&s, &doc, "T!K2", typed);
        ok(&done);
        assert_eq!(formula("T!K2"), stored);
        assert!(done["data"].get("unknown_function").is_none(), "{done}");
    }
    let done = set(&s, &doc, "T!K2", "=REGEXTEST(A2,\"1\")");
    assert_eq!(done["data"]["unknown_function"], json!(["T!K2"]), "{done}");
    assert!(done["warnings"].to_string().contains("#NAME?"), "{done}");
    assert_eq!(formula("T!K2"), "REGEXTEST(A2,\"1\")");
    let insert = json!({"doc": doc.to_string(), "action": "insert", "sheet": "T", "lines": "1"});
    ok(&call(&s, "xlsx_rows_columns", insert));
    assert_eq!(
        (formula("T!H4").as_str(), formula("T!K3").as_str()),
        ("CONCAT(1)", "REGEXTEST(A3,\"1\")")
    );
}
