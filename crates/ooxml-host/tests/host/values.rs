//! Steps 6 to 8 of a call (ooxml-edit's `test_tools_sources`, `test_tools_datasets` and
//! `test_tools_textfacts`, their generic parts, on the toy format): a declared source's
//! dataset checked, its rows handed to the format; one value of it handed as a value
//! written; a reference in a declared text replaced by its value; an unknown dataset refused
//! by the host with the ones there are.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::toy::{call, session};
use ooxml_session::datasets::DatasetEntry;
use ooxml_tools::datasets::Dataset;
use ooxml_tools::sources::Cell;
use serde_json::json;
use std::sync::Arc;

fn with_sales() -> ooxml_host::HostSession {
    let s = session();
    let row = |region: &str, units: i64| vec![Cell::Text(region.into()), Cell::Int(units.to_string())];
    let sales = Dataset::new(
        vec!["region".into(), "units".into()],
        vec![row("North", 3), row("South", 5)],
    )
    .unwrap()
    .with_keys(1)
    .unwrap();
    s.keep_datasets(vec![DatasetEntry::new("sales", Arc::new(sales), None)])
        .unwrap();
    s
}

#[test]
fn a_declared_sources_rows_are_handed_to_the_format() {
    let s = with_sales();
    let reply = call(&s, "toy_fill", json!({"doc": "d1", "from": "d:sales"}));
    assert_eq!(
        reply["data"]["rows"],
        json!([{"given": "d:sales", "address": "d:sales", "rows": 2}]),
        "{reply}"
    );
    assert_eq!(reply["data"]["written"], json!([]));
    let run = call(&s, "toy_fill", json!({"doc": "d1", "from": "d:sales/#2:#2"}));
    assert_eq!(run["data"]["rows"][0]["rows"], 1, "{run}");
}

#[test]
fn a_source_naming_one_value_is_handed_as_a_value_written_and_where_it_is() {
    let s = with_sales();
    let reply = call(&s, "toy_fill", json!({"doc": "d1", "from": "d:sales/South/units"}));
    assert_eq!(
        reply["data"]["written"],
        json!([{"field": "from", "text": "5", "start": 0, "end": 1}]),
        "{reply}"
    );
    assert_eq!(
        reply["data"]["one"],
        json!([{"field": "from", "shown": "d:sales/South/units", "row": 1, "column": 1}])
    );
    let missing = call(&s, "toy_fill", json!({"doc": "d1", "from": "d:sales/East/units"}));
    assert_eq!(missing["data"]["refused"][0]["field"], "from", "{missing}");
    assert_eq!(missing["data"]["written"], json!([]));
}

#[test]
fn a_reference_in_a_declared_text_is_written_with_its_value() {
    let s = with_sales();
    let reply = call(
        &s,
        "toy_fill",
        json!({"doc": "d1", "text": "North sold {{d:sales/North/units}} units"}),
    );
    assert_eq!(reply["data"]["text"], "North sold 3 units", "{reply}");
    assert_eq!(
        reply["data"]["written"],
        json!([{"field": "text", "text": "3", "start": 11, "end": 12}])
    );
}

#[test]
fn an_unknown_dataset_is_refused_by_the_host_with_the_ones_there_are() {
    let s = with_sales();
    let reply = call(&s, "toy_fill", json!({"doc": "d1", "from": "d:sale"}));
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
    assert_eq!(reply["error"]["field"], "from");
    let text = call(&s, "toy_fill", json!({"doc": "d1", "text": "{{d:nope/North/units}}"}));
    assert_eq!(text["ok"], false, "{text}");
}

#[test]
fn describe_lists_the_sessions_datasets_never_their_values() {
    let s = with_sales();
    let described = call(&s, "describe", json!({"doc": "d1"}));
    let listed = described["data"]["datasets"].as_array().unwrap();
    assert_eq!(listed.len(), 1, "{described}");
    assert!(!listed[0].to_string().contains("North"), "{described}");
    let none = call(&session(), "describe", json!({"doc": "d1"}));
    assert!(none["data"].get("datasets").is_none(), "{none}");
}

