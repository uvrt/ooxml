//! A dataset read and queried with no workbook (`Format::without_document`), as 0.1 answered:
//! its values with their `d:` addresses, a row by key, a query's filter; one naming no
//! dataset refused, `doc` named; another tool left to the host. Every name and figure is made up.

use ooxml_fonts::testing::repo_office_tables;
use ooxml_session::{CallContext, Format};
use ooxml_session_sheets::SheetsFormat;
use ooxml_tools::datasets::{Dataset, DatasetAccess, Definition, NamedDataset};
use ooxml_tools::sources::Cell;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Value};
use std::sync::Arc;

/// One dataset, `d:by_region`, kept by no document.
struct Kept(Arc<Dataset>);

impl DatasetAccess for Kept {
    fn dataset(&self, address: &str, field: Option<&str>) -> Result<NamedDataset, ToolError> {
        let id = address.trim_start_matches("d:").split('/').next().unwrap_or_default();
        if id != "by_region" {
            let error = ToolError::refusal(
                Refusal::NotFound,
                format!("no dataset d:{id}"),
                WayOut::one(json!("d:by_region")),
            );
            return Err(match field {
                Some(field) => error.at(field),
                None => error,
            });
        }
        Ok(NamedDataset {
            id: id.to_owned(),
            dataset: Arc::clone(&self.0),
            doc: None,
            version: None,
            origin: Some("t:Sales".into()),
            defined_at: Some("2026-01-05T09:00:00Z".into()),
            closed: false,
            stale: false,
        })
    }

    fn define(&self, made: Definition, _: &str) -> Result<String, ToolError> {
        Ok(format!("d:{}", made.id))
    }
}

fn context() -> CallContext {
    let dataset = Dataset::new(
        vec!["Region".into(), "total".into()],
        vec![
            vec![Cell::Text("North".into()), Cell::Float(3.5)],
            vec![Cell::Text("South".into()), Cell::Float(1.25)],
        ],
    )
    .unwrap()
    .with_keys(1)
    .unwrap();
    CallContext {
        datasets: Some(Arc::new(Kept(Arc::new(dataset)))),
        ..CallContext::default()
    }
}

fn answer(tool: &str, arguments: Value) -> Option<Value> {
    let Value::Object(arguments) = arguments else {
        panic!("arguments are an object")
    };
    SheetsFormat::new(repo_office_tables())
        .without_document(tool, &arguments, &context())
        .map(|reply| Value::Object(reply.to_json()))
}

#[test]
fn a_dataset_is_read_with_no_workbook_its_values_addressed() {
    let reply = answer("xlsx_read", json!({"target": "d:by_region"})).unwrap();
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert_eq!(reply["summary"], json!("d:by_region: rows 1-2 of 2"));
    assert_eq!(
        reply["data"]["dataset"],
        json!({"id": "d:by_region", "doc": null, "stale": false})
    );
    assert_eq!(reply["data"]["columns"], json!(["Region", "total"]));
    assert_eq!(
        reply["data"]["rows"][1][1],
        json!({"a": "d:by_region/#2/total", "v": 1.25, "t": "number"})
    );
    let by_key = answer("xlsx_read", json!({"target": "d:by_region/South/total"})).unwrap();
    assert_eq!(by_key["data"]["target"], json!("d:by_region/#2/total"), "{by_key}");
}

#[test]
fn a_dataset_is_queried_with_no_workbook() {
    let reply = answer(
        "xlsx_query",
        json!({"table": "d:by_region", "where": [{"column": "total", "op": "gte", "value": "2"}]}),
    )
    .unwrap();
    assert_eq!(
        reply["summary"],
        json!("d:by_region: matching rows 1-1 of 1 (of 2)"),
        "{reply}"
    );
    assert_eq!(reply["data"]["rows"][0][0]["v"], json!("North"));
    let part = answer("xlsx_query", json!({"table": "d:by_region/#1"})).unwrap();
    assert_eq!(part["error"]["code"], json!("invalid_arguments"), "{part}");
}

#[test]
fn a_dataset_s_top_rows_by_a_column_are_derived_with_no_workbook() {
    let derive = |more: Value| {
        let mut all = json!({"from": "d:by_region", "id": "worst"});
        all.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
        answer("xlsx_derive", all).unwrap()
    };
    let by = |column: &str| json!([{"column": column}]);
    let reply = derive(json!({"sort": by("total"), "top": 1}));
    assert_eq!(reply["data"]["rows"].as_array().unwrap().len(), 1, "{reply}");
    assert_eq!(reply["data"]["rows"][0][0]["v"], json!("South"), "{reply}");
    let alone = derive(json!({"sort": by("total")}));
    assert_eq!(alone["data"]["rows"].as_array().unwrap().len(), 2, "{alone}");
    let unknown = derive(json!({"sort": by("count")}));
    let error = &unknown["error"];
    assert_eq!(error["valid_options"], json!(["Region", "total"]), "{unknown}");
    assert!(
        error["message"].as_str().unwrap().contains("measures [{fn: count}]"),
        "{unknown}"
    );
    // nothing that asks for rows: the count, as before
    let count = derive(json!({}));
    assert_eq!(count["data"]["rows"][0][0]["v"], json!(2), "{count}");
}

#[test]
fn an_unknown_dataset_is_not_found_and_another_tool_left_to_the_host() {
    let unknown = answer("xlsx_read", json!({"target": "d:by_month"})).unwrap();
    assert_eq!(unknown["error"]["message"], json!("no dataset d:by_month"), "{unknown}");
    assert_eq!(answer("xlsx_trace", json!({"rows": ["d:by_region"]})), None);
}

#[test]
fn a_read_query_or_derive_naming_no_dataset_needs_doc_as_0_1_said() {
    // (xlsx-agent 0.1's workbook_of: invalid_arguments at doc; the way out, the call with doc)
    for (tool, arguments) in [
        ("xlsx_read", json!({"target": "Sheet1!A1:B2"})),
        ("xlsx_read", json!({})),
        ("xlsx_query", json!({"table": "t:Sales"})),
        ("xlsx_derive", json!({"from": "t:Sales", "id": "by_region"})),
    ] {
        let reply = answer(tool, arguments.clone()).unwrap();
        let error = &reply["error"];
        assert_eq!(error["code"], json!("invalid_arguments"), "{tool}: {reply}");
        assert_eq!(error["field"], json!("doc"), "{tool}: {reply}");
        assert_eq!(
            error["message"],
            json!("doc names the workbook (only a dataset, d:, needs none)"),
            "{tool}: {reply}"
        );
        let mut with_doc = arguments.as_object().unwrap().clone();
        with_doc.insert("doc".into(), json!("<doc>"));
        assert_eq!(
            error["try_call"],
            json!({"tool": tool, "arguments": with_doc, "fill": ["doc"]}),
            "{tool}: {reply}"
        );
    }
}
