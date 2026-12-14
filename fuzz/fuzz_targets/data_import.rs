//! The data importer (`ooxml-data`): any bytes, read as CSV, TSV, JSON or headerless CSV
//! (the first byte's low two bits), plain or zstd, under small limits, with or without a
//! Dutch user locale (bit 2: what the export leaves open), with or without a schema typing
//! column `a` (bit 3), read as UTF-16LE when no mark says otherwise (bit 4), with `-` a blank
//! value (bit 5). An import either
//! builds a store whose every table opens and reads back, each child's `#parent` a row of
//! its parent, and each expanded column of JSON cells kept by its name as text with the
//! columns its JSON makes right after it, or is refused with an error; it never panics.
#![no_main]

use arrow_array::cast::AsArray;
use arrow_array::types::Int64Type;
use arrow_schema::DataType;
use libfuzzer_sys::fuzz_target;
use ooxml_data::{CacheDir, ColumnRead, Format, Import, Limits, ReadAs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static NEXT: AtomicU64 = AtomicU64::new(0);

fuzz_target!(|data: &[u8]| {
    let Some((&pick, export)) = data.split_first() else {
        return;
    };
    let mut import = match pick & 3 {
        0 => Import::new(Format::Csv),
        1 => Import::new(Format::Tsv),
        2 => Import::new(Format::Json),
        _ => Import {
            header: false,
            ..Import::new(Format::Csv)
        },
    };
    if pick & 4 != 0 {
        if let Ok(dutch) = ooxml_numfmt::Locale::new(',', '.', "dmy", "nl-NL", ';') {
            import.user_locale = Some(dutch);
        }
    }
    if pick & 8 != 0 {
        import.schema = vec![ColumnRead {
            as_type: Some(ReadAs::Float),
            decimal: Some(','),
            ..ColumnRead::new("a")
        }];
    }
    if pick & 16 != 0 {
        import.encoding = ooxml_data::TextEncoding::for_label("utf-16le");
    }
    if pick & 32 != 0 {
        import.blank_values = vec!["-".to_owned()];
    }
    let limits = Limits {
        max_export_bytes: 1 << 20,
        max_rows: 10_000,
        max_columns: 64,
        max_tables: 16,
        max_depth: 4,
        max_field_bytes: 4096,
        max_record_bytes: 1 << 18,
        build_wait: Duration::from_secs(5),
        cache_bytes: 1 << 20,
    };
    // A directory of its own for each input: no store or lock file outlives it.
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ooxml-fuzz-data-{}-{n}", std::process::id()));
    let Ok(cache) = CacheDir::new(&dir, limits) else { return };
    if let Ok(imported) = cache.import_reader(export, &import) {
        let store = &imported.store;
        // An expanded column is kept by its name, as text, and the columns its JSON makes
        // (`name.` dotted, `name#items` counts) come right after it. Only a column whose
        // objects are all empty makes none, and then it has no table either: any array in it
        // would make a table `root.<name>...` and its count column at the root. A table is
        // the column's when the column is the longest expanded name its path starts with.
        let expanded = &imported.report.expanded;
        let owner = |table: &str| {
            let path = table
                .strip_prefix(store.root().name())
                .and_then(|p| p.strip_prefix('.'));
            let names = expanded.iter().map(|(_, n)| n.as_str());
            let under = |n: &&str| {
                let rest = path.and_then(|p| p.strip_prefix(*n));
                rest.is_some_and(|r| r.is_empty() || r.starts_with('.'))
            };
            names.filter(under).max_by_key(|n| n.len())
        };
        let root = store.root();
        let (schema, text) = (
            root.schema(),
            DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8)),
        );
        for (place, name) in expanded {
            assert!(*place >= 1, "an expanded column has its place");
            let kept = schema.column_with_name(name);
            assert!(
                kept.is_some_and(|(_, f)| f.data_type() == &text),
                "an expanded column is kept as text"
            );
            let next = kept.and_then(|(k, _)| schema.fields().get(k + 1));
            let made = next.is_some_and(|f| {
                let rest = f.name().strip_prefix(name.as_str());
                rest.is_some_and(|r| r.starts_with('.') || r.starts_with('#'))
            });
            assert!(
                made || store.tables().all(|t| owner(t.name()) != Some(name.as_str())),
                "what an expanded column makes follows it"
            );
        }
        for table in store.tables() {
            // A child's parent rows are rows of its parent.
            let parent_rows = table.parent().map(|p| store.table(p).map(|p| p.rows()));
            for column in 0..table.schema().fields().len() {
                for chunk in 0..table.chunk_rows().len() {
                    let read = table.read_column_chunk(column, chunk);
                    assert!(read.is_ok(), "a built store reads back");
                    if let (0, Some(Ok(rows)), Ok(array)) = (column, parent_rows.as_ref(), &read) {
                        let parents = array.as_primitive::<Int64Type>();
                        assert!(
                            parents.iter().flatten().all(|p| (p as u64) < *rows),
                            "a child's #parent is a parent row"
                        );
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
});
