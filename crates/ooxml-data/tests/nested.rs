//! Nested JSON imported as linked tables (step 3), its limits, and an import's progress and
//! cancellation. Made-up exports only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use arrow_schema::DataType;
use common::{ints, text_values, Scratch};
use ooxml_data::format::{FIELD_ROLE, ITEM, PARENT};
use ooxml_data::{
    CacheDir, CancelToken, DataError, Format, Import, ImportPhase, ImportProgress, ImportWatch, Imported, Limits,
    Origin, Table,
};
use std::fs::OpenOptions;
use std::sync::Mutex;
use std::time::{Duration, Instant};

fn json() -> Import {
    Import::new(Format::Json)
}

fn import(cache: &CacheDir, text: &str) -> Result<Imported, DataError> {
    cache.import_reader(text.as_bytes(), &json())
}

fn names(table: &Table) -> Vec<&str> {
    table.schema().fields().iter().map(|f| f.name().as_str()).collect()
}

fn text(n: Option<&str>) -> Option<String> {
    n.map(str::to_owned)
}

/// Made-up network security groups: rules, each with ports, and tags.
const GROUPS: &str = r#"[
{"name": "nsg-a", "properties": {"region": "west", "rules": [
    {"name": "web", "access": "Allow", "ports": [80, 443]},
    {"name": "ssh", "access": "Deny", "ports": [22]}]}, "tags": ["prod", "edge"]},
{"name": "nsg-b", "properties": {"region": "east", "rules": []}, "tags": null},
{"name": "nsg-c", "properties": {"region": "east", "rules": [
    {"name": "all", "access": "Deny", "ports": []}]}}
]"#;

#[test]
fn arrays_are_tables_linked_to_their_parent_rows() {
    let scratch = Scratch::new("nested");
    let cache = scratch.cache(Limits::default());
    let imported = import(&cache, GROUPS).unwrap();
    let store = &imported.store;
    let tables: Vec<(&str, Option<&str>, u64)> = store.tables().map(|t| (t.name(), t.parent(), t.rows())).collect();
    assert_eq!(
        tables,
        [
            ("root", None, 3),
            ("root.properties.rules", Some("root"), 3),
            ("root.properties.rules.ports", Some("root.properties.rules"), 3),
            ("root.tags", Some("root"), 2),
        ]
    );
    assert_eq!(
        imported.report.tables,
        tables.iter().map(|(n, _, r)| ((*n).to_owned(), *r)).collect::<Vec<_>>()
    );

    let root = store.root();
    // A null is a blank scalar, as in a flat export: `tags` is also a column (all blank).
    assert_eq!(
        names(root),
        [
            "name",
            "properties.region",
            "properties.rules#items",
            "tags#items",
            "tags"
        ]
    );
    assert_eq!(text_values(root, 4), [None, None, None]);
    // An empty array counts 0; null and a missing array are blank.
    assert_eq!(ints(root, 2), [Some(2), Some(0), Some(1)]);
    assert_eq!(ints(root, 3), [Some(2), None, None]);
    assert_eq!(role(root, 2).as_deref(), Some("count"));
    assert_eq!(role(root, 0), None);

    children_link_to_their_parents(store);

    let err = store.table("root.rules").unwrap_err().to_string();
    assert!(
        err.contains("root, root.properties.rules, root.properties.rules.ports, root.tags"),
        "{err}"
    );

    // A reuse finds every table again.
    let again = import(&cache, GROUPS).unwrap();
    assert_eq!(again.origin, Origin::Reused);
    assert_eq!(again.report.tables, imported.report.tables);
}

fn role(t: &Table, k: usize) -> Option<String> {
    t.schema().field(k).metadata().get(FIELD_ROLE).cloned()
}

