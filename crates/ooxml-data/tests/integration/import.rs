//! Imports of made-up exports: each format, types, statistics, reuse, limits and
//! malformed input refused with where.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{write_csv, write_ndjson, Scratch};
use arrow_array::cast::AsArray;
use arrow_array::types::{Float64Type, Int64Type};
use arrow_array::Array;
use arrow_schema::{DataType, TimeUnit};
use ooxml_data::{CacheDir, ChunkCache, ChunkCodec, DataError, Format, Import, Imported, Limits, Origin, Store};

fn csv() -> Import {
    Import::new(Format::Csv)
}

fn import(cache: &CacheDir, text: &str, import: &Import) -> Result<Imported, DataError> {
    cache.import_reader(text.as_bytes(), import)
}

fn types(store: &Store) -> Vec<DataType> {
    store
        .root()
        .schema()
        .fields()
        .iter()
        .map(|f| f.data_type().clone())
        .collect()
}

fn text_column(store: &Store, column: usize) -> Vec<Option<String>> {
    crate::common::text_values(store.root(), column)
}

fn text() -> DataType {
    DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8))
}

#[test]
fn a_csv_export_is_typed_by_all_its_values() {
    let scratch = Scratch::new("import-csv");
    let cache = scratch.cache(Limits::default());
    let export = "n,x,code,flag,day,at,zoned,word,,n\n\
                  1,1,007,TRUE,2024-01-31,2024-01-31 10:00,2024-01-31T10:00Z,a,e,1\n\
                  \n\
                  -2,2.5,12,false,2024-02-29,2024-02-29,2024-01-31T11:00+01:00,\"b,\"\"c\"\"\",,2\n\
                  ,,,,,,,\n";
    let imported = import(&cache, export, &csv()).unwrap();
    let store = &imported.store;
    assert_eq!(imported.origin, Origin::Built);
    assert_eq!(store.root().rows(), 3);
    assert_eq!(
        types(store),
        [
            DataType::Int64,
            DataType::Float64,
            text(),
            DataType::Boolean,
            DataType::Date32,
            DataType::Timestamp(TimeUnit::Microsecond, None),
            DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
            text(),
            text(),
            DataType::Int64,
        ]
    );
    let names: Vec<&str> = store
        .root()
        .schema()
        .fields()
        .iter()
        .map(|f| f.name().as_str())
        .collect();
    assert_eq!(names[8..], ["column 9", "n (2)"]);
    assert_eq!(text_column(store, 2), [Some("007".into()), Some("12".into()), None]);
    assert_eq!(text_column(store, 7), [Some("a".into()), Some("b,\"c\"".into()), None]);
    let floats = store.root().read_column_chunk(1, 0).unwrap();
    assert_eq!(
        floats.as_primitive::<Float64Type>().iter().collect::<Vec<_>>(),
        [Some(1.0), Some(2.5), None]
    );

    let report = &imported.report;
    assert_eq!(report.layout, "csv");
    assert_eq!(
        (report.padded_rows, report.first_padded_line, report.empty_lines),
        (1, Some(5), 1)
    );
    assert_eq!(
        report.renamed,
        [(9, "column 9".into(), String::new()), (10, "n (2)".into(), "n".into())]
    );
    assert_eq!(report.export_bytes, export.len() as u64);

    let stats = store.root().stats(0, 0).unwrap();
    assert_eq!((stats.blanks, stats.distinct), (Some(1), Some(2)));
    assert_eq!(stats.min.unwrap().as_primitive::<Int64Type>().value(0), -2);
    assert_eq!(stats.max.unwrap().as_primitive::<Int64Type>().value(0), 1);
    let word = store.root().stats(7, 0).unwrap();
    assert_eq!(word.max.unwrap().as_string::<i32>().value(0), "b,\"c\"");
    assert_eq!(word.distinct, Some(2));
}

