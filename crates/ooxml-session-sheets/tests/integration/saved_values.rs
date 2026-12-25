//! What a saved file holds in its formula cells: after an edit that makes Excel calculate, the
//! value every tool gives of the cell, or none where they give none; else what it held. Every
//! name and figure is made up.

use crate::carried::any_edit;
use crate::common::{call, opened, parts, read, session, sheet, values, zipped, KEPT};
use crate::one_value::{data, declared};
use ooxml_base::LocalMoment;
use ooxml_session::{CallContext, DocId, DocKind, SaveHow, Session};
use ooxml_sheets::cells::{stored_sheet, StoredValue};
use ooxml_sheets::Workbook;
use serde_json::{json, Value};
use std::sync::Arc;

const CALC: &str = r#"<calcPr calcId="191029"/>"#;

/// `doc` as the application saves it.
fn saved(s: &Session, doc: &str) -> Arc<[u8]> {
    s.save(&DocId::parse(doc).unwrap()).unwrap().into()
}

fn workbook(bytes: &Arc<[u8]>) -> Workbook {
    Workbook::open(Arc::clone(bytes), &ooxml_opc::Limits::default()).unwrap()
}

/// The part of `bytes`' sheet `n`, as text.
fn xml(bytes: &Arc<[u8]>, n: usize) -> String {
    let package = ooxml_opc::Package::open(Arc::clone(bytes), &ooxml_opc::Limits::default()).unwrap();
    let part = package.read(&format!("xl/worksheets/sheet{n}.xml")).unwrap().unwrap();
    String::from_utf8(part.to_vec()).unwrap()
}

/// `doc` as `save_document` saves it at `now`, and what it says of its values.
fn by_the_tool(s: &Session, doc: &str, now: Option<LocalMoment>) -> (Arc<[u8]>, Value) {
    let context = CallContext {
        now,
        ..CallContext::default()
    };
    let arguments = json!({"doc": doc, "name": "made-up.xlsx", "format": "xlsx"});
    let result = s.call("save_document", arguments, &context);
    let reply = Value::Object(result.to_json());
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let bytes = result.app.files[0].bytes.clone();
    (bytes.into(), reply["data"]["saved"].clone())
}

/// What `bytes` hold in the cells `A1` to `F9` of sheet `n` (from 0), typed by nothing: each
/// cell's value, by its name.
fn held(bytes: &Arc<[u8]>, n: usize) -> Value {
    let book = workbook(bytes);
    let found = stored_sheet(&book, &book.sheets()[n]).unwrap();
    let cell = |((row, column), cell): (&(u32, u32), &ooxml_sheets::cells::StoredCell)| {
        let name = format!("{}{row}", char::from(b'@' + u8::try_from(*column).unwrap()));
        (name, cell.value.as_ref().map_or(Value::Null, plain))
    };
    found.cells.iter().map(cell).collect::<serde_json::Map<_, _>>().into()
}

fn plain(value: &StoredValue) -> Value {
    match value {
        StoredValue::Number(n) => json!(n),
        StoredValue::Bool(b) => json!(b == "1"),
        StoredValue::Text(t) | StoredValue::Error(t) | StoredValue::Date(t) | StoredValue::Bad(t) => json!(t),
    }
}

fn set(s: &Session, d: &str, cells: Value) {
    data(
        s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": cells, "replace_formulas": true}),
    );
}

