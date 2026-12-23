//! `xlsx_derive` with `coerce: ["number_as_text"]` over a dataset (round 74): the same answer
//! as over the table it was made from, in a comma locale too, for measures, groups, joins and
//! fills; ids and long digit strings as tables take them; and, for a dataset that does not
//! know its workbook's number format (an application's, or one saved and loaded), nothing
//! read that another locale reads otherwise.

use crate::common::{call_as, session_of};
use crate::made::ORDERS;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_session::{CallContext, DocKind, Format, Session, SessionConfig};
use ooxml_session_sheets::SheetsFormat;
use ooxml_sheets::cells::ReadSettings;
use ooxml_tools::datasets::{Dataset, DatasetAccess, Definition, NamedDataset};
use ooxml_tools::sources::Cell;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// The datasets of a session, by id.
#[derive(Default)]
struct Kept(Mutex<BTreeMap<String, Arc<Dataset>>>);

impl DatasetAccess for Kept {
    fn dataset(&self, address: &str, _: Option<&str>) -> Result<NamedDataset, ToolError> {
        let id = address.trim_start_matches("d:").to_owned();
        let Some(dataset) = self.0.lock().unwrap().get(&id).cloned() else {
            let way_out = WayOut::one(json!("describe"));
            return Err(ToolError::refusal(Refusal::NotFound, "no such dataset", way_out));
        };
        Ok(NamedDataset {
            id,
            dataset,
            doc: None,
            version: None,
            origin: None,
            defined_at: None,
            closed: false,
            stale: false,
        })
    }

    fn define(&self, made: Definition, _: &str) -> Result<String, ToolError> {
        self.0.lock().unwrap().insert(made.id.clone(), made.dataset);
        Ok(made.id)
    }
}

/// A session with the made-up table Levels (Control, Level, Blank), its levels text.
struct Book {
    session: Session,
    doc: String,
    kept: Arc<Kept>,
}

impl Book {
    fn new(settings: ReadSettings, levels: &[&str]) -> Book {
        let made = session_of(SheetsFormat::new(repo_office_tables()));
        let config = SessionConfig {
            locale: Some(settings.locale),
            ..SessionConfig::default()
        };
        let session = Session::new(config, made.context().clone(), made.formats().to_vec());
        let doc = session.open(Arc::from(ORDERS), DocKind::Xlsx, "levels.xlsx").unwrap();
        let book = Book {
            session,
            doc: doc.to_string(),
            kept: Arc::default(),
        };
        let rows: Vec<Value> = levels
            .iter()
            .enumerate()
            .map(|(i, l)| json!([{"text": format!("C{:02}", i + 1)}, {"text": l}, {"text": ""}]))
            .collect();
        let written = book.call(
            "xlsx_write_table",
            json!({"at": "Orders!H1", "headers": ["Control", "Level", "Blank"], "rows": rows,
                   "table": true, "name": "Levels"}),
        );
        assert_eq!(written["ok"], json!(true), "{written}");
        book
    }

    fn call(&self, tool: &str, mut arguments: Value) -> Value {
        arguments["doc"] = json!(self.doc);
        self.alone(tool, arguments)
    }

    /// `tool` called naming no workbook but the one `arguments` names, if any.
    fn alone(&self, tool: &str, arguments: Value) -> Value {
        let context = CallContext {
            datasets: Some(Arc::clone(&self.kept) as Arc<dyn DatasetAccess>),
            ..CallContext::default()
        };
        if arguments.get("doc").is_none() {
            let format = SheetsFormat::new(repo_office_tables());
            let given = arguments.as_object().unwrap();
            return Value::Object(format.without_document(tool, given, &context).unwrap().to_json());
        }
        call_as(&self.session, tool, arguments, &context)
    }

    /// `d:<id>` of `from`'s rows by control and level.
    fn derive_levels(&self, id: &str) {
        let made = self.call(
            "xlsx_derive",
            json!({"from": "t:Levels", "id": id, "group_by": ["Control", "Level", "Blank"]}),
        );
        assert_eq!(made["ok"], json!(true), "{made}");
    }

