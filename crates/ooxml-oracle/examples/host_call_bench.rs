//! `cargo run --release -p ooxml-oracle --example host_call_bench -- <case> [repeat]`: what
//! the host's path around a tool costs (phase 5, A1), on made-up documents, through one
//! `HostSession` holding the three formats, each call given as JSON text and its reply
//! written as JSON text, as the Python binding does. The cases:
//!
//! - `table-one`: 50,000 rows of 10 cells through one `xlsx_write_table` (the cells-a-write
//!   limit raised to hold them);
//! - `table-chunks`: the same rows as 101 calls of at most 5,000 cells (the default limit);
//! - `small-xlsx`, `small-docx`, `small-pptx`: 100 small writes and 100 small reads of one
//!   document of the kind;
//! - `read-large`: 10,000 rows written, then `xlsx_read` of them all in pages of the largest reply (500 rows, 24,000 characters)
//!   (`repeat` times);
//! - `appends`: 100 calls of 500 rows each appended (`at` `t:Orders`) to a made-up table of 4
//!   columns with a totals row and a calculated column the rows leave blank (phase 5, A2; as
//!   E5-4c timed it);
//! - `set-cells`: 20 `xlsx_set_cells` calls of 5,000 cells each (phase 5, A3f);
//! - `setup`: the documents and the rows only, for the cost of the rest to be told apart.
//!
//! Prints one JSON line: the case, its calls, wall seconds. CPU time is the caller's to take
//! (the process's, by `wait4`), as no safe call gives it here.
//!
//! Must not: run as a test; it is a timing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::indexing_slicing
)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{CallAs, HostBuilder, HostSession, HostSettings};
use ooxml_session::{DocKind, SessionConfig};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct NoFonts;
impl FontSource for NoFonts {
    fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
        Ok(None)
    }
}
struct NoStore;
impl PartStore for NoStore {
    fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
        Ok(None)
    }
    fn store(&self, _: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
        Ok(())
    }
}
struct Clocks(Instant);
impl Clock for Clocks {
    fn now(&self) -> Timestamp {
        Timestamp { seconds: 0, nanos: 0 }
    }
    fn monotonic(&self) -> Duration {
        self.0.elapsed()
    }
}
struct Unbounded;
impl CacheBudget for Unbounded {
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

const ROWS: usize = 50_000;
const COLUMNS: usize = 10;

fn session(cells_per_write: usize) -> HostSession {
    let mut settings = HostSettings::default();
    settings.limits.cells_per_write = cells_per_write;
    let host = Arc::new(
        HostBuilder::new(settings)
            .word(ooxml_session_word::WordFormat::default())
            .deck(ooxml_session_slides::SlidesFormat::new(repo_office_tables()))
            .workbook(ooxml_session_sheets::SheetsFormat::new(repo_office_tables()))
            .build(),
    );
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoStore),
        clock: Arc::new(Clocks(Instant::now())),
        budget: Arc::new(Unbounded),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    };
    host.session(SessionConfig::default(), context)
}

/// One call as the binding makes it: the arguments given as their text (read by the host), the
/// reply and the record written as text; the reply's envelope back, refused calls stopping the bench.
fn call(s: &HostSession, tool: &str, arguments: &str) -> Value {
    let (result, record) = s.call_text(tool, arguments.to_owned(), &CallAs::default()).unwrap();
    let text = serde_json::to_string(&Value::Object(result.to_json())).unwrap();
    let _ = serde_json::to_string(&record.shape).unwrap();
    let _ = serde_json::to_string(&Value::from(result.app.touched.clone())).unwrap();
    let _ = serde_json::to_string(&Value::from(result.app.changed_parts.clone())).unwrap();
    let reply: Value = serde_json::from_str(&text).unwrap();
    assert!(reply["ok"] == true, "{tool} refused: {text:.600}");
    reply
}

fn new_document(s: &HostSession, kind: &str) -> String {
    let reply = call(s, "new_document", &json!({"kind": kind}).to_string());
    reply["doc"].as_str().unwrap().to_owned()
}

