//! Exports written for a locale (step 4): the delimiter found, numbers with a decimal comma
//! and groups, dates day or month first, each column read one way decided on all its
//! values, the host's locale for a column that reads both ways, and a schema over what is
//! detected. Made-up exports only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use arrow_array::cast::AsArray;
use arrow_array::types::{Date32Type, Float64Type, Int64Type, Time64MicrosecondType, TimestampMicrosecondType};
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
    assert!(Import::new(Format::Csv).recipe().starts_with("import rules 7;"));
}

/// Every value reads both ways: `1,234` and `03/04/2026`.
const AMBIGUOUS: &str = "n,day\n\"1,234\",03/04/2026\n12,04/04/2026\n";

#[test]
fn an_ambiguous_file_reads_three_ways() {
    let scratch = Scratch::new("locale-ambiguous");
    let cache = scratch.cache(Limits::default());
    // No user locale (the host's en-US default is none): both columns are text, reported.
    let plain = csv(&cache, AMBIGUOUS, &Import::new(Format::Csv)).unwrap();
    let root = plain.store.root();
    assert!(types(root).iter().all(|t| matches!(t, DataType::Dictionary(..))));
    assert_eq!(text_values(root, 0), [Some("1,234".to_owned()), Some("12".to_owned())]);
    let n = &plain.report.readings[0];
    assert_eq!((n.decimal, n.decimal_by), (None, None));
    let a = &n.ambiguous[0];
    assert_eq!((a.axis.as_str(), a.record, a.value.as_str()), ("decimal", 1, "1,234"));
    assert_eq!(a.allows, [".", ","]);
    assert_eq!(plain.report.readings[1].ambiguous[0].value, "03/04/2026");

    // The user's locale, given: nl-NL reads day first with a decimal comma, en-US month
    // first with a point, each under its own key, reported as the locale's.
    let user = |locale: Locale| Import {
        user_locale: Some(locale),
        ..Import::new(Format::Csv)
    };
    let nl = csv(&cache, AMBIGUOUS, &user(dutch())).unwrap();
    let root = nl.store.root();
    assert_eq!(floats(root, 0), [Some(1.234), Some(12.0)]);
    assert_eq!(days(root, 1), [Some(APR_3), Some(APR_3 + 1)]);
    let day = &nl.report.readings[1];
    assert_eq!(
        (day.date_order_by, day.date_order_from.as_deref()),
        (Some(ReadBy::Locale), Some("nl-NL"))
    );
    assert_eq!(day.ambiguous.len(), 1);
    let us = csv(&cache, AMBIGUOUS, &user(Locale::default())).unwrap();
    let root = us.store.root();
    assert_eq!(ints(root, 0), [Some(1234), Some(12)]);
    assert_eq!(days(root, 1), [Some(MAR_4), Some(APR_3 + 1)]);
    assert_eq!(us.report.readings[0].decimal_from.as_deref(), Some("en-US"));
    let keys = [&plain.key, &nl.key, &us.key];
    assert!(keys[0] != keys[1] && keys[1] != keys[2] && keys[0] != keys[2]);
    // The host's locale never decides a value.
    let host = Import {
        locale: dutch(),
        ..Import::new(Format::Csv)
    };
    let host = csv(&cache, AMBIGUOUS, &host).unwrap();
    assert!(matches!(types(host.store.root())[1], DataType::Dictionary(..)));
}