#[test]
fn tsv_and_headerless_exports() {
    let scratch = Scratch::new("import-tsv");
    let cache = scratch.cache(Limits::default());
    let tsv = Import::new(Format::Tsv);
    let store = import(&cache, "a\tb\n1\tx y\n", &tsv).unwrap().store;
    assert_eq!(types(&store), [DataType::Int64, text()]);
    let headerless = Import { header: false, ..csv() };
    let imported = import(&cache, "1,x\n2,y\n", &headerless).unwrap();
    assert_eq!(imported.store.root().rows(), 2);
    assert_eq!(imported.store.root().schema().field(1).name(), "column 2");
    // The recipe is part of the key: the same bytes read with a header are another store.
    let with_header = import(&cache, "1,x\n2,y\n", &csv()).unwrap();
    assert_ne!(with_header.key, imported.key);
    assert_eq!(with_header.store.root().rows(), 1);
}

#[test]
fn json_arrays_and_lines_are_flattened() {
    let scratch = Scratch::new("import-json");
    let cache = scratch.cache(Limits::default());
    let json = Import::new(Format::Json);
    let array = r#" [{"id": 1, "who": {"name": "a", "tags": ["x", 1]}, "at": "2024-01-31", "n": "12"},
                     {"id": 2.5, "who": {"name": null}, "ok": true, "big": 18446744073709551615}] "#;
    let imported = import(&cache, array, &json).unwrap();
    let store = &imported.store;
    assert_eq!(imported.report.layout, "json-array");
    let names: Vec<&str> = store
        .root()
        .schema()
        .fields()
        .iter()
        .map(|f| f.name().as_str())
        .collect();
    assert_eq!(names, ["id", "who.name", "who.tags#items", "at", "n", "ok", "big"]);
    assert_eq!(
        types(store),
        [
            DataType::Float64,
            text(),
            DataType::Int64,
            DataType::Date32,
            text(),
            DataType::Boolean,
            text()
        ]
    );
    let counts = store.root().read_column_chunk(2, 0).unwrap();
    assert_eq!(
        counts.as_primitive::<Int64Type>().iter().collect::<Vec<_>>(),
        [Some(2), None]
    );
    let tags = store.table("root.who.tags").unwrap();
    assert_eq!((tags.rows(), tags.parent()), (2, Some("root")));
    assert_eq!(
        crate::common::text_values(tags, 2),
        [Some("x".to_owned()), Some("1".to_owned())]
    );
    assert_eq!(text_column(store, 6), [None, Some("18446744073709551615".into())]);

    let lines = "{\"id\": 1}\n\n{\"id\": 2, \"x\": \"\"}\n";
    let imported = import(&cache, lines, &json).unwrap();
    assert_eq!(imported.report.layout, "ndjson");
    assert_eq!(
        (imported.store.root().rows(), types(&imported.store)),
        (2, vec![DataType::Int64, text()])
    );
}

#[test]
fn a_reimport_reuses_the_store_and_a_kept_key_finds_it() {
    let scratch = Scratch::new("import-reuse");
    let cache = scratch.cache(Limits::default());
    let mut export = Vec::new();
    write_csv(&mut export, 70_000);
    let path = scratch.0.join("export.csv");
    std::fs::write(&path, &export).unwrap();
    let built = cache.import_path(&path, &csv()).unwrap();
    assert_eq!(
        (built.origin, built.store.root().chunk_rows()),
        (Origin::Built, &[65_536, 4_464][..])
    );
    let again = cache.import_reader(&export[..], &csv()).unwrap();
    assert_eq!((again.origin, &again.key), (Origin::Reused, &built.key));
    assert_eq!(again.report, built.report);
    let kept = cache.open_import(&built.key).unwrap().unwrap();
    assert_eq!(kept.store.root().rows(), 70_000);
    // A directory with tighter limits never serves the store built under looser ones.
    let tight = CacheDir::new(
        cache.root(),
        Limits {
            max_rows: 1000,
            ..Limits::default()
        },
    )
    .unwrap();
    let err = tight.open_import(&built.key).unwrap_err();
    assert!(
        matches!(
            err,
            DataError::Limit {
                limit: "max_rows",
                max: 1000,
                found: 70_000,
                ..
            }
        ),
        "{err}"
    );
    let names = scratch.files();
    assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");

    let store = Store::open(built.store.path()).unwrap();
    let price = store.root().read_column_chunk(2, 1).unwrap();
    assert_eq!(price.len(), 4_464);
    assert_eq!(store.root().stats(10, 0).unwrap().distinct, Some(65_536));
}

