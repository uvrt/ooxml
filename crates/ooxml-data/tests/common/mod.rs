//! A made-up table built in code (no parsing), and scratch directories, for the tests.
#![allow(dead_code, clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use arrow_array::types::Int32Type;
use arrow_array::*;
use arrow_schema::{DataType, Field, Schema, TimeUnit};
use ooxml_data::{CacheDir, ContentHasher, ContentKey, Limits};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// A directory of its own under the system's temporary directory, removed when dropped.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ooxml-data-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn cache(&self, limits: Limits) -> CacheDir {
        CacheDir::new(self.0.join("cache"), limits).unwrap()
    }

    pub fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.0.join("cache"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The key of a made-up export `name`.
pub fn key(name: &str) -> ContentKey {
    let mut hasher = ContentHasher::new("made-up", &Limits::default());
    hasher.update(name.as_bytes()).unwrap();
    hasher.finish()
}

fn text() -> DataType {
    DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8))
}

/// Twelve columns: numbers, dates, a flag and four dictionary-encoded texts of growing
/// cardinality.
pub fn schema() -> Schema {
    Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("qty", DataType::Int64, true),
        Field::new("price", DataType::Float64, true),
        Field::new("amount", DataType::Float64, true),
        Field::new("day", DataType::Date32, true),
        Field::new("at", DataType::Timestamp(TimeUnit::Millisecond, None), true),
        Field::new("flag", DataType::Boolean, true),
        Field::new("region", text(), true),
        Field::new("product", text(), true),
        Field::new("customer", text(), true),
        Field::new("note", text(), true),
        Field::new("ratio", DataType::Float64, true),
    ])
}

/// A deterministic xorshift generator.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn texts(values: impl Iterator<Item = String>) -> ArrayRef {
    let values: Vec<String> = values.collect();
    Arc::new(
        values
            .iter()
            .map(String::as_str)
            .collect::<DictionaryArray<Int32Type>>(),
    )
}

/// Rows `start..start + n` of the made-up table.
pub fn chunk(start: usize, n: usize, rng: &mut Rng) -> Vec<ArrayRef> {
    let rows = start..start + n;
    vec![
        Arc::new(Int64Array::from_iter_values(rows.clone().map(|i| i as i64))),
        Arc::new(Int64Array::from_iter_values((0..n).map(|_| (rng.next() % 1000) as i64))),
        Arc::new(Float64Array::from_iter_values(
            (0..n).map(|_| (rng.next() % 100_000) as f64 / 100.0),
        )),
        Arc::new(Float64Array::from_iter_values(
            (0..n).map(|_| (rng.next() % 10_000_000) as f64 / 100.0),
        )),
        Arc::new(Date32Array::from_iter_values(
            (0..n).map(|_| 19_000 + (rng.next() % 2000) as i32),
        )),
        Arc::new(TimestampMillisecondArray::from_iter_values(
            (0..n).map(|_| 1_700_000_000_000 + (rng.next() % 10_000_000_000) as i64),
        )),
        Arc::new(BooleanArray::from_iter(
            (0..n).map(|_| Some(rng.next().is_multiple_of(2))),
        )),
        texts((0..n).map(|_| format!("region-{:02}", rng.next() % 50))),
        texts((0..n).map(|_| format!("product-{:05}", rng.next() % 5000))),
        texts((0..n).map(|_| format!("customer-{:07}@example.invalid", rng.next() % 400_000))),
        texts(rows.map(|i| format!("made-up note number {i} about nothing in particular"))),
        Arc::new(Float64Array::from_iter((0..n).map(|_| {
            let r = rng.next();
            (!r.is_multiple_of(10)).then(|| (r % 1000) as f64 / 1000.0)
        }))),
    ]
}

/// Writes `rows` rows of the made-up table in chunks of `chunk_rows`.
pub fn fill(writer: &mut ooxml_data::StoreWriter, rows: usize, chunk_rows: usize) -> Result<(), ooxml_data::DataError> {
    writer.begin(schema())?;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut start = 0;
    while start < rows {
        let n = chunk_rows.min(rows - start);
        writer.push_chunk(chunk(start, n, &mut rng))?;
        start += n;
    }
    Ok(())
}