    /// The rows of the dataset `id` last made.
    fn rows(&self, id: &str) -> Vec<Vec<Cell>> {
        self.kept.0.lock().unwrap()[id].rows().to_vec()
    }

    /// The one value of `measure` of the levels in `from`.
    fn mean(&self, from: &str) -> Cell {
        let done = self.alone("xlsx_derive", mean(from, &self.doc));
        assert_eq!(done["ok"], json!(true), "{from}: {done}");
        self.rows("mean")[0][0].clone()
    }

    fn keep(&self, id: &str, dataset: Dataset) {
        self.kept.0.lock().unwrap().insert(id.to_owned(), Arc::new(dataset));
    }

    /// The dataset `id` saved and loaded: as JSON and back.
    fn reload(&self, id: &str) {
        let held = Value::Object(self.kept.0.lock().unwrap()[id].to_json());
        self.keep(id, Dataset::from_json(&held).unwrap());
    }
}

fn mean(from: &str, doc: &str) -> Value {
    let mut call = json!({"from": from, "id": "mean", "coerce": ["number_as_text"],
                          "measures": [{"fn": "mean", "column": "Level"}]});
    if from.starts_with("t:") {
        call["doc"] = json!(doc);
    }
    call
}

fn english() -> ReadSettings {
    ReadSettings::default()
}

/// A decimal comma.
fn dutch() -> ReadSettings {
    let mut settings = english();
    settings.locale.decimal_separator = ',';
    settings.locale.thousands_separator = '.';
    settings
}

/// An application's dataset of `levels`, its column labelled as `label`.
fn given(levels: &[&str], label: Option<&str>) -> Dataset {
    let rows = levels
        .iter()
        .enumerate()
        .map(|(i, l)| {
            vec![
                Cell::Text(format!("C{:02}", i + 1)),
                Cell::Text((*l).to_owned()),
                Cell::Blank,
            ]
        })
        .collect();
    Dataset::new(vec!["Control".into(), "Level".into(), "Blank".into()], rows)
        .unwrap()
        .with_types(vec![None, label.map(str::to_owned), None])
        .unwrap()
}

fn message(done: &Value) -> &str {
    assert_eq!(done["ok"], json!(false), "{done}");
    done["error"]["message"].as_str().unwrap()
}

#[test]
fn a_dataset_and_the_table_it_was_made_from_give_one_mean_in_either_locale() {
    let ids = ["007", "12345678901234567890", "2"];
    for (settings, levels) in [
        (english(), ["1", "2", "3"]),
        (english(), ["1,234", "1.5", "50%"]),
        (dutch(), ["1,5", "1.234", "2"]),
        (dutch(), ["1.234,5", "2,25", "1.5"]),
        (english(), ids),
    ] {
        let book = Book::new(settings, &levels);
        book.derive_levels("levels");
        let of_table = book.mean("t:Levels");
        assert_eq!(book.mean("d:levels"), of_table, "{levels:?}");
        // a derive of a derive, its rows filtered and staged, knows the same settings
        let made = book.alone(
            "xlsx_derive",
            json!({"from": "d:levels", "id": "again",
                   "where": [{"column": "Control", "op": "not_blank"}]}),
        );
        assert_eq!(made["ok"], json!(true), "{made}");
        assert_eq!(book.mean("d:again"), of_table, "{levels:?}");
    }
    // no number in either: an id with a dash
    let book = Book::new(english(), &["2024-01", "2024-02", "x"]);
    book.derive_levels("levels");
    for from in ["t:Levels", "d:levels"] {
        let refused = book.alone("xlsx_derive", mean(from, &book.doc));
        assert!(message(&refused).contains("did not apply"), "{refused}");
    }
}

