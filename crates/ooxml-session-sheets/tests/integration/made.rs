//! `xlsx_write_table` making a table (`table`, `name`) and writing a dataset's rows (`from:
//! d:<id>`), as 0.1.43 does both, on the made-up `Orders` workbook (a table `Orders` over A1:D5).

use crate::common::{call, call_as, session};
use ooxml_session::{CallContext, DocId, DocKind, Session};
use ooxml_tools::datasets::{Dataset, DatasetAccess, Definition, NamedDataset};
use ooxml_tools::sources::{Cell, Day};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Value};
use std::sync::Arc;

/// One dataset, `d:by_item`: an item, a quantity and a day per row.
struct Kept(Arc<Dataset>);

impl DatasetAccess for Kept {
    fn dataset(&self, address: &str, field: Option<&str>) -> Result<NamedDataset, ToolError> {
        let id = address
            .trim_start_matches("d:")
            .split(['/', '['])
            .next()
            .unwrap_or_default();
        if id != "by_item" {
            let error = ToolError::refusal(
                Refusal::NotFound,
                format!("no dataset d:{id}"),
                WayOut::one(json!("d:by_item")),
            );
            return Err(field.map_or(error.clone(), |f| error.at(f)));
        }
        Ok(NamedDataset {
            id: id.to_owned(),
            dataset: Arc::clone(&self.0),
            doc: None,
            version: None,
            origin: None,
            defined_at: None,
            closed: false,
            stale: false,
        })
    }

    fn define(&self, _: Definition, _: &str) -> Result<String, ToolError> {
        unreachable!("a write defines nothing")
    }
}

fn with_dataset() -> CallContext {
    let day = Day {
        year: 2026,
        month: 1,
        day: 5,
    };
    let dataset = Dataset::new(
        vec!["Item".into(), "qty".into(), "day".into()],
        vec![
            vec![Cell::Text("Lamp".into()), Cell::Int("3".into()), Cell::Date(day)],
            vec![Cell::Text(String::new()), Cell::Float(4.5), Cell::Blank],
        ],
    )
    .unwrap();
    CallContext {
        datasets: Some(Arc::new(Kept(Arc::new(dataset)))),
        ..CallContext::default()
    }
}

pub const ORDERS: &[u8] = include_bytes!("../data/append-orders.xlsx");
const SHEET: &str = "xl/worksheets/sheet1.xml";

fn opened() -> (Session, DocId) {
    let s = session();
    let id = s.open(Arc::from(ORDERS), DocKind::Xlsx, "orders.xlsx").unwrap();
    (s, id)
}

fn write(s: &Session, d: &DocId, arguments: Value) -> Value {
    let mut arguments = arguments;
    arguments["doc"] = json!(d.to_string());
    call(s, "xlsx_write_table", arguments)
}

fn part(s: &Session, d: &DocId, part: &str) -> Option<String> {
    let package = s.snapshot(d).unwrap().package().clone();
    package
        .read(part)
        .unwrap()
        .map(|bytes| String::from_utf8(bytes.to_vec()).unwrap())
}

fn code(done: &Value) -> (String, String) {
    assert_eq!(done["ok"], json!(false), "{done}");
    let e = &done["error"];
    let code = e["details"]["code"].as_str().unwrap_or(e["code"].as_str().unwrap());
    (code.to_owned(), e["field"].as_str().unwrap_or_default().to_owned())
}