#[test]
fn the_export_s_other_columns_settle_an_ambiguous_one() {
    let scratch = Scratch::new("locale-file");
    let cache = scratch.cache(Limits::default());
    // `due` has 13/04: day first, for `day` too; `total` has "1 234,5": a decimal comma.
    let text = "day,due,n,total\n03/04/2026,13/04/2026,\"1,234\",\"1 234,5\"\n";
    let read = csv(&cache, text, &Import::new(Format::Csv)).unwrap();
    let root = read.store.root();
    assert_eq!(days(root, 0), [Some(APR_3)]);
    assert_eq!(floats(root, 2), [Some(1.234)]);
    let day = &read.report.readings[0];
    assert_eq!(
        (day.date_order_by, day.date_order_from.as_deref()),
        (Some(ReadBy::File), Some("due"))
    );
    // Data evidence beats the user's locale: an en-US user still reads day first.
    let us = Import {
        user_locale: Some(Locale::default()),
        ..Import::new(Format::Csv)
    };
    assert_eq!(days(csv(&cache, text, &us).unwrap().store.root(), 0), [Some(APR_3)]);
    // Columns that disagree settle nothing.
    let text = "day,a,b\n03/04/2026,13/04/2026,04/13/2026\n";
    let read = csv(&cache, text, &Import::new(Format::Csv)).unwrap();
    let day = &read.report.readings[0];
    assert!(day.ambiguous[0].file_conflict, "{day:?}");
    assert!(matches!(types(read.store.root())[0], DataType::Dictionary(..)));
    // The import's own ways come first.
    let given = Import {
        decimal: Some('.'),
        date_order: Some(DateOrder::Mdy),
        ..Import::new(Format::Csv)
    };
    let read = csv(&cache, AMBIGUOUS, &given).unwrap();
    assert_eq!(days(read.store.root(), 1), [Some(MAR_4), Some(APR_3 + 1)]);
    assert_eq!(read.report.readings[1].date_order_by, Some(ReadBy::Import));
    // A typed column nothing settles is refused, with the way out.
    let typed = Import {
        schema: vec![ColumnRead {
            as_type: Some(ReadAs::Date),
            ..ColumnRead::new("day")
        }],
        ..Import::new(Format::Csv)
    };
    let err = csv(&cache, AMBIGUOUS, &typed).unwrap_err().to_string();
    assert!(err.contains("03/04/2026") && err.contains("date_order"), "{err}");
}

#[test]
fn times_amounts_and_two_digit_years() {
    let scratch = Scratch::new("locale-more");
    let cache = scratch.cache(Limits::default());
    let text = "at,price,on,code\n10:30,\"$1,234.50\",03/14/68,20260403\n1:15 PM,$3,5 Jan 70,20261231\n";
    let read = csv(&cache, text, &Import::new(Format::Csv)).unwrap();
    let root = read.store.root();
    assert_eq!(
        types(root),
        [
            DataType::Time64(TimeUnit::Microsecond),
            DataType::Float64,
            DataType::Date32,
            DataType::Int64
        ]
    );
    assert_eq!(floats(root, 1), [Some(1234.5), Some(3.0)]);
    // POSIX's window: 68 is 2068, 70 is 1970.
    assert_eq!(days(root, 2), [Some(35_867), Some(4)]);
    let r = &read.report.readings;
    assert_eq!(
        r.iter().find(|r| r.column == "price").unwrap().currency.as_deref(),
        Some("$")
    );
    assert_eq!(
        r.iter().find(|r| r.column == "on").unwrap().two_digit_years_from,
        Some(1969)
    );
    assert_eq!(
        r.iter().find(|r| r.column == "code").unwrap().date_hint,
        Some(ReadAs::Date)
    );
    // A schema moves the window and reads YYYYMMDD as dates.
    let schema = Import {
        schema: vec![
            ColumnRead {
                two_digit_years_from: Some(1950),
                ..ColumnRead::new("on")
            },
            ColumnRead {
                as_type: Some(ReadAs::Date),
                ..ColumnRead::new("code")
            },
        ],
        ..Import::new(Format::Csv)
    };
    let read = csv(&cache, text, &schema).unwrap();
    let root = read.store.root();
    assert_eq!(days(root, 2)[0], Some(-658));
    assert_eq!(days(root, 3), [Some(APR_3), Some(20_818)]);
}

