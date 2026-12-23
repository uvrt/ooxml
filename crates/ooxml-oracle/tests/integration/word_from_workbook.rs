//! A Word table from a workbook open in the same host session (round 63, R1): saved formula
//! values Excel would not keep -- a workbook the tools wrote, saved and opened again, every
//! formula `invalidated` -- are placed as saved, and the reply warns once, counting them by
//! state as `xlsx_read` marks them and naming the first cells; a formula with no saved value
//! is placed blank and named `absent`; a workbook last saved by a current Excel says nothing.
//! Nothing is marked in the document (`stale-saved-values-served-2026-12-12`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{CallAs, HostBuilder, HostSession, HostSettings};
use ooxml_session::{DocKind, SessionConfig};
use ooxml_session_sheets::SheetsFormat;
use ooxml_session_word::WordFormat;
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

struct NoFonts;
impl FontSource for NoFonts {
    fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
        Ok(None)
    }
}
struct NoParts;
impl PartStore for NoParts {
    fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
        Ok(None)
    }
    fn store(&self, _: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
        Ok(())
    }
}
struct Still;
impl Clock for Still {
    fn now(&self) -> Timestamp {
        Timestamp::default()
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}
struct Unlimited;
impl CacheBudget for Unlimited {
    fn reserve(&self, _: usize) -> bool {
        true
    }
    fn release(&self, _: usize) {}
    fn used(&self) -> usize {
        0
    }
}
struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

const DOCUMENT: &[u8] = include_bytes!("../../fixtures/generated/lists-and-styles.docx");

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
const BOOK_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
const SHEET_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#;
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/tables/table1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/></Types>"#;
const TABLE: &str = r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Orders" displayName="Orders" ref="A1:C4"><autoFilter ref="A1:C4"/><tableColumns count="3"><tableColumn id="1" name="Item"/><tableColumn id="2" name="Qty"/><tableColumn id="3" name="Total"/></tableColumns></table>"#;
const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font/></fonts><fills count="1"><fill/></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0"/></cellXfs></styleSheet>"#;
/// What Excel 16.106 writes of a workbook it saved: its version and calculation features.
const CURRENT: &str = r#"<fileVersion appName="xl" lastEdited="7" lowestEdited="7" rupBuild="28526"/>"#;
const CALC_FEATURES: &str = r#"<extLst><ext uri="{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}" xmlns:xcalcf="http://schemas.microsoft.com/office/spreadsheetml/2018/calcfeatures"><xcalcf:calcFeatures><xcalcf:feature name="microsoft.com:RD"/></xcalcf:calcFeatures></ext></extLst>"#;

/// A made-up workbook last saved by a current Excel, with the table `Orders` (`A1:C4`):
/// Item, Qty, and Total a formula (`Qty*4`) with its saved value; `last` is the last
/// Total's saved value (`""`: none).
fn workbook(last: &str) -> Vec<u8> {
    let book = format!(
        r#"<workbook {NS}>{CURRENT}<sheets><sheet name="Book" sheetId="1" r:id="rId1"/></sheets><calcPr calcId="191029"/>{CALC_FEATURES}</workbook>"#
    );
    let sheet = format!(
        r#"<worksheet {NS}><sheetData>
<row r="1"><c r="A1" t="inlineStr"><is><t>Item</t></is></c><c r="B1" t="inlineStr"><is><t>Qty</t></is></c><c r="C1" t="inlineStr"><is><t>Total</t></is></c></row>
<row r="2"><c r="A2" t="inlineStr"><is><t>Pens</t></is></c><c r="B2"><v>3</v></c><c r="C2"><f>B2*4</f><v>12</v></c></row>
<row r="3"><c r="A3" t="inlineStr"><is><t>Pads</t></is></c><c r="B3"><v>5</v></c><c r="C3"><f>B3*4</f><v>20</v></c></row>
<row r="4"><c r="A4" t="inlineStr"><is><t>Tape</t></is></c><c r="B4"><v>2</v></c><c r="C4"><f>B4*4</f>{last}</c></row>
</sheetData><tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>"#
    );
    let parts = [
        ("[Content_Types].xml", TYPES.to_owned()),
        ("_rels/.rels", ROOT_RELS.to_owned()),
        ("xl/workbook.xml", book),
        ("xl/_rels/workbook.xml.rels", BOOK_RELS.to_owned()),
        ("xl/styles.xml", STYLES.to_owned()),
        ("xl/worksheets/sheet1.xml", sheet),
        ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_RELS.to_owned()),
        ("xl/tables/table1.xml", TABLE.to_owned()),
    ];
    let mut w = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name: name.into(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 0x21,
            external_attr: 0,
            create_system: 0,
        };
        w.add(&entry, data.as_bytes()).unwrap();
    }
    w.finish(b"").unwrap()
}

