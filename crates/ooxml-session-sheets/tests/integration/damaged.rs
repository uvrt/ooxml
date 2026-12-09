//! Writes to a workbook 0.1 met as it is (made-up from frozen inputs): a cell reference that
//! cannot be read, a strict workbook, a table whose `ref` is not one, no `cellXfs`, and a
//! column name already apart from its header. `xlsx_set_cells` and `xlsx_write_table`
//! answer as 0.1 did, never `internal`.

use crate::common::{call, session};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_session::{DocId, DocKind, Session};
use serde_json::{json, Value};
use std::sync::Arc;

/// Stock (A1:I14 and more below, no table) and two other sheets.
const BOOK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/155bae52529c383e3182a1a898c210ce41dc51474bfa5569ae81b2a9841f3841.xlsx"
);
/// Stock with the table Products over A1:BH2 (header row 1); `cellXfs` holds one format.
const TABLE_BOOK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/026bcf8aac56258c170a1153b46297f22da9d8ecf02421e211d27bee5890b701.xlsx"
);

/// `base` with each `(part, from, to)` text replaced once, opened in a new session.
fn opened(base: &[u8], edits: &[(&str, &str, &str)]) -> (Session, DocId, Package) {
    let mut package = Package::open(Arc::from(base), &Limits::default()).unwrap();
    for (part, from, to) in edits {
        let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        assert!(text.contains(from), "{part} lacks {from}");
        package = package.with_bytes(part, Arc::from(text.replacen(from, to, 1).into_bytes()));
    }
    let bytes = package.save().unwrap();
    let s = session();
    let id = s
        .open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "made-up.xlsx")
        .unwrap();
    (s, id, Package::open(Arc::from(bytes), &Limits::default()).unwrap())
}

fn set_cells(s: &Session, d: &DocId, cells: Value) -> Value {
    call(s, "xlsx_set_cells", json!({"doc": d.to_string(), "cells": cells}))
}

fn write_table(s: &Session, d: &DocId, at: &str, rows: Value) -> Value {
    call(
        s,
        "xlsx_write_table",
        json!({"doc": d.to_string(), "at": at, "rows": rows}),
    )
}

/// The error's code, its refusal code (`details.code`), field and message.
fn error(done: &Value) -> [String; 4] {
    assert_eq!(done["ok"], json!(false), "{done}");
    let e = &done["error"];
    [&e["code"], &e["details"]["code"], &e["field"], &e["message"]].map(|v| v.as_str().unwrap_or_default().to_owned())
}

fn expected(parts: [&str; 4]) -> [String; 4] {
    parts.map(str::to_owned)
}

/// The head version's `part`.
fn part(s: &Session, d: &DocId, part: &str) -> Vec<u8> {
    s.snapshot(d).unwrap().package().read(part).unwrap().unwrap().to_vec()
}

#[test]
fn a_cell_reference_that_cannot_be_read_is_invalid_arguments() {
    // ooxml-edit's ArgumentError, worded with Python's repr
    let (s, d, _) = opened(
        TABLE_BOOK,
        &[("xl/worksheets/sheet1.xml", r#"<c r="B2""#, r#"<c r="B02x""#)],
    );
    let expected = expected(["invalid_arguments", "", "", "'B02x' is not a cell reference"]);
    assert_eq!(
        error(&set_cells(&s, &d, json!([{"address": "Stock!B1001", "number": 1}]))),
        expected
    );
    assert_eq!(
        error(&write_table(&s, &d, "Stock!B1001", json!([[{"number": 1}]]))),
        expected
    );
    let (s, d, _) = opened(
        TABLE_BOOK,
        &[("xl/worksheets/sheet1.xml", r#"<c r="B2""#, r#"<c r="XFE2""#)],
    );
    let done = set_cells(&s, &d, json!([{"address": "Stock!B1001", "number": 1}]));
    assert_eq!(error(&done)[3], "'XFE2' is past the sheet's last column, XFD");
    assert_eq!(s.snapshot(&d).unwrap().number(), 0);
}

#[test]
fn a_strict_workbook_is_refused_after_the_blocks_own_problems() {
    let strict = (
        "xl/workbook.xml",
        "http://schemas.openxmlformats.org/spreadsheetml/2006/main",
        "http://purl.oclc.org/ooxml/spreadsheetml/main",
    );
    let (s, d, _) = opened(BOOK, &[strict]);
    let done = set_cells(&s, &d, json!([{"address": "Nowhere!A1", "number": 1}]));
    assert_eq!(error(&done)[..3], ["refused", "strict", "cells"]);
    assert_eq!(done["error"]["details"]["addresses"], json!([]));
    let done = write_table(&s, &d, "Stock!K40", json!([[{"number": 1}]]));
    assert_eq!(error(&done)[..3], ["refused", "strict", "rows"]);
    // the block's cells are read as 0.1 read them, though the writer opens no strict sheet
    let done = write_table(&s, &d, "Stock!D10", json!([[{"number": 1}, {"number": 2}]]));
    assert_eq!(error(&done)[..3], ["refused", "not_empty", "at"]);
}

#[test]
fn a_table_whose_ref_is_not_one_is_written_beside() {
    let (s, d, _) = opened(
        TABLE_BOOK,
        &[(
            "xl/tables/table1.xml",
            r#"ref="A1:BH2"><autoFilter"#,
            r#"ref="bad"><autoFilter"#,
        )],
    );
    let done = set_cells(&s, &d, json!([{"address": "Stock!B1001", "number": 1}]));
    assert_eq!(done["ok"], json!(true), "{done}");
    let done = write_table(&s, &d, "Stock!B1003", json!([[{"number": 1}, {"text": "a"}]]));
    assert_eq!(done["ok"], json!(true), "{done}");
    assert!(String::from_utf8(part(&s, &d, "xl/tables/table1.xml"))
        .unwrap()
        .contains(r#"ref="bad""#));
}

#[test]
fn no_cell_formats_is_not_found_where_a_write_needs_one() {
    // 0.1's Styles raised IndexError
    let (s, d, _) = opened(
        TABLE_BOOK,
        &[(
            "xl/styles.xml",
            r#"<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#,
            "",
        )],
    );
    let expected = expected(["not_found", "", "", "cell format 0 does not exist; the workbook has 0"]);
    let date = json!({"address": "Stock!B1001", "date": "2026-01-05", "format": "yyyy-mm-dd"});
    assert_eq!(error(&set_cells(&s, &d, json!([date]))), expected);
    assert_eq!(
        error(&write_table(&s, &d, "Stock!B1001", json!([[{"date": "2026-01-05"}]]))),
        expected
    );
    let done = set_cells(&s, &d, json!([{"address": "Stock!B1001", "number": 1}]));
    assert_eq!(done["ok"], json!(true), "{done}");
}

#[test]
fn a_column_name_apart_from_its_header_is_left_as_the_file_has_it() {
    // 0.1 names no column on a cell write: a header cell is refused (table_header)
    let (s, d, given) = opened(
        TABLE_BOOK,
        &[("xl/tables/table1.xml", r#"name="Key""#, r#"name="Code""#)],
    );
    let done = set_cells(&s, &d, json!([{"address": "Stock!B1001", "number": 1}]));
    assert_eq!(done["ok"], json!(true), "{done}");
    let done = write_table(&s, &d, "Stock!C1003", json!([[{"text": "a"}]]));
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(
        part(&s, &d, "xl/tables/table1.xml"),
        given.read("xl/tables/table1.xml").unwrap().unwrap().to_vec()
    );
}