/// Made-up rows: an order list (numbers, texts, dates, booleans), the same every run.
fn rows(count: usize) -> Vec<Value> {
    let mut seed: u64 = 42;
    let mut next = move |n: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let regions = ["North", "South", "East", "West"];
    let states = ["open", "closed", "pending"];
    (0..count)
        .map(|i| {
            let day = next(700);
            json!([
                {"number": i + 1},
                {"text": format!("Customer {:04}", next(5000))},
                {"text": format!("user{}@example.com", next(100_000))},
                {"text": regions[usize::try_from(next(4)).unwrap()]},
                {"text": states[usize::try_from(next(3)).unwrap()]},
                {"number": f64::from(u32::try_from(next(1_000_000)).unwrap()) / 100.0},
                {"number": next(99) + 1},
                {"number": f64::from(u32::try_from(next(300)).unwrap()) / 1000.0},
                {"date": format!("2024-{:02}-{:02}", day % 12 + 1, day % 28 + 1)},
                {"bool": next(10) < 7}
            ])
        })
        .collect()
}

const HEADERS: [&str; COLUMNS] = [
    "id",
    "customer",
    "email",
    "region",
    "status",
    "amount",
    "quantity",
    "discount",
    "order_date",
    "active",
];

/// The rows as `xlsx_write_table` calls' texts, at most `per_call` rows each, the headers
/// in the first.
fn table_calls(doc: &str, rows: &[Value], per_call: usize) -> Vec<String> {
    let mut calls = Vec::new();
    let mut at = 1;
    // (the first call's headers count among its cells)
    let first = per_call.saturating_sub(1).min(rows.len());
    let chunks = std::iter::once(&rows[..first]).chain(rows[first..].chunks(per_call));
    for (k, chunk) in chunks.enumerate() {
        let mut arguments = json!({"doc": doc, "at": format!("Sheet1!A{at}"), "rows": chunk});
        if k == 0 {
            arguments["headers"] = json!(HEADERS);
            at += 1;
        }
        at += chunk.len();
        calls.push(arguments.to_string());
    }
    calls
}

/// The orders sheet's part: the headers, three rows and the totals row of `Orders`, Total
/// calculated by `calc`, and a formula beside the table.
fn orders_sheet(calc: &str) -> String {
    let rows = [("Lamp", 3, 2.5), ("Fan", 4, 10.0), ("Desk", 1, 99.0)];
    let mut data = String::new();
    for (k, (item, qty, price)) in rows.iter().enumerate() {
        let r = k + 2;
        data.push_str(&format!(
            "<row r=\"{r}\"><c r=\"A{r}\" t=\"inlineStr\"><is><t>{item}</t></is></c><c r=\"B{r}\"><v>{qty}</v></c>\
             <c r=\"C{r}\"><v>{price}</v></c><c r=\"D{r}\"><f>{calc}</f><v>{}</v></c></row>",
            f64::from(*qty) * price
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheetData>\
         <row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Item</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>Qty</t></is></c>\
         <c r=\"C1\" t=\"inlineStr\"><is><t>Price</t></is></c><c r=\"D1\" t=\"inlineStr\"><is><t>Total</t></is></c>\
         <c r=\"F1\"><f>SUM(Orders[Total])</f><v>146.5</v></c></row>{data}\
         <row r=\"5\"><c r=\"A5\" t=\"inlineStr\"><is><t>Total</t></is></c><c r=\"D5\"><f>SUBTOTAL(109,Orders[Total])</f><v>146.5</v></c></row>\
         </sheetData><tableParts count=\"1\"><tablePart r:id=\"rId1\"/></tableParts></worksheet>"
    )
}

/// The orders table's part: `A1:D5` with a totals row, Total calculated by `calc`.
fn orders_table(calc: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <table xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" id=\"1\" name=\"Orders\" \
         displayName=\"Orders\" ref=\"A1:D5\" totalsRowCount=\"1\"><autoFilter ref=\"A1:D4\"/><tableColumns count=\"4\">\
         <tableColumn id=\"1\" name=\"Item\" totalsRowLabel=\"Total\"/><tableColumn id=\"2\" name=\"Qty\"/>\
         <tableColumn id=\"3\" name=\"Price\"/><tableColumn id=\"4\" name=\"Total\" totalsRowFunction=\"sum\">\
         <calculatedColumnFormula>{calc}</calculatedColumnFormula></tableColumn></tableColumns>\
         <tableStyleInfo name=\"TableStyleMedium2\" showFirstColumn=\"0\" showLastColumn=\"0\" showRowStripes=\"1\" \
         showColumnStripes=\"0\"/></table>"
    )
}

/// A styles part with one cell format.
fn styles_part(main: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <styleSheet xmlns=\"{main}\"><fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
         <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
         <borders count=\"1\"><border/></borders><cellStyleXfs count=\"1\"><xf/></cellStyleXfs>\
         <cellXfs count=\"1\"><xf xfId=\"0\"/></cellXfs></styleSheet>"
    )
}