#[test]
fn a_saved_file_holds_the_values_the_tools_give_and_no_old_one() {
    let s = session();
    let rows = sheet(&[
        &["2", "=A1*2|4", "=NOPE(A1)|9", "=NOPE(E1)|7", "1"],
        &["=B1+1|5", "=E1+1|2", "=[1]Prices!A1|50"],
    ]);
    let d = opened(&s, &[("S", rows)], KEPT);
    set(
        &s,
        &d,
        json!([{"address": "S!A1", "number": 5}, {"address": "S!F1", "formula": "=A1&\" pieces\""}]),
    );
    let bytes = saved(&s, &d);
    assert_eq!(
        held(&bytes, 0),
        json!({"A1": 5.0, "B1": 10.0, "C1": null, "D1": 7.0, "E1": 1.0, "F1": "5 pieces",
            "A2": 11.0, "B2": 2.0, "C2": 50.0})
    );
    let shown = values(&read(&s, &d, "S!A1:F1", json!({"cells_only": true})));
    assert_eq!(shown, json!([[5, 10, null, 7, 1, "5 pieces"]]));
    assert!(
        xml(&bytes, 1).contains(r#"<f>NOPE(E1)</f><v>7</v>"#),
        "its bytes as they were"
    );

    let (file, said) = by_the_tool(&s, &d, None);
    assert_eq!(held(&file, 0), held(&bytes, 0));
    assert_eq!(
        said,
        json!({"verified": 2, "calculation": "invalidated", "without_value": 1, "not_calculated": [
            {"reason": "unknown_function", "name": "NOPE", "at": "S!C1", "count": 2, "old_values": 1, "outdated": 1},
            {"reason": "unsupported", "name": "[1]Prices", "at": "S!C2", "count": 1, "old_values": 1},
        ]})
    );
    // what the next edit changes back is written back
    set(&s, &d, json!([{"address": "S!A1", "number": 2}]));
    let again = held(&saved(&s, &d), 0);
    assert_eq!((&again["B1"], &again["C1"]), (&json!(4.0), &json!(9.0)));
}

/// The formula cells of `xml`, as it writes them.
fn formulas(xml: &str) -> Vec<&str> {
    let cells = xml.split("<c ").skip(1);
    cells
        .filter(|c| c.contains("<f"))
        .map(|c| c.split("</c>").next().unwrap())
        .collect()
}

#[test]
fn a_workbook_never_edited_or_only_formatted_keeps_every_formula_cell_as_it_is() {
    let rows = sheet(&[&["2", "=A1*2|7", "=A1+1", "=NOPE(A1)|9"]]);
    for calc in [KEPT, "", r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#] {
        let s = session();
        let bytes: Arc<[u8]> = zipped(parts(&[("S", rows.clone())], calc)).into();
        let d = s.open(Arc::clone(&bytes), DocKind::Xlsx, "made-up.xlsx").unwrap();
        let d = d.to_string();
        read(&s, &d, "S!A1:D1", json!({}));
        assert_eq!(saved(&s, &d), bytes, "{calc}");
        assert_eq!(by_the_tool(&s, &d, None).1.get("not_calculated"), None);
        let before = xml(&bytes, 1);
        data(
            &s,
            "xlsx_format",
            json!({"doc": d, "target": ["S!A1"], "number_format": "0.00"}),
        );
        for file in [saved(&s, &d), by_the_tool(&s, &d, None).0] {
            assert_ne!(file, bytes);
            assert_eq!(formulas(&xml(&file, 1)), formulas(&before), "{calc}");
        }
        // edited and undone: as it was
        set(&s, &d, json!([{"address": "S!A1", "number": 3}]));
        assert_eq!(held(&saved(&s, &d), 0)["B1"], json!(6.0));
        call(&s, "undo", json!({"doc": d}));
        assert_eq!(formulas(&xml(&saved(&s, &d), 1)), formulas(&before), "{calc}");
    }
}

#[test]
fn every_kind_of_value_is_saved_as_the_tools_give_it() {
    let rows = r#"<sheetData>
        <row r="1"><c r="A1"><v>1</v></c><c r="B1" t="str"><f>A1&gt;1</f><v>old</v></c><c r="C1" t="b"><f>1/(A1-2)</f><v>1</v></c><c r="D1"><f>"  "&amp;"a&lt;b"</f><v>5</v></c><c r="E1" t="e"><f>IF(A1=2,"","x")</f><v>#N/A</v></c><c r="F1" t="inlineStr"><f>A1/3</f><is><t>old</t></is></c><c r="G1" t="s"><f>"al"&amp;"pha"</f><v>0</v></c></row>
        <row r="2"><c r="A2"><f t="shared" ref="A2:C2" si="0">A1+$A$1</f><v>2</v></c><c r="B2"><f t="shared" si="0"/></c><c r="C2"><f t="shared" si="0"/><v>9</v></c></row>
        <row r="3"><c r="A3"><f t="array" ref="A3:B3">NOPE(A1)</f><v>3</v></c><c r="B3"><v>4</v></c><c r="C3"><f t="array" ref="C3:D3">NOPE(H9)</f><v>5</v></c><c r="D3"><v>6</v></c></row>
        <row r="4"><c r="A4"><f t="dataTable" ref="A4:B4" dt2D="0" dtr="1" r1="A1"/><v>7</v></c><c r="B4"><v>8</v></c><c r="C4"><f>NOPE(INDIRECT("A1"))</f><v>1</v></c><c r="D4"><f>D4+A1</f><v>1</v></c><c r="E4"><f>SUM(OFFSET(A1,0,0,2))+INDIRECT("A"&amp;1)</f><v>1</v></c></row>
        </sheetData>"#;
    let s = session();
    let d = opened(&s, &[("S", rows.to_owned())], KEPT);
    set(&s, &d, json!([{"address": "S!A1", "number": 2}]));
    let file = saved(&s, &d);
    let now = held(&file, 0);
    assert_eq!(
        now,
        json!({"A1": 2.0, "B1": true, "C1": "#DIV/0!", "D1": "  a<b", "E1": "", "F1": 2.0 / 3.0, "G1": "alpha",
            "A2": 4.0, "B2": 3.0, "C2": "#DIV/0!", "A3": null, "C3": 5.0, "D3": 6.0,
            "A4": null, "C4": null, "D4": null, "E4": 8.0})
    );
    let written = xml(&file, 1);
    for cell in [
        r#"<c r="C1" t="e"><f>1/(A1-2)</f><v>#DIV/0!</v></c>"#,
        r#"<f>"  "&amp;"a&lt;b"</f><v xml:space="preserve">  a&lt;b</v>"#,
        r#"<c r="E1" t="str"><f>IF(A1=2,"","x")</f><v></v></c>"#,
        r#"<c r="A2"><f t="shared" ref="A2:C2" si="0">A1+$A$1</f><v>4</v></c>"#,
        r#"<c r="A3"><f t="array" ref="A3:B3">NOPE(A1)</f></c><c r="B3"></c>"#,
    ] {
        assert!(written.contains(cell), "{cell} in {written}");
    }
    assert_eq!(held(&by_the_tool(&s, &d, None).0, 0), now);
}

#[test]
fn todays_date_is_saved_where_the_application_says_which_day_it_is() {
    let s = session();
    let rows = sheet(&[&["1", "=TODAY()+A1|5", "=B1*2|10"]]);
    let d = opened(&s, &[("S", rows)], KEPT);
    let day = LocalMoment {
        day: 20_811,
        hundredths: 0,
    };
    let id = DocId::parse(&d).unwrap();
    let both = |now| {
        let how = SaveHow {
            now,
            ..SaveHow::default()
        };
        let app = s.save_at(&id, s.snapshot(&id).unwrap().any(), how).unwrap();
        let app = held(&Arc::from(app.data.to_vec()), 0);
        assert_eq!(held(&by_the_tool(&s, &d, now).0, 0), app);
        json!([app["B1"], app["C1"]])
    };
    set(&s, &d, json!([{"address": "S!E9", "number": 2}]));
    assert_eq!(both(None), json!([5.0, 10.0]), "nothing it rests on was changed");
    assert_eq!(both(Some(day)), json!([46_381.0, 92_762.0]));
    set(&s, &d, json!([{"address": "S!A1", "number": 2}]));
    assert_eq!(both(None), json!([null, null]));
    assert_eq!(both(Some(day)), json!([46_382.0, 92_764.0]));
}

/// A hidden formula cell has its value in the file, its owner's. A cell that tells of one has
/// none, however far away: a formula written now, one over another, a name or a table's column in
/// between, a key that chooses the hidden cell. The file may be opened again for the same model.
#[test]
fn nothing_a_model_edits_brings_a_hidden_value_out_by_saving_and_opening_again() {
    let fields = json!([{"column": "A", "id": "code"}, {"column": "B", "id": "qty"}, {"column": "C", "hidden": true}]);
    let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let rows = sheet(&[
        &[
            "Code",
            "Qty",
            "Cost",
            "",
            "L-1",
            "=VLOOKUP(E1,A2:C3,3,FALSE)|71",
            "=F1*2|142",
        ],
        &["L-1", "1", "71", "", "1", "=SUM(Costs)*E2|163", "=F2+1|164"],
        &[
            "L-2",
            "2",
            "=B3*46|92",
            "",
            "1",
            "=SUM(Stock[Cost])*E3|163",
            "=IF(F3&gt;0,\"y\",\"n\")|y",
        ],
        &["L-3", "1", "", "", "1", "=B2*E4|1", "=F4&amp;\" of \"&amp;F1|1 of 71"],
    ]) + &format!(r#"<tableParts count="1"><tablePart xmlns:r="{office}" r:id="rId1"/></tableParts>"#);
    let names = format!(r#"<definedNames><definedName name="Costs">S!$C$2:$C$3</definedName></definedNames>{CALC}"#);
    let mut parts = parts(&[("S", rows)], &names);
    parts.push((
        "xl/worksheets/_rels/sheet1.xml.rels".into(),
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{office}/table" Target="../tables/table1.xml"/></Relationships>"#),
    ));
    parts.push((
        "xl/tables/table1.xml".into(),
        r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Stock" displayName="Stock" ref="A1:C3"><autoFilter ref="A1:C3"/><tableColumns count="3"><tableColumn id="1" name="Code"/><tableColumn id="2" name="Qty"/><tableColumn id="3" name="Cost"/></tableColumns></table>"#.into(),
    ));
    let s = declared(&fields);
    let d = s
        .open(Arc::from(zipped(parts)), DocKind::Xlsx, "made-up.xlsx")
        .unwrap()
        .to_string();
    let untouched = held(&saved(&s, &d), 0);
    assert_eq!(untouched["G2"], json!(164.0));
    let edits = json!([{"address": "S!E1", "text": "L-2"}, {"address": "S!E2", "number": 2},
        {"address": "S!E3", "number": 3}, {"address": "S!E4", "number": 4}, {"address": "S!B3", "number": 3},
        {"address": "S!H1", "formula": "=C3"}]);
    set(&s, &d, edits);
    let (file, said) = by_the_tool(&s, &d, None);
    let now = held(&file, 0);
    assert_eq!((&now["C3"], &now["F4"]), (&json!(138.0), &json!(4.0)), "{now}");
    let telling = ["F1", "G1", "F2", "G2", "F3", "G3", "G4", "H1"];
    for cell in telling {
        assert_eq!(now[cell], json!(null), "{cell}");
    }
    let again = s.open(file, DocKind::Xlsx, "made-up.xlsx").unwrap().to_string();
    let target = json!({"cells_only": true, "formulas": true});
    let given = read(&s, &again, "S!A1:H4", target);
    for hidden in ["138", "209", "142", "163"] {
        assert!(!given["rows"].to_string().contains(hidden), "{hidden}: {given}");
    }
    let cells = given["rows"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|r| r.as_array().unwrap());
    let empty =
        cells.filter(|c| telling.iter().any(|t| c["a"] == json!(format!("S!{t}"))) && c.get("v") == Some(&json!(null)));
    assert_eq!(empty.count(), telling.len(), "{given}");
    // the reply says what a read of the same cells does
    assert_eq!(said["without_value"], json!(telling.len()));
    let read = read(&s, &d, "S!E1:H4", json!({}));
    assert_eq!(said["not_calculated"], read["not_calculated"], "{said}");
    assert!(!said.to_string().contains("S!C"), "{said}");
}

fn names(s: &Session, doc: &str) -> Vec<String> {
    let described = call(s, "describe", json!({"doc": doc}));
    let sheets = described["data"]["sheets"].as_array().unwrap().iter();
    sheets.map(|s| s["name"].as_str().unwrap().to_owned()).collect()
}

/// What a read gives of each cell of `sheets`, by its name.
fn shown(s: &Session, doc: &str, sheets: &[String]) -> Vec<Value> {
    let of = |sheet: &String| {
        let found = read(
            s,
            doc,
            &format!("{sheet}!A1:H9"),
            json!({"cells_only": true, "max_chars": 20_000}),
        );
        assert_eq!(found.get("cut"), None, "{found}");
        let rows = found["rows"].as_array().unwrap().iter();
        let cells = rows.flat_map(|row| row.as_array().unwrap().clone());
        cells
            .map(|c| {
                (
                    c["a"].as_str().unwrap().split('!').nth(1).unwrap().to_owned(),
                    c["v"].clone(),
                )
            })
            .collect()
    };
    sheets.iter().map(of).collect()
}

#[test]
fn whatever_the_edits_the_file_holds_what_the_tools_give() {
    let odd = r#"<row r="7"><c r="A7"><f t="array" ref="A7:B7">NOPE(B1:C1)</f><v>1</v></c><c r="B7"><v>2</v></c><c r="C7"><f>A7+1</f><v>2</v></c><c r="D7"><f>NOPE(INDIRECT("A1"))</f><v>3</v></c></row><row r="8"><c r="A8"><f t="dataTable" ref="A8:B8" dt2D="0" dtr="1" r1="A1"/><v>7</v></c><c r="B8"><v>8</v></c><c r="C8"><f>[1]X!A1*D1</f><v>3</v></c><c r="D8" t="b"><f>A1&gt;3</f><v>0</v></c></row></sheetData>"#;
    let base = [
        (
            "A",
            sheet(&[
                &["1", "=B!A1*2|10", "=NOPE(A1)|3", "$0"],
                &["=SUM(B!A1:A2)|11", "=D1&amp;\"x\"|alphax", "4", "=NOPE(C2)|2"],
            ])
            .replace("</sheetData>", odd),
        ),
        ("B", sheet(&[&["5", "$1"], &["6", "=A!C1+1|4"]])),
        ("C", sheet(&[&["7", "=A!B1|10"]])),
    ];
    let mut without = 0;
    for seed in 1..=4_u64 {
        let s = session();
        let d = opened(&s, &base, KEPT);
        let (mut state, mut log) = (seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), Vec::new());
        for step in 0..40 {
            let mut below = |n: u64| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 20) % n
            };
            let sheets = names(&s, &d);
            let (tool, mut arguments) =
                any_edit(&mut below, &sheets.iter().map(String::as_str).collect::<Vec<_>>(), step);
            arguments["doc"] = json!(d);
            log.push(format!("{tool} {arguments}"));
            call(&s, tool, arguments);
            let sheets = names(&s, &d);
            let (file, said) = by_the_tool(&s, &d, None);
            without += said["without_value"].as_u64().unwrap_or(0);
            let given = shown(&s, &d, &sheets);
            for (n, given) in given.iter().enumerate() {
                let held = held(&file, n);
                let stored = held.as_object().unwrap();
                let told = given.as_object().unwrap();
                for cell in stored.keys().chain(told.keys()) {
                    let value = &held[cell];
                    let same = match (value.as_f64(), given[cell].as_f64()) {
                        (Some(one), Some(two)) => (one - two).abs() < 1e-12,
                        _ => *value == given[cell],
                    };
                    assert!(same, "seed {seed}: {n}!{cell} {value} {}: {log:#?}", given[cell]);
                }
            }
            let fresh = s.open(file, DocKind::Xlsx, "made-up.xlsx").unwrap();
            assert_eq!(shown(&s, &fresh.to_string(), &sheets), given, "seed {seed}: {log:#?}");
            s.close(&fresh).unwrap();
        }
    }
    assert!(without > 40, "{without}");
}

