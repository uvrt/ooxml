//! A deck's table from a workbook open in the same host session (Phase 4 T4c through X1):
//! `ppt_add_table` and `ppt_edit_table`'s `set_cells` with `from` naming the workbook's table
//! place its saved values as the shared rule writes a value (as a Word table from it does),
//! the reply saying where they came from (the workbook's cells, its caches); and a workbook
//! whose saved values Excel would recalculate on open is refused, with X1's way out, and
//! changes nothing (`stale-saved-values-refused-2026-12-02`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_host::{CallAs, Host, HostSession, HostSettings, HostTools};
use ooxml_session::{DocKind, Format, SessionConfig};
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
    let book = format!(
        r#"<workbook {NS}>{CURRENT}<sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets>{calc}{CALC_FEATURES}</workbook>"#
    );
    let sheet = format!(
        r#"<worksheet {NS}><sheetData>
<row r="1"><c r="A1" t="inlineStr"><is><t>Region</t></is></c><c r="B1" t="inlineStr"><is><t>Units</t></is></c><c r="C1" t="inlineStr"><is><t>Revenue</t></is></c></row>
<row r="2"><c r="A2" t="inlineStr"><is><t>North</t></is></c><c r="B2"><v>120</v></c><c r="C2" s="1"><f>B2*10.5</f><v>1260</v></c></row>
<row r="3"><c r="A3" t="inlineStr"><is><t>West</t></is></c><c r="B3"><v>15</v></c><c r="C3" s="1"><f>B3*10.5</f><v>157.5</v></c></row>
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

/// A host of decks and workbooks, the deck `d1` and the workbook `sales.xlsx` (`d2`, its
/// calculation properties `calc`) open in it.
fn session(calc: &str) -> HostSession {
    let formats: Vec<Arc<dyn Format>> = vec![Arc::new(SlidesFormat::default()), Arc::new(SheetsFormat::default())];
    let host = Arc::new(Host::new(formats, HostSettings::default(), Arc::new(HostTools)));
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
    s.open(Arc::from(workbook(calc)), DocKind::Xlsx, "sales.xlsx").unwrap();
    s
}

fn call(s: &HostSession, name: &str, arguments: Value) -> Value {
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
    let warned = again["warnings"].to_string();
    assert!(warned.contains("the other cells keep their text"), "{again:#}");
}

#[test]
fn a_workbook_excel_would_recalculate_is_refused_and_changes_nothing() {
    let s = session(r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#);
    let reply = add(&s);
    assert_eq!(reply["ok"], json!(false), "{reply:#}");
    assert_eq!(
        reply["error"]["details"]["code"],
        json!("stale_saved_values"),
        "{reply:#}"
    );
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains("open and save the workbook in Excel"), "{message}");
    assert_eq!(reply["version"], json!(0), "{reply:#}");
}
