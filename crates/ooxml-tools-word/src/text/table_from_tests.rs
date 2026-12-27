//! `word_insert_markdown`'s `from` naming rows ([`super::table_from`]): each argument, the
//! record kept, tracking, and each refusal, on a made-up document and made-up rows.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::insert_markdown::{word_insert_markdown, WordInsertMarkdown};
use crate::planned::held::{args, opened};
use crate::review::{CallEditor, Editing};
use crate::sources::{Cell, Day, SourceRefused, SourceRows, Sources};
use ooxml_base::Cancel;
use ooxml_store::Caller;
use ooxml_tools::{ErrorCode, Refusal};
use ooxml_word_edit::{Editor, Tracking};
use serde_json::{json, Map, Value};

struct Never;

impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// Rows `d:scores`: a check's name, its rating and its due date.
fn scores() -> SourceRows {
    let day = |d: u32| {
        Cell::Date(Day {
            year: 2026,
            month: 3,
            day: d,
        })
    };
    SourceRows {
        given: "d:scores".to_owned(),
        address: "d:scores".to_owned(),
        columns: vec!["check".to_owned(), "rating".to_owned(), "due".to_owned()],
        types: None,
        rows: vec![
            vec![Cell::Text("Doors".to_owned()), Cell::Int("4".to_owned()), day(2)],
            vec![Cell::Text("Roof\nand gutters".to_owned()), Cell::Float(2.5), day(14)],
        ],
        sources: None,
        doc: None,
        name: None,
        version: None,
        stale: false,
        cache: None,
        warnings: Vec::new(),
        near: None,
    }
}

/// `arguments` called on a fresh document holding the sources `rows`, tracked by `author`.
fn call(arguments: Value, sources: &Sources, author: Option<&str>) -> (Value, Editor) {
    let editor = opened("ids-and-markup.docx");
    let tracking = author.map(|a| Tracking {
        author: a.to_owned(),
        date: "2026-12-01T10:00:00Z".to_owned(),
    });
    let call_editor = CallEditor::new(&editor);
    let caller = Caller::named("last");
    let first = editor.store().snapshot().doc().clone();
    let mut editing = Editing::new(&call_editor, &caller, &first, "d1", &Never, "2026-12-01T10:00:00Z")
        .with_tracking(tracking.as_ref());
    editing.others = crate::Others::default().with_sources(sources);
    let given: WordInsertMarkdown = args(arguments);
    let reply = Value::Object(word_insert_markdown(&given, &editing).to_json());
    (reply, editor)
}

fn with_scores() -> Sources {
    Sources {
        rows: vec![scores()],
        refused: Vec::new(),
    }
}

/// The body's document XML on `editor`'s head.
fn body_xml(editor: &Editor) -> String {
    let head = editor.store().snapshot();
    let package = head.doc().package().package().written();
    String::from_utf8(package.read("word/document.xml").unwrap().unwrap().to_vec()).unwrap()
}

#[test]
fn rows_are_a_new_table_with_a_header_row_and_where_each_column_came_from() {
    let (reply, editor) = call(json!({"at": "end", "from": "d:scores"}), &with_scores(), None);
    assert_eq!(reply["ok"], true, "{reply}");
    let data = &reply["data"];
    let table = data["id"].as_str().unwrap();
    assert!(table.starts_with("t:"));
    assert_eq!(data["blocks"][0], table);
    assert_eq!((data["rows"].clone(), data["columns"].clone()), (json!(3), json!(3)));
    assert_eq!(reply["summary"], format!("Inserted a 3x3 table {table} from d:scores"));
    assert_eq!(data["from"]["source"], "d:scores");
    assert_eq!(
        (data["from"]["header_row"].clone(), data["from"]["first_row"].clone()),
        (json!(0), json!(1))
    );
    assert_eq!(data["from"]["columns"].as_array().unwrap().len(), 3);
    let xml = body_xml(&editor);
    for text in [
        "check",
        "rating",
        "due",
        "Doors",
        "Roof",
        "and gutters",
        "3/2/2026",
        "2.5",
    ] {
        assert!(xml.contains(&format!(">{text}<")), "{text} written");
    }
    // a value's line break is a break in the cell's one paragraph
    assert!(
        xml.contains("<w:t>Roof</w:t><w:br/>") || xml.contains("Roof</w:t></w:r><w:r><w:br/>"),
        "{xml}"
    );
    // the record kept with the table, in the same step
    let head = editor.store().snapshot();
    let parts = head.doc().package().package().part_names();
    assert!(parts.iter().any(|p| p.starts_with("customXml/item")), "{parts:?}");
}

