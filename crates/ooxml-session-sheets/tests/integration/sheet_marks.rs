//! Round 61 (r61-merge): merged areas made and split (`xlsx_format` `merge`), a sheet protected
//! and unprotected (`xlsx_manage_sheets`), whole rows and columns hidden and shown
//! (`xlsx_format` `hidden`) and read back (`describe`), on made-up workbooks; what Excel writes
//! for each is excel/observations/merge-excel.json. The saved workbooks are kept in
//! `CARGO_TARGET_TMPDIR` as `r61-*.xlsx` for Excel to open (the oracle's resave).

use crate::common::{call, session};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_session::{DocId, DocKind, Format, NewDocument, Session};
use ooxml_session_sheets::SheetsFormat;
use ooxml_tools::TryCall;
use serde_json::{json, Value};
use std::sync::Arc;

/// A new workbook (Sheet1) open in `s`, with `cells` written.
fn book(s: &Session, cells: Value) -> (DocId, String) {
    let retry = TryCall {
        tool: "new_document".to_owned(),
        arguments: serde_json::Map::new(),
        fill: Vec::new(),
    };
    let new = NewDocument {
        size: None,
        title: None,
        author: None,
        template: None,
        created: "2026-01-05T09:00:00Z",
        locale: None,
        retry: &retry,
    };
    let bytes = SheetsFormat::new(repo_office_tables())
        .new_document(&new, &s.open_env())
        .unwrap();
    let id = s.open(Arc::from(bytes), DocKind::Xlsx, "book.xlsx").unwrap();
    let d = id.to_string();
    let done = call(s, "xlsx_set_cells", json!({"doc": d, "cells": cells}));
    assert_eq!(done["ok"], json!(true), "{done}");
    (id, d)
}

fn sheet_xml(s: &Session, id: &DocId) -> String {
    let bytes = s
        .snapshot(id)
        .unwrap()
        .package()
        .read("xl/worksheets/sheet1.xml")
        .unwrap()
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The workbook as saved, kept for Excel to open.
fn keep(s: &Session, id: &DocId, name: &str) {
    let bytes = s.snapshot(id).unwrap().package().save().unwrap();
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("r61-{name}.xlsx"));
    std::fs::write(path, bytes).unwrap();
}

fn ok(done: &Value) -> &Value {
    assert_eq!(done["ok"], json!(true), "{done}");
    &done["data"]
}

fn refused(done: &Value) -> (&str, &str) {
    assert_eq!(done["ok"], json!(false), "{done}");
    (
        done["error"]["details"]["code"].as_str().unwrap_or_default(),
        done["error"]["message"].as_str().unwrap_or_default(),
    )
}

/// The brief's repro: Results [Id, Result], [A, blank], [B, blank], B2:B3 merged.
fn results(s: &Session) -> (DocId, String) {
    let (id, d) = book(
        s,
        json!([
            {"address": "Sheet1!A1", "text": "Id"}, {"address": "Sheet1!B1", "text": "Result"},
            {"address": "Sheet1!A2", "text": "A"}, {"address": "Sheet1!A3", "text": "B"}
        ]),
    );
    ok(&call(
        s,
        "xlsx_manage_sheets",
        json!({"doc": d, "action": "rename", "sheet": "Sheet1", "name": "Results"}),
    ));
    let merged = call(
        s,
        "xlsx_format",
        json!({"doc": d, "target": ["Results!B2:B3"], "merge": true}),
    );
    assert_eq!(ok(&merged)["merged"], json!(["Results!B2:B3"]), "{merged}");
    (id, d)
}

#[test]
fn a_merged_result_column_is_refused_with_its_area_and_split_so_each_row_gets_its_result() {
    let s = session();
    let (id, d) = results(&s);
    let write = |cells: Value| call(&s, "xlsx_set_cells", json!({"doc": d, "cells": cells}));
    let done = write(json!([{"address": "Results!B3", "text": "pass"}]));
    let (code, message) = refused(&done);
    assert_eq!(code, "merged_cell");
    assert!(
        message.contains("the first cell of the merged area B2:B3; or split the area first: xlsx_format target Results!B2:B3 merge false"),
        "{message}"
    );
    let split = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Results!B:B"], "merge": false}),
    );
    assert_eq!(ok(&split)["split"], json!(["Results!B2:B3"]), "{split}");
    assert!(!sheet_xml(&s, &id).contains("mergeCell"));
    ok(&write(
        json!([{"address": "Results!B2", "text": "pass"}, {"address": "Results!B3", "text": "fail"}]),
    ));
    // a no-op is no error (rule 3)
    let again = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Results!B2:B3"], "merge": false}),
    );
    assert_eq!(ok(&again)["changed"], json!(0), "{again}");
    assert_eq!(
        again["warnings"],
        json!(["no merged area there: nothing to split"]),
        "{again}"
    );
    keep(&s, &id, "split");
}

