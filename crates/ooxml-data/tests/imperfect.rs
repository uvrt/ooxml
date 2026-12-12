//! Imperfect delimited exports, made up (round 62, B2 and B3): their encodings, lines before
//! the header, extra fields, values the caller names as blanks, and why a column is text.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use arrow_array::cast::AsArray;
use arrow_array::types::Date32Type;
use arrow_schema::DataType;
use common::{ints, text_values, Scratch};
use ooxml_data::{
    CacheDir, ColumnRead, DataError, EncodingBy, Format, Import, Imported, Limits, ReadAs, Table, TextEncoding,
};

fn csv() -> Import {
    Import::new(Format::Csv)
}

fn import(cache: &CacheDir, bytes: &[u8], import: &Import) -> Result<Imported, DataError> {
    cache.import_reader(bytes, import)
}

fn names(table: &Table) -> Vec<String> {
    table.schema().fields().iter().map(|f| f.name().clone()).collect()
}

fn days(table: &Table, column: usize) -> Vec<Option<i32>> {
    let array = table.read_column_chunk(column, 0).unwrap();
    array.as_primitive::<Date32Type>().iter().collect()
}

fn utf16(text: &str, le: bool) -> Vec<u8> {
    text.encode_utf16()
        .flat_map(|u| if le { u.to_le_bytes() } else { u.to_be_bytes() })
        .collect()
}

#[test]
fn exports_in_other_encodings_are_read_and_say_so() {
    let scratch = Scratch::new("imperfect-encodings");
    let cache = scratch.cache(Limits::default());
    let text = "naam\tstad\nJosé\tLiège\nZoë\tÉpinal\n";
    // Excel's "Unicode Text": UTF-16LE with a mark, tab-delimited.
    let mut marked = vec![0xFF, 0xFE];
    marked.extend(utf16(text, true));
    let read = import(&cache, &marked, &csv()).unwrap();
    assert_eq!(read.report.encoding, Some(("UTF-16LE".into(), EncodingBy::Bom)));
    assert_eq!(read.report.delimiter, Some('\t'));
    assert_eq!(
        text_values(read.store.root(), 1),
        [Some("Liège".into()), Some("Épinal".into())]
    );
    // UTF-16BE with no mark: found by its NUL bytes.
    let read = import(&cache, &utf16(text, false), &csv()).unwrap();
    assert_eq!(read.report.encoding, Some(("UTF-16BE".into(), EncodingBy::Detected)));
    assert_eq!(text_values(read.store.root(), 0)[1], Some("Zoë".into()));
    // Not UTF-8: Windows-1252, reported.
    let latin = b"name,price\nCaf\xE9,\x80 3\nCr\xE8me,\x80 4\n";
    let read = import(&cache, latin, &csv()).unwrap();
    assert_eq!(
        read.report.encoding,
        Some(("windows-1252".into(), EncodingBy::Fallback))
    );
    assert_eq!(
        text_values(read.store.root(), 0),
        [Some("Café".into()), Some("Crème".into())]
    );
    // UTF-8 stays unreported.
    let read = import(&cache, "a\né\n".as_bytes(), &csv()).unwrap();
    assert_eq!(read.report.encoding, None);
    // A given encoding: Shift_JIS ("名前" and "東京").
    let sjis = Import {
        encoding: TextEncoding::for_label("shift_jis"),
        ..csv()
    };
    let read = import(&cache, b"\x96\xBC\x91\x4F\n\x93\x8C\x8B\x9E\n", &sjis).unwrap();
    assert_eq!(names(read.store.root()), ["名前"]);
    assert_eq!(text_values(read.store.root(), 0), [Some("東京".into())]);
    assert_eq!(read.report.encoding, Some(("Shift_JIS".into(), EncodingBy::Given)));
    // The encoding is part of the recipe, so of the key.
    assert_ne!(sjis.recipe(), csv().recipe());
    // UTF-16 JSON with a mark (as PowerShell 5 writes it).
    let mut json = vec![0xFF, 0xFE];
    json.extend(utf16("[{\"stad\": \"Liège\"}]", true));
    let read = import(&cache, &json, &Import::new(Format::Json)).unwrap();
    assert_eq!(text_values(read.store.root(), 0), [Some("Liège".into())]);
}

