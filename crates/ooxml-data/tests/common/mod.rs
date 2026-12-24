//! A made-up table built in code (no parsing), and scratch directories, for the tests.
#![allow(dead_code, clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use arrow_array::types::Int32Type;
use arrow_array::*;
use arrow_schema::{DataType, Field, Schema, TimeUnit};
use ooxml_data::{CacheDir, ContentHasher, ContentKey, Limits, Table};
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
            (!r.is_multiple_of(10)).then_some((r % 1000) as f64 / 1000.0)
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

/// One made-up export row, as the columns of `schema` would print it: id, qty, price,
/// amount, day, at, flag, region, product, customer, note, ratio (blank one time in ten).
fn export_row(i: usize, rng: &mut Rng) -> [String; 12] {
    let day = 19_000 + rng.next() % 2000;
    let (y, m, d) = civil(day as i64);
    let secs = 1_700_000_000 + rng.next() % 10_000_000;
    let (sy, sm, sd) = civil((secs / 86_400) as i64);
    let s = secs % 86_400;
    let r = rng.next();
    [
        i.to_string(),
        (rng.next() % 1000).to_string(),
        format!("{:.2}", (rng.next() % 100_000) as f64 / 100.0),
        format!("{:.2}", (rng.next() % 10_000_000) as f64 / 100.0),
        format!("{y:04}-{m:02}-{d:02}"),
        format!(
            "{sy:04}-{sm:02}-{sd:02}T{:02}:{:02}:{:02}",
            s / 3600,
            s / 60 % 60,
            s % 60
        ),
        rng.next().is_multiple_of(2).to_string(),
        format!("region-{:02}", rng.next() % 50),
        format!("product-{:05}", rng.next() % 5000),
        format!("customer-{:07}@example.invalid", rng.next() % 400_000),
        format!("made-up note, number {i}, about \"nothing\" in particular"),
        if r.is_multiple_of(10) {
            String::new()
        } else {
            format!("{}", (r % 1000) as f64 / 1000.0)
        },
    ]
}

/// The made-up export's header.
pub const EXPORT_HEADER: [&str; 12] = [
    "id", "qty", "price", "amount", "day", "at", "flag", "region", "product", "customer", "note", "ratio",
];

/// Writes `rows` rows of the made-up export as CSV, with its header.
pub fn write_csv(out: &mut impl std::io::Write, rows: usize) {
    writeln!(out, "{}", EXPORT_HEADER.join(",")).unwrap();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for i in 0..rows {
        let row = export_row(i, &mut rng);
        let quoted: Vec<String> = row
            .iter()
            .map(|f| {
                if f.contains([',', '"']) {
                    format!("\"{}\"", f.replace('"', "\"\""))
                } else {
                    f.clone()
                }
            })
            .collect();
        writeln!(out, "{}", quoted.join(",")).unwrap();
    }
}

/// Writes `rows` rows of the made-up export as NDJSON, numbers as numbers.
pub fn write_ndjson(out: &mut impl std::io::Write, rows: usize) {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for i in 0..rows {
        let row = export_row(i, &mut rng);
        let fields: Vec<String> = EXPORT_HEADER
            .iter()
            .zip(&row)
            .enumerate()
            .map(|(k, (name, value))| match k {
                0..=3 | 11 if !value.is_empty() => format!("\"{name}\":{value}"),
                6 => format!("\"{name}\":{value}"),
                _ => format!("\"{name}\":{}", serde_json_string(value)),
            })
            .collect();
        writeln!(out, "{{{}}}", fields.join(",")).unwrap();
    }
}

/// `parents` made-up network security groups as NDJSON: each with 2 to 6 rules (objects,
/// each with 1 to 3 ports) and 1 to 3 tags. A rule's ports are a grandchild table.
pub fn write_nested_ndjson(out: &mut impl std::io::Write, parents: usize) {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let regions = ["westeurope", "northeurope", "eastus", "westus2"];
    for i in 0..parents {
        let rules: Vec<String> =
            (0..2 + rng.next() % 5)
                .map(|r| {
                    let ports: Vec<String> = (0..1 + rng.next() % 3)
                        .map(|_| (rng.next() % 65_536).to_string())
                        .collect();
                    format!(
                    "{{\"name\":\"rule-{r}\",\"priority\":{},\"access\":\"{}\",\"direction\":\"{}\",\"ports\":[{}]}}",
                    100 + r * 10,
                    if rng.next().is_multiple_of(4) { "Deny" } else { "Allow" },
                    if rng.next().is_multiple_of(2) { "Inbound" } else { "Outbound" },
                    ports.join(",")
                )
                })
                .collect();
        let tags: Vec<String> = (0..1 + rng.next() % 3)
            .map(|t| format!("\"team-{}\"", (i + t as usize) % 40))
            .collect();
        writeln!(
            out,
            "{{\"id\":\"nsg-{i}\",\"properties\":{{\"region\":\"{}\",\"rules\":[{}]}},\"tags\":[{}]}}",
            regions[i % regions.len()],
            rules.join(","),
            tags.join(",")
        )
        .unwrap();
    }
}