#[test]
fn merging_over_values_keeps_the_first_and_names_what_went() {
    let s = session();
    let (id, d) = book(
        &s,
        json!([
            {"address": "Sheet1!A1", "text": "Section"}, {"address": "Sheet1!B1", "text": "x"},
            {"address": "Sheet1!C1", "number": 3}
        ]),
    );
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:C1"], "merge": true, "horizontal": "center", "bold": true}),
    );
    let data = ok(&done);
    assert_eq!(data["dropped"], json!({"Sheet1": ["B1:C1"]}), "{done}");
    assert_eq!(
        done["warnings"],
        json!(["2 cell value(s) dropped (dropped): a merged area keeps only its first cell's value, as Excel merges"]),
        "{done}"
    );
    let xml = sheet_xml(&s, &id);
    assert!(
        xml.contains(r#"<mergeCells count="1"><mergeCell ref="A1:C1"/></mergeCells>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<c r="B1" s="#) && !xml.contains(r#"<c r="B1" t="#),
        "{xml}"
    );
    // a merge over a merged area met in part is refused with the way out
    let part = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!B1:D1"], "merge": true}),
    );
    let (code, message) = refused(&part);
    assert_eq!(code, "merged_cell");
    assert!(
        message.contains("it meets the merged area A1:C1 only in part"),
        "{message}"
    );
    keep(&s, &id, "merged");
}

/// The border cell `cell` of Sheet1 draws, as styles.xml writes it.
fn border_of(s: &Session, id: &DocId, cell: &str) -> String {
    let xml = sheet_xml(s, id);
    let at = xml.find(&format!(r#"<c r="{cell}""#)).unwrap();
    let style: usize = xml[at..]
        .split_once(r#" s=""#)
        .and_then(|(_, rest)| rest.split_once('"'))
        .map_or(0, |(n, _)| n.parse().unwrap());
    let bytes = s
        .snapshot(id)
        .unwrap()
        .package()
        .read("xl/styles.xml")
        .unwrap()
        .unwrap();
    let styles = String::from_utf8(bytes.to_vec()).unwrap();
    let xfs = &styles[styles.find("<cellXfs").unwrap()..];
    let xf = xfs.split("<xf ").nth(style + 1).unwrap();
    let border: usize = xf
        .split_once(r#"borderId=""#)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .parse()
        .unwrap();
    let borders = &styles[styles.find("<borders").unwrap()..styles.find("</borders>").unwrap()];
    format!(
        "<border>{}",
        borders
            .split("<border>")
            .nth(border + 1)
            .map_or("", |b| b.split("</border>").next().unwrap())
    )
}

#[test]
fn a_merged_area_keeps_the_outline_sides_its_cells_draw_alike_and_no_other_border() {
    // measured (merge-excel.json): merge_box_first drops the first cell's box; merge_over_values
    // keeps the bottom both bottom cells draw
    let s = session();
    let (id, d) = book(
        &s,
        json!([{"address": "Sheet1!B2", "number": 1}, {"address": "Sheet1!C3", "number": 2}]),
    );
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!B2"], "border": "all", "bold": true}),
    ));
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!B3:C3"], "border": "bottom"}),
    ));
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!B2:C3"], "merge": true}),
    );
    assert_eq!(ok(&done)["dropped"], json!({"Sheet1": ["C3"]}), "{done}");
    let plain = "<border><left/><right/><top/><bottom/><diagonal/>";
    assert_eq!(border_of(&s, &id, "B2"), plain);
    assert_eq!(border_of(&s, &id, "C2"), plain);
    for cell in ["B3", "C3"] {
        assert_eq!(
            border_of(&s, &id, cell),
            r#"<border><left/><right/><top/><bottom style="thin"><color indexed="64"/></bottom><diagonal/>"#
        );
    }
    keep(&s, &id, "merged-borders");
}