/// GROUPS' child and grandchild tables: keys, values and counts.
fn children_link_to_their_parents(store: &ooxml_data::Store) {
    let rules = store.table("root.properties.rules").unwrap();
    assert_eq!(names(rules), [PARENT, ITEM, "name", "access", "ports#items"]);
    assert!(!rules.schema().field(0).is_nullable());
    assert_eq!(rules.schema().field(0).data_type(), &DataType::Int64);
    assert_eq!(role(rules, 1).as_deref(), Some("item"));
    assert_eq!(ints(rules, 0), [Some(0), Some(0), Some(2)]);
    assert_eq!(ints(rules, 1), [Some(0), Some(1), Some(0)]);
    assert_eq!(
        text_values(rules, 2),
        [text(Some("web")), text(Some("ssh")), text(Some("all"))]
    );
    assert_eq!(ints(rules, 4), [Some(2), Some(1), Some(0)]);

    // Scalar items are the column `value`; a grandchild's parent is its child table's row.
    let ports = store.table("root.properties.rules.ports").unwrap();
    assert_eq!(names(ports), [PARENT, ITEM, "value"]);
    assert_eq!(ints(ports, 0), [Some(0), Some(0), Some(1)]);
    assert_eq!(ints(ports, 1), [Some(0), Some(1), Some(0)]);
    assert_eq!(ints(ports, 2), [Some(80), Some(443), Some(22)]);
    // `#parent` never decreases, and its statistics bound each chunk.
    let stats = ports.stats(0, 0).unwrap();
    assert_eq!(stats.blanks, Some(0));

    let tags = store.table("root.tags").unwrap();
    assert_eq!(text_values(tags, 2), [text(Some("prod")), text(Some("edge"))]);
}

#[test]
fn mixed_arrays_and_paths_both_scalar_and_array() {
    let scratch = Scratch::new("nested-mixed");
    let cache = scratch.cache(Limits::default());
    let text_in = r#"[{"id": 1, "x": [5, "five", {"k": true}, [6, 7], null, {"value": 8}], "a": 3},
                      {"id": 2, "x": [], "a": [4]},
                      {"id": 3, "a": {"b": 1}}]"#;
    let imported = import(&cache, text_in).unwrap();
    let store = &imported.store;
    let root = store.root();
    // `a` is a scalar in one record and an array in another: a column and a table.
    assert_eq!(names(root), ["id", "x#items", "a", "a#items", "a.b"]);
    assert_eq!(ints(root, 2), [Some(3), None, None]);
    assert_eq!(ints(root, 3), [None, Some(1), None]);
    assert_eq!(store.table("root.a").unwrap().rows(), 1);

    // Every item is a row: scalars in `value` (shared with an object's `value` key, so the
    // mix of numbers and text is text), objects' keys, arrays counted and in a grandchild.
    let x = store.table("root.x").unwrap();
    assert_eq!(x.rows(), 6);
    assert_eq!(names(x), [PARENT, ITEM, "value", "k", "value#items"]);
    assert_eq!(
        text_values(x, 2),
        [text(Some("5")), text(Some("five")), None, None, None, text(Some("8"))]
    );
    assert_eq!(ints(x, 4), [None, None, None, Some(2), None, None]);
    let inner = store.table("root.x.value").unwrap();
    assert_eq!(inner.parent(), Some("root.x"));
    assert_eq!(ints(inner, 0), [Some(3), Some(3)]);
    assert_eq!(ints(inner, 2), [Some(6), Some(7)]);
}

#[test]
fn an_empty_array_alone_makes_an_empty_table() {
    let scratch = Scratch::new("nested-empty");
    let cache = scratch.cache(Limits::default());
    let imported = import(&cache, "{\"id\": 1, \"list\": []}\n").unwrap();
    let list = imported.store.table("root.list").unwrap();
    assert_eq!((list.rows(), list.chunk_rows().len()), (0, 0));
    assert_eq!(names(list), [PARENT, ITEM]);
    assert_eq!(ints(imported.store.root(), 1), [Some(0)]);
}

#[test]
fn a_key_naming_a_column_the_import_makes_is_refused_with_where() {
    let scratch = Scratch::new("nested-collide");
    let cache = scratch.cache(Limits::default());
    for (text_in, name, table) in [
        ("{\"r\": [{\"#parent\": 1}]}\n", "#parent", Some("root.r")),
        ("{\"r\": [1], \"r#items\": 2}\n", "r#items", None),
    ] {
        let err = import(&cache, text_in).unwrap_err();
        let DataError::Malformed { at, why } = &err else {
            panic!("{err}")
        };
        assert_eq!(
            (at.name.as_deref(), at.table.as_deref(), at.record),
            (Some(name), table, Some(1))
        );
        assert!(why.contains("a column the import makes"), "{why}");
    }
}

