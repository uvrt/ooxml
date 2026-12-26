//! A workbook's calculated values ([`ooxml_sheets::calculated`]) over the versions a session
//! makes of it: an edit's version keeps none of the one before, takes no value saved before the
//! edit (in manual calculation neither), and an undo finds the results of the version it brings
//! back.

use crate::common::{call, session, Never};
use ooxml_session::{DocId, DocKind, Session};
use ooxml_session_sheets::Book;
use ooxml_sheets::calculated::{CalculateError, Host, Limits, Reading, Stopped, Value, Values, Versions};
use ooxml_sheets::Cell;
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::json;
use std::sync::Arc;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";

/// `S!A1:C2`: a number, `=A1*10` saved as 7 and `=B1+1` as 8; `=A1+B2` with no saved value, and
/// a number.
fn manual() -> Vec<u8> {
    let sheet = r#"<row r="1"><c r="A1"><v>2</v></c><c r="B1"><f>A1*10</f><v>7</v></c><c r="C1"><f>B1+1</f><v>8</v></c></row><row r="2"><c r="A2"><f>C1+B2</f></c><c r="B2"><v>1</v></c></row>"#;
    let kind = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let parts = [
        (
            "[Content_Types].xml",
            format!(
                r#"<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="{kind}.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="{kind}.worksheet+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets><calcPr calcId="191029" calcMode="manual"/></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="rId1" Type="{OFFICE}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!(r#"<worksheet xmlns="{MAIN}"><sheetData>{sheet}</sheetData></worksheet>"#),
        ),
    ];
    let mut writer = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name: name.into(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 0x21,
            external_attr: 0,
            create_system: 0,
        };
        writer.add(&entry, data.as_bytes()).unwrap();
    }
    writer.finish(b"").unwrap()
}

/// `B1`, `C1` and `A2` at the head, each with whether it is unverified; `cells` the most read.
fn values(s: &Session, id: &DocId, cells: u64) -> Result<Vec<(f64, bool)>, CalculateError> {
    let opened = s.snapshot(id).unwrap();
    let read = opened.any().snapshot::<Book>().unwrap().doc().read().unwrap();
    let reading = Reading {
        now: None,
        seen: None,
        workbook: read.workbook(),
        regions: read.regions(),
        cache: read.sources(),
        versions: &Versions::default(),
        host: Host::EN_US,
        cancel: &Never,
        limits: Limits {
            cells,
            ..Limits::default()
        },
    };
    let asked = [(1, 2), (1, 3), (2, 1)].map(|(row, column)| (0, Cell { row, column }));
    let found = Values::of(read.sources()).read(&reading, &asked)?;
    Ok(found
        .into_iter()
        .map(|c| match c.value {
            Ok(Value::Number(n)) => (n, c.unverified),
            other => panic!("{other:?}"),
        })
        .collect())
}

#[test]
fn a_value_saved_before_an_edit_is_no_input_after_it_and_an_undo_finds_its_results() {
    let s = session();
    let id = s.open(Arc::from(manual()), DocKind::Xlsx, "manual.xlsx").unwrap();
    let nothing_kept = Err(CalculateError::Stopped(Stopped::Limit));
    let saved = Ok(vec![(7.0, true), (8.0, true), (9.0, true)]);
    assert_eq!(values(&s, &id, 0), nothing_kept);
    assert_eq!(values(&s, &id, 100), saved);
    assert_eq!(values(&s, &id, 0), saved, "kept");
    // an edit upstream: what was saved for its dependents is calculated again, not taken
    let done = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": id.to_string(), "cells": [{"address": "S!A1", "number": 3}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(values(&s, &id, 0), nothing_kept, "a new version starts with nothing");
    assert_eq!(
        values(&s, &id, 100),
        Ok(vec![(30.0, false), (31.0, false), (32.0, false)])
    );
    let undone = call(&s, "undo", json!({"doc": id.to_string()}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_eq!(values(&s, &id, 0), saved, "found again");
}