/// A host of documents and workbooks.
fn host_session() -> HostSession {
    let host = Arc::new(
        HostBuilder::new(HostSettings::default())
            .word(WordFormat::default())
            .workbook(SheetsFormat::new(repo_office_tables()))
            .build(),
    );
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    };
    host.session(SessionConfig::default(), context)
}

/// A session with the document `d1` and the workbook `book` open as `d2`.
fn session(book: Vec<u8>) -> HostSession {
    let s = host_session();
    s.open(Arc::from(DOCUMENT), DocKind::Docx, "report.docx").unwrap();
    s.open(Arc::from(book), DocKind::Xlsx, "orders.xlsx").unwrap();
    s
}

fn call(s: &HostSession, name: &str, arguments: Value) -> Value {
    Value::Object(s.call(name, arguments, &CallAs::default()).unwrap().to_json())
}

fn insert(s: &HostSession) -> Value {
    call(
        s,
        "word_insert_markdown",
        json!({"doc": "d1", "at": "end", "from": "t:Orders"}),
    )
}

/// The table's text as `word_read` gives it now.
fn table_text(s: &HostSession, reply: &Value) -> String {
    let table = reply["data"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no table: {reply:#}"));
    let read = call(s, "word_read", json!({"doc": "d1", "range": table}));
    assert_eq!(read["ok"], json!(true), "{read:#}");
    read["data"].as_str().unwrap().to_owned()
}

/// The warnings that say unverified saved values were served.
fn said(reply: &Value) -> Vec<String> {
    reply["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .filter(|w| w.contains("served unverified saved values"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_workbook_the_tools_wrote_and_saved_feeds_a_word_table_its_saved_values_said_once() {
    // the tools write the workbook (a new quantity), save it and open it again: every
    // formula value is now invalidated (Excel recalculates when it opens the file), and a read
    // gives the calculated one; the insert places the saved ones still
    let writer = host_session();
    let d = writer
        .open(Arc::from(workbook("<v>8</v>")), DocKind::Xlsx, "orders.xlsx")
        .unwrap();
    let wrote = call(
        &writer,
        "xlsx_set_cells",
        json!({"doc": "d1", "cells": [{"address": "Book!B2", "number": 4}]}),
    );
    assert_eq!(wrote["ok"], json!(true), "{wrote:#}");
    let saved = writer.save(&d).unwrap().data;

    let s = session(saved);
    let read = call(&s, "xlsx_read", json!({"doc": "d2", "target": "t:Orders[Total]"}));
    let marks: Vec<&Value> = read["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r[0]["cache"])
        .collect();
    assert_eq!(marks, [&json!("calculated"); 3], "{read:#}");

    let reply = insert(&s);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(
        said(&reply),
        [
            "t:Orders: 3 formula cells served unverified saved values (3 invalidated): Book!C2 invalidated, \
          Book!C3 invalidated, Book!C4 invalidated; xlsx_read t:Orders shows each cell's cache"
        ],
        "{reply:#}"
    );
    // the saved values, as saved (12, never recalculated to 16), and nothing else in the table
    let text = table_text(&s, &reply);
    assert!(
        text.contains("| Pens | 4 | 12 |\n| Pads | 5 | 20 |\n| Tape | 2 | 8 |\n"),
        "{text}"
    );
}

#[test]
fn a_formula_with_no_saved_value_is_placed_blank_and_named() {
    let s = session(workbook(""));
    let reply = insert(&s);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(
        said(&reply),
        [
            "t:Orders: 1 formula cell served unverified saved values (1 absent, placed blank): Book!C4 absent; \
          xlsx_read t:Orders shows each cell's cache"
        ],
        "{reply:#}"
    );
    let text = table_text(&s, &reply);
    assert!(
        text.contains("| Pens | 3 | 12 |\n| Pads | 5 | 20 |\n| Tape | 2 |  |\n"),
        "{text}"
    );
}

#[test]
fn a_workbook_excel_last_saved_says_nothing() {
    let s = session(workbook("<v>8</v>"));
    let reply = insert(&s);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert!(said(&reply).is_empty(), "{reply:#}");
}
