//! A store built, reopened and read back; its limits, refusals and damaged files.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use arrow_array::cast::AsArray;
use arrow_array::types::Float64Type;
use arrow_array::{Array, ArrayRef, Float64Array, Int64Array, StringArray};
use arrow_schema::{DataType, Field, Schema};
use common::{chunk, fill, key, schema, Rng, Scratch};
use ooxml_data::{format, ChunkCache, ColumnStats, DataError, Limits, Origin, Store};
use std::sync::Arc;

#[test]
fn a_store_reads_back_column_by_column() {
    let scratch = Scratch::new("roundtrip");
    let cache = scratch.cache(Limits::default());
    let built = cache
        .get_or_build(&key("roundtrip"), "csv", |w| fill(w, 2500, 1000))
        .unwrap();
    assert_eq!(built.origin, Origin::Built);
    let store = Store::open(built.store.path()).unwrap();
    assert_eq!(store.root().rows(), 2500);
    assert_eq!(store.root().chunk_rows(), &[1000, 1000, 500]);
    assert_eq!(store.source(), Some("csv"));
    assert_eq!(store.key_hex(), Some(key("roundtrip").hex().as_str()));
    assert_eq!(store.root().schema().fields(), schema().fields());
    let meta = store.metadata();
    assert_eq!(meta.get(format::META_FORMAT).map(String::as_str), Some("2"));
    assert_eq!((store.root().name(), store.root().parent()), (format::ROOT, None));
    assert_eq!(store.tables().count(), 1);

    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for (k, start) in [0, 1000, 2000].into_iter().enumerate() {
        let expected = chunk(start, store.root().chunk_rows()[k] as usize, &mut rng);
        for (column, want) in expected.iter().enumerate() {
            let got = store.root().read_column_chunk(column, k).unwrap();
            assert_eq!(&got, want, "column {column} of chunk {k}");
        }
    }
    assert!(store.root().read_column_chunk(12, 0).is_err());
    assert!(store.root().read_column_chunk(0, 3).is_err());
    assert_eq!(
        scratch.files(),
        [
            format!("{}.lock", key("roundtrip").stem()),
            format!("{}.oxd", key("roundtrip").stem())
        ]
    );
}

#[test]
fn statistics_are_kept_typed_in_the_index() {
    let scratch = Scratch::new("stats");
    let cache = scratch.cache(Limits::default());
    let one = Schema::new(vec![
        Field::new("n", DataType::Float64, true),
        Field::new("t", DataType::Utf8, true),
    ]);
    let built = cache
        .get_or_build(&key("stats"), "csv", |w| {
            w.begin(one.clone())?;
            let n: ArrayRef = Arc::new(Float64Array::from(vec![Some(2.0), None, Some(-1.5)]));
            let t: ArrayRef = Arc::new(StringArray::from(vec!["b", "a", "b"]));
            let stats = vec![
                ColumnStats {
                    blanks: Some(1),
                    distinct: Some(2),
                    min: Some(Arc::new(Float64Array::from(vec![-1.5]))),
                    max: Some(Arc::new(Float64Array::from(vec![2.0]))),
                },
                ColumnStats::default(),
            ];
            w.push_chunk_with_stats(vec![n.clone(), t.clone()], stats)?;
            w.push_chunk(vec![n, t])
        })
        .unwrap();
    let store = built.store;
    let first = store.root().stats(0, 0).unwrap();
    assert_eq!((first.blanks, first.distinct), (Some(1), Some(2)));
    assert_eq!(first.min.unwrap().as_primitive::<Float64Type>().value(0), -1.5);
    assert_eq!(first.max.unwrap().as_primitive::<Float64Type>().value(0), 2.0);
    let unknown = store.root().stats(1, 1).unwrap();
    assert!(unknown.blanks.is_none() && unknown.min.is_none() && unknown.max.is_none());
    assert!(store.root().stats(2, 0).is_none());
}

#[test]
fn statistics_of_the_wrong_type_are_refused() {
    let scratch = Scratch::new("bad-stats");
    let cache = scratch.cache(Limits::default());
    let err = cache
        .get_or_build(&key("bad-stats"), "csv", |w| {
            w.begin(Schema::new(vec![Field::new("n", DataType::Int64, false)]))?;
            let stats = ColumnStats {
                min: Some(Arc::new(Float64Array::from(vec![1.0]))),
                ..ColumnStats::default()
            };
            w.push_chunk_with_stats(vec![Arc::new(Int64Array::from(vec![1]))], vec![stats])
        })
        .unwrap_err();
    assert!(matches!(err, DataError::Invalid(_)), "{err}");
    assert!(err.to_string().contains("must be one value of Int64"), "{err}");
}

#[test]
fn a_second_call_reuses_the_store() {
    let scratch = Scratch::new("reuse");
    let cache = scratch.cache(Limits::default());
    cache.get_or_build(&key("reuse"), "csv", |w| fill(w, 10, 10)).unwrap();
    let again = cache
        .get_or_build(&key("reuse"), "csv", |_| panic!("built twice"))
        .unwrap();
    assert_eq!(again.origin, Origin::Reused);
    assert_eq!(again.store.root().rows(), 10);
}

fn refused(limits: Limits, build: impl FnOnce(&mut ooxml_data::StoreWriter) -> Result<(), DataError>) -> DataError {
    let scratch = Scratch::new("limits");
    let cache = scratch.cache(limits);
    let err = cache.get_or_build(&key("limits"), "csv", build).unwrap_err();
    // Nothing is kept of a refused export, but the lock file.
    assert_eq!(scratch.files(), [format!("{}.lock", key("limits").stem())]);
    err
}

