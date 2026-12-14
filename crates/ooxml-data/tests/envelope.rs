//! A JSON export of one object whose arrays hold the records (`{"value": [...]}`, as many
//! APIs write them), read member by member: its arrays' items streamed into their tables,
//! its scalars one root row, the same rows a record of an array export would make. Made-up
//! exports only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{ints, text_values, Scratch};
use ooxml_data::{
    CacheDir, DataError, Format, Import, ImportPhase, ImportProgress, ImportWatch, Limits, Origin, Store,
};
use std::sync::Mutex;

fn json() -> Import {
    Import::new(Format::Json)
}

/// A table's name, parent and columns, and every value as text, column by column.
type Shape = (String, Option<String>, Vec<String>, Vec<Vec<Option<String>>>);

/// Each table's [`Shape`].
fn shape(store: &Store) -> Vec<Shape> {
    store
        .tables()
        .map(|t| {
            let names: Vec<String> = t.schema().fields().iter().map(|f| f.name().clone()).collect();
            let values = (0..names.len())
                .map(|k| match t.schema().field(k).data_type() {
                    arrow_schema::DataType::Int64 => ints(t, k).iter().map(|n| n.map(|n| n.to_string())).collect(),
                    _ => text_values(t, k),
                })
                .collect();
            (t.name().to_owned(), t.parent().map(str::to_owned), names, values)
        })
        .collect()
}

/// Made-up orders wrapped in an envelope: a count, the records with their lines, a link.
const WRAPPED: &str = r#"{"count": 3, "value": [
  {"id": 1, "customer": "Ann", "lines": [{"sku": "a-1", "qty": 2}, {"sku": "b-2", "qty": 1}]},
  {"id": 2, "customer": "Bo", "lines": []},
  {"id": 3, "customer": "Cy", "lines": [{"sku": "a-1", "qty": 5}]}
], "next": null}"#;

#[test]
fn an_envelope_one_line_or_pretty_reads_its_records_as_a_child_table() {
    let scratch = Scratch::new("envelope");
    let cache = scratch.cache(Limits::default());
    let pretty = cache.import_reader(WRAPPED.as_bytes(), &json()).unwrap();
    let one_line = WRAPPED.replace('\n', "");
    let flat = cache.import_reader(one_line.as_bytes(), &json()).unwrap();
    assert_eq!(pretty.report.layout, "json-object");
    assert_eq!(flat.report.layout, "json-object");
    assert_eq!(
        pretty.report.tables,
        [
            ("root".to_owned(), 1),
            ("root.value".to_owned(), 3),
            ("root.value.lines".to_owned(), 3)
        ]
    );
    assert_eq!(shape(&pretty.store), shape(&flat.store));
    let root = pretty.store.root();
    let names: Vec<&str> = root.schema().fields().iter().map(|f| f.name().as_str()).collect();
    assert_eq!(names, ["count", "value#items", "next"]);
    assert_eq!(ints(root, 1), [Some(3)]);
    let value = pretty.store.table("root.value").unwrap();
    assert_eq!(
        ints(value, 0),
        [Some(0), Some(0), Some(0)],
        "every record links to the one root row"
    );
    assert_eq!(
        text_values(value, 3),
        [Some("Ann".into()), Some("Bo".into()), Some("Cy".into())]
    );
    let lines = pretty.store.table("root.value.lines").unwrap();
    assert_eq!(ints(lines, 0), [Some(0), Some(0), Some(2)]);
}

#[test]
fn an_envelopes_records_are_the_rows_an_array_of_them_makes() {
    let scratch = Scratch::new("envelope-array");
    let cache = scratch.cache(Limits::default());
    let records =
        r#"[{"id": 1, "tags": ["x"], "at": {"city": "Ghent"}}, {"id": 2, "tags": [], "at": {"city": "Lyon"}}]"#;
    let array = cache.import_reader(records.as_bytes(), &json()).unwrap();
    let wrapped = format!("{{\"data\": {records}}}");
    let wrapped = cache.import_reader(wrapped.as_bytes(), &json()).unwrap();
    // The array's root is the envelope's `root.data`, behind its two key columns.
    let (a, w) = (shape(&array.store), shape(&wrapped.store));
    assert_eq!(a[0].2[..], w[1].2[2..]);
    assert_eq!(a[0].3[..], w[1].3[2..]);
    // Their tags link to the same rows: the root's there, `root.data`'s here.
    assert_eq!((&a[1].2, &a[1].3), (&w[2].2, &w[2].3));
    assert_eq!(w[2].0, "root.data.tags");
}

