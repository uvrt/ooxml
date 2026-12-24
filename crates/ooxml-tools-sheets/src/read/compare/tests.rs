// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::xlsx_compare;
use crate::args::XlsxCompare;
use crate::call::{BookCall, Noted, OtherBook, OtherDoc};
use ooxml_base::Cancel;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::source::{Regions, SourceCache};
use ooxml_sheets::{NewBook, NewCell, NewValue, Workbook};
use ooxml_tools::{Done, Limits, ToolArgs, ToolError};
use serde_json::{json, Map, Value};
use std::sync::Arc;

struct Never;

impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// A made-up stock list (SKU, Name, Price) of `rows`.
fn book(rows: &[(&str, &str, f64)]) -> Arc<Workbook> {
    let cell = |column: u32, value: NewValue| NewCell {
        column,
        value,
        style: 0,
    };
    let text = |t: &str| NewValue::Text(t.to_owned());
    let mut cells = vec![(
        1,
        vec![cell(1, text("SKU")), cell(2, text("Name")), cell(3, text("Price"))],
    )];
    for (n, (sku, name, price)) in rows.iter().enumerate() {
        let row = u32::try_from(n).unwrap() + 2;
        cells.push((
            row,
            vec![
                cell(1, text(sku)),
                cell(2, text(name)),
                cell(3, NewValue::Number(*price)),
            ],
        ));
    }
    let book = NewBook {
        sheet: "Stock".into(),
        rows: cells,
        dimension: format!("A1:C{}", rows.len() + 1),
        formats: Vec::new(),
    };
    Arc::new(Workbook::open(Arc::from(book.write().unwrap()), &ooxml_base::Limits::default()).unwrap())
}

fn older() -> Arc<Workbook> {
    book(&[
        ("SKU-1", "Bolt", 0.25),
        ("SKU-2", "Nut", 0.1),
        ("SKU-3", "Washer", 0.09),
        ("SKU-3", "Pin", 1.0),
    ])
}

fn newer() -> Arc<Workbook> {
    book(&[
        ("SKU-1", "Bolt", 0.3),
        ("SKU-2", "Nut", 0.05),
        ("SKU-4", "Clamp", 6.5),
        ("SKU-3", "Pin", 1.0),
    ])
}

fn compare(a: &Arc<Workbook>, b: Option<&Arc<Workbook>>, arguments: Value, limits: &Limits) -> Result<Done, ToolError> {
    let (args, _) = XlsxCompare::accept(arguments.clone(), Some("xlsx")).unwrap();
    with_call(a, b, arguments, limits, |call| xlsx_compare(&args, call, &Never))
}

/// `then` handed the call on `a` (`d1`) with `b` (`d2`, a docx without it) as its other.
fn with_call<T>(
    a: &Arc<Workbook>,
    b: Option<&Arc<Workbook>>,
    arguments: Value,
    limits: &Limits,
    then: impl FnOnce(&BookCall<'_>) -> T,
) -> T {
    let (regions_a, sources_a) = (Regions::of(a).unwrap(), SourceCache::default());
    let settings = ReadSettings::default();
    let (noted, versions) = (Noted::default(), ooxml_sheets::calculated::Versions::default());
    let b_parts = b.map(|b| (Regions::of(b).unwrap(), SourceCache::default()));
    let others: Vec<OtherDoc<'_>> = vec![OtherDoc {
        doc: "d2",
        kind: if b.is_some() { "xlsx" } else { "docx" },
        book: b.zip(b_parts.as_ref()).map(|(book, (regions, sources))| OtherBook {
            book,
            regions,
            sources,
            versions: &versions,
            noted: &noted,
            version: 0,
            name: "b.xlsx",
        }),
    }];
    let arguments: Map<String, Value> = arguments.as_object().cloned().unwrap();
    let call = BookCall {
        book: a,
        regions: &regions_a,
        sources: &sources_a,
        versions: &ooxml_sheets::calculated::Versions::default(),
        cancel: &ooxml_base::NeverCancel,
        settings: &settings,
        seen: &ooxml_sheets::calculated::Seen::default(),
        limits,
        noted: &noted,
        doc: "d1",
        version: 0,
        name: "a.xlsx",
        policies: &[],
        tool: "xlsx_compare",
        arguments: &arguments,
        datasets: None,
        others: &others,
        editor: None,
        opened: None,
        office: ooxml_fonts::testing::repo_office(),
    };
    then(&call)
}

fn args(extra: Value) -> Value {
    let mut out = json!({"a": "d1", "b": "d2", "tables": ["t:Stock!A1"], "key": "SKU"});
    out.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap());
    out
}

