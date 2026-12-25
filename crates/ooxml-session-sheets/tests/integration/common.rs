//! What the test modules share: a session of workbooks with no fonts, stored parts, budget limit
//! or cancelling; a call's reply as JSON; a made-up workbook's parts; the smallest arguments a tool's schema takes.

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_session::{CallContext, DocKind, Format, Session, SessionConfig};
use ooxml_session_sheets::SheetsFormat;
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";

pub struct NoFonts;
impl FontSource for NoFonts {
    fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
        Ok(None)
    }
}
pub struct NoParts;
impl PartStore for NoParts {
    fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
        Ok(None)
    }
    fn store(&self, _: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
        Ok(())
    }
}
pub struct Still;
impl Clock for Still {
    fn now(&self) -> Timestamp {
        Timestamp::default()
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}
pub struct Unlimited;
impl CacheBudget for Unlimited {
    fn reserve(&self, _: usize) -> bool {
        true
    }
    fn release(&self, _: usize) {}
    fn used(&self) -> usize {
        0
    }
}
pub struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

pub fn session() -> Session {
    session_of(SheetsFormat::new(repo_office_tables()))
}

/// A session of workbooks opened by `format`.
pub fn session_of(format: SheetsFormat) -> Session {
    session_stopped_by(format, Arc::new(Never))
}

/// [`session_of`] whose calls `cancel` ends.
pub fn session_stopped_by(format: SheetsFormat, cancel: Arc<dyn Cancel>) -> Session {
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel,
        limits: Limits::default(),
        locale: Locale::default(),
    };
    let formats: Vec<Arc<dyn Format>> = vec![Arc::new(format)];
    Session::new(SessionConfig::default(), context, formats)
}

/// `name` called with `arguments` in `context`, its reply as JSON.
pub fn call_as(session: &Session, name: &str, arguments: Value, context: &CallContext) -> Value {
    Value::Object(session.call(name, arguments, context).to_json())
}

/// `name` called with `arguments`, its reply as JSON.
pub fn call(session: &Session, name: &str, arguments: Value) -> Value {
    call_as(session, name, arguments, &CallContext::default())
}

/// The smallest arguments `export`'s schema takes: each required property given a value of
/// its type (an enum's first value, an array of one such item, an object of its required
/// properties), and the first of each group of which exactly one is given.
pub fn minimal(export: &Value, doc: &str) -> Value {
    let schema = &export["schema"];
    let mut out = value_of(schema);
    for group in export["exactly_one"].as_array().into_iter().flatten() {
        let first = group[0].as_str().unwrap();
        out[first] = value_of(&schema["properties"][first]);
    }
    for field in ["doc", "a", "b"] {
        if schema["properties"].get(field).is_some() {
            out[field] = json!(doc);
        }
    }
    out
}

fn value_of(schema: &Value) -> Value {
    if let Some(first) = schema["enum"].as_array().and_then(|e| e.first()) {
        return first.clone();
    }
    match schema["type"].as_str() {
        Some("object") => {
            let mut out = serde_json::Map::new();
            for name in schema["required"].as_array().into_iter().flatten() {
                let name = name.as_str().unwrap();
                out.insert(name.to_owned(), value_of(&schema["properties"][name]));
            }
            Value::Object(out)
        }
        Some("array") => json!([value_of(&schema["items"])]),
        Some("integer") => json!(schema["minimum"].as_i64().unwrap_or(1).max(1)),
        Some("number") => json!(schema["minimum"].as_f64().unwrap_or(1.0).max(1.0)),
        Some("boolean") => json!(false),
        _ => json!("s:256"),
    }
}

/// What a current Excel writes of a workbook whose saved values it keeps.
pub const KEPT: &str = r#"<fileVersion appName="xl"/><calcPr calcId="191029"/><extLst><ext uri="{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}" xmlns:x="http://schemas.microsoft.com/office/spreadsheetml/2018/calcfeatures"><x:calcFeatures/></ext></extLst>"#;

