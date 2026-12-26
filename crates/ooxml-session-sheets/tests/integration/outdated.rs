//! A formula that is not calculated keeps its saved value where no edit can have outdated it,
//! and loses it where one may have, in every tool alike. Every name and figure is made up.

use crate::common::{opened, parts, read, session, sheet, values, zipped};
use crate::one_value::{bulk, data, declared, taken, typed};
use ooxml_session::{DocKind, Session};
use ooxml_tools::rows::RowsForm;
use serde_json::{json, Value};
use std::sync::Arc;

const CALC: &str = r#"<calcPr calcId="191029"/>"#;

fn set(s: &Session, d: &str, address: &str, number: u32) {
    let cells = json!([{"address": address, "number": number}]);
    data(
        s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": cells, "replace_formulas": true}),
    );
}

/// The first row of `target`, by value.
fn row(s: &Session, d: &str, target: &str) -> Value {
    values(&read(s, d, target, json!({})))[0].clone()
}

#[test]
fn an_edit_takes_the_saved_value_of_what_rests_on_it_and_no_other() {
    let s = session();
    let cells = sheet(&[
        &["1", "2", "3"],
        &[
            "=NOPE(A1)|10",
            "=NOPE(B1)|20",
            "=NOPE(C2)|30",
            "=NOPE(A2:B2)|40",
            "=[1]Prices!A1|50",
            "=[1]Prices!A1*B1|60",
            "=TODAY()|70",
        ],
        &["=A1*2|2", "=NOPE(A3)|80", "=B1*2|4", "=NOPE(C3)|90"],
    ]);
    let d = opened(&s, &[("S", cells)], CALC);
    let second = |s: &Session| row(s, &d, "S!A2:G2");
    let saved = json!([10, 20, 30, 40, 50, 60, 70]);
    assert_eq!(second(&s), saved);

    // an unrelated cell: nothing of what a read shows changes, a circle's value aside
    set(&s, &d, "S!A9", 1);
    let unrelated = json!([10, 20, null, 40, 50, 60, 70]);
    assert_eq!(second(&s), unrelated);
    set(&s, &d, "S!A1", 5);
    assert_eq!(second(&s), json!([null, 20, null, null, 50, 60, 70]));
    assert_eq!(
        row(&s, &d, "S!A3:D3"),
        json!([10, null, 4, 90]),
        "behind one calculated"
    );
    set(&s, &d, "S!B1", 5);
    assert_eq!(second(&s), json!([null, null, null, null, 50, null, 70]));
    assert_eq!(row(&s, &d, "S!A3:D3"), json!([10, null, 10, null]));

    // the cell says it has no value, the reply how many an edit outdated
    let told = read(&s, &d, "S!A2:G2", json!({}));
    assert_eq!(
        told["rows"][0][0],
        json!({"a": "S!A2", "v": null, "t": "blank", "formula": true, "cache": "absent", "issue": "no_cached_value"})
    );
    assert_eq!(told["rows"][0][4]["cache"], json!("invalidated"));
    assert_eq!(
        told["not_calculated"][0],
        json!({"reason": "unknown_function", "name": "NOPE", "at": "S!A2", "count": 4, "outdated": 4})
    );

    // as it was: nothing is outdated any more; and undone
    set(&s, &d, "S!A1", 1);
    assert_eq!(second(&s), json!([10, null, null, null, 50, null, 70]));
    set(&s, &d, "S!B1", 2);
    assert_eq!(second(&s), unrelated);
    for _ in 0..4 {
        data(&s, "undo", json!({"doc": d}));
    }
    assert_eq!(second(&s), unrelated);
    data(&s, "undo", json!({"doc": d}));
    assert_eq!(second(&s), saved);
}