#[test]
fn limits_are_refused_by_name_never_cut() {
    let rows = refused(
        Limits {
            max_rows: 1500,
            ..Limits::default()
        },
        |w| fill(w, 2000, 1000),
    );
    assert!(
        matches!(
            rows,
            DataError::Limit {
                limit: "max_rows",
                max: 1500,
                found: 2000,
                ..
            }
        ),
        "{rows}"
    );
    assert_eq!(rows.to_string(), "max_rows is 1500, and the export has 2000");

    let columns = refused(
        Limits {
            max_columns: 11,
            ..Limits::default()
        },
        |w| fill(w, 10, 10),
    );
    assert!(
        matches!(
            columns,
            DataError::Limit {
                limit: "max_columns",
                max: 11,
                found: 12,
                ..
            }
        ),
        "{columns}"
    );

    // The longest note is "made-up note number 9 about nothing in particular", 49 bytes.
    let field = refused(
        Limits {
            max_field_bytes: 48,
            ..Limits::default()
        },
        |w| fill(w, 10, 10),
    );
    assert!(
        matches!(
            field,
            DataError::Limit {
                limit: "max_field_bytes",
                max: 48,
                found: 49,
                ..
            }
        ),
        "{field}"
    );
}

#[test]
fn the_writer_is_used_in_order_with_fitting_columns() {
    let no_schema = refused(Limits::default(), |w| w.push_chunk(vec![]));
    assert!(matches!(no_schema, DataError::Invalid(_)), "{no_schema}");
    let twice = refused(Limits::default(), |w| {
        w.begin(schema())?;
        w.begin(schema())
    });
    assert!(matches!(twice, DataError::Invalid(_)), "{twice}");
    let wrong_type = refused(Limits::default(), |w| {
        w.begin(Schema::new(vec![Field::new("n", DataType::Int64, false)]))?;
        w.push_chunk(vec![Arc::new(Float64Array::from(vec![1.0]))])
    });
    assert!(matches!(wrong_type, DataError::Arrow(_)), "{wrong_type}");
    let empty = refused(Limits::default(), |w| {
        w.begin(Schema::new(vec![Field::new("n", DataType::Int64, false)]))?;
        w.push_chunk(vec![Arc::new(Int64Array::from(Vec::<i64>::new()))])
    });
    assert!(matches!(empty, DataError::Invalid(_)), "{empty}");
}

#[test]
fn a_damaged_file_is_refused_and_rebuilt() {
    let scratch = Scratch::new("damaged");
    let cache = scratch.cache(Limits::default());
    let path = cache
        .get_or_build(&key("damaged"), "csv", |w| fill(w, 100, 50))
        .unwrap()
        .store
        .path()
        .to_path_buf();
    let whole = std::fs::read(&path).unwrap();

    std::fs::write(&path, &whole[..whole.len() - 1]).unwrap();
    assert!(matches!(Store::open(&path), Err(DataError::Corrupt { .. })));
    let mut other_version = whole.clone();
    other_version[8] = 9;
    std::fs::write(&path, &other_version).unwrap();
    assert!(matches!(Store::open(&path), Err(DataError::Corrupt { .. })));

    // A damaged chunk is refused when read, not at open.
    let mut bad_chunk = whole.clone();
    let at = format::HEADER_LEN as usize + 24;
    bad_chunk[at..at + 16].fill(0xff);
    std::fs::write(&path, &bad_chunk).unwrap();
    let store = Store::open(&path).unwrap();
    assert!(store.root().read_column_chunk(0, 0).is_err());
    drop(store);

    std::fs::write(&path, &whole[..whole.len() - 1]).unwrap();
    let rebuilt = cache
        .get_or_build(&key("damaged"), "csv", |w| fill(w, 100, 50))
        .unwrap();
    assert_eq!(rebuilt.origin, Origin::Built);
    assert_eq!(std::fs::read(&path).unwrap(), whole);
}

#[test]
fn a_file_of_another_key_is_not_reused() {
    let scratch = Scratch::new("other-key");
    let cache = scratch.cache(Limits::default());
    let theirs = cache
        .get_or_build(&key("theirs"), "csv", |w| fill(w, 10, 10))
        .unwrap()
        .store
        .path()
        .to_path_buf();
    std::fs::copy(&theirs, cache.path_of(&key("ours"))).unwrap();
    assert!(cache.open(&key("ours")).unwrap().is_none());
    let ours = cache.get_or_build(&key("ours"), "csv", |w| fill(w, 20, 10)).unwrap();
    assert_eq!((ours.origin, ours.store.root().rows()), (Origin::Built, 20));
}

#[test]
fn threads_read_one_store_through_one_cache() {
    let scratch = Scratch::new("threads");
    let cache = scratch.cache(Limits::default());
    let store = Arc::new(
        cache
            .get_or_build(&key("threads"), "csv", |w| fill(w, 8000, 1000))
            .unwrap()
            .store,
    );
    let chunks = Arc::new(ChunkCache::from_limits(&Limits::default()));
    let sum = |store: &Store, chunks: &ChunkCache| -> i64 {
        (0..store.root().chunk_rows().len())
            .map(|k| {
                let ids = store.root().column_chunk(0, k, chunks).unwrap();
                ids.as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .values()
                    .iter()
                    .sum::<i64>()
            })
            .sum()
    };
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let (store, chunks) = (store.clone(), chunks.clone());
            std::thread::spawn(move || sum(&store, &chunks))
        })
        .collect();
    for handle in handles {
        assert_eq!(handle.join().unwrap(), (0..8000).sum::<i64>());
    }
    assert!(chunks.used_bytes() > 0);
    let kept = chunks.used_bytes();
    sum(&store, &chunks);
    assert_eq!(chunks.used_bytes(), kept);
    assert!(store.root().column_chunk(0, 0, &chunks).unwrap().len() == 1000);
}
