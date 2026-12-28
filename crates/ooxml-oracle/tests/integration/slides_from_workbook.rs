//! A deck's table from a workbook open in the same host session (Phase 4 T4c through X1):
//! `ppt_add_table` and `ppt_edit_table`'s `set_cells` with `from` naming the workbook's table
//! place its saved values as the shared rule writes a value (as a Word table from it does),
//! the reply saying where they came from (the workbook's cells, its caches); and a workbook
//! whose saved values Excel would recalculate on open is placed with calculated values, the
//! reply warning once with the cells that are not and why (`formulas-calculated-2026-12-22`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{CallAs, HostBuilder, HostSession, HostSettings};
use ooxml_session::{DocKind, SessionConfig};
use ooxml_session_sheets::SheetsFormat;
use ooxml_session_slides::SlidesFormat;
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

const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
const BOOK_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
const SHEET_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#;
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/tables/table1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/></Types>"#;
const TABLE: &str = r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Sales" displayName="Sales" ref="A1:C3"><autoFilter ref="A1:C3"/><tableColumns count="3"><tableColumn id="1" name="Region"/><tableColumn id="2" name="Units"/><tableColumn id="3" name="Revenue"/></tableColumns></table>"#;
const STYLES: &str = r##"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="#,##0.00"/></numFmts><fonts count="1"><font/></fonts><fills count="1"><fill/></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="164" applyNumberFormat="1"/></cellXfs></styleSheet>"##;
/// What Excel 16.106 writes of a workbook it saved: its version and calculation features.
const CURRENT: &str = r#"<fileVersion appName="xl" lastEdited="7" lowestEdited="7" rupBuild="28526"/>"#;
const CALC_FEATURES: &str = r#"<extLst><ext uri="{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}" xmlns:xcalcf="http://schemas.microsoft.com/office/spreadsheetml/2018/calcfeatures"><xcalcf:calcFeatures><xcalcf:feature name="microsoft.com:RD"/></xcalcf:calcFeatures></ext></extLst>"#;

/// A workbook last saved by a current Excel, with the table `Sales` (`A1:C3`): Region, Units,
/// and Revenue a formula with its saved value shown as `#,##0.00`; `calc` its calculation
/// properties.
fn workbook(calc: &str) -> Vec<u8> {
    workbook_of(calc, ["B2*10.5", "B3*10.5"], ["1260", "157.5"])
}

/// [`workbook`] with the Revenues' formulas and their saved values.
fn workbook_of(calc: &str, [a, b]: [&str; 2], [x, y]: [&str; 2]) -> Vec<u8> {
    let book = format!(
        r#"<workbook {NS}>{CURRENT}<sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets>{calc}{CALC_FEATURES}</workbook>"#
    );
    let sheet = format!(
        r#"<worksheet {NS}><sheetData>
<row r="1"><c r="A1" t="inlineStr"><is><t>Region</t></is></c><c r="B1" t="inlineStr"><is><t>Units</t></is></c><c r="C1" t="inlineStr"><is><t>Revenue</t></is></c></row>
<row r="2"><c r="A2" t="inlineStr"><is><t>North</t></is></c><c r="B2"><v>120</v></c><c r="C2" s="1"><f>{a}</f><v>{x}</v></c></row>
<row r="3"><c r="A3" t="inlineStr"><is><t>West</t></is></c><c r="B3"><v>15</v></c><c r="C3" s="1"><f>{b}</f><v>{y}</v></c></row>
</sheetData><tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>"#
    );
    zipped(book, sheet, TABLE.to_owned())
}