#[test]
fn a_dataset_the_application_kept_reads_back_with_its_serial_and_goes_stale_with_its_document() {
    use ooxml_session::datasets::DocMeta;
    let s = session();
    let made =
        |units: i64| Arc::new(Dataset::new(vec!["units".into()], vec![vec![Cell::Int(units.to_string())]]).unwrap());
    let meta = DocMeta {
        doc: "d1".into(),
        kind: ooxml_session::DocKind::Pptx,
        name: "deck.pptx".into(),
    };
    let serials = s
        .keep_datasets(vec![DatasetEntry::new("units", made(3), Some(&meta))])
        .unwrap();
    let kept = s.kept_dataset("units").unwrap();
    assert_eq!(serials, vec![kept.serial]);
    assert!(!kept.stale && !kept.closed);
    assert_eq!(kept.entry.version(), Some(0), "of the document's head when kept");
    let reply = call(&s, "toy_set", json!({"doc": "d1", "target": "a", "text": "changed"}));
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert!(s.kept_dataset("units").unwrap().stale, "its document changed since");
    s.keep_datasets(vec![DatasetEntry::new("units", made(4), None)])
        .unwrap();
    let again = s.kept_dataset("units").unwrap();
    assert_ne!(again.serial, kept.serial, "kept again: another serial");
    assert!(!again.stale);
    s.drop_dataset("d:units").unwrap();
    assert!(s.kept_dataset("units").is_none());
    assert_eq!(s.drop_dataset("d:units").unwrap_err().code().as_str(), "not_found");
}

#[test]
fn a_dataset_kept_with_its_documents_handle_alone_takes_the_document_from_the_host() {
    // round 61 #15: the application names the document the host holds by its handle, with no
    // kind, name or version; a handle that names no open document is closed
    let s = session();
    let entry = |id: &str, doc: &str| {
        DatasetEntry::from_json(&json!({
            "id": id,
            "dataset": {"columns": ["code"], "rows": [["G1"]]},
            "source": {"id": id, "doc": doc},
        }))
        .unwrap()
    };
    s.keep_datasets(vec![entry("codes", "d1"), entry("gone", "d9")])
        .unwrap();
    let kept = s.kept_dataset("codes").unwrap();
    assert!(!kept.stale && !kept.closed);
    assert_eq!(kept.entry.version(), Some(0), "of the document's head when kept");
    assert_eq!(kept.entry.source.kind, Some(ooxml_session::DocKind::Pptx));
    assert_eq!(kept.entry.source.name.as_deref(), Some("deck.pptx"));
    let gone = s.kept_dataset("gone").unwrap();
    assert!(gone.closed && !gone.stale, "no open document d9");
    assert_eq!(gone.entry.source.name, None);
    let reply = call(&s, "toy_set", json!({"doc": "d1", "target": "a", "text": "changed"}));
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert!(s.kept_dataset("codes").unwrap().stale, "its document changed since");
}

#[test]
fn the_applications_images_and_outputs_are_the_sessions() {
    let s = session();
    assert_eq!(s.images_remaining(), Some(40));
    s.images(39, true).unwrap();
    assert_eq!(s.images(2, false).unwrap_err().code().as_str(), "limit");
    s.release_images(9);
    assert_eq!(s.images_remaining(), Some(10));
    s.add_output(ooxml_session::outputs::Output {
        name: "notes.txt".into(),
        format: "txt".into(),
        data: Arc::from(&b"hello"[..]),
        doc: None,
        validate: None,
        state: None,
    });
    let taken = s.take_outputs();
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].name, "notes.txt");
    assert!(s.take_outputs().is_empty());
}

mod waiting_workbook {
    //! A source its format does not serve yet refuses the call that names it not supported
    //! -- its rows, a reference to one of its values, a check of numbers that would read its
    //! tables -- never answered without it.

    use crate::toy::{call, session_with_a_waiting_workbook};
    use serde_json::json;

    fn refused_waiting(reply: &serde_json::Value) {
        assert_eq!(reply["ok"], json!(false), "{reply}");
        let form = reply["error"]["details"]["not_supported"].as_str().unwrap_or_default();
        assert!(form.ends_with(" from a workbook"), "{reply}");
    }

    #[test]
    fn a_source_in_the_workbook_refuses_the_call_not_supported() {
        let s = session_with_a_waiting_workbook();
        refused_waiting(&call(&s, "toy_fill", json!({"doc": "d1", "from": "t:Sales"})));
        refused_waiting(&call(
            &s,
            "toy_fill",
            json!({"doc": "d1", "from": "d2/t:Sales/North/Units"}),
        ));
    }

    #[test]
    fn a_reference_to_one_of_its_values_refuses_the_call_not_supported() {
        let s = session_with_a_waiting_workbook();
        refused_waiting(&call(
            &s,
            "toy_fill",
            json!({"doc": "d1", "text": "{{t:Sales/North/Units}}"}),
        ));
    }

    #[test]
    fn a_check_of_numbers_that_would_read_its_tables_is_refused_not_supported() {
        let s = session_with_a_waiting_workbook();
        refused_waiting(&call(&s, "check", json!({"doc": "d1", "include": ["numbers"]})));
    }
}