#[test]
fn a_merged_area_drops_the_last_cells_box_and_takes_the_first_cells_format() {
    // measured (merge-excel.json merge_box_last, rerun in r61-close3): B2 plain, C3 boxed;
    // after Merge Cells every cell of B2:C3 has B2's plain format, C3's box gone
    let s = session();
    let (id, d) = book(&s, json!([{"address": "Sheet1!B2", "number": 1}]));
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!C3"], "border": "all"}),
    ));
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!B2:C3"], "merge": true}),
    );
    ok(&done);
    // Excel writes C2, B3 and C3 with a copy of B2's plain format; here B2 has the default
    // one, so they are left out: the same cells to see
    let sheet = sheet_xml(&s, &id);
    assert!(
        sheet.contains(r#"<sheetData><row r="2"><c r="B2"><v>1</v></c></row></sheetData>"#),
        "{sheet}"
    );
    assert_eq!(
        border_of(&s, &id, "B2"),
        "<border><left/><right/><top/><bottom/><diagonal/>"
    );
    assert!(sheet.contains(r#"<mergeCell ref="B2:C3"/>"#), "{sheet}");
}

/// The brief's repro: a new workbook, Sheet1 A1 "Question", C1 "Answer", C2:C10 unlocked.
fn questionnaire(s: &Session) -> (DocId, String) {
    let (id, d) = book(
        s,
        json!([{"address": "Sheet1!A1", "text": "Question"}, {"address": "Sheet1!C1", "text": "Answer"}]),
    );
    ok(&call(
        s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!C2:C10"], "locked": false}),
    ));
    (id, d)
}

#[test]
fn a_questionnaire_is_unprotected_answered_and_protected_again() {
    let s = session();
    let (id, d) = questionnaire(&s);
    let manage = |args: Value| {
        let mut args = args;
        args["doc"] = json!(d);
        call(&s, "xlsx_manage_sheets", args)
    };
    let done = manage(json!({"action": "protect", "sheet": "Sheet1", "password": "secret",
                             "allow": ["select_unlocked", "format_cells"]}));
    let data = ok(&done);
    assert_eq!(data["allowed"], json!(["select_unlocked", "format_cells"]), "{done}");
    assert_eq!(data["password"], json!(true), "{done}");
    let xml = sheet_xml(&s, &id);
    assert!(
        xml.contains(r#"<sheetProtection algorithmName="SHA-512" hashValue=""#),
        "{xml}"
    );
    assert!(
        xml.contains(
            r#"spinCount="100000" sheet="1" objects="1" scenarios="1" formatCells="0" selectLockedCells="1"/>"#
        ),
        "{xml}"
    );
    assert!(!xml.contains("secret") && !done.to_string().contains("secret"));
    keep(&s, &id, "protected");
    // an answer goes into an unlocked cell; a locked one is refused, naming the way out
    ok(&call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "Sheet1!C2", "text": "yes"}]}),
    ));
    let locked = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "Sheet1!A2", "text": "x"}]}),
    );
    assert!(
        refused(&locked).1.contains("xlsx_manage_sheets action unprotect"),
        "{locked}"
    );
    // the wrong password, or none, is refused with the call again and the password not echoed
    let wrong = manage(json!({"action": "unprotect", "sheet": "Sheet1", "password": "guess"}));
    assert_eq!(refused(&wrong).0, "wrong_password");
    assert_eq!(
        wrong["error"]["try_call"]["arguments"]["password"],
        json!(""),
        "{wrong}"
    );
    assert_eq!(
        refused(&manage(json!({"action": "unprotect", "sheet": "Sheet1"}))).0,
        "password_needed"
    );
    // protecting again with a password it was not given is refused
    let again = manage(json!({"action": "protect", "sheet": "Sheet1"}));
    assert_eq!(refused(&again).0, "already_protected");
    assert_eq!(
        again["error"]["try_call"]["arguments"]["action"],
        json!("unprotect"),
        "{again}"
    );
    // the same protection with its password is a no-op
    let same = manage(json!({"action": "protect", "sheet": "Sheet1", "password": "secret",
                             "allow": ["format_cells", "select_unlocked"]}));
    assert_eq!(ok(&same)["changed"], json!(false), "{same}");
    ok(&manage(
        json!({"action": "unprotect", "sheet": "Sheet1", "password": "secret"}),
    ));
    assert!(!sheet_xml(&s, &id).contains("sheetProtection"));
    ok(&call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "Sheet1!A2", "text": "Why?"}]}),
    ));
    let protected = manage(json!({"action": "protect", "sheet": "Sheet1"}));
    assert_eq!(
        ok(&protected)["allowed"],
        json!(["select_locked", "select_unlocked"]),
        "{protected}"
    );
    assert!(sheet_xml(&s, &id).contains(r#"<sheetProtection sheet="1" objects="1" scenarios="1"/>"#));
    let unprotected = manage(json!({"action": "unprotect", "sheet": "Sheet1"}));
    assert_eq!(ok(&unprotected)["changed"], json!(true), "{unprotected}");
    let none = manage(json!({"action": "unprotect", "sheet": "Sheet1"}));
    assert_eq!(ok(&none)["note"], json!("the sheet is not protected"), "{none}");
}

#[test]
fn excels_own_and_legacy_protections_open_with_their_password_or_force() {
    let s = session();
    let (id, d) = questionnaire(&s);
    // Excel 16.106's protection of "secret" (merge-excel.json, protect_password)
    let excel = r#"<sheetProtection algorithmName="SHA-512" hashValue="rkir3s5v5wvhipiwKMgZAHDlsO4XsuegxzfMXCoIeKkm1FvlYgtJcKrukyzWw+dMZd0TAsrMkCHQleNq3HP7cA==" saltValue="zphQPB1l1yZ+BrrpNCcuOA==" spinCount="100000" sheet="1" objects="1" scenarios="1"/>"#;
    for (protection, password) in [
        (excel, "secret"),
        (r#"<sheetProtection password="DAA7" sheet="1"/>"#, "secret"),
    ] {
        let given = with_protection(&s, &id, protection);
        let d2 = given.to_string();
        let manage = |args: Value| {
            let mut args = args;
            args["doc"] = json!(d2);
            call(&s, "xlsx_manage_sheets", args)
        };
        assert_eq!(
            refused(&manage(
                json!({"action": "unprotect", "sheet": "Sheet1", "password": "wrong"})
            ))
            .0,
            "wrong_password"
        );
        ok(&manage(
            json!({"action": "unprotect", "sheet": "Sheet1", "password": password}),
        ));
        assert!(!sheet_xml(&s, &given).contains("sheetProtection"));
    }
    let given = with_protection(
        &s,
        &id,
        r#"<sheetProtection algorithmName="MD5" hashValue="AAAA" sheet="1"/>"#,
    );
    let d3 = given.to_string();
    let unchecked = call(
        &s,
        "xlsx_manage_sheets",
        json!({"doc": d3, "action": "unprotect", "sheet": "Sheet1", "password": "x"}),
    );
    assert_eq!(refused(&unchecked).0, "unchecked_password");
    assert_eq!(
        unchecked["error"]["try_call"]["arguments"]["force"],
        json!(true),
        "{unchecked}"
    );
    let forced = call(
        &s,
        "xlsx_manage_sheets",
        json!({"doc": d3, "action": "unprotect", "sheet": "Sheet1", "force": true}),
    );
    assert_eq!(
        ok(&forced)["note"],
        json!("its password was not checked (force)"),
        "{forced}"
    );
    let _ = d;
}

/// The workbook `id` with `protection` written into its sheet, opened anew.
fn with_protection(s: &Session, id: &DocId, protection: &str) -> DocId {
    let package = s.snapshot(id).unwrap().package().clone();
    let xml = String::from_utf8(package.read("xl/worksheets/sheet1.xml").unwrap().unwrap().to_vec()).unwrap();
    let xml = xml.replace("</sheetData>", &format!("</sheetData>{protection}"));
    let package = package.with_bytes("xl/worksheets/sheet1.xml", Arc::from(xml.into_bytes()));
    s.open(Arc::from(package.save().unwrap()), DocKind::Xlsx, "given.xlsx")
        .unwrap()
}

#[test]
fn a_hidden_row_and_columns_are_written_as_excel_hides_them_and_read_back() {
    let s = session();
    let (id, d) = book(
        &s,
        json!([{"address": "Sheet1!A3", "text": "gone"}, {"address": "Sheet1!B1", "number": 1}]),
    );
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!3:3", "Sheet1!C:D"], "hidden": true}),
    );
    assert_eq!(ok(&done)["hidden"], json!(["Sheet1!3:3", "Sheet1!C:D"]), "{done}");
    let xml = sheet_xml(&s, &id);
    assert!(
        xml.contains(r#"<row r="3" spans="1:1" hidden="1">"#) || xml.contains(r#"hidden="1">"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<cols><col min="3" max="4" width="0" hidden="1" customWidth="1"/></cols>"#),
        "{xml}"
    );
    let described = call(&s, "describe", json!({"doc": d}));
    let sheet = &described["data"]["sheets"][0];
    assert_eq!(sheet["hidden_rows"], json!(["3:3"]), "{described}");
    assert_eq!(sheet["hidden_columns"], json!(["C:D"]), "{described}");
    let read = call(&s, "xlsx_read", json!({"doc": d, "target": "Sheet1!A3"}));
    assert!(read.to_string().contains(r#""hidden":true"#), "{read}");
    keep(&s, &id, "hidden");
    // a range of cells is not rows or columns: refused with the forms it takes
    let cells = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A3:B3"], "hidden": true}),
    );
    assert!(
        refused(&cells)
            .1
            .contains("this takes whole rows, as Stock!2:5 or whole columns, as Stock!D:F"),
        "{cells}"
    );
    let shown = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!3:3", "Sheet1!C:D"], "hidden": false}),
    );
    assert_eq!(ok(&shown)["shown"], json!(["Sheet1!3:3", "Sheet1!C:D"]), "{shown}");
    assert!(!sheet_xml(&s, &id).contains("hidden"));
    let described = call(&s, "describe", json!({"doc": d}));
    assert!(
        described["data"]["sheets"][0].get("hidden_rows").is_none(),
        "{described}"
    );
}