#[test]
fn from_columns_pick_and_order_the_columns_and_header_names_them_or_leaves_it_out() {
    let sources = with_scores();
    let (reply, _) = call(
        json!({"at": "end", "from": "d:scores", "from_columns": ["due", "check"], "header": ["When", "What"]}),
        &sources,
        None,
    );
    assert_eq!(reply["data"]["columns"], 2, "{reply}");
    assert_eq!(reply["data"]["from"]["columns"][0]["column"], "due");
    let (none, editor) = call(json!({"at": "end", "from": "d:scores", "header": []}), &sources, None);
    assert_eq!(none["data"]["rows"], 2, "{none}");
    assert_eq!(none["data"]["from"]["header_row"], Value::Null);
    assert!(!body_xml(&editor).contains(">rating<"));
    // `columns` read as from_columns
    let (read, _) = call(
        json!({"at": "end", "from": "d:scores", "columns": ["check"]}),
        &sources,
        None,
    );
    assert_eq!(read["data"]["columns"], 1, "{read}");
}

#[test]
fn a_date_format_writes_the_dates_in_it() {
    let (reply, editor) = call(
        json!({"at": "end", "from": "d:scores", "date_format": "d mmmm yyyy"}),
        &with_scores(),
        None,
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(body_xml(&editor).contains(">14 March 2026<"));
}

#[test]
fn tracked_the_table_is_one_insertion_by_the_author() {
    let (reply, editor) = call(json!({"at": "end", "from": "d:scores"}), &with_scores(), Some("Ann"));
    assert_eq!(reply["ok"], true, "{reply}");
    let xml = body_xml(&editor);
    assert!(xml.contains("<w:ins ") && xml.contains("w:author=\"Ann\""), "tracked");
}

fn refused(arguments: Value, sources: &Sources) -> Value {
    let (reply, editor) = call(arguments, sources, None);
    assert_eq!(reply["ok"], false, "{reply}");
    assert!(!body_xml(&editor).contains(">Doors<"), "nothing written");
    reply["error"].clone()
}

#[test]
fn each_refusal_names_its_argument_and_offers_the_call() {
    let sources = with_scores();
    let error = refused(
        json!({"at": "end", "from": "d:scores", "from_columns": ["nope"]}),
        &sources,
    );
    assert_eq!(
        (error["code"].clone(), error["field"].clone()),
        (json!("not_found"), json!("from_columns[0]"))
    );
    let error = refused(
        json!({"at": "end", "from": "d:scores", "from_columns": ["due", "due"]}),
        &sources,
    );
    assert_eq!(error["message"], "a column is named twice");
    let error = refused(json!({"at": "end", "from": "d:scores", "from_columns": []}), &sources);
    assert_eq!(
        error["message"],
        "from_columns names no column; leave it out for every column"
    );
    let error = refused(json!({"at": "end", "from": "d:scores", "header": ["one"]}), &sources);
    assert_eq!(error["message"], "1 header texts for 3 columns; [] for no header row");
    assert_eq!(error["field"], "header");
    let error = refused(
        json!({"at": "end", "from": "d:scores", "from_columns": ["check"], "date_format": "d mmmm"}),
        &sources,
    );
    assert_eq!(error["field"], "date_format");
    assert!(error["message"]
        .as_str()
        .unwrap()
        .starts_with("date_format is for dates"));
    // the call as given is the way out where 0.1 offered none
    assert_eq!(error["try_call"]["arguments"]["from"], "d:scores");
}

#[test]
fn what_belongs_to_from_without_it_is_refused() {
    for (name, value) in [
        ("from_columns", json!(["a"])),
        ("header", json!(["a"])),
        ("date_format", json!("d mmmm")),
    ] {
        let mut arguments = json!({"at": "end", "markdown": "x"});
        arguments[name] = value;
        let error = refused(arguments, &with_scores());
        assert_eq!(error["message"], format!("{name} is for from; give from too"));
        assert_eq!(error["field"], name);
    }
}

#[test]
fn a_source_the_host_refused_or_gave_no_rows_for_is_refused() {
    let sources = Sources {
        rows: Vec::new(),
        refused: vec![SourceRefused {
            given: "d:1".to_owned(),
            message: "no dataset d:1".to_owned(),
            options: vec!["d:scores".to_owned()],
            field: None,
            code: ErrorCode::Refusal(Refusal::NotFound),
            details: Map::new(),
        }],
    };
    let error = refused(json!({"at": "end", "from": "d:1"}), &sources);
    assert_eq!(error["code"], "not_found");
    assert!(error["message"]
        .as_str()
        .unwrap()
        .contains("is a drawing's id (none here), not a dataset"));
    let error = refused(json!({"at": "end", "from": "d:other"}), &with_scores());
    assert_eq!(error["message"], "no dataset d:other");
}

#[test]
fn too_many_columns_or_cells_is_a_limit_never_cut() {
    let mut wide = scores();
    wide.columns = (0..64).map(|k| format!("c{k}")).collect();
    wide.rows = vec![vec![Cell::Int("1".to_owned()); 64]];
    let sources = Sources {
        rows: vec![wide],
        refused: Vec::new(),
    };
    let error = refused(json!({"at": "end", "from": "d:scores"}), &sources);
    assert_eq!(
        (error["code"].clone(), error["field"].clone()),
        (json!("limit"), json!("from_columns"))
    );
}

/// A format that writes a run of addresses as one range.
struct Joined;

impl ooxml_tools::sources::SourceMerge for Joined {
    fn merge(&self, _rows: &SourceRows, sources: Vec<String>) -> Vec<String> {
        vec![format!("{}:{}", sources[0], sources[sources.len() - 1])]
    }
}

#[test]
fn each_columns_sources_are_written_as_their_format_merges_them() {
    let mut rows = scores();
    rows.sources = Some(vec![
        vec![
            vec!["G!A2".to_owned()],
            vec!["G!B2".to_owned()],
            vec!["G!C2".to_owned()],
        ],
        vec![
            vec!["G!A3".to_owned()],
            vec!["G!B3".to_owned()],
            vec!["G!C3".to_owned()],
        ],
    ]);
    let sources = Sources {
        rows: vec![rows],
        refused: Vec::new(),
    };
    let editor = opened("ids-and-markup.docx");
    let call_editor = CallEditor::new(&editor);
    let caller = Caller::named("last");
    let first = editor.store().snapshot().doc().clone();
    let mut editing = Editing::new(&call_editor, &caller, &first, "d1", &Never, "2026-12-01T10:00:00Z");
    editing.others = crate::Others::default()
        .with_sources(&sources)
        .with_merge(Some(&Joined));
    let given: WordInsertMarkdown = args(json!({"at": "end", "from": "d:scores"}));
    let reply = Value::Object(word_insert_markdown(&given, &editing).to_json());
    assert_eq!(
        reply["data"]["from"]["columns"][0]["sources"],
        json!(["G!A2:G!A3"]),
        "{reply}"
    );
}

#[test]
fn a_drawings_id_the_host_never_resolved_is_named_a_drawing() {
    let none = Sources {
        rows: Vec::new(),
        refused: Vec::new(),
    };
    let error = refused(json!({"at": "end", "from": "d:999"}), &none);
    assert_eq!(
        error["message"],
        "no dataset d:999; d:999 is a drawing's id (none here), not a dataset: a source is a dataset d:<id>, its id \
         starting with a letter, or a table t:<name>"
    );
    assert_eq!(error["field"], "from");
}
