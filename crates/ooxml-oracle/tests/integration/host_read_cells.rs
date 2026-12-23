//! `HostSession::read_cells` (round 63, R3.7), the application's whole read of a workbook's
//! cells, and `HostSession::rows` (round 69, PR3), the paged bulk read it rests on, on
//! made-up workbooks: a sheet of long texts reads back whole, each cell once, equal to the
//! workbook's cells; `max_rows` stops with a cursor; a refusal is the tool's; the answer is
//! the one `xlsx_read`'s pages joined gave before round 69, byte for byte, but for `pages`
//! and the counts of the whole read; typed values; one version for every page.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{CallAs, HostBuilder, HostSession, HostSettings};
use ooxml_session::{DocKind, SessionConfig};
use ooxml_session_sheets::SheetsFormat;
use ooxml_sheets::{NewBook, NewCell, NewValue};
use serde_json::{json, Map, Value};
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

fn session() -> HostSession {
    let host = Arc::new(
        HostBuilder::new(HostSettings::default())
            .workbook(SheetsFormat::new(repo_office_tables()))
            .build(),
    );
    host.session(SessionConfig::default(), context())
}

fn context() -> Context {
    Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    }
}

/// The made-up text of row `r`, column `c`: `length` characters, each cell's own.
fn text_of(r: u32, c: u32, length: usize) -> String {
    let stem = format!("r{r}c{c}-");
    stem.chars().cycle().take(length).collect()
}

/// A log sheet: `rows` rows of 6 cells, every text `length` characters long.
fn log(rows: u32, length: usize) -> Vec<u8> {
    let cells = (1..=rows)
        .map(|r| {
            let row = (1..=6)
                .map(|c| NewCell {
                    column: c,
                    value: NewValue::Text(text_of(r, c, length)),
                    style: 0,
                })
                .collect();
            (r, row)
        })
        .collect();
    NewBook {
        sheet: "Log".into(),
        rows: cells,
        dimension: format!("A1:F{rows}"),
        formats: Vec::new(),
    }
    .write()
    .unwrap()
}