#[test]
fn what_a_formula_may_rest_on_is_outdated_by_any_edit_and_by_no_format() {
    let s = session();
    let cells = sheet(&[
        &["1", "2"],
        &[
            "=NOPE(INDIRECT(\"A1\"))|10",
            "=NOPE(OFFSET(A1,0,1))|20",
            "=NOPE(Gone!A1)|30",
            "=NOPE(Rate)|40",
            "=NOPE(Fixed,B1)|50",
        ],
    ]);
    let names = format!(
        "<definedNames><definedName name=\"Fixed\">0.21</definedName><definedName name=\"Rate\">S!$A$1</definedName></definedNames>{CALC}"
    );
    let d = opened(&s, &[("S", cells)], &names);
    let second = || row(&s, &d, "S!A2:E2");
    set(&s, &d, "S!A9", 1);
    assert_eq!(second(), json!([null, null, null, 40, 50]));
    set(&s, &d, "S!A1", 7);
    assert_eq!(second(), json!([null, null, null, null, 50]));
}

/// A workbook that asks for a full calculation as it opens: after a change of formats alone it
/// shows what it did, and rows hidden change what only the rows shown go into.
#[test]
fn a_format_outdates_nothing_but_a_total_of_the_rows_shown() {
    let s = session();
    let cells = sheet(&[
        &[
            "1",
            "=NOPE(INDIRECT(\"A1\"))|10",
            "=NOPE(SUBTOTAL(109,A1:A2))|20",
            "=NOPE(A1:A2)|30",
        ],
        &["2"],
    ]);
    let d = opened(&s, &[("S", cells)], r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#);
    let format = |more: Value| {
        let mut arguments = json!({"doc": d, "target": ["S!2:2"]});
        arguments
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        data(&s, "xlsx_format", arguments);
        row(&s, &d, "S!A1:D1")
    };
    assert_eq!(format(json!({"number_format": "0.00"})), json!([1, 10, 20, 30]));
    assert_eq!(format(json!({"hidden": true})), json!([1, null, null, 30]));
}

/// Rows an edit filters are left out of a `SUBTOTAL` at once, and with them the rows hidden by
/// hand, wherever: a total that is not calculated is outdated then, also where only those are.
#[test]
fn a_filter_set_or_taken_away_changes_the_totals_of_the_rows_shown() {
    let s = session();
    let cells = sheet(&[
        &["Item", "Qty", "=SUBTOTAL(9,B2:B4)|7", "=SUBTOTAL(109,B2:B7)|15"],
        &["Lamp", "1", "=SUBTOTAL(9,B6:B7)|24", "=NOPE(SUBTOTAL(9,B6:B7))|5"],
        &["Desk", "2", "=NOPE(SUM(B2:B7))|6"],
        &["Lamp", "4"],
        &[""],
        &["", "8"],
        &["", "16"],
    ])
    .replace("<row r=\"6\">", "<row r=\"6\" hidden=\"1\">");
    assert!(cells.contains("hidden"));
    let d = opened(&s, &[("S", cells)], CALC);
    let totals = || {
        let rows = values(&read(&s, &d, "S!C1:D3", json!({})));
        json!([rows[0], rows[1], rows[2][0]])
    };
    let format = |filter: Value| {
        data(
            &s,
            "xlsx_format",
            json!({"doc": d, "target": ["S!A1:B4"], "filter": filter}),
        );
        totals()
    };
    set(&s, &d, "S!F1", 1);
    assert_eq!(totals(), json!([[7, 23], [24, 5], 6]));
    let lamps = json!([{"column": "Item", "values": ["Lamp"]}]);
    assert_eq!(format(lamps), json!([[5, 21], [16, null], 6]));
    set(&s, &d, "S!B4", 40);
    assert_eq!(totals(), json!([[41, 57], [16, null], null]));
    assert_eq!(format(json!([])), json!([[43, 59], [24, 5], null]));
}

/// A visible formula over cells hidden from the model says the same whatever they hold.
#[test]
fn a_formula_over_hidden_cells_is_outdated_by_any_edit() {
    let fields = json!([{"column": "A", "id": "key"}, {"column": "B", "id": "secret", "hidden": true},
        {"column": "C", "id": "odd"}]);
    let s = declared(&fields);
    for hidden in ["1", "=A9*2|1", ""] {
        let rows = sheet(&[
            &["Key", "Secret", "Odd"],
            &["k-1", hidden, "=NOPE(B2)|10"],
            &["k-2", hidden, "=NOPE(A3)|20"],
        ]);
        let d = opened(&s, &[("S", rows)], CALC);
        set(&s, &d, "S!E9", 1);
        let odd = read(&s, &d, "S!C2:C3", json!({"cells_only": true}));
        assert_eq!(values(&odd), json!([[null], [20]]), "{hidden}");
    }
}

/// A shared group, an array formula of one cell and one of several, and a data table.
#[test]
fn the_cells_of_a_group_or_an_array_are_told_apart() {
    let s = session();
    let cells = r#"<sheetData>
        <row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B3" si="0">NOPE(A1)</f><v>10</v></c></row>
        <row r="2"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" si="0"/><v>20</v></c></row>
        <row r="3"><c r="A3"><v>3</v></c><c r="B3"><f t="shared" si="0"/><v>30</v></c></row>
        <row r="4"><c r="A4"><f t="array" ref="A4">SUM(A1:A2*2)</f><v>6</v></c><c r="B4"><f t="array" ref="B4:C4">A2:A3*2</f><v>4</v></c><c r="C4"><v>6</v></c><c r="D4"><f>NOPE(C4)</f><v>40</v></c></row>
        <row r="6"><c r="A6"><f>A3*2</f><v>6</v></c><c r="B6"><v>1</v></c><c r="C6"><v>2</v></c></row>
        <row r="7"><c r="A7"><v>5</v></c><c r="B7"><f t="dataTable" ref="B7:C7" dt2D="1" dtr="1" r1="H1" r2="H2"/><v>50</v></c><c r="C7"><v>60</v></c></row>
        </sheetData>"#;
    let d = opened(&s, &[("S", cells.to_owned())], CALC);
    let all = || {
        let column = values(&read(&s, &d, "S!B1:B3", json!({})));
        (column, row(&s, &d, "S!A4:D4"), row(&s, &d, "S!B7:B7"))
    };
    set(&s, &d, "S!A9", 1);
    assert_eq!(all(), (json!([[10], [20], [30]]), json!([6, 4, 6, 40]), json!([50])));
    // the group's first cell written over: the others hold the same formula as before
    set(&s, &d, "S!B1", 1);
    assert_eq!(all().0, json!([[1], [20], [30]]));
    set(&s, &d, "S!A2", 5);
    let (column, arrays, table) = all();
    assert_eq!((column, table), (json!([[1], [null], [30]]), json!([50])));
    assert_eq!(
        (&arrays[0], &arrays[1], &arrays[3]),
        (&json!(null), &json!(null), &json!(null))
    );
    set(&s, &d, "S!A3", 5);
    assert_eq!(all().2, json!([null]), "the table's formula rests on it");
}

/// Sheet `S` with the table `Sales` over `A1:C3`, its last column not calculated.
fn sales(s: &Session) -> String {
    let rows = sheet(&[
        &[
            "Item",
            "Qty",
            "Odd",
            "",
            "=NOPE(Sales[Qty])|7",
            "=NOPE(Sales[Item])|8",
            "=NOPE(Sales[[#This Row],[Qty]])|9",
        ],
        &["a", "1", "=NOPE(Sales[[#This Row],[Qty]])|10"],
        &["b", "2", "=NOPE(Sales[[#This Row],[Qty]])|20"],
    ]);
    let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let table = format!(r#"<tableParts count="1"><tablePart xmlns:r="{office}" r:id="rId1"/></tableParts>"#);
    let mut parts = parts(&[("S", rows + &table)], CALC);
    parts.push((
        "xl/worksheets/_rels/sheet1.xml.rels".into(),
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{office}/table" Target="../tables/table1.xml"/></Relationships>"#),
    ));
    parts.push((
        "xl/tables/table1.xml".into(),
        r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Sales" displayName="Sales" ref="A1:C3"><autoFilter ref="A1:C3"/><tableColumns count="3"><tableColumn id="1" name="Item"/><tableColumn id="2" name="Qty"/><tableColumn id="3" name="Odd"/></tableColumns></table>"#.into(),
    ));
    let types = &mut parts[0].1;
    let table = r#"<Override PartName="/xl/tables/table1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/></Types>"#;
    *types = types.replace("</Types>", table);
    s.open(Arc::from(zipped(parts)), DocKind::Xlsx, "made-up.xlsx")
        .unwrap()
        .to_string()
}

#[test]
fn a_tables_column_and_a_formulas_own_row_are_what_they_name() {
    let s = session();
    let d = sales(&s);
    let odd = || values(&read(&s, &d, "S!C2:C3", json!({"cells_only": true})));
    set(&s, &d, "S!A9", 1);
    assert_eq!((odd(), row(&s, &d, "S!E1:G1")), (json!([[10], [20]]), json!([7, 8, 9])));
    set(&s, &d, "S!B3", 5);
    assert_eq!(
        (odd(), row(&s, &d, "S!E1:G1")),
        (json!([[10], [null]]), json!([null, 8, 9]))
    );
}

#[test]
fn every_tool_leaves_a_value_an_edit_outdated_out() {
    let s = session();
    let rows = || {
        sheet(&[
            &["Code", "Qty", "Odd"],
            &["c-1", "3", "=NOPE(B2)|77", "", "=NOPE(B2)|old"],
            &["c-2", "1", "=NOPE(B3)|77", "", "=NOPE(B3)|old"],
        ])
    };
    let d = opened(&s, &[("S", rows())], CALC);
    let before = opened(&s, &[("S", rows())], CALC);
    set(&s, &d, "S!B2", 4);
    let shown = json!([["c-1", 4, null], ["c-2", 1, 77]]);
    let table = "t:S!A1";
    assert_eq!(values(&read(&s, &d, table, json!({}))), shown);

    let filtered = |op: &str, value: Value| {
        let mut test = json!({"column": "Odd", "op": op});
        test.as_object_mut().unwrap().extend(value.as_object().unwrap().clone());
        values(&data(
            &s,
            "xlsx_query",
            json!({"doc": d, "table": table, "where": [test]}),
        ))
    };
    assert_eq!(filtered("gte", json!({"value": "1"})), json!([["c-2", 1, 77]]));
    assert_eq!(filtered("blank", json!({})), json!([["c-1", 4, null]]));

    let measures = json!([{"fn": "sum", "column": "Odd"}, {"fn": "count", "column": "Odd"}]);
    let derived = data(
        &s,
        "xlsx_derive",
        json!({"doc": d, "from": table, "id": "m", "measures": measures}),
    );
    assert_eq!(values(&derived), json!([[77.0, 1]]), "{derived}");
    assert_eq!(derived["cache"], json!({"invalidated": 1, "absent": 1}), "{derived}");
    assert_eq!(derived["not_calculated"][0]["outdated"], json!(1), "{derived}");

    let found = data(&s, "find_text", json!({"doc": d, "text": "old"}));
    let matches = found["matches"].to_string();
    assert!(matches.contains("S!E3") && !matches.contains("S!E2"), "{found}");

    // each of the two by its own edits
    for (a, b) in [(&before, &d), (&d, &before)] {
        let compared = data(&s, "xlsx_compare", json!({"a": a, "b": b, "cells": true, "tables": []}));
        assert_eq!(compared["cells"]["not_compared"], json!(2), "{compared}");
    }

    // what an edit expects of it is what a read shows
    let expects = |value: &str| {
        let cells = json!([{"address": "S!C2", "number": 1, "expect_value": value}]);
        let edit = json!({"doc": d, "cells": cells, "replace_formulas": true});
        crate::common::call(&s, "xlsx_set_cells", edit)["ok"].clone()
    };
    assert_eq!(expects("77"), json!(false));

    // another document's rows: blank, and said
    let rows = taken(&s, &d, "t:S!A1[Odd]");
    assert_eq!(format!("{:?}", rows.rows()[0]), "[Blank]");
    assert_eq!(
        rows.warnings(),
        [
            "t:S!A1[Odd]: 2 formula cells served unverified saved values (1 outdated by an edit, placed blank until \
          Excel calculates it, 1 invalidated): S!C2 absent, S!C3 invalidated; not calculated: unknown_function NOPE at \
          S!C2 (2 cells); xlsx_read t:S!A1[Odd] shows each cell's cache"
        ]
    );
}

/// Codes and amounts three formulas fill, a spill, an array formula and a data table, each with
/// its first cell above the others; `D` and `E` rest on nothing that is written.
fn filled(first: &str) -> String {
    let mut rows = String::new();
    for (row, (key, spill, array, table)) in (2..).zip([("k1", 10, 11, 12), ("k2", 20, 21, 22), ("k3", 30, 31, 32)]) {
        let of = |formula: &str| if row == 2 { formula.to_owned() } else { String::new() };
        let (b, c, d) = (
            of(r#"<f t="array" ref="B2:B4">NOPE(G1:G3)</f>"#),
            of(r#"<f t="array" ref="C2:C4">NOPE(G1)</f>"#),
            of(r#"<f t="dataTable" ref="D2:D4" dt2D="0" dtr="0" r1="G1"/>"#),
        );
        let e = of(r#"<f t="array" ref="E2:E4">NOPE(H1)</f>"#);
        rows += &format!(
            r#"<row r="{row}"><c r="A{row}" t="inlineStr"><is><t>{key}</t></is></c><c r="B{row}" cm="1">{b}<v>{spill}</v></c><c r="C{row}">{c}<v>{array}</v></c><c r="D{row}">{d}<v>{table}</v></c><c r="E{row}" t="str">{e}<v>old{row}</v></c></row>"#
        );
    }
    let head: String = ('A'..='E')
        .zip(["Key", "Spill", "Array", "Table", "Text"])
        .map(|(c, t)| format!(r#"<c r="{c}1" t="inlineStr"><is><t>{t}</t></is></c>"#))
        .collect();
    format!(r#"<sheetData><row r="1">{head}<c r="G1"><v>{first}</v></c><c r="H1"><v>1</v></c></row>{rows}</sheetData>"#)
}

#[test]
fn the_cells_a_formula_fills_lose_their_values_with_its_first() {
    let s = session();
    let d = opened(&s, &[("S", filled("1"))], CALC);
    let whole = || values(&read(&s, &d, "S!B2:E4", json!({})));
    let saved = json!([[10, 11, 12, "old2"], [20, 21, 22, "old3"], [30, 31, 32, "old4"]]);
    assert_eq!(whole(), saved);
    let before = read(&s, &d, "S!B3", json!({}))["rows"][0][0].clone();
    assert_eq!(before.get("formula"), None, "it has none of its own");
    // nothing they rest on is written; a format says nothing either
    set(&s, &d, "S!J9", 1);
    data(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["S!B3"], "number_format": "0.0"}),
    );
    assert_eq!(whole(), saved);
    assert_eq!(read(&s, &d, "S!B3:E3", json!({})).get("old_values"), None);

    set(&s, &d, "S!G1", 5);
    let gone = json!([
        [null, null, null, "old2"],
        [null, null, null, "old3"],
        [null, null, null, "old4"]
    ]);
    assert_eq!(whole(), gone);
    // on a page of its own, below the first cells and beside them
    let told = read(&s, &d, "S!B3:C4", json!({}));
    assert_eq!(
        told["rows"][0][0],
        json!({"a": "S!B3", "v": null, "t": "blank", "cache": "absent", "issue": "no_cached_value"})
    );
    let counts: Vec<_> = told["not_calculated"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            (
                w["name"].clone(),
                w["at"].clone(),
                w["count"].clone(),
                w["outdated"].clone(),
            )
        })
        .collect();
    assert_eq!(
        counts,
        [(json!("array_formula"), json!("S!B2"), json!(4), json!(4))],
        "{told}"
    );
    let table = read(&s, &d, "S!D4", json!({}));
    assert_eq!(table["not_calculated"][0]["outdated"], json!(1), "{table}");
    // the cells alone, without what holds nothing
    let cells = read(&s, &d, "S!B3:E3", json!({"cells_only": true}));
    assert_eq!(values(&cells), json!([[null, null, null, "old3"]]), "{cells}");
    // an application's bulk read, on pages that begin below the first cells
    for size in [1, 2, 9] {
        let pages = bulk(&s, &d, ("S!B2:E4", json!({})), RowsForm::Values, size);
        assert_eq!(typed(&pages), gone, "by {size}");
        let of = |why: &Vec<_>| {
            why.iter()
                .map(|w| json!(w)["outdated"].as_u64().unwrap_or(0))
                .sum::<u64>()
        };
        assert_eq!(pages.iter().map(|p| of(&p.not_calculated)).sum::<u64>(), 9, "by {size}");
    }
    // back as it was, and undone
    set(&s, &d, "S!G1", 1);
    assert_eq!(whole(), saved);
    data(&s, "undo", json!({"doc": d}));
    assert_eq!(whole(), gone);
}

#[test]
fn every_tool_leaves_out_what_an_outdated_formula_filled() {
    let s = session();
    let d = opened(&s, &[("S", filled("1"))], CALC);
    let same = opened(&s, &[("S", filled("1"))], CALC);
    set(&s, &d, "S!G1", 5);
    let find = |text: &str| data(&s, "find_text", json!({"doc": d, "text": text}));
    let gone = find("20");
    assert_eq!(gone["matches"], json!([]), "{gone}");
    assert!(gone["not_calculated"][0]["outdated"].as_u64() >= Some(3), "{gone}");
    assert_eq!(find("old3")["matches"][0]["address"], json!("S!E3"), "{}", find("old3"));

    let table = json!({"doc": d, "target": "t:S!A1", "columns": ["Spill"]});
    let rows = read(&s, &d, "t:S!A1[Spill]", json!({}));
    assert_eq!(values(&rows), json!([[null], [null], [null]]), "{rows} {table}");
    let derived = data(
        &s,
        "xlsx_derive",
        json!({"doc": d, "from": "t:S!A1", "id": "sum", "measures": [{"fn": "count", "column": "Table"}]}),
    );
    assert_eq!(derived["not_calculated"][0]["outdated"], json!(3), "{derived}");
    let rows = taken(&s, &d, "t:S!A1[Array]");
    assert_eq!(format!("{:?}", rows.rows()[1]), "[Blank]");
    assert!(!rows.warnings().is_empty());

    let compared = data(&s, "xlsx_compare", json!({"a": same, "b": d, "cells": true}));
    assert_eq!(
        compared["cells"]["cells"]["value_changed"],
        json!({"S": ["G1"]}),
        "{compared}"
    );
    assert_eq!(compared["cells"]["not_compared"], json!(9), "{compared}");
    let counts = &compared["cells"]["not_calculated"];
    assert_eq!(counts.get("a"), None, "{compared}");
    assert_eq!(
        (&counts["b"][0]["outdated"], &counts["b"][1]["outdated"]),
        (&json!(6), &json!(3)),
        "{compared}"
    );
}

/// A key and a list whose values a formula fills, and one whose first cell is hidden.
#[test]
fn a_list_and_a_hidden_first_cell_follow_what_fills_them() {
    let s = session();
    let list = r#"<dataValidations><dataValidation type="list" sqref="J2"><formula1>S!$B$2:$B$4</formula1></dataValidation></dataValidations>"#;
    let d = opened(&s, &[("S", filled("1") + list)], CALC);
    let outdated = || {
        let rule = read(&s, &d, "S!J2", json!({"validations": true}))["validations"][0].clone();
        rule["not_calculated"][0]["outdated"].clone()
    };
    set(&s, &d, "S!J9", 1);
    assert_eq!(outdated(), json!(null));
    set(&s, &d, "S!G1", 5);
    assert_eq!(outdated(), json!(3));

    // across: the first cell hidden, the other shown; what is said does not name the first
    let s = declared(
        &json!([{"column": "A", "id": "key"}, {"column": "B", "id": "secret", "hidden": true},
        {"column": "C", "id": "shown"}]),
    );
    let rows = r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Key</t></is></c><c r="B1" t="inlineStr"><is><t>Secret</t></is></c><c r="C1" t="inlineStr"><is><t>Shown</t></is></c></row>
        <row r="2"><c r="A2"><v>7</v></c><c r="B2"><f t="array" ref="B2:C2">NOPE(G1)</f><v>10</v></c><c r="C2"><v>20</v></c></row></sheetData>"#;
    let d = opened(&s, &[("S", rows.to_owned())], CALC);
    let shown = || read(&s, &d, "S!C2", json!({"cells_only": true}));
    assert_eq!(values(&shown()), json!([[20]]));
    set(&s, &d, "S!E9", 1);
    let told = shown();
    assert_eq!(values(&told), json!([[null]]), "any edit: what fills it is not told of");
    let why = json!([{"reason": "unsupported", "at": "S!C2", "count": 1, "outdated": 1}]);
    assert_eq!(told["not_calculated"], why, "the first cell is not named");
}

/// The opened sheet, read whole before the edits or told from the edited one after them.
#[test]
fn what_is_outdated_is_the_same_whether_or_not_the_sheet_was_read_before_its_edits() {
    let rows: String = (1..=900)
        .map(|r| {
            let shared = match r {
                1 => "<f t=\"shared\" ref=\"C1:C900\" si=\"0\">NOPE(A1)</f>",
                _ => "<f t=\"shared\" si=\"0\"/>",
            };
            format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c><c r="B{r}"><f>NOPE(A{r},D{r})</f><v>{r}</v></c><c r="C{r}">{shared}<v>{r}</v></c><c r="E{r}"><f>NOPE(E$1:E{r},F$1)</f><v>{r}</v></c></row>"#)
        })
        .collect();
    let cells = |cells: Value| ("xlsx_set_cells", json!({"cells": cells, "replace_formulas": true}));
    let lines = |action: &str, lines: &str| {
        (
            "xlsx_rows_columns",
            json!({"action": action, "sheet": "S", "lines": lines}),
        )
    };
    let edits = [
        vec![cells(json!([{"address": "S!A7", "formula": "1+1"}]))],
        vec![cells(
            json!([{"address": "S!B7", "number": 3}, {"address": "S!A9", "blank": true}]),
        )],
        vec![cells(json!([{"address": "S!A950", "number": 3}]))],
        vec![cells(json!([{"address": "S!C1", "formula": "NOPE(A2)"}]))],
        vec![
            cells(json!([{"address": "S!A7", "number": 3}])),
            cells(json!([{"address": "S!D800", "number": 3}])),
        ],
        vec![
            cells(json!([{"address": "S!A7", "number": 3}])),
            cells(json!([{"address": "S!A7", "number": 7}])),
        ],
        vec![
            cells(json!([{"address": "T!A1", "number": 3}])),
            cells(json!([{"address": "S!A7", "number": 3}])),
        ],
        vec![lines("insert", "5:6")],
        vec![lines("delete", "5"), cells(json!([{"address": "S!A7", "number": 3}]))],
        vec![
            cells(json!([{"address": "S!A7", "number": 3}])),
            lines("delete", "880:900"),
        ],
    ];
    for (at, edits) in edits.iter().enumerate() {
        let told = |before: bool| {
            let s = session();
            let sheets = [("S", format!("<sheetData>{rows}</sheetData>")), ("T", sheet(&[&["1"]]))];
            let d = opened(&s, &sheets, r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#);
            if before {
                data(&s, "find_text", json!({"doc": d, "text": "none"}));
            }
            for (tool, arguments) in edits {
                let mut arguments = arguments.clone();
                arguments["doc"] = json!(d);
                data(&s, tool, arguments);
            }
            let found = data(&s, "find_text", json!({"doc": d, "text": "none"}))["not_calculated"].clone();
            (
                read(&s, &d, "S!A1:E30", json!({})),
                read(&s, &d, "S!A780:E960", json!({})),
                found,
            )
        };
        let (one, two) = (told(true), told(false));
        assert_eq!(one, two, "edits {at}");
        assert_eq!(one.2.to_string().contains("outdated"), at != 5, "edits {at}: {}", one.2);
    }
}