#[test]
fn zstd_exports_are_decoded_and_keyed_by_their_content() {
    let scratch = Scratch::new("import-zstd");
    let cache = scratch.cache(Limits::default());
    let plain = "a,b\n1,2\n";
    // `printf 'a,b\n1,2\n' | zstd --check`.
    let packed: &[u8] = &[
        0x28, 0xb5, 0x2f, 0xfd, 0x04, 0x58, 0x41, 0x00, 0x00, 0x61, 0x2c, 0x62, 0x0a, 0x31, 0x2c, 0x32, 0x0a, 0x35,
        0xe7, 0xca, 0xce,
    ];
    let path = scratch.0.join("export.csv.zst");
    std::fs::write(&path, packed).unwrap();
    let from_path = cache.import_path(&path, &csv()).unwrap();
    assert_eq!((from_path.origin, from_path.store.root().rows()), (Origin::Built, 1));
    let from_plain = import(&cache, plain, &csv()).unwrap();
    assert_eq!((from_plain.origin, &from_plain.key), (Origin::Reused, &from_path.key));
    let mut damaged = packed.to_vec();
    damaged[20] ^= 1;
    let err = cache.import_reader(&damaged[..], &csv()).unwrap_err();
    assert!(
        matches!(&err, DataError::Malformed { why, .. } if why.contains("checksum")),
        "{err}"
    );
}

#[test]
fn lz4_chunks_read_back_as_written() {
    let scratch = Scratch::new("import-lz4");
    let cache = scratch.cache(Limits::default()).with_chunk_codec(ChunkCodec::Lz4);
    let mut export = Vec::new();
    write_ndjson(&mut export, 2000);
    let imported = cache.import_reader(&export[..], &Import::new(Format::Json)).unwrap();
    let plain = Scratch::new("import-lz4-plain");
    let plain = plain
        .cache(Limits::default())
        .import_reader(&export[..], &Import::new(Format::Json))
        .unwrap();
    let cache_of_chunks = ChunkCache::from_limits(&Limits::default());
    for column in 0..12 {
        let a = imported.store.root().column_chunk(column, 0, &cache_of_chunks).unwrap();
        let b = plain.store.root().read_column_chunk(column, 0).unwrap();
        assert_eq!(a.as_ref(), b.as_ref(), "column {column}");
    }
    let size = |s: &Store| std::fs::metadata(s.path()).unwrap().len();
    assert!(size(&imported.store) < size(&plain.store));
}

fn refusal(text: &str, import: &Import, limits: Limits) -> String {
    let scratch = Scratch::new("import-refused");
    let cache = scratch.cache(limits);
    let err = cache.import_reader(text.as_bytes(), import).unwrap_err();
    assert!(scratch
        .files()
        .iter()
        .all(|n| !n.ends_with(".tmp") && !n.ends_with(".oxd")));
    err.to_string()
}