#[test]
fn rows_are_paired_by_key_a_shared_key_never_and_cells_compared_by_type_then_value() {
    let done = compare(&older(), Some(&newer()), args(json!({})), &Limits::DEFAULT).unwrap();
    let data = done.data.unwrap().into_value();
    assert_eq!(
        data["totals"],
        json!({"duplicate_key": 1, "rows_added": 1, "cells_changed": 2})
    );
    let table = &data["tables"][0];
    assert_eq!(
        (table["key"].clone(), table["label"].clone()),
        (json!("SKU"), json!("Name"))
    );
    assert_eq!(
        (table["paired"].clone(), table["unchanged"].clone()),
        (json!(2), json!(0))
    );
    // the summary by column: exact moves on the decimals Python shows, the largest by key
    assert_eq!(
        table["columns"]["Price"],
        json!({"changed": 2, "up": 1, "down": 1, "max_up": "t:Stock!A1/SKU-1/Price +0.05",
               "max_down": "t:Stock!A1/SKU-2/Price -0.05"})
    );
    assert_eq!(table["added"], json!(["t:Stock!A1/SKU-4"]));
    let differences = data["differences"].as_array().unwrap();
    assert_eq!(
        differences[0],
        json!({"table": "t:Stock!A1", "duplicate_key": "SKU-3", "a": ["t:Stock!A1/#3", "t:Stock!A1/#4"],
               "b": ["t:Stock!A1/#4"]})
    );
    assert_eq!(differences[1]["row"], json!("added"));
    assert_eq!(differences[1]["label"], json!("Clamp"));
    assert_eq!(
        differences[2],
        json!({"cell": "changed", "at": "t:Stock!A1/SKU-1/Price", "label": "Bolt",
               "a": {"a": "Stock!C2", "v": 0.25, "t": "number"}, "b": {"a": "Stock!C2", "v": 0.3, "t": "number"}})
    );
    // rule 7 of the design: no key or value in the summary
    assert_eq!(
        done.summary,
        "d1 and d2: 1 tables compared; 1 duplicate key, 1 rows added, 2 cells changed; differences 1-4 of 4"
    );
}

#[test]
fn a_comparison_is_paged_within_the_hosts_list_items_with_a_cursor_of_its_own() {
    // tool design rule 4: nothing cut silently, the next page by cursor
    let limits = Limits {
        list_items: 3,
        ..Limits::DEFAULT
    };
    let first = compare(&older(), Some(&newer()), args(json!({})), &limits).unwrap();
    assert_eq!(
        first.data.as_ref().unwrap().to_value()["cut"],
        json!({"differences": 1})
    );
    let cursor = first.next_cursor.unwrap();
    let next = compare(&older(), Some(&newer()), args(json!({"cursor": cursor})), &limits).unwrap();
    let data = next.data.unwrap().into_value();
    assert_eq!(data["differences"].as_array().unwrap().len(), 1);
    assert!(
        data["tables"][0].get("columns").is_none(),
        "the summary is the first page's"
    );
    assert!(next.next_cursor.is_none());
    // a cursor of another comparison is refused, its way out the first page (rule 2)
    let other = args(json!({"cursor": cursor, "columns": ["Price"]}));
    let refused = compare(&older(), Some(&newer()), other, &limits).unwrap_err();
    assert_eq!(refused.field(), Some("cursor"));
    assert!(refused.way_out().and_then(|w| w.try_call()).is_some());
}

#[test]
fn a_refusal_names_the_way_out() {
    let (a, b) = (older(), newer());
    let refused = compare(&a, Some(&b), args(json!({"key": "Nope"})), &Limits::DEFAULT).unwrap_err();
    assert_eq!(refused.code().as_str(), "not_found");
    assert_eq!(refused.message(), "no column 'Nope' in t:Stock!A1 or t:Stock!A1");
    assert!(!refused.way_out().unwrap().valid_options().is_empty());
    let refused = compare(
        &a,
        Some(&b),
        args(json!({"tables": ["t:Stock!A1[SKU]"]})),
        &Limits::DEFAULT,
    )
    .unwrap_err();
    assert_eq!(refused.field(), Some("tables"));
    let refused = compare(&a, Some(&b), args(json!({"formula_text": true})), &Limits::DEFAULT).unwrap_err();
    assert_eq!(refused.field(), Some("formula_text"));
    let refused = compare(&a, None, args(json!({})), &Limits::DEFAULT).unwrap_err();
    assert_eq!(
        refused.message(),
        "xlsx_compare compares two workbooks; d2 is a docx document"
    );
    assert_eq!(refused.way_out().unwrap().valid_options(), &[json!("open_document")]);
}

#[test]
fn cells_are_compared_by_address() {
    let (a, b) = (older(), newer());
    let found = with_call(&a, Some(&b), json!({}), &Limits::DEFAULT, |call| {
        super::cells::compare_cells(call, &call.named("d2").unwrap(), false, 0).unwrap()
    });
    assert_eq!(found.sheets, vec!["Stock".to_owned()]);
    assert!(found.structure.is_empty());
    assert_eq!(
        Value::Object(found.json()),
        json!({"sheets": 1, "counts": {"value_changed": 5},
               "cells": {"value_changed": {"Stock": ["C2:C3", "A4:C4"]}}})
    );
}

#[test]
fn a_workbook_compared_with_itself_has_no_differences() {
    let a = older();
    let done = compare(
        &a,
        None,
        args(json!({"b": "d1", "tables": ["t:Stock!A1"]})),
        &Limits::DEFAULT,
    );
    // the session hands the call's own workbook once: `b` naming it reads it
    let done = done.unwrap();
    assert_eq!(
        done.summary,
        "d1 and d1: 1 tables compared; 1 duplicate key; differences 1-1 of 1"
    );
}

#[test]
fn the_tool_compares_cells_and_names_tables_only_when_asked() {
    let (a, b) = (older(), newer());
    let done = compare(
        &a,
        Some(&b),
        json!({"a": "d1", "b": "d2", "cells": true}),
        &Limits::DEFAULT,
    )
    .unwrap();
    assert_eq!(done.data.unwrap().into_value()["tables"], json!([]));
    assert_eq!(
        done.summary,
        "d1 and d2: 0 tables compared, cells of 1 sheets; 5 value changed"
    );
}
