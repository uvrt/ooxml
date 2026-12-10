//! Exports written for a locale (step 4): the delimiter found, numbers with a decimal comma
//! and groups, dates day or month first, each column read one way decided on all its
//! values, the host's locale for a column that reads both ways, and a schema over what is
//! detected. Made-up exports only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use arrow_array::cast::AsArray;
use arrow_array::types::{Date32Type, Float64Type, Int64Type, TimestampMicrosecondType};
use arrow_schema::{DataType, TimeUnit};
use common::{text_values, Scratch};
use ooxml_data::{
    CacheDir, ColumnRead, DataError, DateOrder, Delimiter, DelimiterBy, Format, Import, Imported, Limits, Origin,
    ReadAs, ReadBy, Table,
};
use ooxml_numfmt::Locale;

fn csv(cache: &CacheDir, text: &str, import: &Import) -> Result<Imported, DataError> {
    cache.import_reader(text.as_bytes(), import)
}

fn types(table: &Table) -> Vec<DataType> {
    table.schema().fields().iter().map(|f| f.data_type().clone()).collect()
}

fn floats(table: &Table, column: usize) -> Vec<Option<f64>> {
    let array = table.read_column_chunk(column, 0).unwrap();
    array.as_primitive::<Float64Type>().iter().collect()
}

fn ints(table: &Table, column: usize) -> Vec<Option<i64>> {
    let array = table.read_column_chunk(column, 0).unwrap();
    array.as_primitive::<Int64Type>().iter().collect()
}

fn days(table: &Table, column: usize) -> Vec<Option<i32>> {
    let array = table.read_column_chunk(column, 0).unwrap();
    array.as_primitive::<Date32Type>().iter().collect()
}

fn micros(table: &Table, column: usize) -> Vec<Option<i64>> {
    let array = table.read_column_chunk(column, 0).unwrap();
    array.as_primitive::<TimestampMicrosecondType>().iter().collect()
}

/// Days since 1970 of 2026-04-03, 2026-03-04 and 2026-04-13.
const APR_3: i32 = 20_546;
const MAR_4: i32 = 20_516;
const APR_13: i32 = 20_556;

fn dutch() -> Locale {
    Locale::new(',', '.', "dmy", "nl-NL", ';').unwrap()
}

/// A European export: `;`, decimal commas with groups, percentages, dates day first.
const EUROPEAN: &str = "id;amount;share;day;at\n\
1;1.234,56;12,5 %;03/04/2026;03.04.2026 13:45\n\
2;-7,5;3 %;13/04/2026;13.04.2026 08:00\n\
3;;;;\n";

#[test]
fn a_european_export_reads_for_en_us_hosts_too() {
    let scratch = Scratch::new("locale-european");
    let cache = scratch.cache(Limits::default());
    let imported = csv(&cache, EUROPEAN, &Import::new(Format::Csv)).unwrap();
    let root = imported.store.root();
    assert_eq!(
        (imported.report.delimiter, imported.report.delimiter_by),
        (Some(';'), Some(DelimiterBy::Detected))
    );
    let stamp = DataType::Timestamp(TimeUnit::Microsecond, None);
    assert_eq!(
        types(root),
        [
            DataType::Int64,
            DataType::Float64,
            DataType::Float64,
            DataType::Date32,
            stamp
        ]
    );
    assert_eq!(floats(root, 1), [Some(1234.56), Some(-7.5), None]);
    assert_eq!(floats(root, 2), [Some(0.125), Some(0.03), None]);
    // 13/04 is day first only, so the column is, and 03/04 is 3 April.
    assert_eq!(days(root, 3), [Some(APR_3), Some(APR_13), None]);
    assert_eq!(
        micros(root, 4)[0],
        Some(i64::from(APR_3) * 86_400_000_000 + (13 * 60 + 45) * 60_000_000)
    );
    let readings = &imported.report.readings;
    let amount = readings.iter().find(|r| r.column == "amount").unwrap();
    assert_eq!(
        (amount.decimal, amount.decimal_by, amount.table.as_str()),
        (Some(','), Some(ReadBy::Data), "root")
    );
    assert!(readings.iter().find(|r| r.column == "share").unwrap().percent);
    let day = readings.iter().find(|r| r.column == "day").unwrap();
    assert_eq!(
        (day.date_order, day.date_order_by),
        (Some(DateOrder::Dmy), Some(ReadBy::Data))
    );
    assert!(day.ambiguous.is_empty());
    assert!(!readings.iter().any(|r| r.column == "id"));
    // A reuse reports the same.
    let again = csv(&cache, EUROPEAN, &Import::new(Format::Csv)).unwrap();
    assert_eq!(again.origin, Origin::Reused);
    assert_eq!(again.report, imported.report);
    assert!(Import::new(Format::Csv).recipe().starts_with("import rules 4;"));
}