#[test]
fn every_limit_refuses_naming_itself_and_where() {
    let limits = |f: fn(&mut Limits)| {
        let mut limits = Limits::default();
        f(&mut limits);
        limits
    };
    let csv = csv();
    let err = refusal("a,b\n1,2\n3,4\n", &csv, limits(|l| l.max_rows = 1));
    assert_eq!(err, "max_rows is 1, and the export has 2 at line 3, record 2");
    let err = refusal("a,b,c\n1,2,3\n", &csv, limits(|l| l.max_columns = 2));
    assert_eq!(
        err,
        "max_columns is 2, and the export has 3 at line 1, column 3, byte 4"
    );
    let err = refusal("a,b\n1,xyz\n", &csv, limits(|l| l.max_field_bytes = 2));
    assert_eq!(
        err,
        "max_field_bytes is 2, and the export has 3 at line 2, record 1, column 2 (\"b\")"
    );
    let err = refusal("a,b\n1,2\n", &csv, limits(|l| l.max_export_bytes = 5));
    assert_eq!(err, "max_export_bytes is 5, and the export has 8");
    let json = Import::new(Format::Json);
    let err = refusal("{\"a\": 1, \"b\": 2}\n", &json, limits(|l| l.max_columns = 1));
    assert_eq!(
        err,
        "max_columns is 1, and the export has 2 at line 1, record 1, column \"b\", byte 16"
    );
    let err = refusal("{\"a\": \"xyz\"}\n", &json, limits(|l| l.max_field_bytes = 2));
    assert_eq!(
        err,
        "max_field_bytes is 2, and the export has 3 at line 1, record 1, column 1 (\"a\"), byte 12"
    );
    let long = format!("[{{\"a\": \"{}\"}}]", "x".repeat(70_000));
    let err = refusal(
        &long,
        &json,
        limits(|l| (l.max_record_bytes, l.max_field_bytes) = (1 << 16, 10)),
    );
    assert!(err.starts_with("max_record_bytes is 65536"), "{err}");
    let err = refusal(
        "a,b\n1,2\nxyz,uvw\n",
        &csv,
        limits(|l| (l.max_record_bytes, l.max_field_bytes) = (4, 3)),
    );
    assert_eq!(err, "max_record_bytes is 4, and the export has 6 at line 3, record 2");
}

/// The text of a field of `n` bytes: `n` letters of a made-up note.
fn note(n: usize) -> String {
    "lorem ipsum ".chars().cycle().take(n).collect()
}

/// The rows of `text` read by `import` under `limits`, each row's cells as text.
fn rows_of(text: &str, import: &Import, limits: Limits) -> Vec<Vec<String>> {
    let scratch = Scratch::new("import-long");
    let cache = scratch.cache(limits);
    let imported = cache.import_reader(text.as_bytes(), import).unwrap();
    let store = &imported.store;
    let chunks = ChunkCache::new(1 << 20);
    let query = ooxml_data::query::Query {
        limit: 10,
        ..ooxml_data::query::Query::default()
    };
    let scan = ooxml_data::query::Scan::new(&chunks);
    let found = ooxml_data::query::select(store, store.root().name(), &query, scan).unwrap();
    found
        .cells
        .iter()
        .map(|row| row.iter().map(ooxml_data::query::Cell::text).collect())
        .collect()
}

#[test]
fn a_field_past_32_kib_reads_back_whole() {
    let long = note(33 * 1024);
    let csv_text = format!("id,notes\n1,\"{long}\"\n2,short\n");
    let rows = rows_of(&csv_text, &csv(), Limits::default());
    assert_eq!(rows[0][1], long);
    assert_eq!(rows[1][1], "short");
    let json_text = format!("[{{\"id\": 1, \"notes\": \"{long}\"}}]");
    let rows = rows_of(&json_text, &Import::new(Format::Json), Limits::default());
    assert_eq!(rows[0][1], long);
    assert_eq!(Limits::default().max_field_bytes, 2 << 20);
}

