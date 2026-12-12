//! JSON inside a CSV's cells, expanded as JSON exports are (step 3b): objects as dotted
//! columns, arrays as linked tables, the column itself kept as text. Made-up exports only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use arrow_schema::DataType;
use common::{ints, text_values, Scratch};
use ooxml_data::{CacheDir, ColumnRead, DataError, Format, Import, Imported, Limits, Origin, ReadAs, Table};

fn csv(cache: &CacheDir, text: &str) -> Result<Imported, DataError> {
    cache.import_reader(text.as_bytes(), &Import::new(Format::Csv))
}

fn names(table: &Table) -> Vec<&str> {
    table.schema().fields().iter().map(|f| f.name().as_str()).collect()
}

fn texts(values: &[Option<&str>]) -> Vec<Option<String>> {
    values.iter().map(|v| v.map(str::to_owned)).collect()
}

/// Made-up resources: a JSON object of properties beside plain columns, blank in one row.
const OBJECTS: &str = r#"id,properties,note
vm-1,"{""region"": ""west"", ""size"": 3, ""disk"": {""gb"": 128}}",a
vm-2,,b
vm-3," {""region"": ""east"", ""size"": 4}",c
"#;

#[test]
fn an_object_column_is_dotted_columns_in_its_place() {
    let scratch = Scratch::new("cells-object");
    let cache = scratch.cache(Limits::default());
    let imported = csv(&cache, OBJECTS).unwrap();
    let root = imported.store.root();
    assert_eq!(
        names(root),
        [
            "id",
            "properties",
            "properties.region",
            "properties.size",
            "properties.disk.gb",
            "note"
        ]
    );
    assert_eq!(imported.report.expanded, [(2, "properties".to_owned())]);
    assert_eq!(imported.report.tables, [("root".to_owned(), 3)]);
    // The column keeps its text as written, and says its JSON was read.
    assert_eq!(
        text_values(root, 1),
        texts(&[
            Some(r#"{"region": "west", "size": 3, "disk": {"gb": 128}}"#),
            None,
            Some(r#" {"region": "east", "size": 4}"#)
        ])
    );
    let reading = imported
        .report
        .readings
        .iter()
        .find(|r| r.column == "properties")
        .unwrap();
    assert!(reading.json_parsed);
    assert_eq!(text_values(root, 2), texts(&[Some("west"), None, Some("east")]));
    assert_eq!(root.schema().field(3).data_type(), &DataType::Int64);
    assert_eq!(ints(root, 3), [Some(3), None, Some(4)]);
    assert_eq!(ints(root, 4), [Some(128), None, None]);
    assert_eq!(text_values(root, 5), texts(&[Some("a"), Some("b"), Some("c")]));

    // A reuse reports the expansion too; the rules' version is in the recipe, so a store of
    // an earlier version is rebuilt under its new key.
    let again = csv(&cache, OBJECTS).unwrap();
    assert_eq!(again.origin, Origin::Reused);
    assert_eq!(again.report.expanded, imported.report.expanded);
    assert!(Import::new(Format::Csv).recipe().starts_with("import rules 8;"));
}

/// Made-up role assignments: an array of scopes, and an array of rules with ports.
const ARRAYS: &str = r#"name,scopes,rules
a,"[""/subs/1"", ""/subs/2""]","[{""name"": ""web"", ""ports"": [80, 443]}, {""name"": ""ssh"", ""ports"": []}]"
b,[],
c,,"[{""name"": ""all"", ""ports"": [1]}]"
"#;

#[test]
fn an_array_column_is_a_linked_table() {
    let scratch = Scratch::new("cells-array");
    let cache = scratch.cache(Limits::default());
    let imported = csv(&cache, ARRAYS).unwrap();
    let store = &imported.store;
    let tables: Vec<(&str, Option<&str>, u64)> = store.tables().map(|t| (t.name(), t.parent(), t.rows())).collect();
    assert_eq!(
        tables,
        [
            ("root", None, 3),
            ("root.scopes", Some("root"), 2),
            ("root.rules", Some("root"), 3),
            ("root.rules.ports", Some("root.rules"), 3),
        ]
    );
    assert_eq!(
        imported.report.expanded,
        [(2, "scopes".to_owned()), (3, "rules".to_owned())]
    );
    let root = store.root();
    assert_eq!(names(root), ["name", "scopes", "scopes#items", "rules", "rules#items"]);
    // An empty array counts 0, a blank cell is blank.
    assert_eq!(ints(root, 2), [Some(2), Some(0), None]);
    assert_eq!(ints(root, 4), [Some(2), None, Some(1)]);
    assert_eq!(text_values(root, 1)[1].as_deref(), Some("[]"));

    let scopes = store.table("root.scopes").unwrap();
    assert_eq!(names(scopes), ["#parent", "#item", "value"]);
    assert_eq!(ints(scopes, 0), [Some(0), Some(0)]);
    assert_eq!(ints(scopes, 1), [Some(0), Some(1)]);
    assert_eq!(text_values(scopes, 2), texts(&[Some("/subs/1"), Some("/subs/2")]));

    let rules = store.table("root.rules").unwrap();
    assert_eq!(names(rules), ["#parent", "#item", "name", "ports#items"]);
    assert_eq!(ints(rules, 0), [Some(0), Some(0), Some(2)]);
    assert_eq!(text_values(rules, 2), texts(&[Some("web"), Some("ssh"), Some("all")]));
    assert_eq!(ints(rules, 3), [Some(2), Some(0), Some(1)]);
    let ports = store.table("root.rules.ports").unwrap();
    assert_eq!(ints(ports, 0), [Some(0), Some(0), Some(2)]);
    assert_eq!(ints(ports, 2), [Some(80), Some(443), Some(1)]);
}

#[test]
fn a_column_with_objects_and_arrays_has_both() {
    let scratch = Scratch::new("cells-both");
    let cache = scratch.cache(Limits::default());
    let text = "id,entities\n1,\"{\"\"kind\"\": \"\"host\"\"}\"\n2,\"[1, 2]\"\n";
    let imported = csv(&cache, text).unwrap();
    let root = imported.store.root();
    assert_eq!(names(root), ["id", "entities", "entities.kind", "entities#items"]);
    assert_eq!(ints(root, 3), [None, Some(2)]);
    assert_eq!(imported.store.table("root.entities").unwrap().rows(), 2);
}

#[test]
fn a_column_that_is_not_json_late_in_the_export_stays_text() {
    let scratch = Scratch::new("cells-late");
    let cache = scratch.cache(Limits::default());
    // More than a chunk of JSON, then a cell that is not: its column is text, as written.
    let mut text = String::from("id,data,more\n");
    for i in 0..70_000 {
        text.push_str(&format!("{i},\"{{\"\"n\"\": {i}, \"\"t\"\": [{i}]}}\",\"[{i}]\"\n"));
    }
    text.push_str("70000,{not json},[70000]\n");
    let imported = csv(&cache, &text).unwrap();
    let store = &imported.store;
    assert_eq!(names(store.root()), ["id", "data", "more", "more#items"]);
    assert_eq!(imported.report.expanded, [(3, "more".to_owned())]);
    let tables: Vec<&str> = store.tables().map(Table::name).collect();
    assert_eq!(tables, ["root", "root.more"]);
    let data = text_values(store.root(), 1);
    assert_eq!(data.len(), 70_001);
    assert_eq!(data[0].as_deref(), Some(r#"{"n": 0, "t": [0]}"#));
    assert_eq!(data[70_000].as_deref(), Some("{not json}"));
    assert_eq!(store.table("root.more").unwrap().rows(), 70_001);

    // A JSON scalar, a number or text first is text too.
    for cell in ["\"\"\"x\"\"\"", "12", "text", "\" [1]x\""] {
        let imported = csv(&cache, &format!("a,b\n1,\"[1]\"\n2,{cell}\n")).unwrap();
        assert_eq!(names(imported.store.root()), ["a", "b"], "{cell}");
        assert!(imported.report.expanded.is_empty());
    }
}

#[test]
fn a_column_of_blanks_stays_text() {
    let scratch = Scratch::new("cells-blank");
    let cache = scratch.cache(Limits::default());
    let imported = csv(&cache, "a,b,c\n1,,\"[]\"\n2,,\n").unwrap();
    assert_eq!(names(imported.store.root()), ["a", "b", "c", "c#items"]);
    assert!(matches!(
        imported.store.root().schema().field(1).data_type(),
        DataType::Dictionary(..)
    ));
    assert_eq!(imported.report.expanded, [(3, "c".to_owned())]);
    // An expanded column whose arrays are all empty has its table, with no rows.
    assert_eq!(
        imported.report.tables,
        [("root".to_owned(), 2), ("root.c".to_owned(), 0)]
    );
}

/// A column of arrays nested two deep, past `max_tables` 2 (the root and one more).
const DEEP: &str = "id,x\n1,\"[[1, 2], [3]]\"\n2,\"[[4]]\"\n";

#[test]
fn a_limit_hit_while_guessing_is_raised_only_if_the_column_ends_as_json() {
    let scratch = Scratch::new("cells-limits");
    let limits = Limits {
        max_tables: 2,
        ..Limits::default()
    };
    let cache = scratch.cache(limits.clone());
    let err = csv(&cache, DEEP).unwrap_err();
    let DataError::Limit { limit, max, found, at } = &err else {
        panic!("{err}")
    };
    assert_eq!((*limit, *max, *found), ("max_tables", 2, 3));
    let at = at.as_deref().unwrap();
    assert_eq!((at.record, at.table.as_deref()), (Some(1), Some("root.x.value")));

    // The same column, but its last cell is text: it is never expanded, nothing is refused.
    let imported = csv(&cache, &format!("{DEEP}3,none\n")).unwrap();
    assert_eq!(names(imported.store.root()), ["id", "x"]);
    assert!(imported.report.expanded.is_empty());

    // Rows, depth and columns too, each with the export's column for the root's.
    let tight = |limits: Limits, text: &str| csv(&scratch.cache(limits), text);
    let err = tight(
        Limits {
            max_rows: 2,
            ..Limits::default()
        },
        "id,x\n1,\"[1, 2, 3]\"\n",
    )
    .unwrap_err();
    assert!(matches!(&err, DataError::Limit { limit: "max_rows", .. }), "{err}");
    assert!(tight(
        Limits {
            max_rows: 2,
            ..Limits::default()
        },
        "id,x\n1,\"[1, 2, 3]\"\n2,no\n"
    )
    .is_ok());
    let err = tight(
        Limits {
            max_depth: 1,
            ..Limits::default()
        },
        DEEP,
    )
    .unwrap_err();
    assert!(matches!(&err, DataError::Limit { limit: "max_depth", .. }), "{err}");
    let err = tight(
        Limits {
            max_columns: 3,
            ..Limits::default()
        },
        "id,x\n1,\"{\"\"a\"\": 1, \"\"b\"\": 2, \"\"c\"\": 3, \"\"d\"\": 4}\"\n",
    )
    .unwrap_err();
    let DataError::Limit { limit, at, .. } = &err else {
        panic!("{err}")
    };
    assert_eq!(*limit, "max_columns");
    let at = at.as_deref().unwrap();
    assert_eq!((at.column, at.table.as_deref()), (Some(2), None), "{err}");
}

#[test]
fn the_columns_of_two_expansions_together_are_held_to_the_limits() {
    let scratch = Scratch::new("cells-total");
    let limits = Limits {
        max_columns: 4,
        ..Limits::default()
    };
    // Each column alone makes three columns, and is kept; the export, with the plain one, nine.
    let cell = "\"{\"\"a\"\": 1, \"\"b\"\": 2, \"\"c\"\": 3}\"";
    let err = csv(&scratch.cache(limits), &format!("id,x,y\n1,{cell},{cell}\n")).unwrap_err();
    let DataError::Limit { limit, found, at, .. } = &err else {
        panic!("{err}")
    };
    assert_eq!((*limit, *found), ("max_columns", 6));
    assert_eq!(at.as_deref().unwrap().name.as_deref(), Some("x"), "{err}");
}

#[test]
fn an_expanded_name_another_column_has_is_refused_with_where() {
    let scratch = Scratch::new("cells-collide");
    let cache = scratch.cache(Limits::default());
    let err = csv(&cache, "props,props.region\n\"{\"\"region\"\": 1}\",x\n").unwrap_err();
    let DataError::Malformed { at, why } = &err else {
        panic!("{err}")
    };
    assert_eq!((at.column, at.name.as_deref()), (Some(1), Some("props")), "{err}");
    assert!(why.contains("props.region"), "{why}");
    // A count column, and two expanded columns making one table, are refused too.
    let err = csv(&cache, "t#items,t\n1,[1]\n").unwrap_err();
    assert!(
        matches!(&err, DataError::Malformed { at, .. } if at.column == Some(2)),
        "{err}"
    );
    let err = csv(&cache, "a,a.b.c\n\"{\"\"b\"\": [{\"\"c\"\": [1]}]}\",[2]\n").unwrap_err();
    let DataError::Malformed { at, why } = &err else {
        panic!("{err}")
    };
    assert_eq!(at.column, Some(2), "{err}");
    assert!(why.contains("\"root.a.b.c\""), "{why}");
    // A key the importer's own columns use, inside a column's JSON.
    let err = csv(&cache, "a\n\"[{\"\"#parent\"\": 1}]\"\n").unwrap_err();
    assert!(
        matches!(&err, DataError::Malformed { at, .. } if at.table.as_deref() == Some("root.a")),
        "{err}"
    );
    // Not raised if the column ends as text.
    assert!(csv(&cache, "a\n\"[{\"\"#parent\"\": 1}]\"\nb\n").is_ok());
}

#[test]
fn expansion_reads_a_zstd_export() {
    let scratch = Scratch::new("cells-zstd");
    let cache = scratch.cache(Limits::default());
    let packed = ruzstd::encoding::compress_to_vec(ARRAYS.as_bytes(), ruzstd::encoding::CompressionLevel::Fastest);
    let path = scratch.0.join("export.csv.zst");
    std::fs::write(&path, &packed).unwrap();
    let from_path = cache.import_path(&path, &Import::new(Format::Csv)).unwrap();
    assert_eq!(from_path.origin, Origin::Built);
    let plain = csv(&cache, ARRAYS).unwrap();
    // The same bytes decoded: the same key, reused.
    assert_eq!((plain.origin, &plain.key), (Origin::Reused, &from_path.key));
    let rows: Vec<(String, u64)> = from_path.report.tables.clone();
    assert_eq!(rows.len(), 4);
    assert_eq!(
        ints(from_path.store.table("root.rules.ports").unwrap(), 2),
        [Some(80), Some(443), Some(1)]
    );
}

#[test]
fn a_schema_type_leaves_a_json_column_unread() {
    let scratch = Scratch::new("cells-as-text");
    let cache = scratch.cache(Limits::default());
    let read = |as_type: ReadAs| Import {
        schema: vec![ColumnRead {
            as_type: Some(as_type),
            ..ColumnRead::new("properties")
        }],
        ..Import::new(Format::Csv)
    };
    let imported = cache.import_reader(OBJECTS.as_bytes(), &read(ReadAs::Text)).unwrap();
    assert_eq!(names(imported.store.root()), ["id", "properties", "note"]);
    assert!(imported.report.expanded.is_empty());
    let reading = imported
        .report
        .readings
        .iter()
        .find(|r| r.column == "properties")
        .unwrap();
    assert!(!reading.json_parsed);
    // A schema naming a column the export does not have is refused with where, and the
    // names it has: never an internal error.
    let missing = Import {
        schema: vec![ColumnRead {
            as_type: Some(ReadAs::Text),
            ..ColumnRead::new("region")
        }],
        ..Import::new(Format::Csv)
    };
    let err = cache.import_reader(OBJECTS.as_bytes(), &missing).unwrap_err();
    let DataError::Malformed { at, why } = &err else {
        panic!("{err}")
    };
    assert_eq!(at.name.as_deref(), Some("region"));
    assert!(why.contains("\"properties.region\""), "{why}");
}

/// Made-up: an object column, an array column with a nested array and a cell with a leading
/// space, a column of empty objects only, and a column that starts as JSON but ends as text
/// (never expanded).
const KEPT: &str = r#"id,props,tags,none,late
1,"{""a"": 1}","[""x"", [1, 2]]",{},[1]
2,," [{""k"": 1}]",{},text
"#;

/// The nightly fuzz target's invariant (round 64): every column the report calls expanded is
/// still a root column of its own name, as text, with the columns its JSON makes right after
/// it; only a column of empty objects makes none, and then no table either.
#[test]
fn every_expanded_column_is_kept_by_name_as_text() {
    let scratch = Scratch::new("cells-kept");
    let cache = scratch.cache(Limits::default());
    let imported = csv(&cache, KEPT).unwrap();
    assert_eq!(
        imported.report.expanded,
        [(2, "props".to_owned()), (3, "tags".to_owned()), (4, "none".to_owned())]
    );
    let root = imported.store.root();
    assert_eq!(
        names(root),
        ["id", "props", "props.a", "tags", "tags#items", "none", "late"]
    );
    let text = DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8));
    for (_, name) in &imported.report.expanded {
        let (_, field) = root.schema().column_with_name(name).unwrap();
        assert_eq!(field.data_type(), &text, "{name}");
    }
    let tables: Vec<&str> = imported.store.tables().map(|t| t.name()).collect();
    assert_eq!(tables, ["root", "root.tags", "root.tags.value"]);
    assert_eq!(
        text_values(root, 3),
        texts(&[Some(r#"["x", [1, 2]]"#), Some(r#" [{"k": 1}]"#)])
    );
    assert_eq!(text_values(root, 5), texts(&[Some("{}"), Some("{}")]));
    assert_eq!(text_values(root, 6), texts(&[Some("[1]"), Some("text")]));
}