#[test]
fn without_coerce_the_refusal_names_it_and_a_group_reads_the_numbers() {
    let book = Book::new(english(), &["1", "2", "2"]);
    book.derive_levels("levels");
    for from in ["t:Levels", "d:levels"] {
        let mut call = mean(from, &book.doc);
        call.as_object_mut().unwrap().remove("coerce");
        let refused = book.alone("xlsx_derive", call);
        let said = message(&refused);
        assert!(said.contains("3 of its values are numbers stored as text"), "{said}");
        assert!(
            said.contains("coerce [\"number_as_text\"] reads them as numbers"),
            "{said}"
        );
        let mut call = mean(from, &book.doc);
        call["group_by"] = json!(["Level"]);
        call["measures"] = json!([{"fn": "count"}]);
        let grouped = book.alone("xlsx_derive", call);
        assert_eq!(grouped["ok"], json!(true), "{grouped}");
        let table = book.rows("mean");
        assert_eq!(table.len(), 2, "{from}: {table:?}");
        assert!(!matches!(table[0][0], Cell::Text(_)), "{from}: {table:?}");
    }
}

#[test]
fn a_join_reads_each_side_as_its_own_and_a_fill_follows_known_settings() {
    let book = Book::new(dutch(), &["1,5", "1.234", "2"]);
    book.derive_levels("levels");
    let of_table = book.mean("t:Levels");
    book.keep("owners", given(&["1", "2", "3"], None));
    for (from, with) in [
        ("t:Orders", "d:levels"),
        ("d:owners", "d:levels"),
        ("d:levels", "d:owners"),
    ] {
        let left = if from == "t:Orders" { "Item" } else { "Control" };
        let mut call = json!({"from": from, "id": "joined", "doc": book.doc,
                              "join": {"from": with, "on": [left, "Control"]}});
        let joined = book.alone("xlsx_derive", call.clone());
        assert_eq!(joined["ok"], json!(true), "{joined}");
        if from == "t:Orders" {
            continue;
        }
        let column = if from == "d:levels" { "Level" } else { "Level (levels)" };
        call["measures"] = json!([{"fn": "mean", "column": column}]);
        call["coerce"] = json!(["number_as_text"]);
        let done = book.alone("xlsx_derive", call);
        assert_eq!(done["ok"], json!(true), "{done}");
        assert_eq!(book.rows("joined")[0][0], of_table, "{from} with {with}");
    }
    let filled = |from: &str| {
        let done = book.alone(
            "xlsx_derive",
            json!({"from": from, "id": "filled", "doc": book.doc,
                   "fill": [{"column": "Blank", "from": "Level", "coerce": "number"}]}),
        );
        assert_eq!(done["ok"], json!(true), "{done}");
        book.rows("filled").iter().map(|r| r[2].clone()).collect::<Vec<_>>()
    };
    assert_eq!(filled("d:levels"), filled("t:Levels"));
}

#[test]
fn a_dataset_that_does_not_know_its_number_format_reads_only_what_every_locale_does() {
    let book = Book::new(english(), &["1,234", "1.234", "2"]);
    for label in [None, Some("text")] {
        book.keep("given", given(&["1", "2", "3"], label));
        assert_eq!(book.mean("d:given"), Cell::Float(2.0), "{label:?}");
    }
    // saved and loaded, a derive's dataset no longer knows its workbook's format
    book.derive_levels("levels");
    let before = book.mean("d:levels");
    book.reload("levels");
    let refused = book.alone("xlsx_derive", mean("d:levels", &book.doc));
    let said = message(&refused);
    assert!(said.contains("no longer knows once it was saved and loaded"), "{said}");
    assert!(
        said.contains("derive the dataset again from the workbook's table"),
        "{said}"
    );
    assert_eq!(
        refused["error"]["details"]["issue"],
        json!("locale_number_text"),
        "{refused}"
    );
    // the way out it names works
    book.derive_levels("levels");
    assert_eq!(book.mean("d:levels"), before);
}

#[test]
fn a_fill_from_an_applications_dataset_answers_as_it_did() {
    let book = Book::new(dutch(), &["1"]);
    book.keep("given", given(&["2.333", "1,234", "3", "1,5"], None));
    let done = book.alone(
        "xlsx_derive",
        json!({"from": "d:given", "id": "filled",
               "fill": [{"column": "Blank", "from": "Level", "coerce": "number"}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    let column: Vec<Cell> = book.rows("filled").iter().map(|r| r[2].clone()).collect();
    assert_eq!(
        column,
        [Cell::Float(2.333), Cell::Float(1234.0), Cell::Float(3.0), Cell::Blank]
    );
}