#[test]
fn a_block_is_made_a_table_as_excel_makes_one_and_undone_whole() {
    let (s, d) = opened();
    let before = s.snapshot(&d).unwrap().package().save().unwrap();
    let rows = json!([[{"text": "Lamp"}, {"number": 3}], [{"text": "Fan"}, {"number": 4}]]);
    let done = write(
        &s,
        &d,
        json!({"at": "Orders!H1", "headers": ["Item", "Qty"], "rows": rows, "table": true}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["summary"], json!("Wrote Orders!H1:I3 as table Table1"));
    assert_eq!(done["data"]["table"], json!("Table1"));
    assert_eq!(done["data"]["header"], json!("Orders!H1:I1"));
    let table = part(&s, &d, "xl/tables/table2.xml").unwrap();
    assert!(
        table.contains(
            r#"id="2" name="Table1" displayName="Table1" ref="H1:I3" totalsRowShown="0"><autoFilter ref="H1:I3"/>"#
        ),
        "{table}"
    );
    assert!(table.contains(r#"<tableStyleInfo name="TableStyleMedium2""#), "{table}");
    let sheet = part(&s, &d, SHEET).unwrap();
    assert!(sheet.contains(r#"<tableParts count="2">"#), "{sheet}");
    // a table with no rows gets one empty data row; a name asks for a table
    let done = write(&s, &d, json!({"at": "Orders!K1", "headers": ["A"], "name": "Empty"}));
    assert_eq!(done["data"]["range"], json!("Orders!K1:K2"), "{done}");
    assert_eq!(done["data"]["rows"], json!(0));
    for _ in 0..2 {
        assert_eq!(call(&s, "undo", json!({"doc": d.to_string()}))["ok"], json!(true));
    }
    assert_eq!(s.snapshot(&d).unwrap().package().save().unwrap(), before);
}

#[test]
fn a_table_refused_says_why_and_changes_nothing() {
    let (s, d) = opened();
    let rows = json!([[{"text": "Lamp"}]]);
    let cases = [
        (
            json!({"at": "Orders!H1", "headers": ["K"], "rows": rows, "name": "orders"}),
            "bad_table_name",
        ),
        (
            json!({"at": "Orders!H1", "headers": ["K"], "rows": rows, "name": "R1C1"}),
            "bad_table_name",
        ),
        (
            json!({"at": "Orders!H1", "headers": ["K"], "rows": rows, "table": true, "style": "Nope"}),
            "bad_table_style",
        ),
        (json!({"at": "Orders!H1", "rows": rows, "table": true}), "bad_value"),
        (
            json!({"at": "Orders!H1", "headers": ["K", "k"], "rows": rows, "table": true}),
            "bad_value",
        ),
        (
            json!({"at": "Orders!B2", "headers": ["K"], "rows": rows, "table": true}),
            "table_overlap",
        ),
    ];
    for (arguments, expected) in cases {
        let done = write(&s, &d, arguments);
        assert_eq!(code(&done).0, expected, "{done}");
    }
    let done = write(
        &s,
        &d,
        json!({"at": "Orders!H1", "headers": ["K"], "rows": rows, "name": "A1"}),
    );
    let message = done["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("it reads as a cell reference; 'A1_' would do"),
        "{message}"
    );
    // names Excel refuses and repairs (table-names-excel.json): the way out is one it takes
    for (name, instead) in [
        ("T2", "'T2_' would do"),
        ("RC", "'RC_' would do"),
        ("XFD1048576", "'XFD1048576_' would do"),
    ] {
        let done = write(
            &s,
            &d,
            json!({"at": "Orders!H1", "headers": ["K"], "rows": rows, "name": name}),
        );
        assert_eq!(code(&done).0, "bad_table_name", "{done}");
        let message = done["error"]["message"].as_str().unwrap();
        assert!(message.contains(instead), "{message}");
    }
    assert_eq!(s.snapshot(&d).unwrap().number(), 0);
}

#[test]
fn a_datasets_rows_are_written_with_its_columns_as_headers() {
    let (s, d) = opened();
    let context = with_dataset();
    let write = |arguments: Value| {
        let mut arguments = arguments;
        arguments["doc"] = json!(d.to_string());
        call_as(&s, "xlsx_write_table", arguments, &context)
    };
    let done = write(json!({"at": "Orders!H1", "from": "d:by_item", "headers": ["x", "y"], "table": true}));
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["range"], json!("Orders!H1:J3"));
    assert_eq!(done["warnings"], json!(["headers replaced by the dataset's columns"]));
    let table = part(&s, &d, "xl/tables/table2.xml").unwrap();
    assert!(
        table.contains(
            r#"<tableColumn id="1" name="Item"/><tableColumn id="2" name="qty"/><tableColumn id="3" name="day"/>"#
        ),
        "{table}"
    );
    let sheet = part(&s, &d, SHEET).unwrap();
    // the day a date with the short date format, the empty text a blank
    assert!(
        sheet.contains(r#"<c r="J2" s="#) && !sheet.contains(r#"r="H3" t="s""#),
        "{sheet}"
    );
    let rows = json!([[{"text": "a"}]]);
    let done = write(json!({"at": "Orders!H10", "from": "d:by_item", "rows": rows}));
    assert_eq!(code(&done), ("invalid_arguments".into(), "from".into()));
    let done = write(json!({"at": "Orders!H10", "from": "d:nope"}));
    assert_eq!(code(&done), ("not_found".into(), "from".into()));
}
