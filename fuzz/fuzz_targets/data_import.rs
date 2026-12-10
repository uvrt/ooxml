//! The data importer (`ooxml-data`): any bytes, read as CSV, TSV, JSON or headerless CSV
//! (the first byte's low two bits), plain or zstd, under small limits. An import either
//! builds a store that opens and reads back, or is refused with an error; it never panics.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_data::{CacheDir, Format, Import, Limits};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static NEXT: AtomicU64 = AtomicU64::new(0);

fuzz_target!(|data: &[u8]| {
    let Some((&pick, export)) = data.split_first() else { return };
    let import = match pick & 3 {
        0 => Import::new(Format::Csv),
        1 => Import::new(Format::Tsv),
        2 => Import::new(Format::Json),
        _ => Import { format: Format::Csv, header: false },
    };
    let limits = Limits {
        max_export_bytes: 1 << 20,
        max_rows: 10_000,
        max_columns: 64,
        max_field_bytes: 4096,
        build_wait: Duration::from_secs(5),
        cache_bytes: 1 << 20,
    };
    // A directory of its own for each input: no store or lock file outlives it.
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ooxml-fuzz-data-{}-{n}", std::process::id()));
    let Ok(cache) = CacheDir::new(&dir, limits) else { return };
    if let Ok(imported) = cache.import_reader(export, &import) {
        let store = &imported.store;
        for column in 0..store.schema().fields().len() {
            for chunk in 0..store.chunk_rows().len() {
                assert!(store.read_column_chunk(column, chunk).is_ok(), "a built store reads back");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
});