#[test]
fn records_under_a_nested_member_and_several_arrays_stream_too() {
    let scratch = Scratch::new("envelope-nested");
    let cache = scratch.cache(Limits::default());
    let text = r#"{"d": {"results": [{"n": 1}, {"n": 2}], "__count": "2"}, "warnings": ["slow"], "ok": true}"#;
    let imported = cache.import_reader(text.as_bytes(), &json()).unwrap();
    assert_eq!(
        imported.report.tables,
        [
            ("root".to_owned(), 1),
            ("root.d.results".to_owned(), 2),
            ("root.warnings".to_owned(), 1)
        ]
    );
    let root = imported.store.root();
    let names: Vec<&str> = root.schema().fields().iter().map(|f| f.name().as_str()).collect();
    assert_eq!(names, ["d.results#items", "d.__count", "warnings#items", "ok"]);
}

#[test]
fn one_object_per_line_still_reads_each_line_as_a_record() {
    let scratch = Scratch::new("envelope-ndjson");
    let cache = scratch.cache(Limits::default());
    let text = "{\"id\": 1, \"tags\": [\"a\"]}\n\n{\"id\": 2, \"tags\": [\"b\", \"c\"]}\n{\"id\": 3}\n";
    let imported = cache.import_reader(text.as_bytes(), &json()).unwrap();
    assert_eq!(imported.report.layout, "ndjson");
    assert_eq!(
        imported.report.tables,
        [("root".to_owned(), 3), ("root.tags".to_owned(), 3)]
    );
    let tags = imported.store.table("root.tags").unwrap();
    assert_eq!(ints(tags, 0), [Some(0), Some(1), Some(1)]);
    // A later line's error names its line.
    let err = cache
        .import_reader("{\"id\": 1}\n{\"id\": \n".as_bytes(), &json())
        .unwrap_err();
    assert!(err.to_string().starts_with("line 2, record 2"), "{err}");
    let err = cache
        .import_reader("{\"id\": 1} {\"id\": 2}\n".as_bytes(), &json())
        .unwrap_err();
    assert!(err.to_string().contains("line 1"), "{err}");
}

#[test]
fn an_envelope_bounds_each_record_not_the_whole() {
    let scratch = Scratch::new("envelope-bound");
    let limits = Limits {
        max_columns: 2,
        max_field_bytes: 10,
        max_record_bytes: 1 << 16,
        ..Limits::default()
    };
    // The bound is 64 KiB a record: an envelope of many small records is far past it.
    let cache = CacheDir::new(scratch.0.join("cache"), limits).unwrap();
    let many: Vec<String> = (0..20_000).map(|i| format!("{{\"n\": {i}}}")).collect();
    let many = format!("{{\"value\": [{}]}}", many.join(","));
    assert!(many.len() > 1 << 17);
    let imported = cache.import_reader(many.as_bytes(), &json()).unwrap();
    assert_eq!(imported.report.tables[1], ("root.value".to_owned(), 20_000));
    // One record past it is refused, with where.
    let long = format!("{{\"value\": [{{\"n\": \"{}\"}}]}}", "x".repeat(70_000));
    let err = cache.import_reader(long.as_bytes(), &json()).unwrap_err();
    match err {
        DataError::Limit { limit, at, .. } => {
            assert_eq!(limit, "max_record_bytes");
            assert_eq!(at.unwrap().line, Some(1));
        }
        other => panic!("not a limit: {other}"),
    }
}

#[test]
fn a_store_already_there_is_found_from_the_key_alone() {
    let scratch = Scratch::new("envelope-key");
    let cache = scratch.cache(Limits::default());
    let path = scratch.0.join("orders.json");
    std::fs::write(&path, WRAPPED).unwrap();
    cache.import_path(&path, &json()).unwrap();
    let seen = Mutex::new(Vec::new());
    let progress = |p: &ImportProgress| seen.lock().unwrap().push(p.phase);
    let watch = ImportWatch {
        progress: Some(&progress),
        cancel: None,
    };
    let again = cache.import_path_watched(&path, &json(), &watch).unwrap();
    assert_eq!(again.origin, Origin::Reused);
    let seen = seen.into_inner().unwrap();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|p| *p == ImportPhase::Key), "no scan: {seen:?}");
}