/// The parts of a workbook of `sheets` (a name, and what its root holds) with `calc`; styles 1
/// to 4 are `0.00%`, a date, `0.00" EUR"` and `[h]:mm`; its shared strings `alpha`, `beta`.
pub fn parts(sheets: &[(&str, String)], calc: &str) -> Vec<(String, String)> {
    let kind = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let (mut types, mut listed, mut rels) = (String::new(), String::new(), String::new());
    for (n, (name, _)) in (1..).zip(sheets) {
        write!(
            types,
            r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="{kind}.worksheet+xml"/>"#
        )
        .unwrap();
        write!(listed, r#"<sheet name="{name}" sheetId="{n}" r:id="rId{n}"/>"#).unwrap();
        write!(
            rels,
            r#"<Relationship Id="rId{n}" Type="{OFFICE}/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        )
        .unwrap();
    }
    let mut parts = vec![
        (
            "[Content_Types].xml".to_owned(),
            format!(
                r#"<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="{kind}.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="{kind}.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="{kind}.sharedStrings+xml"/>{types}</Types>"#
            ),
        ),
        (
            "_rels/.rels".to_owned(),
            format!(
                r#"<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml".to_owned(),
            format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheets>{listed}</sheets>{calc}</workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels".to_owned(),
            format!(
                r#"<Relationships xmlns="{PACKAGE}/relationships">{rels}<Relationship Id="rId99" Type="{OFFICE}/styles" Target="styles.xml"/><Relationship Id="rId98" Type="{OFFICE}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/styles.xml".to_owned(),
            format!(
                r#"<styleSheet xmlns="{MAIN}"><numFmts count="2"><numFmt numFmtId="170" formatCode="0.00&quot; EUR&quot;"/><numFmt numFmtId="171" formatCode="[h]:mm"/></numFmts><cellXfs count="5"><xf numFmtId="0"/><xf numFmtId="10"/><xf numFmtId="14"/><xf numFmtId="170"/><xf numFmtId="171"/></cellXfs></styleSheet>"#
            ),
        ),
    ];
    for (n, (_, inside)) in (1..).zip(sheets) {
        parts.push((
            format!("xl/worksheets/sheet{n}.xml"),
            format!(r#"<worksheet xmlns="{MAIN}">{inside}</worksheet>"#),
        ));
    }
    let strings = format!(r#"<sst xmlns="{MAIN}"><si><t>alpha</t></si><si><t>beta</t></si></sst>"#);
    parts.push(("xl/sharedStrings.xml".to_owned(), strings));
    parts
}

pub fn zipped(parts: Vec<(String, String)>) -> Vec<u8> {
    let mut writer = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name,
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

/// Rows of cells, as XML writes them: `5` a number, `$1` a shared string, `=A1` a formula,
/// `=A1|5` with its saved value, `=!A1|5` one Excel marked, `` none, any other a text; `{2}` before one is its style.
pub fn sheet(rows: &[&[&str]]) -> String {
    let mut out = String::from("<sheetData>");
    for (r, cells) in (1..).zip(rows) {
        write!(out, r#"<row r="{r}">"#).unwrap();
        for (c, cell) in ('A'..).zip(*cells) {
            let (style, cell) = match cell.strip_prefix('{') {
                Some(rest) => (&rest[..1], &rest[2..]),
                None => ("0", *cell),
            };
            let formula = cell.strip_prefix('=');
            let marked = formula.and_then(|f| f.strip_prefix('!'));
            let mark = if marked.is_some() { r#" ca="1""# } else { "" };
            match marked.or(formula).map(|f| f.split_once('|').unwrap_or((f, ""))) {
                Some((f, "")) => write!(out, r#"<c r="{c}{r}" s="{style}"><f{mark}>{f}</f></c>"#),
                Some((f, v)) if v.parse::<f64>().is_err() => {
                    write!(
                        out,
                        r#"<c r="{c}{r}" s="{style}" t="str"><f{mark}>{f}</f><v>{v}</v></c>"#
                    )
                }
                Some((f, v)) => write!(out, r#"<c r="{c}{r}" s="{style}"><f{mark}>{f}</f><v>{v}</v></c>"#),
                None if cell.is_empty() => Ok(()),
                None if cell.starts_with('$') => {
                    write!(out, r#"<c r="{c}{r}" s="{style}" t="s"><v>{}</v></c>"#, &cell[1..])
                }
                None if cell.parse::<f64>().is_ok() => write!(out, r#"<c r="{c}{r}" s="{style}"><v>{cell}</v></c>"#),
                None => write!(
                    out,
                    r#"<c r="{c}{r}" s="{style}" t="inlineStr"><is><t>{cell}</t></is></c>"#
                ),
            }
            .unwrap();
        }
        out.push_str("</row>");
    }
    out + "</sheetData>"
}

pub fn opened(s: &Session, sheets: &[(&str, String)], calc: &str) -> String {
    let bytes = Arc::from(zipped(parts(sheets, calc)));
    s.open(bytes, DocKind::Xlsx, "made-up.xlsx").unwrap().to_string()
}

/// The data of a read of `target` with `more` arguments.
pub fn read(s: &Session, doc: &str, target: &str, more: Value) -> Value {
    let mut arguments = json!({"doc": doc, "target": target});
    arguments
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let reply = call(s, "xlsx_read", arguments);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply["data"].clone()
}

/// Each cell's `v`, row by row.
pub fn values(data: &Value) -> Value {
    let row = |row: &Value| {
        row.as_array()
            .unwrap()
            .iter()
            .map(|c| c["v"].clone())
            .collect::<Value>()
    };
    data["rows"].as_array().unwrap().iter().map(row).collect()
}