#[test]
fn lines_before_the_header_are_passed_over_and_reported() {
    let scratch = Scratch::new("imperfect-preamble");
    let cache = scratch.cache(Limits::default());
    let export = "Quarterly units by region\nGenerated on 2026-12-01 by the planning tool\n\n\
                  region,units,price\nNorth,5,1.5\nSouth,7,2.25\n";
    let read = import(&cache, export.as_bytes(), &csv()).unwrap();
    let root = read.store.root();
    assert_eq!(names(root), ["region", "units", "price"]);
    assert_eq!(ints(root, 1), [Some(5), Some(7)]);
    assert_eq!(read.report.skipped_lines, 3);
    assert_eq!(
        read.report.skipped,
        [
            "Quarterly units by region",
            "Generated on 2026-12-01 by the planning tool"
        ]
    );
    // A title padded with delimiters, as a spreadsheet saves it.
    let padded = "Units by region,,\n,,\nregion,units,price\nNorth,5,1.5\n";
    let read = import(&cache, padded.as_bytes(), &csv()).unwrap();
    assert_eq!(names(read.store.root()), ["region", "units", "price"]);
    assert_eq!(read.report.skipped_lines, 2);
    // A header with every record ending in a delimiter is the header, not a title.
    let trailing = "a,b\n1,2,\n3,4,\n";
    let read = import(&cache, trailing.as_bytes(), &csv()).unwrap();
    assert_eq!(read.report.skipped_lines, 0);
    assert_eq!(names(read.store.root())[..2], ["a", "b"]);
    // A first record that could be the header is: nothing is dropped on a guess.
    let plain = "id,name,note\n1,a,\n2,b,c\n";
    assert_eq!(
        import(&cache, plain.as_bytes(), &csv()).unwrap().report.skipped_lines,
        0
    );
    // skip_lines says it instead: a title with an unclosed quote, which no reader would split.
    let broken = "\"Units, as of today\n\nregion;units\nNorth;5\n";
    let given = Import {
        skip_lines: Some(2),
        ..csv()
    };
    let read = import(&cache, broken.as_bytes(), &given).unwrap();
    assert_eq!(names(read.store.root()), ["region", "units"]);
    assert_eq!(
        (read.report.skipped_lines, read.report.skipped.as_slice()),
        (2, &["\"Units, as of today".to_owned()][..])
    );
    // skip_lines 0: the first line is the header.
    let none = Import {
        skip_lines: Some(0),
        ..csv()
    };
    let read = import(&cache, export.as_bytes(), &none).unwrap();
    assert_eq!(names(read.store.root())[0], "Quarterly units by region");
}

#[test]
fn extra_fields_are_columns_of_their_own() {
    let scratch = Scratch::new("imperfect-extra");
    let cache = scratch.cache(Limits::default());
    let export = "id,city\n1,Gent\n2,Brussel,BE,x\n3,Luik\n4,Namen,BE\n";
    let read = import(&cache, export.as_bytes(), &csv()).unwrap();
    let root = read.store.root();
    assert_eq!(names(root), ["id", "city", "_extra1", "_extra2"]);
    assert_eq!(text_values(root, 2), [None, Some("BE".into()), None, Some("BE".into())]);
    assert_eq!(
        (read.report.extra_rows, read.report.extra_records.as_slice()),
        (2, &[2, 4][..])
    );
    assert_eq!(read.report.padded_rows, 0);
}