#[test]
fn a_field_past_the_cap_is_refused_with_its_whole_length_record_and_column() {
    let cap = 64 * 1024;
    let limits = Limits {
        max_field_bytes: cap,
        ..Limits::default()
    };
    let long = note(200_000);
    // Quoted (with a doubled quote, kept once) and unquoted, each over many reads of a buffer.
    let quoted = format!("{}\"\"{}", &long[..100_000], &long[100_000..]);
    let text = format!("id,title,notes\n1,a,b\n2,c,\"{quoted}\"\n3,d,e\n");
    let err = refusal(&text, &csv(), limits.clone());
    assert_eq!(
        err,
        "max_field_bytes is 65536, and the export has 200001 at line 3, record 2, column 3 (\"notes\")"
    );
    let text = format!("id,title,notes\n1,{long},b\n");
    let err = refusal(&text, &csv(), limits.clone());
    assert_eq!(
        err,
        "max_field_bytes is 65536, and the export has 200000 at line 2, record 1, column 2 (\"title\")"
    );
    // One byte past it is refused; at it, read.
    let text = format!("id,notes\n1,{}\n", note(cap as usize + 1));
    assert!(refusal(&text, &csv(), limits.clone()).contains("has 65537 at line 2, record 1, column 2 (\"notes\")"));
    let text = format!("id,notes\n1,{}\n", note(cap as usize));
    assert_eq!(rows_of(&text, &csv(), limits.clone())[0][1].len(), cap as usize);
    // A quoted field the export never closes is refused as that, at where it opened.
    let text = format!("id,notes\n1,\"{long}");
    let err = refusal(&text, &csv(), limits);
    assert!(
        err.starts_with("line 2, record 1, column 2, byte 11: this quoted field is never closed"),
        "{err}"
    );
}

#[test]
fn raising_the_field_cap_never_refuses_a_record_of_one_field() {
    // A field within its own (raised) cap is never refused as a record: the record's bound
    // is never less than the field's.
    let limits = Limits {
        max_field_bytes: 300_000,
        max_record_bytes: 100_000,
        ..Limits::default()
    };
    let long = note(250_000);
    let csv_text = format!("id,notes\n1,{long}\n");
    assert_eq!(rows_of(&csv_text, &csv(), limits.clone())[0][1], long);
    let json_text = format!("[{{\"id\": 1, \"notes\": \"{long}\"}}]");
    assert_eq!(
        rows_of(&json_text, &Import::new(Format::Json), limits.clone())[0][1],
        long
    );
    // Two such fields in one record are past the record's bound: its whole length is given.
    let csv_text = format!("id,a,b\n1,{long},{long}\n");
    let err = refusal(&csv_text, &csv(), limits);
    assert_eq!(
        err,
        "max_record_bytes is 300000, and the export has 500001 at line 2, record 1"
    );
}

#[test]
fn malformed_exports_are_refused_with_where_and_what_would_read() {
    let csv = csv();
    let json = Import::new(Format::Json);
    let ok = Limits::default;
    let err = refusal("a,b\n1,\"x\"y\n", &csv, ok());
    assert!(
        err.starts_with("line 2, record 1, column 2, byte 9: a quoted field's closing"),
        "{err}"
    );
    let err = refusal("a,b\n1,\"open\n", &csv, ok());
    assert!(
        err.starts_with("line 2, record 1, column 2, byte 6: this quoted field is never closed"),
        "{err}"
    );
    let scratch = Scratch::new("import-utf8");
    let err = scratch
        .cache(ok())
        .import_reader(&b"a,b\n\xC3\xBC,\xFF\n"[..], &csv)
        .unwrap_err()
        .to_string();
    assert!(
        err.starts_with("line 2, byte 7: this byte is not UTF-8, and UTF-8 characters come before it"),
        "{err}"
    );
    let err = refusal("{\"a\": 1}\n{\"a\": }\n", &json, ok());
    assert!(err.starts_with("line 2, record 2, byte 15:"), "{err}");
    let err = refusal("[{\"a\": 1}, 2]", &json, ok());
    assert!(
        err.starts_with("record 2: this record is a number, not an object"),
        "{err}"
    );
    let err = refusal("[{\"a\": 1},\n {\"a\": 2}", &json, ok());
    assert!(err.starts_with("line 2,"), "{err}");
    let err = refusal("{\"a.b\": 1, \"a\": {\"b\": 2}}\n", &json, ok());
    assert!(err.contains("two values for one column"), "{err}");
}