/// Every value reads both ways: `1,234` and `03/04/2026`.
const AMBIGUOUS: &str = "n,day\n\"1,234\",03/04/2026\n12,04/04/2026\n";

#[test]
fn a_column_that_reads_both_ways_is_read_the_locale_s_way_and_reported() {
    let scratch = Scratch::new("locale-ambiguous");
    let cache = scratch.cache(Limits::default());
    let us = csv(&cache, AMBIGUOUS, &Import::new(Format::Csv)).unwrap();
    let root = us.store.root();
    assert_eq!(ints(root, 0), [Some(1234), Some(12)]);
    assert_eq!(days(root, 1), [Some(MAR_4), Some(APR_3 + 1)]);
    let n = &us.report.readings[0];
    assert_eq!((n.decimal, n.decimal_by), (Some('.'), Some(ReadBy::Locale)));
    assert_eq!(
        (
            n.ambiguous[0].axis.as_str(),
            n.ambiguous[0].record,
            n.ambiguous[0].value.as_str()
        ),
        ("decimal", 1, "1,234")
    );
    let day = &us.report.readings[1];
    assert_eq!(
        (day.date_order, day.date_order_by),
        (Some(DateOrder::Mdy), Some(ReadBy::Locale))
    );
    assert_eq!(day.ambiguous[0].value, "03/04/2026");

    // A Dutch host reads them the other way, under its own key.
    let nl = Import {
        locale: dutch(),
        ..Import::new(Format::Csv)
    };
    let dutch = csv(&cache, AMBIGUOUS, &nl).unwrap();
    assert_ne!(dutch.key, us.key);
    let root = dutch.store.root();
    assert_eq!(floats(root, 0), [Some(1.234), Some(12.0)]);
    assert_eq!(days(root, 1), [Some(APR_3), Some(APR_3 + 1)]);
}

#[test]
fn a_sep_line_says_the_delimiter() {
    let scratch = Scratch::new("locale-sep");
    let cache = scratch.cache(Limits::default());
    let text = "sep=;\r\na;b\r\n1,5;x\r\n2;y;z\r\n";
    let err = csv(&cache, text, &Import::new(Format::Csv)).unwrap_err();
    // The sep line is not a record: the wide record is on line 4.
    let DataError::Malformed { at, .. } = err else {
        panic!("{err:?}")
    };
    assert_eq!((at.line, at.record), (Some(4), Some(2)));
    let imported = csv(&cache, "sep=;\na;b\n1,5;x\n", &Import::new(Format::Csv)).unwrap();
    assert_eq!(imported.report.delimiter_by, Some(DelimiterBy::SepLine));
    assert_eq!(floats(imported.store.root(), 0), [Some(1.5)]);
    // A given delimiter is the delimiter.
    let given = Import {
        delimiter: Delimiter::Comma,
        ..Import::new(Format::Csv)
    };
    let one = csv(&cache, "a;b\n1;2\n", &given).unwrap();
    assert_eq!(one.store.root().schema().fields().len(), 1);
    assert_eq!(one.report.delimiter_by, Some(DelimiterBy::Given));
    assert_eq!(text_values(one.store.root(), 0), [Some("1;2".to_owned())]);
}