#[test]
fn a_sheet_in_another_encoding_is_saved_with_its_values() {
    let text = |sheet: &str| {
        format!("<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">{sheet}</worksheet>")
    };
    let other = text(&sheet(&[&["=S!A1&amp;\"é\"|1é", "=S!A1*2|2"]]));
    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend(other.encode_utf16().flat_map(u16::to_le_bytes));
    let bytes = Arc::from(zipped(parts(&[("S", sheet(&[&["1"]])), ("T", String::new())], KEPT)));
    let package = ooxml_opc::Package::open(bytes, &ooxml_opc::Limits::default()).unwrap();
    let package = package.with_bytes("xl/worksheets/sheet2.xml", utf16.into());
    let s = session();
    let d = s
        .open(package.save().unwrap().into(), DocKind::Xlsx, "made-up.xlsx")
        .unwrap()
        .to_string();
    set(&s, &d, json!([{"address": "S!A1", "number": 7}]));
    assert_eq!(held(&by_the_tool(&s, &d, None).0, 1), json!({"A1": "7é", "B1": 14.0}));
}

#[test]
fn a_declared_table_keyed_by_formulas_is_the_same_in_the_file() {
    let s = declared(&json!([{"column": "A", "id": "key"}, {"column": "B", "id": "no"}, {"column": "C", "id": "qty"}]));
    let keyed = |r: u32| format!("=\"k-\"&amp;B{r}|old-{r}");
    let (one, two) = (keyed(2), keyed(3));
    let rows = sheet(&[&["Key", "No", "Qty"], &[&one, "1", "=B2*10"], &[&two, "2", "=B3*10|5"]]);
    let d = opened(&s, &[("S", rows)], KEPT);
    set(&s, &d, json!([{"address": "S!B3", "number": 7}]));
    let file = saved(&s, &d);
    let again = s.open(file, DocKind::Xlsx, "made-up.xlsx").unwrap().to_string();
    for doc in [&d, &again] {
        assert_eq!(
            values(&read(&s, doc, "t:lines/k-7", json!({}))),
            json!([["k-7", 7, 70]])
        );
        assert_eq!(
            values(&read(&s, doc, "t:lines/k-1", json!({}))),
            json!([["k-1", 1, 10]])
        );
    }
    let regions = |doc: &str| call(&s, "describe", json!({"doc": doc}))["data"]["regions"].clone();
    assert_eq!(regions(&d), regions(&again));
}