/// The made-up orders book: `Orders!A1:D5`, a table of Item, Qty, Price and Total (Total a
/// calculated column), three data rows, a totals row summing Total, and a formula beside it.
fn orders_book() -> Arc<[u8]> {
    const CALC: &str = "Orders[[#This Row],[Qty]]*Orders[[#This Row],[Price]]";
    let sheet = orders_sheet(CALC);
    let table = orders_table(CALC);
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let parts: [(&str, String); 7] = [
        (
            "[Content_Types].xml",
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
             <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
             <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
             <Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
             <Override PartName=\"/xl/tables/table1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml\"/>\
             <Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\
             </Types>"
                .to_owned(),
        ),
        (
            "_rels/.rels",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
                 <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
                 <Relationship Id=\"rId1\" Type=\"{rel}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
                 <workbook xmlns=\"{main}\" xmlns:r=\"{rel}\"><sheets><sheet name=\"Orders\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
                 <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
                 <Relationship Id=\"rId1\" Type=\"{rel}/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
                 <Relationship Id=\"rId2\" Type=\"{rel}/styles\" Target=\"styles.xml\"/></Relationships>"
            ),
        ),
        ("xl/worksheets/sheet1.xml", sheet),
        (
            "xl/worksheets/_rels/sheet1.xml.rels",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
                 <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
                 <Relationship Id=\"rId1\" Type=\"{rel}/table\" Target=\"../tables/table1.xml\"/></Relationships>"
            ),
        ),
        ("xl/tables/table1.xml", table),
    ];
    let styles = styles_part(main);
    let mut writer = ooxml_zip::Writer::new();
    for (name, text) in parts
        .iter()
        .map(|(n, t)| (*n, t.as_str()))
        .chain([("xl/styles.xml", styles.as_str())])
    {
        let entry = ooxml_zip::NewEntry {
            name: name.into(),
            method: ooxml_zip::Method::Deflated,
            dos_time: 0,
            dos_date: 33,
            external_attr: 0,
            create_system: 3,
        };
        writer.add(&entry, text.as_bytes()).unwrap();
    }
    Arc::from(writer.finish(b"").unwrap())
}

/// `count` made-up order lines for the `appends` case's call `k`: an item, a quantity and a
/// price, the Total left for the calculated column.
fn order_lines(k: usize, count: usize) -> Vec<Value> {
    (0..count)
        .map(|i| {
            json!([
                {"text": format!("Item {k}-{i}")},
                {"number": i % 97 + 1},
                {"number": f64::from(u32::try_from(i * 37 % 5000).unwrap()) / 100.0}
            ])
        })
        .collect()
}

/// The `set-cells` case's call `k`: 5,000 made-up cells, 625 rows of 8 from row
/// `625 * k + 1`, a number, a text and a date among them.
fn set_cells_call(doc: &str, k: usize) -> String {
    let cells: Vec<Value> = (0..5_000)
        .map(|n| {
            let row = 625 * k + n / 8 + 1;
            let column = char::from(b'A' + u8::try_from(n % 8).unwrap());
            let address = format!("Sheet1!{column}{row}");
            match n % 4 {
                0 => json!({"address": address, "number": n}),
                1 => json!({"address": address, "text": format!("Item {k}-{n}")}),
                2 => json!({"address": address, "number": f64::from(u32::try_from(n % 977).unwrap()) / 8.0}),
                _ => json!({"address": address, "date": "2026-03-14"}),
            }
        })
        .collect();
    json!({"doc": doc, "cells": cells}).to_string()
}

/// The `set-cells` case: its calls made, their time told; the calls made.
fn set_cells(s: &HostSession) -> usize {
    let doc = new_document(s, "xlsx");
    let texts: Vec<String> = (0..20).map(|k| set_cells_call(&doc, k)).collect();
    let begun = Instant::now();
    for text in &texts {
        call(s, "xlsx_set_cells", text);
    }
    eprintln!("set_cells: {:.3} s", begun.elapsed().as_secs_f64());
    texts.len()
}