#[test]
fn a_schema_reads_over_detection() {
    let scratch = Scratch::new("locale-schema");
    let cache = scratch.cache(Limits::default());
    let schema = |rules: Vec<ColumnRead>| Import {
        schema: rules,
        ..Import::new(Format::Csv)
    };
    let decimal = ColumnRead {
        decimal: Some(','),
        ..ColumnRead::new("n")
    };
    let read = csv(&cache, AMBIGUOUS, &schema(vec![decimal])).unwrap();
    assert_eq!(floats(read.store.root(), 0), [Some(1.234), Some(12.0)]);
    assert_eq!(read.report.readings[0].decimal_by, Some(ReadBy::Schema));
    assert!(read.report.readings[0].ambiguous.is_empty());

    // A type, epoch milliseconds: the hint says so first.
    let epoch = "id,at\n1,1775000000000\n2,1775000060000\n";
    let plain = csv(&cache, epoch, &Import::new(Format::Csv)).unwrap();
    assert_eq!(plain.report.readings[0].epoch_hint, Some(ReadAs::EpochMillis));
    let millis = ColumnRead {
        as_type: Some(ReadAs::EpochMillis),
        ..ColumnRead::new("at")
    };
    let read = csv(&cache, epoch, &schema(vec![millis])).unwrap();
    let root = read.store.root();
    assert_eq!(
        root.schema().field(1).data_type(),
        &DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()))
    );
    assert_eq!(
        micros(root, 1),
        [Some(1_775_000_000_000_000), Some(1_775_000_060_000_000)]
    );

    // A value that is not of the type is refused, with where and the way out.
    let float = ColumnRead {
        as_type: Some(ReadAs::Float),
        ..ColumnRead::new("v")
    };
    let err = csv(&cache, "v\n1.5\n2\nn/a\n", &schema(vec![float.clone()])).unwrap_err();
    let DataError::Malformed { at, why } = err else {
        panic!("{err:?}")
    };
    assert_eq!((at.line, at.record, at.column), (Some(4), Some(3), Some(1)));
    assert!(
        why.contains("\"n/a\"") && why.contains("remove the column's as_type"),
        "{why}"
    );
    // Under one reading every value fits: that one.
    let read = csv(&cache, "v\n\"1,5\"\n2\n", &schema(vec![float])).unwrap();
    assert_eq!(floats(read.store.root(), 0), [Some(1.5), Some(2.0)]);

    // A column the export does not have is refused with the ones it has.
    let err = csv(&cache, "a,b\n1,2\n", &schema(vec![ColumnRead::new("c")])).unwrap_err();
    assert!(err.to_string().contains(r#"its columns are "a", "b""#), "{err}");
    let schemas = [schema(vec![]).recipe(), schema(vec![ColumnRead::new("a")]).recipe()];
    assert_ne!(schemas[0], schemas[1]);
}

#[test]
fn offsets_and_json_dates_are_read() {
    let scratch = Scratch::new("locale-json");
    let cache = scratch.cache(Limits::default());
    let ndjson = "{\"at\": \"2026-04-03T10:00:00+02:00\", \"day\": \"13/04/2026\"}\n\
{\"at\": \"2026-04-03T10:00:00-05:30\", \"day\": \"03/04/2026\"}\n";
    let imported = cache
        .import_reader(ndjson.as_bytes(), &Import::new(Format::Json))
        .unwrap();
    let root = imported.store.root();
    assert_eq!(days(root, 1), [Some(APR_13), Some(APR_3)]);
    let at = imported.report.readings.iter().find(|r| r.column == "at").unwrap();
    assert_eq!(at.offsets, ["+02:00", "-05:30"]);
}