fn limit_of(err: &DataError) -> (&'static str, u64, Option<String>, Option<u64>) {
    match err {
        DataError::Limit { limit, found, at, .. } => (
            limit,
            *found,
            at.as_ref().and_then(|a| a.table.clone()),
            at.as_ref().and_then(|a| a.record),
        ),
        other => panic!("not a limit: {other}"),
    }
}

#[test]
fn depth_tables_columns_and_rows_are_refused_by_name_with_where() {
    let scratch = Scratch::new("nested-limits");
    let tight = |f: &dyn Fn(&mut Limits)| {
        let mut limits = Limits::default();
        f(&mut limits);
        limits
    };
    let deep = "{\"a\": 1}\n{\"a\": [[[1]]]}\n";
    let cache = CacheDir::new(scratch.0.join("depth"), tight(&|l| l.max_depth = 2)).unwrap();
    assert_eq!(
        limit_of(&import(&cache, deep).unwrap_err()),
        ("max_depth", 3, Some("root.a.value.value".into()), Some(2))
    );
    let wide = "{\"a\": [1], \"b\": [2], \"c\": [3]}\n";
    let cache = CacheDir::new(scratch.0.join("tables"), tight(&|l| l.max_tables = 3)).unwrap();
    assert_eq!(
        limit_of(&import(&cache, wide).unwrap_err()),
        ("max_tables", 4, Some("root.c".into()), Some(1))
    );
    // Columns count across tables, key columns not: a's value, b's value, then the root's
    // a#items and b#items (a first object is read member by member: its root row last).
    let cache = CacheDir::new(scratch.0.join("columns"), tight(&|l| l.max_columns = 3)).unwrap();
    assert_eq!(
        limit_of(&import(&cache, "{\"a\": [1], \"b\": [2]}\n").unwrap_err()),
        ("max_columns", 4, None, Some(1))
    );
    // Rows count per table: three items in one child, one root row.
    let cache = CacheDir::new(scratch.0.join("rows"), tight(&|l| l.max_rows = 2)).unwrap();
    assert_eq!(
        limit_of(&import(&cache, "{\"a\": [1, 2, 3]}\n").unwrap_err()),
        ("max_rows", 3, Some("root.a".into()), Some(1))
    );

    // A store built under looser limits is refused by a tighter directory's reuse.
    let loose = CacheDir::new(scratch.0.join("shared"), Limits::default()).unwrap();
    let built = import(&loose, deep).unwrap();
    let strict = CacheDir::new(scratch.0.join("shared"), tight(&|l| l.max_tables = 2)).unwrap();
    assert_eq!(limit_of(&strict.open_import(&built.key).unwrap_err()).0, "max_tables");
    let strict = CacheDir::new(scratch.0.join("shared"), tight(&|l| l.max_depth = 1)).unwrap();
    assert_eq!(limit_of(&strict.open_import(&built.key).unwrap_err()).0, "max_depth");
}

/// NDJSON of `n` made-up records, each with a list of three items.
fn records(n: usize) -> String {
    (0..n)
        .map(|i| format!("{{\"id\": {i}, \"list\": [{i}, {}, {}]}}\n", i + 1, i + 2))
        .collect()
}

/// The cache directory holds no temporary file and no spool, and `key`'s lock (if made)
/// is free.
fn left_clean(scratch: &Scratch, stem: &str) {
    let files = scratch.files();
    assert!(
        files.iter().all(|f| !f.ends_with(".tmp") && !f.ends_with(".oxd")),
        "{files:?}"
    );
    let lock = scratch.0.join("cache").join(format!("{stem}.lock"));
    if lock.exists() {
        let file = OpenOptions::new().write(true).open(&lock).unwrap();
        file.try_lock().expect("the lock is free");
    }
}