fn small(s: &HostSession, kind: &str) -> usize {
    let doc = new_document(s, kind);
    let mut calls = 0;
    match kind {
        "xlsx" => {
            for k in 1..=100 {
                let cell = json!({"doc": doc, "cells": [{"address": format!("Sheet1!B{k}"), "number": k}]});
                call(s, "xlsx_set_cells", &cell.to_string());
                call(
                    s,
                    "xlsx_read",
                    &json!({"doc": doc, "target": format!("Sheet1!A1:C{k}")}).to_string(),
                );
                calls += 2;
            }
        }
        "docx" => {
            for k in 1..=100 {
                let insert = json!({"doc": doc, "at": "end", "markdown": format!("Paragraph {k} of a made-up note.")});
                call(s, "word_insert_markdown", &insert.to_string());
                call(s, "word_read", &json!({"doc": doc}).to_string());
                calls += 2;
            }
        }
        _ => {
            let added = call(
                s,
                "ppt_add_slide",
                &json!({"doc": doc, "layout": "Title Only"}).to_string(),
            );
            let slide = added["created"][0].as_str().unwrap_or("1").to_owned();
            for k in 1..=100 {
                let item = json!({"preset": "textbox", "box": {"x": 40, "y": 40 + k, "w": 200, "h": 30}, "text": format!("Box {k}")});
                let shape = json!({"doc": doc, "slide": slide, "items": [item]});
                call(s, "ppt_add_shape", &shape.to_string());
                call(
                    s,
                    "ppt_read_slides",
                    &json!({"doc": doc, "detail": "outline"}).to_string(),
                );
                calls += 2;
            }
        }
    }
    call(s, "close_document", &json!({"doc": doc}).to_string());
    calls + 1
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let case = args.first().map_or("table-chunks", String::as_str);
    let repeat: usize = args.get(1).and_then(|r| r.parse().ok()).unwrap_or(1);
    let s = session(if case == "table-one" {
        (ROWS + 1) * COLUMNS
    } else {
        5_000
    });
    let started = Instant::now();
    let mut calls = 0;
    match case {
        "setup" => {
            let doc = new_document(&s, "xlsx");
            let _ = table_calls(&doc, &rows(ROWS), 500);
        }
        "table-one" | "table-chunks" => {
            let doc = new_document(&s, "xlsx");
            let per_call = if case == "table-one" { ROWS + 1 } else { 500 };
            let texts = table_calls(&doc, &rows(ROWS), per_call);
            let begun = Instant::now();
            for text in &texts {
                call(&s, "xlsx_write_table", text);
                calls += 1;
            }
            eprintln!("writes: {:.3} s", begun.elapsed().as_secs_f64());
        }
        "appends" => {
            let doc = s.open(orders_book(), DocKind::Xlsx, "orders.xlsx").unwrap().to_string();
            let texts: Vec<String> = (0..100)
                .map(|k| json!({"doc": doc, "at": "t:Orders", "rows": order_lines(k, 500)}).to_string())
                .collect();
            let begun = Instant::now();
            for (k, text) in texts.iter().enumerate() {
                let one = Instant::now();
                call(&s, "xlsx_write_table", text);
                calls += 1;
                if k == 0 || k == 49 || k == 99 {
                    eprintln!("append {k}: {:.3} s", one.elapsed().as_secs_f64());
                }
            }
            eprintln!("appends: {:.3} s", begun.elapsed().as_secs_f64());
        }
        "set-cells" => calls += set_cells(&s),
        "read-large" => {
            let doc = new_document(&s, "xlsx");
            for text in &table_calls(&doc, &rows(10_000), 500) {
                call(&s, "xlsx_write_table", text);
            }
            let begun = Instant::now();
            for _ in 0..repeat {
                let mut cursor = Value::Null;
                loop {
                    let mut arguments =
                        json!({"doc": doc, "target": "Sheet1!A1:J10001", "limit": 500, "max_chars": 24_000});
                    if !cursor.is_null() {
                        arguments["cursor"] = cursor.clone();
                    }
                    let reply = call(&s, "xlsx_read", &arguments.to_string());
                    calls += 1;
                    cursor = reply["next_cursor"].clone();
                    if cursor.is_null() {
                        break;
                    }
                }
            }
            eprintln!("reads: {:.3} s", begun.elapsed().as_secs_f64());
        }
        "small-xlsx" | "small-docx" | "small-pptx" => {
            for _ in 0..repeat {
                calls += small(&s, &case["small-".len()..]);
            }
        }
        other => panic!("no case {other}"),
    }
    println!(
        "{}",
        json!({"case": case, "calls": calls, "wall_s": started.elapsed().as_secs_f64()})
    );
}