/// The header of the made-up export written for a locale with a decimal comma.
pub const LOCALE_HEADER: [&str; 8] = ["id", "name", "amount", "share", "day", "at", "count", "seen"];

/// `rows` made-up rows as a European spreadsheet exports them: `;` between fields, amounts
/// with a decimal comma and `.` groups (`1.234,56`), percentages (`12,5 %`), dates day first
/// (`31/12/2026`), timestamps day first (`31.12.2026 13:45`), and ISO timestamps with two
/// offsets.
pub fn write_locale_csv(out: &mut impl std::io::Write, rows: usize) {
    writeln!(out, "{}", LOCALE_HEADER.join(";")).unwrap();
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for i in 0..rows {
        let cents = rng.next() % 1_000_000_000;
        let (whole, cents) = (cents / 100, cents % 100);
        let (mut grouped, mut rest) = (String::new(), whole);
        loop {
            let group = rest % 1000;
            rest /= 1000;
            grouped = match rest {
                0 => format!("{group}{grouped}"),
                _ => format!(".{group:03}{grouped}"),
            };
            if rest == 0 {
                break;
            }
        }
        let share = rng.next() % 1000;
        let (d, m, y) = (1 + rng.next() % 28, 1 + rng.next() % 12, 2000 + rng.next() % 27);
        let (h, min) = (rng.next() % 24, rng.next() % 60);
        let offset = if rng.next().is_multiple_of(2) {
            "+01:00"
        } else {
            "+02:00"
        };
        writeln!(
            out,
            "{i};item {};{grouped},{cents:02};{},{} %;{d:02}/{m:02}/{y};{d:02}.{m:02}.{y} {h:02}:{min:02};{};{y}-{m:02}-{d:02}T{h:02}:{min:02}:00{offset}",
            i % 977,
            share / 10,
            share % 10,
            rng.next() % 100_000,
        )
        .unwrap();
    }
}

/// `rows` made-up resources as CSV, like a Resource Graph export: an id, a type and a
/// region, and a `properties` column of JSON. Nine rows in ten hold an object (a SKU, 1 to
/// 4 rules, each with 1 to 3 ports, and 0 to 2 tags); every tenth an array of 1 to 3 scopes.
pub fn write_csv_with_json(out: &mut impl std::io::Write, rows: usize) {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let regions = ["westeurope", "northeurope", "eastus", "westus2"];
    writeln!(out, "id,type,location,properties").unwrap();
    for i in 0..rows {
        let json = if i % 10 == 9 {
            let scopes: Vec<String> = (0..1 + rng.next() % 3)
                .map(|s| format!("\"/subscriptions/{}/rg-{s}\"", i % 97))
                .collect();
            format!("[{}]", scopes.join(","))
        } else {
            let rules: Vec<String> = (0..1 + rng.next() % 4)
                .map(|r| {
                    let ports: Vec<String> = (0..1 + rng.next() % 3)
                        .map(|_| (rng.next() % 65_536).to_string())
                        .collect();
                    let access = if rng.next().is_multiple_of(4) { "Deny" } else { "Allow" };
                    format!(
                        "{{\"name\":\"rule-{r}\",\"priority\":{},\"access\":\"{access}\",\"ports\":[{}]}}",
                        100 + r * 10,
                        ports.join(",")
                    )
                })
                .collect();
            let tags: Vec<String> = (0..rng.next() % 3)
                .map(|t| format!("\"team-{}\"", (i + t as usize) % 40))
                .collect();
            format!(
                "{{\"sku\":{{\"name\":\"Standard\",\"tier\":{}}},\"provisioned\":{},\"rules\":[{}],\"tags\":[{}]}}",
                1 + rng.next() % 3,
                rng.next().is_multiple_of(2),
                rules.join(","),
                tags.join(",")
            )
        };
        writeln!(
            out,
            "res-{i},microsoft.network/networksecuritygroups,{},\"{}\"",
            regions[i % regions.len()],
            json.replace('"', "\"\"")
        )
        .unwrap();
    }
}

fn serde_json_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Year, month and day of a day count since 1970-01-01.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// A text column of `table`, all its chunks.
pub fn text_values(table: &Table, column: usize) -> Vec<Option<String>> {
    use arrow_array::cast::AsArray;
    let mut out = Vec::new();
    for chunk in 0..table.chunk_rows().len() {
        let array = table.read_column_chunk(column, chunk).unwrap();
        let dict = array.as_dictionary::<Int32Type>();
        let words = dict.values().as_any().downcast_ref::<StringArray>().unwrap();
        out.extend(
            dict.keys()
                .iter()
                .map(|k| k.map(|k| words.value(k as usize).to_owned())),
        );
    }
    out
}

/// An integer column of `table`, all its chunks.
pub fn ints(table: &Table, column: usize) -> Vec<Option<i64>> {
    use arrow_array::cast::AsArray;
    let mut out = Vec::new();
    for chunk in 0..table.chunk_rows().len() {
        let array = table.read_column_chunk(column, chunk).unwrap();
        out.extend(array.as_primitive::<arrow_array::types::Int64Type>().iter());
    }
    out
}