fn texts(answer: &Value) -> Vec<Vec<String>> {
    answer["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap()
                .iter()
                .map(|cell| {
                    assert!(cell.get("from").is_none() && cell.get("length").is_none(), "{cell}");
                    cell["v"].as_str().unwrap().to_owned()
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_sheet_of_long_texts_reads_back_whole_over_its_pages() {
    let s = session();
    // a row of 6 texts of 9,000 characters is wider than a page, and each text alone longer
    // than half a page: rows split between cells, texts in parts
    let d = s.open(Arc::from(log(3, 9_000)), DocKind::Xlsx, "log.xlsx").unwrap();
    let answer = s
        .read_cells(&d.to_string(), "Log!A1:F3", &Map::new(), None, &CallAs::default())
        .unwrap();
    assert_eq!(answer["pages"], json!(1));
    let wanted: Vec<Vec<String>> = (1..=3)
        .map(|r| (1..=6).map(|c| text_of(r, c, 9_000)).collect())
        .collect();
    assert_eq!(texts(&answer), wanted);
    assert_eq!(answer["data"]["target"], json!("Log!A1:F3"));
    assert!(answer.get("next_cursor").is_none());
}

#[test]
fn max_rows_stops_with_a_cursor_and_a_refusal_is_the_tools() {
    let s = session();
    let d = s.open(Arc::from(log(30, 10)), DocKind::Xlsx, "log.xlsx").unwrap();
    let mut options = Map::new();
    options.insert("limit".into(), json!(10));
    let answer = s
        .read_cells(&d.to_string(), "Log!A1:F30", &options, Some(15), &CallAs::default())
        .unwrap();
    assert_eq!(answer["data"]["rows"].as_array().unwrap().len(), 15);
    assert_eq!(answer["pages"], json!(1));
    assert!(answer["next_cursor"].is_string(), "{answer}");
    let refused = s
        .read_cells(&d.to_string(), "Nowhere!A1:B2", &Map::new(), None, &CallAs::default())
        .unwrap_err();
    assert_eq!(refused.code().as_str(), "not_found", "{}", refused.message());
}

/// `R69_BOOK=<a.xlsx> R69_BENCH=cells|page:<row>:<count> cargo test --release -p ooxml-oracle
/// --test integration -- --ignored --nocapture host_read_cells::deep_pages_bench` (round 69):
/// a made-up book whose first sheet has 100,000 rows of 10 short texts (round69/repro's
/// `book-100000.xlsx`) read whole through `read_cells` (1 M cells), or `count` `xlsx_read` pages of 500
/// rows at `row` after one there to warm the store. Time the process (`/usr/bin/time -l`):
/// the pages' CPU time is the run's less the same run with a count of 0.
#[test]
#[ignore = "a timing: R69_BOOK=<xlsx> R69_BENCH=cells|page:<row>:<count> cargo test --release -- --ignored"]
fn deep_pages_bench() {
    let rows = 100_000u32;
    let what = std::env::var("R69_BENCH").unwrap_or_else(|_| "cells".into());
    let bytes = std::fs::read(std::env::var("R69_BOOK").expect("R69_BOOK: the book to read")).unwrap();
    let s = session();
    let d = s.open(Arc::from(bytes), DocKind::Xlsx, "big.xlsx").unwrap().to_string();
    let sheet = "'Access review'";
    let started = std::time::Instant::now();
    if what == "cells" {
        let answer = s
            .read_cells(
                &d,
                &format!("{sheet}!A1:J{rows}"),
                &Map::new(),
                None,
                &CallAs::default(),
            )
            .unwrap();
        assert_eq!(answer["data"]["rows"].as_array().unwrap().len(), rows as usize);
        println!(
            "cells {} pages {:.3} s",
            answer["pages"],
            started.elapsed().as_secs_f64()
        );
        return;
    }
    let mut parts = what.split(':').skip(1).map(|n| n.parse::<u32>().unwrap());
    let (top, count) = (parts.next().unwrap(), parts.next().unwrap());
    let page = || {
        let arguments = json!({"doc": d, "target": format!("{sheet}!A{top}:J{rows}"), "limit": 500});
        let result = s.call("xlsx_read", arguments, &CallAs::default()).unwrap();
        assert!(!result.is_error());
    };
    page();
    let warm = started.elapsed();
    for _ in 0..count {
        page();
    }
    println!(
        "page {top} count {count} warm {:.3} s pages {:.3} s",
        warm.as_secs_f64(),
        (started.elapsed() - warm).as_secs_f64()
    );
}

/// `xlsx_read`'s pages followed and joined as `read_cells` joined them before round 69: a row
/// a page split joined again, a text in parts joined, merges/arrays/annotated gathered.
fn joined_pages(s: &HostSession, d: &str, target: &str, options: &Map<String, Value>) -> Value {
    let mut arguments = options.clone();
    arguments.insert("doc".into(), json!(d));
    arguments.insert("target".into(), json!(target));
    arguments.insert("text_chars".into(), json!(32_767));
    arguments.entry("limit").or_insert(json!(500));
    let (mut head, mut rows, mut open, mut pages) = (Map::new(), Vec::<Vec<Value>>::new(), false, 0);
    let mut warnings = Vec::<String>::new();
    let version = loop {
        let result = s
            .call("xlsx_read", Value::Object(arguments.clone()), &CallAs::default())
            .unwrap();
        let reply: Value = serde_json::from_str(&result.to_text(None)).unwrap();
        assert_eq!(reply["ok"], json!(true), "{reply}");
        for w in reply["warnings"].as_array().into_iter().flatten() {
            let w = w.as_str().unwrap().to_owned();
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
        let Value::Object(mut data) = reply["data"].clone() else {
            panic!("{reply}")
        };
        pages += 1;
        let mut page_rows = match data.remove("rows") {
            Some(Value::Array(r)) => r,
            _ => Vec::new(),
        };
        // a page calculates what no value was saved for; the bulk read gives what was saved
        data.remove("not_calculated");
        let cells = page_rows.iter_mut().filter_map(Value::as_array_mut).flatten();
        for cell in cells.filter(|c| c["cache"] == "calculated") {
            let Value::Object(given) = cell.take() else {
                unreachable!()
            };
            let mut saved = Map::new();
            for (field, value) in given {
                match &*field {
                    "v" => saved.insert(field, Value::Null),
                    "t" => saved.insert(field, json!("blank")),
                    "cache" => {
                        saved.insert(field, json!("absent"));
                        saved.insert("issue".into(), json!("no_cached_value"))
                    }
                    _ => saved.insert(field, value),
                };
            }
            *cell = Value::Object(saved);
        }
        let cut = data.remove("cut");
        let now_open = cut
            .as_ref()
            .is_some_and(|c| c.get("cells").is_some() || c.get("continues").is_some());
        if pages == 1 {
            head = data;
        } else {
            gather(&mut head, data);
        }
        join_rows(&mut rows, page_rows, open);
        open = now_open;
        match reply.get("next_cursor").and_then(Value::as_str) {
            Some(cursor) => {
                arguments.insert("cursor".into(), json!(cursor));
            }
            None => break reply["version"].clone(),
        }
    };
    head.insert(
        "rows".into(),
        Value::Array(rows.into_iter().map(Value::Array).collect()),
    );
    json!({"data": head, "pages": pages, "version": version, "warnings": warnings})
}

/// A later page's merges, arrays and annotated cells gathered into the first page's head.
fn gather(head: &mut Map<String, Value>, mut data: Map<String, Value>) {
    for key in ["merges", "arrays", "annotated"] {
        if let Some(Value::Array(more)) = data.remove(key) {
            let list = head.entry(key).or_insert_with(|| json!([]));
            for item in more {
                if !list.as_array().unwrap().contains(&item) {
                    list.as_array_mut().unwrap().push(item);
                }
            }
        }
    }
}

/// A page's rows joined to those before: a row the page split (`open`) joined again, a text
/// in parts joined.
fn join_rows(rows: &mut Vec<Vec<Value>>, page_rows: Vec<Value>, open: bool) {
    let whole = |mut c: Value| {
        if c.get("from").is_some() {
            c.as_object_mut().unwrap().remove("from");
            c.as_object_mut().unwrap().remove("length");
        }
        c
    };
    for (n, row) in page_rows.into_iter().enumerate() {
        let Value::Array(cells) = row else { continue };
        match rows.last_mut().filter(|_| n == 0 && open) {
            Some(last) => {
                for cell in cells {
                    let continues = cell.get("from").and_then(Value::as_u64).is_some_and(|f| f > 0);
                    match last.last_mut().filter(|l| continues && l.get("a") == cell.get("a")) {
                        Some(l) => {
                            let more = cell["v"].as_str().unwrap().to_owned();
                            l["v"] = json!(format!("{}{more}", l["v"].as_str().unwrap()));
                        }
                        None => last.push(whole(cell)),
                    }
                }
            }
            None => rows.push(cells.into_iter().map(whole).collect()),
        }
    }
}

/// The cells of `answer` a declared column's rule changed, counted as the whole read's.
fn cleaned_of(answer: &Value) -> Option<Value> {
    let marked: Vec<String> = answer["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|r| r.as_array().unwrap())
        .filter(|c| c.get("cleaned") == Some(&json!(true)))
        .map(|c| c["a"].as_str().unwrap().to_owned())
        .collect();
    (!marked.is_empty()).then(|| json!({"count": marked.len(), "first": marked.iter().take(3).collect::<Vec<_>>()}))
}

/// A made-up sales sheet: a header and 80 rows of an item (spaced, which a declared rule
/// collapses), an amount, a code the application withholds, a date, a formula (some reading
/// the withheld code) and a note; two merged areas; declared as the table `sales`.
fn sales(s: &HostSession) -> String {
    let declared = ooxml_tools_sheets::config::SessionConfig {
        tables: Some(
            ooxml_tools_sheets::config::declarations(&json!({"name": "sales", "sheets": "Sales",
                "fields": [{"column": "A", "clean": {"collapse_space": true}}, {"column": "C", "hidden": true}]}))
            .unwrap(),
        ),
        policies: Vec::new(),
    };
    s.session().format_settings().set(DocKind::Xlsx, Arc::new(declared));
    let text = |column, t: &str| NewCell {
        column,
        value: NewValue::Text(t.to_owned()),
        style: 0,
    };
    let number = |column, n: f64, style| NewCell {
        column,
        value: NewValue::Number(n),
        style,
    };
    let mut rows = vec![(
        1,
        ["Item", "Amount", "Code", "When", "Calc", "Note"]
            .iter()
            .zip(1..)
            .map(|(t, c)| text(c, t))
            .collect(),
    )];
    for r in 2..=81u32 {
        rows.push((
            r,
            vec![
                text(1, &format!("  item   {r} ")),
                number(2, f64::from(r) * 1.5, 0),
                text(3, &format!("C-{r:03}")),
                number(4, 46_000.0 + f64::from(r), 1),
                number(6, f64::from(r), 0),
            ],
        ));
    }
    let bytes = NewBook {
        sheet: "Sales".into(),
        rows,
        dimension: "A1:F81".into(),
        formats: vec!["yyyy-mm-dd".into()],
    }
    .write()
    .unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    let package = ooxml_opc::Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    let xml = String::from_utf8(package.read(sheet).unwrap().unwrap().to_vec()).unwrap();
    let merged = r#"<mergeCells count="2"><mergeCell ref="E5:F5"/><mergeCell ref="E70:F70"/></mergeCells>"#;
    let xml = xml.replacen("</sheetData>", &format!("</sheetData>{merged}"), 1);
    let bytes = package.with_bytes(sheet, Arc::from(xml.into_bytes())).save().unwrap();
    let d = s
        .open(Arc::from(bytes), DocKind::Xlsx, "sales.xlsx")
        .unwrap()
        .to_string();
    let mut cells: Vec<Value> = (2..=81)
        .step_by(3)
        .map(|r| {
            let formula = if r % 2 == 0 {
                format!("=B{r}*2")
            } else {
                format!("=LEN(C{r})")
            };
            json!({"address": format!("Sales!E{r}"), "formula": formula})
        })
        .collect();
    cells.push(json!({"address": "Sales!F7", "comment": {"text": "checked", "author": "Audit"}}));
    let wrote = s
        .call("xlsx_set_cells", json!({"doc": d, "cells": cells}), &CallAs::default())
        .unwrap();
    assert!(!wrote.is_error(), "{}", wrote.to_text(None));
    d
}

#[test]
fn read_cells_gives_what_the_joined_pages_gave_but_pages_and_whole_counts() {
    // two sessions of the same books (d1, d2, d3): the note a session gives once each
    // read gives in its own
    let books = |s: &HostSession| {
        let logs = s
            .open(Arc::from(log(3, 9_000)), DocKind::Xlsx, "log.xlsx")
            .unwrap()
            .to_string();
        let many = s
            .open(Arc::from(log(700, 12)), DocKind::Xlsx, "many.xlsx")
            .unwrap()
            .to_string();
        (logs, many, sales(s))
    };
    let (s, before) = (session(), session());
    let (logs, many, d) = books(&s);
    assert_eq!(books(&before), (logs.clone(), many.clone(), d.clone()));
    let options = |o: Value| o.as_object().unwrap().clone();
    let cases: Vec<(&str, &str, Map<String, Value>)> = vec![
        (&logs, "Log!A1:F3", Map::new()),
        (&many, "Log!A1:F700", options(json!({"formats": true}))),
        (&many, "Log!B:C", Map::new()),
        (&d, "Sales!A1:F81", Map::new()),
        (
            &d,
            "Sales!A1:F81",
            options(json!({"cells_only": true, "formulas": true, "merges": true, "comments": true})),
        ),
        (
            &d,
            "Sales!A:F",
            options(json!({"formulas": true, "formats": true, "merges": true})),
        ),
        (&d, "t:sales", options(json!({"formats": true, "comments": true}))),
        (&d, "t:sales/#2:#40", options(json!({"formulas": true}))),
        (&d, "t:sales", options(json!({"columns": ["Item", "When"]}))),
        (&d, "Sales!B2", Map::new()),
    ];
    for (doc, target, options) in cases {
        let mut old = joined_pages(&before, doc, target, &options);
        let mut new = s.read_cells(doc, target, &options, None, &CallAs::default()).unwrap();
        assert!(new["pages"].as_u64().unwrap() >= 1);
        // the differences said: the pages counted are the bulk read's, the counts the whole
        // read's
        let data = old["data"].as_object_mut().unwrap();
        if data.contains_key("cleaned") {
            let whole = cleaned_of(&old).unwrap();
            old["data"]["cleaned"] = whole;
        }
        old.as_object_mut().unwrap().remove("pages");
        new.as_object_mut().unwrap().remove("pages");
        assert_eq!(new.to_string(), old.to_string(), "{target} {options:?}");
    }
}

#[test]
fn a_bulk_read_gives_typed_values_a_page_at_a_time_of_one_version() {
    use ooxml_tools::rows::{Day, PageRows, RowValue, RowsForm};
    let s = session();
    let d = sales(&s);
    let how = CallAs::default();
    let formulas = json!({"formulas": true}).as_object().unwrap().clone();
    let mut reader = s.rows(&d, "t:sales", &formulas, (RowsForm::Values, 30), &how).unwrap();
    let version = reader.version();
    // a writer commits after the read started: every page is still the version it began on
    let wrote = s
        .call(
            "xlsx_set_cells",
            json!({"doc": d, "cells": [{"address": "Sales!B70", "number": 0}]}),
            &how,
        )
        .unwrap();
    assert!(!wrote.is_error());
    let mut pages = Vec::new();
    while let Some(page) = reader.next_page() {
        pages.push(page.unwrap());
    }
    assert_eq!(pages.iter().map(|p| p.first_row).collect::<Vec<_>>(), [1, 31, 61]);
    assert!(pages.iter().all(|p| p.version == version));
    // (the withheld code is no column of the table)
    assert_eq!(pages[0].columns, ["Item", "Amount", "When", "Calc", "Note"]);
    let values = |pages: &[ooxml_tools::rows::RowsPage]| -> Vec<Vec<RowValue>> {
        pages
            .iter()
            .flat_map(|p| match &p.rows {
                PageRows::Values(rows) => rows.clone(),
                PageRows::Cells(_) => panic!("values asked for"),
            })
            .collect()
    };
    let rows = values(&pages);
    assert_eq!(rows.len(), 80);
    let day = Day {
        year: 2026,
        month: 2,
        day: 16,
    };
    // row 69: its item cleaned, its date a date
    assert_eq!(
        rows[67][..4],
        [
            RowValue::Text("item 69".into()),
            RowValue::Float(103.5),
            RowValue::Date(day),
            RowValue::Blank
        ],
        "{:?}",
        rows[67]
    );
    assert_eq!(rows[0][1], RowValue::Int(3));
    assert_eq!(pages.iter().map(|p| p.cleaned.count).sum::<usize>(), 80);
    assert!(pages[..2].iter().all(|p| p.next_cursor.is_some()) && pages[2].next_cursor.is_none());
    // the sheet's cells alone: the code withheld (blank, counted), the formulas reading it
    // their text withheld
    let cells = json!({"formulas": true, "cells_only": true})
        .as_object()
        .unwrap()
        .clone();
    let mut reader = s
        .rows(&d, "Sales!A2:F81", &cells, (RowsForm::Values, 50), &how)
        .unwrap();
    let pages: Vec<_> = std::iter::from_fn(|| reader.next_page()).map(Result::unwrap).collect();
    assert_eq!(pages[0].columns, ["A", "B", "C", "D", "E", "F"]);
    assert_eq!(values(&pages)[0][2], RowValue::Blank);
    assert_eq!(pages.iter().map(|p| p.withheld.count).sum::<usize>(), 80);
    assert_eq!(pages[0].withheld.first, ["Sales!C2", "Sales!C3", "Sales!C4"]);
    let formulas: Vec<&Option<String>> = pages
        .iter()
        .flat_map(|p| p.formulas.as_ref().unwrap().iter().flatten())
        .collect();
    assert_eq!(formulas.iter().filter(|f| f.is_some()).count(), 14, "{formulas:?}");
    assert_eq!(pages.iter().map(|p| p.formula_withheld.count).sum::<usize>(), 13);
    // without formulas, the sheet's cells are typed as they are read: the same values
    let alone = json!({"cells_only": true}).as_object().unwrap().clone();
    let mut reader = s
        .rows(&d, "Sales!A2:F81", &alone, (RowsForm::Values, 50), &how)
        .unwrap();
    let typed: Vec<_> = std::iter::from_fn(|| reader.next_page()).map(Result::unwrap).collect();
    assert_eq!(values(&typed), values(&pages));
    assert_eq!(typed[0].withheld, pages[0].withheld);
    assert!(typed[0].formulas.is_none());
}

#[test]
fn a_bulk_read_is_refused_as_xlsx_read_refuses_and_read_cells_is_capped_where_asked() {
    use ooxml_tools::rows::RowsForm;
    let how = CallAs::default();
    let s = session();
    let d = s
        .open(Arc::from(log(30, 10)), DocKind::Xlsx, "log.xlsx")
        .unwrap()
        .to_string();
    let refused = s.rows(&d, "Nowhere!A1:B2", &Map::new(), (RowsForm::Values, 10), &how);
    let error = refused.err().map(|r| r.code().as_str().to_owned());
    // (the target is read when the first page is asked for)
    assert!(error.is_none() || error.as_deref() == Some("not_found"));
    let mut reader = s
        .rows(&d, "Nowhere!A1:B2", &Map::new(), (RowsForm::Values, 10), &how)
        .unwrap();
    let error = reader.next_page().unwrap().unwrap_err();
    assert_eq!(error.code().as_str(), "not_found", "{}", error.message());
    assert!(reader.next_page().is_none());
    let bad = json!({"formats": "yes"}).as_object().unwrap().clone();
    let error = s
        .rows(&d, "Log!A1:B2", &bad, (RowsForm::Values, 10), &how)
        .err()
        .unwrap();
    assert_eq!(error.code().as_str(), "invalid_arguments", "{}", error.message());
    let error = s.rows(&d, "d:nothing", &Map::new(), (RowsForm::Values, 10), &how);
    let error = error.and_then(|mut r| r.next_page().unwrap()).err().unwrap();
    assert_eq!(error.field(), Some("target"), "{}", error.message());

    let settings = HostSettings {
        read_cells: Some(100),
        ..HostSettings::default()
    };
    let host = Arc::new(
        HostBuilder::new(settings)
            .workbook(SheetsFormat::new(repo_office_tables()))
            .build(),
    );
    let capped = host.session(SessionConfig::default(), context());
    let d = capped
        .open(Arc::from(log(30, 10)), DocKind::Xlsx, "log.xlsx")
        .unwrap()
        .to_string();
    let within = capped.read_cells(&d, "Log!A1:F16", &Map::new(), None, &how).unwrap();
    assert_eq!(within["data"]["rows"].as_array().unwrap().len(), 16);
    let error = capped
        .read_cells(&d, "Log!A1:F30", &Map::new(), None, &how)
        .unwrap_err();
    assert_eq!(error.code().as_str(), "limit", "{}", error.message());
    let details = error.to_json()["details"].clone();
    assert_eq!(
        details,
        json!({"limit": 100, "given": 180, "setting": "max_read_cells"})
    );
    assert!(error.message().contains("read_rows"), "{}", error.message());
}