#[test]
fn a_cancelled_import_leaves_nothing_and_lets_its_lock_go() {
    let scratch = Scratch::new("cancel");
    let export = records(70_000);
    // The key is the export's, whatever the directory.
    let stem = import(&Scratch::new("cancel-key").cache(Limits::default()), &export)
        .unwrap()
        .key
        .stem();
    let cache = scratch.cache(Limits::default());

    // Cancelled before it starts: the scan stops, nothing is locked.
    let cancel = CancelToken::new();
    cancel.cancel();
    let watch = ImportWatch {
        cancel: Some(cancel),
        ..ImportWatch::default()
    };
    let err = cache
        .import_reader_watched(export.as_bytes(), &json(), &watch)
        .unwrap_err();
    assert!(matches!(err, DataError::Cancelled { .. }), "{err}");
    left_clean(&scratch, &stem);

    // Cancelled once the build has written a chunk: the temporary file goes, the lock too.
    for phase in [ImportPhase::Scan, ImportPhase::Build] {
        let cancel = CancelToken::new();
        let seen = Mutex::new(Vec::new());
        let progress = |p: &ImportProgress| {
            seen.lock().unwrap().push(p.phase);
            if p.phase == phase {
                cancel.cancel();
            }
        };
        let watch = ImportWatch {
            progress: Some(&progress),
            cancel: Some(cancel.clone()),
        };
        let err = cache
            .import_reader_watched(export.as_bytes(), &json(), &watch)
            .unwrap_err();
        let DataError::Cancelled { at } = &err else {
            panic!("{err}")
        };
        assert!(at.record.is_some(), "{err}");
        assert_eq!(seen.lock().unwrap().last(), Some(&phase));
        left_clean(&scratch, &stem);
    }

    // Cancelled while it waits for another build's lock.
    std::fs::create_dir_all(scratch.0.join("cache")).unwrap();
    let held = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(scratch.0.join("cache").join(format!("{stem}.lock")))
        .unwrap();
    held.lock().unwrap();
    let cancel = CancelToken::new();
    let start = Instant::now();
    std::thread::scope(|s| {
        let later = cancel.clone();
        s.spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            later.cancel();
        });
        let watch = ImportWatch {
            cancel: Some(cancel.clone()),
            ..ImportWatch::default()
        };
        let err = cache
            .import_reader_watched(export.as_bytes(), &json(), &watch)
            .unwrap_err();
        assert!(matches!(err, DataError::Cancelled { .. }), "{err}");
    });
    assert!(start.elapsed() < Duration::from_secs(60));
    held.unlock().unwrap();
    left_clean(&scratch, &stem);

    // And the same export then imports whole.
    let imported = import(&cache, &export).unwrap();
    assert_eq!(imported.origin, Origin::Built);
    assert_eq!(imported.store.table("root.list").unwrap().rows(), 210_000);
}

#[test]
fn progress_is_reported_in_both_passes() {
    let scratch = Scratch::new("progress");
    let cache = scratch.cache(Limits::default());
    let export = records(70_000);
    let path = scratch.0.join("export.ndjson");
    std::fs::write(&path, &export).unwrap();
    let seen = Mutex::new(Vec::new());
    let progress = |p: &ImportProgress| seen.lock().unwrap().push(p.clone());
    let watch = ImportWatch {
        progress: Some(&progress),
        ..ImportWatch::default()
    };
    let imported = cache.import_path_watched(&path, &json(), &watch).unwrap();
    assert_eq!(imported.origin, Origin::Built);
    let seen = seen.into_inner().unwrap();
    let bytes = export.len() as u64;
    for phase in [ImportPhase::Scan, ImportPhase::Build] {
        let reports: Vec<&ImportProgress> = seen.iter().filter(|p| p.phase == phase).collect();
        assert!(reports.len() >= 2, "{phase:?}: {reports:?}");
        assert!(reports
            .windows(2)
            .all(|w| w[0].bytes <= w[1].bytes && w[0].rows <= w[1].rows));
        let last = reports.last().unwrap();
        assert_eq!((last.bytes, last.total_bytes, last.rows), (bytes, Some(bytes), 70_000));
    }
    // The scan's reports all come before the build's.
    let first_build = seen.iter().position(|p| p.phase == ImportPhase::Build).unwrap();
    assert!(seen[first_build..].iter().all(|p| p.phase == ImportPhase::Build));

    // A key is the same whether watched or not.
    assert_eq!(cache.import_path(&path, &json()).unwrap().key, imported.key);
}