/// A workbook of one table `Sales`: each row a key (text), a number and a note.
pub(crate) fn keyed_workbook(rows: &[(&str, u32, &str)]) -> Vec<u8> {
    let text = |at: String, t: &str| format!(r#"<c r="{at}" t="inlineStr"><is><t>{t}</t></is></c>"#);
    let mut sheet = format!(r#"<worksheet {NS}><sheetData><row r="1">"#);
    for (column, name) in [("A", "Region"), ("B", "Units"), ("C", "Revenue")] {
        sheet += &text(format!("{column}1"), name);
    }
    sheet += "</row>";
    for (n, (key, units, note)) in (2..).zip(rows) {
        sheet += &format!(
            r#"<row r="{n}">{}<c r="B{n}"><v>{units}</v></c>{}</row>"#,
            text(format!("A{n}"), key),
            text(format!("C{n}"), note)
        );
    }
    sheet += r#"</sheetData><tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>"#;
    let book = format!(
        r#"<workbook {NS}>{CURRENT}<sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets>{CALC_FEATURES}</workbook>"#
    );
    zipped(book, sheet, TABLE.replace("A1:C3", &format!("A1:C{}", rows.len() + 1)))
}

/// The workbook's parts in one file.
fn zipped(book: String, sheet: String, table: String) -> Vec<u8> {
    let parts = [
        ("[Content_Types].xml", TYPES.to_owned()),
        ("_rels/.rels", ROOT_RELS.to_owned()),
        ("xl/workbook.xml", book),
        ("xl/_rels/workbook.xml.rels", BOOK_RELS.to_owned()),
        ("xl/styles.xml", STYLES.to_owned()),
        ("xl/worksheets/sheet1.xml", sheet),
        ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_RELS.to_owned()),
        ("xl/tables/table1.xml", table),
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

/// A host of decks and workbooks, the deck `d1` and the workbook `sales.xlsx` (`d2`, its
/// calculation properties `calc`) open in it.
fn session(calc: &str) -> HostSession {
    session_of(workbook(calc))
}

/// [`session`] with the workbook `book`.
pub(crate) fn session_of(book: Vec<u8>) -> HostSession {
    let host = Arc::new(
        HostBuilder::new(HostSettings::default())
            .deck(SlidesFormat::new(repo_office_tables()))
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
    let s = host.session(SessionConfig::default(), context);
    s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    s.open(Arc::from(book), DocKind::Xlsx, "sales.xlsx").unwrap();
    s
}

pub(crate) fn call(s: &HostSession, name: &str, arguments: Value) -> Value {
    Value::Object(s.call(name, arguments, &CallAs::default()).unwrap().to_json())
}

fn add(s: &HostSession) -> Value {
    call(
        s,
        "ppt_add_table",
        json!({"doc": "d1", "slide": "s:256", "box": {"x": 40, "y": 120, "w": 600, "h": 0}, "from": "t:Sales"}),
    )
}

#[test]
fn a_decks_table_from_a_workbook_places_its_saved_values() {
    let s = session(r#"<calcPr calcId="191029"/>"#);
    let reply = add(&s);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let data = &reply["data"];
    assert_eq!(
        data["cells"],
        json!([
            ["Region", "Units", "Revenue"],
            ["North", "120", "1260"],
            ["West", "15", "157.5"]
        ]),
        "{data:#}"
    );
    let from = &data["from"];
    assert_eq!(from["source"], json!("d2/t:Sales"), "{from:#}");
    assert_eq!(from["columns"][2]["sources"], json!(["Data!C2:C3"]), "{from:#}");
    assert_eq!((&from["header_row"], &from["first_row"]), (&json!(0), &json!(1)));
    assert!(
        reply["summary"].as_str().unwrap().contains(" from d2/t:Sales"),
        "{}",
        reply["summary"]
    );
    let frame = data["address"].as_str().unwrap().to_owned();
    // the same rows written into the table again, from row 1: the header kept
    let again = call(
        &s,
        "ppt_edit_table",
        json!({"doc": "d1", "target": frame, "action": "set_cells", "from": "t:Sales",
               "from_columns": ["Region", "Revenue"], "header": [], "index": 1}),
    );
    assert_eq!(again["ok"], json!(true), "{again:#}");
    assert_eq!(again["data"]["cells"][1], json!(["North", "1260", "1260"]));
    assert_eq!(again["data"]["from"]["header_row"], Value::Null);
    // every cell of the block is named, the texts being the same or not
    let cells = ["cell1,0", "cell1,1", "cell2,0", "cell2,1"].map(|c| format!("{frame}/{c}"));
    let named: Vec<String> = std::iter::once(frame.clone()).chain(cells).collect();
    assert_eq!(again["changed"], json!(named), "{again:#}");
    let warned = again["warnings"].to_string();
    assert!(warned.contains("the other cells keep their text"), "{again:#}");
}

/// A table's or a chart's `from` naming one value of the workbook is refused as rows, in the
/// workbook's words: a deck takes rows there (pptx-agent 0.1 read them as rows only), never
/// one value read instead (that is docx-agent's `word_insert_markdown`).
#[test]
fn a_decks_from_naming_one_value_is_refused_as_rows() {
    let s = session(r#"<calcPr calcId="191029"/>"#);
    let table = call(
        &s,
        "ppt_add_table",
        json!({"doc": "d1", "slide": "s:256", "box": {"x": 40, "y": 100, "w": 400, "h": 250},
               "from": "t:Sales/#1/Units"}),
    );
    let refusal = json!({"code": "invalid_arguments",
        "message": "t:Sales/#1/Units is one value, not rows: name the table, a column or the rows",
        "field": "from", "valid_options": ["t:Sales", "t:Sales[Units]"], "details": {"code": "not_rows"}});
    assert_eq!(table["error"], refusal, "{table:#}");
    let chart = call(
        &s,
        "edit_chart",
        json!({"doc": "d1", "target": "s:256", "action": "add", "chart_type": "column",
               "box": {"x": 40, "y": 100, "w": 400, "h": 250}, "from": "t:Sales/#1/Units"}),
    );
    assert_eq!(chart["error"], refusal, "{chart:#}");
    assert_eq!(chart["version"], json!(0), "{chart:#}");
}

/// The calculation properties of a workbook whose saved values Excel would recalculate.
const RECALCULATED: &str = r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#;

/// The Revenue of West is one this library cannot calculate.
fn half_calculated() -> HostSession {
    session_of(workbook_of(RECALCULATED, ["B2*10.5", "NOPE(B3)"], ["1", "157.5"]))
}

const HALF_SAID: &str = "t:Sales: 1 formula cell served unverified saved values (1 invalidated): Data!C3 invalidated; \
    not calculated: unknown_function NOPE at Data!C3; xlsx_read t:Sales shows each cell's cache";

#[test]
fn a_workbook_excel_would_recalculate_is_placed_calculated_and_what_is_not_is_said_once() {
    let reply = add(&half_calculated());
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(
        (&reply["data"]["cells"][1], &reply["data"]["cells"][2]),
        (&json!(["North", "120", "1260"]), &json!(["West", "15", "157.5"])),
        "{reply:#}"
    );
    assert_eq!(
        reply["data"]["from"]["cache"],
        json!({"calculated": 1, "invalidated": 1}),
        "{reply:#}"
    );
    assert_eq!(reply["warnings"], json!([HALF_SAID]), "{reply:#}");
}

/// Rows placed again after an edit change a table and a chart where a value is another one,
/// and show the same where it differs from the saved one in its last bits only (the record of
/// where they came from names the version read).
#[test]
fn rows_placed_again_show_changed_values_and_no_last_bits() {
    let s = session_of(workbook_of(
        r#"<calcPr calcId="191029"/>"#,
        ["B2*10.5", "B3/50*3"],
        ["1260", "0.9"],
    ));
    let table = add(&s)["data"]["address"].clone();
    let chart = json!({"doc": "d1", "target": "s:256", "action": "add", "chart_type": "column",
        "box": {"x": 40, "y": 100, "w": 400, "h": 250}, "from": "t:Sales", "columns": ["Region", "Revenue"]});
    let chart = call(&s, "edit_chart", chart)["data"]["address"].clone();
    let place = || {
        let rows = call(
            &s,
            "ppt_edit_table",
            json!({"doc": "d1", "target": table, "action": "set_cells", "from": "t:Sales"}),
        );
        let points = call(
            &s,
            "edit_chart",
            json!({"doc": "d1", "target": chart, "action": "set_values", "series": "Revenue",
                   "from": "t:Sales", "columns": ["Region", "Revenue"]}),
        );
        assert_eq!(
            (&rows["ok"], &points["ok"]),
            (&json!(true), &json!(true)),
            "{rows:#} {points:#}"
        );
        (
            rows["data"]["cells"].clone(),
            points["data"]["series"][0]["values"].clone(),
        )
    };
    let set = |address: &str, number: i64| {
        let cells = json!([{"address": address, "number": number}]);
        let wrote = call(&s, "xlsx_set_cells", json!({"doc": "d2", "cells": cells}));
        assert_eq!(wrote["ok"], json!(true), "{wrote:#}");
    };
    let before = place();
    set("Data!B3", 16);
    set("Data!B3", 15);
    let read = call(&s, "xlsx_read", json!({"doc": "d2", "target": "Data!C3"}));
    let cell = &read["data"]["rows"][0][2];
    assert_eq!(cell["cache"], json!("calculated"), "{read:#}");
    assert_ne!(cell["v"], json!(0.9), "{read:#}");
    assert_eq!(place(), before);
    set("Data!B2", 10);
    let after = place();
    assert_ne!(after.0, before.0);
    // a series that changes is written as given, to the last bit
    assert_eq!(after.1, json!([105, 0.899_999_999_999_999_9]));
}

/// A deck's chart from the workbook's table (T6c through X1): `add` takes the categories and
/// a series from its saved values, the reply and a later read saying where they came from;
/// `set_values` from the same rows matches them to the chart's categories by label; and a
/// workbook Excel would recalculate gives calculated values, and a saved one said once where
/// it cannot be calculated.
#[test]
fn a_decks_chart_from_a_workbook_places_its_saved_values() {
    let s = session(r#"<calcPr calcId="191029"/>"#);
    let reply = call(
        &s,
        "edit_chart",
        json!({"doc": "d1", "target": "s:256", "action": "add", "chart_type": "column",
               "box": {"x": 40, "y": 100, "w": 400, "h": 250}, "from": "t:Sales",
               "columns": ["Region", "Revenue"]}),
    );
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let data = &reply["data"];
    assert_eq!(data["categories"], json!(["North", "West"]), "{data:#}");
    assert_eq!(data["series"][0]["values"], json!([1260, 157.5]), "{data:#}");
    // as pptx-agent 0.1.27 with xlsx-agent 0.1.43 gives them (ph4-t2 t6c ref_x1.py)
    let categories = json!({"column": "Region", "rows": "1-2", "sources": ["Data!A2:A3"]});
    assert_eq!(
        data["from"],
        json!({"source": "d2/t:Sales", "doc": "d2", "version": 0, "cache": {"cached_unverified": 2},
               "categories": categories,
               "series": [{"name": "Revenue", "column": "Revenue", "rows": "1-2", "sources": ["Data!C2:C3"]}]}),
        "{data:#}"
    );
    let frame = data["address"].as_str().unwrap().to_owned();
    let read = call(
        &s,
        "edit_chart",
        json!({"doc": "d1", "target": frame, "action": "read"}),
    );
    assert_eq!(
        read["data"]["from"],
        json!({"v": 1, "source": "t:Sales", "document": "sales.xlsx", "version": 0,
               "cache": {"cached_unverified": 2}, "categories": categories,
               "series": [{"name": "Revenue", "column": "Revenue", "rows": "1-2", "sources": ["Data!C2:C3"]}]}),
        "{read:#}"
    );
    let again = call(
        &s,
        "edit_chart",
        json!({"doc": "d1", "target": frame, "action": "set_values", "series": "Revenue",
               "from": "t:Sales", "columns": ["Region", "Units"]}),
    );
    assert_eq!(again["ok"], json!(true), "{again:#}");
    assert_eq!(again["data"]["series"][0]["values"], json!([120, 15]), "{again:#}");
    assert_eq!(
        again["data"]["from"]["series"],
        json!([{"name": "Revenue", "column": "Units", "rows": "1-2", "sources": ["Data!B2:B3"]}]),
        "{again:#}"
    );

    // the same rows again change nothing: no part, no new version (0.1 compared bytes)
    let same = call(
        &s,
        "edit_chart",
        json!({"doc": "d1", "target": frame, "action": "set_values", "series": "Revenue",
               "from": "t:Sales", "columns": ["Region", "Units"]}),
    );
    assert_eq!(
        (&same["ok"], &same["version"]),
        (&json!(true), &again["version"]),
        "{same:#}"
    );

    let stale = half_calculated();
    let placed = call(
        &stale,
        "edit_chart",
        json!({"doc": "d1", "target": "s:256", "action": "add", "chart_type": "column",
               "box": {"x": 40, "y": 100, "w": 400, "h": 250}, "from": "t:Sales",
               "columns": ["Region", "Revenue"]}),
    );
    assert_eq!(placed["ok"], json!(true), "{placed:#}");
    assert_eq!(
        placed["data"]["series"][0]["values"],
        json!([1260, 157.5]),
        "{placed:#}"
    );
    let said = placed["warnings"].to_string();
    assert!(said.contains(HALF_SAID), "{said}");
}

/// A tile of a workbook's row takes what the workbook gives the model: a term redacted as the
/// application writes it, a hidden column as no column, in the shapes, the reply and a refusal.
#[test]
fn a_tile_never_holds_what_the_application_hides_of_a_workbook() {
    let s = session("");
    let declared = ooxml_tools_sheets::config::SessionConfig {
        tables: Some(
            ooxml_tools_sheets::config::declarations(&json!([{"redact": ["North"], "with": "[redacted]"},
                {"name": "regions", "sheets": "Data", "fields": [{"column": "B", "hidden": true}]}]))
            .unwrap(),
        ),
        policies: Vec::new(),
    };
    s.session().format_settings().set(DocKind::Xlsx, Arc::new(declared));
    s.open(Arc::from(workbook("")), DocKind::Xlsx, "hidden.xlsx").unwrap();
    let tiles = |text: &str| {
        call(
            &s,
            "ppt_tiles",
            json!({"doc": "d1", "slide": "s:256", "from": "d3/t:regions", "text": text, "group_by": "Region",
                "grid": {"columns": 2, "gap": 5, "box": {"x": 40, "y": 100, "w": 400, "h": 200}}}),
        )
    };
    let made = tiles("{Region}: {Revenue:0.0}");
    assert_eq!(made["ok"], json!(true), "{made:#}");
    assert_eq!(made["data"]["groups"][0]["group"], json!("[redacted]"), "{made:#}");
    let hidden = tiles("{Units}");
    assert_eq!(hidden["error"]["code"], json!("not_found"), "{hidden:#}");
    let saved = s.save(&ooxml_session::DocId::parse("d1").unwrap()).unwrap();
    let package = ooxml_opc::Package::open(Arc::from(saved.data.as_slice()), &ooxml_opc::Limits::default()).unwrap();
    let mut texts = format!("{made}{hidden}");
    for name in package
        .part_names()
        .iter()
        .filter(|n| n.contains("slides/") || n.contains("tags/"))
    {
        texts.push_str(&String::from_utf8_lossy(&package.read(name).unwrap().unwrap()));
    }
    assert!(texts.contains("[redacted]: ") && texts.contains("1260.0"), "{texts}");
    assert!(!texts.contains("North") && !texts.contains("120\""), "{texts}");
}

/// Rows named by their keys: one is a tile, or a shape filled, its value kept under its key;
/// several have no position to be kept by, and the source offered instead makes them all.
#[test]
fn a_row_by_its_key_is_a_tile_and_several_are_refused_with_what_would() {
    let s = session("");
    let keyed = json!([{"name": "keyed", "sheets": "Data", "key": "Region"}]);
    let declared = ooxml_tools_sheets::config::SessionConfig {
        tables: Some(ooxml_tools_sheets::config::declarations(&keyed).unwrap()),
        policies: Vec::new(),
    };
    s.session().format_settings().set(DocKind::Xlsx, Arc::new(declared));
    s.open(Arc::from(workbook("")), DocKind::Xlsx, "keyed.xlsx").unwrap();
    let new = |from: &str| {
        let grid = json!({"columns": 2, "gap": 5, "box": {"x": 40, "y": 100, "w": 400, "h": 200}});
        let arguments = json!({"doc": "d1", "slide": "s:256", "from": from, "text": "{Region}: {Units}", "grid": grid});
        call(&s, "ppt_tiles", arguments)
    };
    let one = new("d3/t:keyed/West");
    assert_eq!(one["created"].as_array().map(Vec::len), Some(1), "{one:#}");
    let fill = |target: &Value| {
        let arguments = json!({"doc": "d1", "targets": [target], "from": "d3/t:keyed/North", "text": "{Units}"});
        call(&s, "ppt_tiles", arguments)
    };
    let filled = fill(&one["created"][0]);
    assert_eq!(filled["ok"], json!(true), "{filled:#}");
    let several = new("d3/t:keyed/{North,West}");
    let error = &several["error"];
    assert!(error["message"].as_str().unwrap().contains("by key"), "{several:#}");
    let offered = new(error["valid_options"][0]["from"].as_str().unwrap());
    assert_eq!(offered["created"].as_array().map(Vec::len), Some(2), "{offered:#}");
}

/// Codes of a source shown by other labels in the one call that makes the chart: the values
/// still say where they came from, and the reply that rows can no longer be matched.
#[test]
fn a_charts_categories_from_a_source_are_shown_by_other_labels() {
    let s = session(r#"<calcPr calcId="191029"/>"#);
    let chart = json!({"doc": "d1", "target": "s:256", "action": "add", "chart_type": "column",
        "box": {"x": 40, "y": 100, "w": 400, "h": 250}, "from": "t:Sales", "columns": ["Region", "Units"]});
    let plain = call(&s, "edit_chart", chart.clone());
    assert!(!plain["warnings"].to_string().contains("other labels"), "{plain:#}");
    let mut relabelled = chart;
    relabelled["renames"] = json!([{"category": "West", "text": "Westland"}]);
    let made = call(&s, "edit_chart", relabelled);
    assert_eq!(made["ok"], json!(true), "{made:#}");
    assert!(made["warnings"].to_string().contains("other labels"), "{made:#}");
    let set = |chart: &Value| {
        let mut set = json!({"doc": "d1", "action": "set_values", "series": "Units", "from": "t:Sales",
            "columns": ["Region", "Units"]});
        set["target"] = chart["data"]["address"].clone();
        call(&s, "edit_chart", set)
    };
    let read = json!({"doc": "d1", "target": made["data"]["address"], "action": "read"});
    let read = call(&s, "edit_chart", read)["data"].to_string();
    assert!(read.contains("Westland") && read.contains("North"), "{read}");
    assert_eq!(set(&made)["ok"], json!(false));
    // renamed after: said there too, once
    let rename = json!({"doc": "d1", "target": plain["data"]["address"], "action": "rename_category",
        "category": "West", "text": "Westland"});
    let renamed = call(&s, "edit_chart", rename.clone());
    assert!(renamed["warnings"].to_string().contains("other labels"), "{renamed:#}");
    assert_eq!(set(&plain)["ok"], json!(false));
    let again = call(&s, "edit_chart", rename);
    assert!(!again["warnings"].to_string().contains("other labels"), "{again:#}");
}