#[test]
fn a_text_column_says_which_values_kept_it_text() {
    let scratch = Scratch::new("imperfect-text");
    let cache = scratch.cache(Limits::default());
    let export = "id,renewed\n1,2026-01-05\n2,Never\n3,2026-02-01\n4,2026-03-01\n5,N/A\n6,2026-04-01\n";
    let read = import(&cache, export.as_bytes(), &csv()).unwrap();
    let because = read.report.readings[0].text_because.clone().unwrap();
    assert_eq!((because.as_type, because.values), (ReadAs::Date, 2));
    let first: Vec<(u64, &str)> = because.first.iter().map(|u| (u.record, u.value.as_str())).collect();
    assert_eq!(first, [(2, "Never"), (5, "N/A")]);
    // A column of names says nothing.
    let names_only = import(&cache, b"name\nAn\nBo\n3\n", &csv()).unwrap();
    assert!(names_only.report.readings.is_empty());

    // Named as blanks, the values are blanks and the column dates, each blank counted.
    let blanks = Import {
        blank_values: vec!["Never".into(), " N/A ".into()],
        ..csv()
    };
    let read = import(&cache, export.as_bytes(), &blanks).unwrap();
    let root = read.store.root();
    assert_eq!(root.schema().field(1).data_type(), &DataType::Date32);
    assert_eq!(days(root, 1)[1], None);
    assert_eq!(read.report.readings[0].blank_values, 2);
    assert_ne!(blanks.recipe(), csv().recipe());
    // Case counts: "never" is data.
    let lower = import(&cache, b"d\n2026-01-05\nnever\n2026-01-06\n", &blanks).unwrap();
    assert_eq!(lower.report.readings[0].text_because.as_ref().unwrap().values, 1);
}

#[test]
fn a_typed_column_refuses_its_values_by_name_unless_they_are_blanks() {
    let scratch = Scratch::new("imperfect-typed");
    let cache = scratch.cache(Limits::default());
    let export = "id,renewed\n1,2026-01-05\n2,Never\n3,Never\n4,-\n5,2026-04-01\n";
    let date = ColumnRead {
        as_type: Some(ReadAs::Date),
        ..ColumnRead::new("renewed")
    };
    let typed = Import {
        schema: vec![date.clone()],
        ..csv()
    };
    let err = import(&cache, export.as_bytes(), &typed).unwrap_err();
    let DataError::NotOfType { at, unfit, why } = err else {
        panic!("{err:?}")
    };
    assert_eq!((unfit.column.as_str(), at.record), ("renewed", Some(2)));
    assert_eq!(unfit.values, ["Never", "-"]);
    // The values with their records, all counted; an ISO column names no reading.
    assert!(
        why.contains("\"Never\" (record 2), \"-\" (record 4), 3 values in all")
            && why.contains("blank_values")
            && !why.contains("month first"),
        "{why}"
    );
    // The column's blank_values cover them: no refusal.
    let covered = Import {
        schema: vec![ColumnRead {
            blank_values: vec!["Never".into(), "-".into()],
            ..date
        }],
        ..csv()
    };
    let read = import(&cache, export.as_bytes(), &covered).unwrap();
    assert_eq!(days(read.store.root(), 1)[1..4], [None, None, None]);
    assert_eq!(read.report.readings[0].blank_values, 3);

    // Values that read two ways nothing settles: refused with the reading to give.
    let float = Import {
        schema: vec![ColumnRead {
            as_type: Some(ReadAs::Float),
            ..ColumnRead::new("n")
        }],
        ..csv()
    };
    let err = import(&cache, b"n\n\"1,234\"\n12\n", &float).unwrap_err();
    let DataError::Unsettled { unsettled, why } = err else {
        panic!("{err:?}")
    };
    assert_eq!(
        (unsettled.field, unsettled.allows.as_slice()),
        ("decimal", &[".".to_owned(), ",".to_owned()][..])
    );
    assert!(why.contains("is read as float") && !why.contains("schema"), "{why}");
}