#[test]
fn a_sep_line_says_the_delimiter() {
    let scratch = Scratch::new("locale-sep");
    let cache = scratch.cache(Limits::default());
    let text = "sep=;\r\na;b\r\n1,5;x\r\n2;y;z\r\n";
    let wide = csv(&cache, text, &Import::new(Format::Csv)).unwrap();
    // The sep line is not a record: the wide record is record 2, its extra field a column.
    assert_eq!(
        (wide.report.extra_rows, wide.report.extra_records.as_slice()),
        (1, &[2][..])
    );
    assert_eq!(wide.store.root().schema().field(2).name(), "_extra1");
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
    let DataError::NotOfType { at, unfit, why } = err else {
        panic!("{err:?}")
    };
    let values = unfit.values;
    assert_eq!((at.line, at.record, at.column), (Some(4), Some(3), Some(1)));
    assert_eq!(values, ["n/a"]);
    assert!(
        why.contains("\"n/a\" (record 3)")
            && why.contains("blank_values")
            && why.contains("(read with a decimal point)"),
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

/// What Excel for Mac made of each made-up CSV it opened (`csv_open_probe.py`).
const OBSERVED: &str = include_str!("../../ooxml-oracle/excel/observations/csv-open-excel.json");

fn observed() -> serde_json::Value {
    serde_json::from_str(OBSERVED).unwrap()
}

/// A value as Excel stores a cell, or as the import read a one-value column.
#[derive(Debug, PartialEq)]
enum Read {
    Text,
    Bool,
    Number(f64),
    /// Days since 1970.
    Date(i64),
    /// Milliseconds since 1970, wall clock.
    Stamp(i64),
    /// Milliseconds since midnight.
    Time(i64),
}

/// Excel's cell: its type, its value, and whether its number format is a date's or a time's.
fn excel_read(cell: &serde_json::Value) -> Read {
    let value = cell["value"].as_str().unwrap();
    match cell["type"].as_str().unwrap() {
        "b" => Read::Bool,
        "n" => {
            let n: f64 = value.parse().unwrap();
            // The built-in date and time formats: 14 date, 15 d-mmm-yy, 20 h:mm, 22 m/d/yy
            // h:mm, 47 mm:ss.0 (Excel's choice for seconds with a fraction).
            match cell["format"].as_str().unwrap() {
                "builtin 14" | "builtin 15" => Read::Date(n as i64 - 25_569),
                "builtin 20" if n < 1.0 => Read::Time((n * 86_400_000.0).round() as i64),
                "builtin 20" | "builtin 22" | "builtin 47" => {
                    Read::Stamp(((n - 25_569.0) * 86_400_000.0).round() as i64)
                }
                _ => Read::Number(n),
            }
        }
        _ => Read::Text,
    }
}

/// `text`, alone in a CSV column, read as Excel reads a cell under `locale`: the column's
/// reading given by a schema (the locale's decimal mark and date order).
fn ours_read(cache: &CacheDir, text: &str, decimal: char, order: DateOrder) -> Read {
    let import = Import {
        schema: vec![ColumnRead {
            decimal: Some(decimal),
            date_order: Some(order),
            ..ColumnRead::new("v")
        }],
        delimiter: Delimiter::Comma,
        ..Import::new(Format::Csv)
    };
    let quoted = text.replace('"', "\"\"");
    let imported = csv(cache, &format!("v\n\"{quoted}\"\n"), &import).unwrap();
    let root = imported.store.root();
    match root.schema().field(0).data_type() {
        DataType::Boolean => Read::Bool,
        DataType::Int64 => Read::Number(ints(root, 0)[0].unwrap() as f64),
        DataType::Float64 => Read::Number(floats(root, 0)[0].unwrap()),
        DataType::Date32 => Read::Date(i64::from(days(root, 0)[0].unwrap())),
        DataType::Timestamp(..) => Read::Stamp(micros(root, 0)[0].unwrap() / 1000),
        DataType::Time64(_) => {
            let array = root.read_column_chunk(0, 0).unwrap();
            Read::Time(array.as_primitive::<Time64MicrosecondType>().value(0) / 1000)
        }
        _ => Read::Text,
    }
}

/// The values where the import reads otherwise than Excel's cell, on purpose, and why.
const DIFFERENT: &[(&str, &str)] = &[
    (
        "3.4.2026",
        "a date with points is read in the column's order: exports from such locales write it",
    ),
    (
        "03.04.2026",
        "a date with points is read in the column's order: exports from such locales write it",
    ),
    (
        "2026-04-03T13:45:00",
        "ISO 8601 / RFC 3339 with a T is a timestamp: Excel opens it as text",
    ),
    (
        "2026-04-03T13:45:00+02:00",
        "ISO 8601 / RFC 3339 with a T is a timestamp: Excel opens it as text",
    ),
    (
        "03/04/50",
        "two-digit years: POSIX's window (69-99 1900s, 00-68 2000s); Excel for Mac reads 50-99 as 1900s",
    ),
    (
        " 03/04/2026 ",
        "white space around a value that is not text is not part of it (CSVW); Excel keeps the text",
    ),
];

#[test]
fn each_value_reads_as_excel_reads_its_cell() {
    let observed = observed();
    let scratch = Scratch::new("locale-excel-values");
    let cache = scratch.cache(Limits::default());
    // Excel for Mac reads a CSV's values with a decimal point and month first under every
    // locale it was started in (the observations say so); the decimal comma and day-first
    // readings are Windows' and could not be measured.
    for (locale, found) in observed["locales"].as_object().unwrap() {
        for cell in found["values"].as_array().unwrap() {
            let text = cell["text"].as_str().unwrap();
            if DIFFERENT.iter().any(|(t, _)| *t == text) {
                continue;
            }
            let excel = excel_read(cell);
            let ours = ours_read(&cache, text, '.', DateOrder::Mdy);
            assert_eq!(ours, excel, "{text:?} under {locale}");
        }
    }
    // Every difference is one Excel shows.
    let en_us = observed["locales"]["en_US"]["values"].as_array().unwrap();
    for (text, why) in DIFFERENT {
        let cell = en_us.iter().find(|c| c["text"] == *text).unwrap();
        assert_ne!(
            ours_read(&cache, text, '.', DateOrder::Mdy),
            excel_read(cell),
            "{text}: {why}"
        );
    }
}

#[test]
fn excel_splits_on_one_separator_and_reads_each_cell_alone() {
    let observed = observed();
    let scratch = Scratch::new("locale-excel-split");
    let cache = scratch.cache(Limits::default());
    for (locale, found) in observed["locales"].as_object().unwrap() {
        // A `sep=` line splits under every locale, as here.
        assert_eq!(found["sep_line"]["C2"]["value"], "3", "{locale}");
        // Excel splits on one separator (the system's): never on all three. The import
        // finds the delimiter in the data, so each file splits.
        let split = ["comma", "semicolon", "tab"]
            .iter()
            .filter(|f| found[**f].get("C2").is_some())
            .count();
        assert!(split <= 1, "{locale}");
        // Excel reads each cell on its own: 03/04/2026 a date, 13/04/2026 text.
        assert_eq!(found["per_cell"]["A2"]["type"], "s", "{locale}");
    }
    for text in ["a,b,c\n1,2,3\n", "a;b;c\n1;2;3\n", "a\tb\tc\n1\t2\t3\n"] {
        let imported = csv(&cache, text, &Import::new(Format::Csv)).unwrap();
        assert_eq!(imported.store.root().schema().fields().len(), 3, "{text:?}");
    }
    // The import reads a column one way: both are day first.
    let imported = csv(&cache, "d\n03/04/2026\n13/04/2026\n", &Import::new(Format::Csv)).unwrap();
    assert_eq!(days(imported.store.root(), 0), [Some(APR_3), Some(APR_13)]);
}