#[test]
fn a_record_with_an_extra_field_keeps_a_semicolon_export_whole() {
    // Round 64, D1: decimal commas put one `,` in every record; one record has an extra
    // trailing field. The header and its two columns are kept, the extra field counted.
    let scratch = Scratch::new("imperfect-extra-semicolon");
    let cache = scratch.cache(Limits::default());
    let export = "item;weight\nbolt;1,5\nnut;0,25\nwasher;0,1;spare\nscrew;2,75\n";
    let read = import(&cache, export.as_bytes(), &csv()).unwrap();
    let root = read.store.root();
    assert_eq!(names(root), ["item", "weight", "_extra1"]);
    assert_eq!(root.schema().field(1).data_type(), &DataType::Float64);
    assert_eq!(
        (read.report.delimiter, read.report.delimiter_also),
        (Some(';'), Some(','))
    );
    assert_eq!((read.report.extra_rows, read.report.skipped_lines), (1, 0));
    // The caller's delimiter reads it the other way, and nothing is close then.
    let comma = Import {
        delimiter: ooxml_data::Delimiter::Comma,
        ..csv()
    };
    let read = import(&cache, export.as_bytes(), &comma).unwrap();
    assert_eq!((read.report.delimiter, read.report.delimiter_also), (Some(','), None));
    // A pipe export is found.
    let read = import(&cache, b"id|name\n1|Ann, Lee\n2|Bo\n", &csv()).unwrap();
    assert_eq!(
        (names(read.store.root()), read.report.delimiter),
        (vec!["id".to_owned(), "name".to_owned()], Some('|'))
    );
}

#[test]
fn a_text_column_reports_only_the_ways_its_dates_settle() {
    // Round 64, D3: day-first dates with a placeholder are text; the date order is the
    // one the dates read (a day past 12), with who said it, never a default.
    let scratch = Scratch::new("imperfect-text-order");
    let cache = scratch.cache(Limits::default());
    let export = "id,due\n1,24.03.2026\n2,n/a\n3,15.04.2026\n4,01.05.2026\n";
    let read = import(&cache, export.as_bytes(), &csv()).unwrap();
    let reading = &read.report.readings[0];
    assert!(reading.text_because.is_some(), "{reading:?}");
    assert_eq!(
        (reading.date_order, reading.date_order_by),
        (Some(ooxml_data::DateOrder::Dmy), Some(ooxml_data::ReadBy::Data)),
        "{reading:?}"
    );
    // Days of 12 or less read both ways: no order is said.
    let export = "id,due\n1,04.03.2026\n2,n/a\n3,05.04.2026\n4,01.05.2026\n";
    let read = import(&cache, export.as_bytes(), &csv()).unwrap();
    let reading = &read.report.readings[0];
    assert!(reading.text_because.is_some(), "{reading:?}");
    assert_eq!((reading.date_order, reading.date_order_by), (None, None));
    // The caller's order is said, with who said it.
    let dmy = Import {
        date_order: Some(ooxml_data::DateOrder::Dmy),
        ..csv()
    };
    let read = import(&cache, export.as_bytes(), &dmy).unwrap();
    let reading = &read.report.readings[0];
    assert_eq!(
        (reading.date_order, reading.date_order_by),
        (Some(ooxml_data::DateOrder::Dmy), Some(ooxml_data::ReadBy::Import))
    );
}

#[test]
fn skipped_lines_are_given_whole_up_to_a_cap() {
    // Round 64, F4.
    let scratch = Scratch::new("imperfect-skipped-whole");
    let cache = scratch.cache(Limits::default());
    let title = "Quarterly stock of the north warehouse as counted by hand on the last Friday of the month";
    let long = "x".repeat(250);
    let export = format!("{title}\n{long}\nsku,qty\nA1,3\nB2,4\nC3,5\n");
    let read = import(&cache, export.as_bytes(), &csv()).unwrap();
    assert_eq!(read.report.skipped_lines, 2);
    assert_eq!(read.report.skipped[0], title);
    assert_eq!(read.report.skipped[1], format!("{}…", "x".repeat(200)));
}
