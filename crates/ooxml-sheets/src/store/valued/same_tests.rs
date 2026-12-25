//! The walk over a plain part against the scan of any part: the same bytes, whatever the text and
//! wherever a window ends. Every name and figure is made up.

use super::{Pass, SheetValues, Valued};
use crate::store::quick::READ;
use crate::write::{compact_on_save, written_on_save, Saving};
use crate::{Cell, SheetsError};
use ooxml_base::{Cancel, NeverCancel};
use ooxml_formula::{ExcelError, Value};
use ooxml_opc::{Limits, Package};
use std::sync::atomic::{AtomicUsize, Ordering};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const BOOK: &[u8] = include_bytes!("../../write/golden/chart_column.xlsx");
const SHEET: &str = "xl/worksheets/sheet1.xml";

/// Numbers that look random, the same each run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 20).unwrap() % n
    }
}

/// A workbook of one sheet as stored, and 40 shared strings, those put in place by an edit.
fn book(sheet: &[u8]) -> Package {
    let open = |bytes: &[u8]| Package::open(bytes.into(), &Limits::default()).unwrap();
    let stored = open(&open(BOOK).with_bytes(SHEET, sheet.into()).save().unwrap());
    let items: String = (0..40).map(|n| format!("<si><t>made-up {n}</t></si>")).collect();
    let strings = format!(r#"<sst xmlns="{MAIN}" count="9" uniqueCount="40">{items}</sst>"#);
    stored.with_bytes("xl/sharedStrings.xml", strings.into_bytes().into())
}

fn saving(values: &SheetValues, window: usize) -> Saving<'static> {
    Saving {
        values: vec![(SHEET.to_owned(), values.clone())],
        limits: ooxml_xml::Limits::default(),
        window,
        cancel: &NeverCancel,
    }
}

/// A save of `sheet` with `values`, whose every part is what the scan, then the compaction of what
/// it wrote, made of it, read `window` bytes at a time; and whether the walk took the sheet.
fn same(sheet: &[u8], values: &SheetValues, window: usize) -> bool {
    let package = book(sheet);
    let mut plain = Vec::new();
    for package in [package.clone(), package.with_bytes(SHEET, sheet.into())] {
        let saving = saving(values, window);
        let valued: Valued<'_> = saving.valued(&package, SHEET).unwrap();
        plain.push(valued.plain(Pass::new(values, None), None).unwrap().is_some());
        let scanned = valued.scanned().unwrap();
        let scanned = package.with_bytes(SHEET, scanned.into());
        let scanned = compact_on_save(&scanned).unwrap().unwrap_or(scanned);
        let new = written_on_save(&package, saving).unwrap().unwrap_or(package);
        let saved = Package::open(new.save().unwrap().into(), &Limits::default()).unwrap();
        assert_eq!(saved.part_names(), scanned.part_names());
        for part in saved.part_names() {
            let (one, two) = (
                saved.read(&part).unwrap().unwrap(),
                scanned.read_saved(&part).unwrap().unwrap(),
            );
            assert!(one == two, "{part}: {}", String::from_utf8_lossy(&one));
        }
    }
    assert_eq!(plain[0], plain[1]);
    plain[0]
}

fn value(n: usize) -> Value {
    match n % 7 {
        0 => Value::Blank,
        1 => Value::Text(" é<&\u{1F600}\n".into()),
        2 => Value::Text("".into()),
        3 => Value::Bool(true),
        4 => Value::Error(ExcelError::NotAvailable),
        5 => Value::Number(0.1 + 0.2),
        _ => Value::Number(-1e300),
    }
}

/// `count` rows of cells of every kind, some of them given a value, and where in the text each row starts.
fn rows(dice: &mut Dice, count: u32) -> (Vec<String>, SheetValues) {
    let (mut rows, mut values, mut row) = (Vec::new(), Vec::new(), 0);
    for n in 0..count {
        row += 1 + u32::try_from(dice.below(6) / 5).unwrap();
        let mut cells = String::new();
        for column in 1..=5 {
            let at = format!("{}{row}", char::from(b'@' + column));
            let string = dice.below(24);
            let (cell, formula) = match dice.below(14) {
                0..=2 => (format!(r#"<c r="{at}" s="3"><f>B{row}*2</f><v>{string}</v></c>"#), true),
                3 => (
                    format!(r#"<c r='{at}' t="str"><f a="b>c">A1&amp;"é"</f><v>é&#233;&lt;😀</v></c>"#),
                    true,
                ),
                4 => (format!(r#"<c r="{at}" t="s"><f>A1</f><v>{string}</v></c>"#), true),
                5 => (
                    format!(
                        r#"<c r="{at}" t="e" vm="1"><f t="array" ref="{at}:E{}">X()</f></c>"#,
                        row + 3
                    ),
                    true,
                ),
                6 => (format!(r#"<c r="{at}"><f t="shared" si="0"/><v/></c>"#), true),
                7 | 8 => (format!(r#"<c r="{at}" t="s"><v>{string}</v></c>"#), false),
                9 => (
                    format!(r#"<c r="{at}" t="inlineStr"><is><r><rPr><b/></rPr><t>é</t></r></is></c>"#),
                    false,
                ),
                10 => (format!(r#"<c r="{at}" s="1"/>"#), false),
                11 => (format!("<c r=\"{at}\"\n x14ac:a=\"1\" > <v>1</v>\n</c>"), false),
                _ => continue,
            };
            cells.push_str(&cell);
            // the first row's and the last's always
            if formula && (n == 0 || n + 1 == count || dice.below(3) > 0) {
                values.push((
                    Cell {
                        row,
                        column: column.into(),
                    },
                    value(dice.below(99)),
                ));
            }
        }
        rows.push(match cells.as_str() {
            "" => format!(r#"<row r="{row}"/>"#),
            cells => format!(r#"<row r="{row}" ht="9">{cells}</row>"#),
        });
    }
    (rows, values)
}

fn sheet(rows: &[String]) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<worksheet xmlns=\"{MAIN}\" xmlns:x14ac=\"urn:made-up\" xmlns:x=\"{MAIN}\"><dimension ref=\"A1\"/><cols><col min=\"1\"/></cols><sheetData>{}</sheetData><pageMargins left=\"1\"/></worksheet>",
        rows.concat()
    )
}

#[test]
fn a_plain_part_is_written_as_the_scan_writes_it_wherever_a_window_ends() {
    let mut dice = Dice(0x9E37_79B9);
    for window in [1, 7, 64, 300, 5_000] {
        for count in [1, 2, 9, 40] {
            let (rows, values) = rows(&mut dice, count);
            assert!(same(sheet(&rows).as_bytes(), &values, window), "{window} {count}");
        }
    }
}

/// What is not plain, before a row, at its end or after it, and where that row stands.
#[test]
fn a_part_not_plain_is_scanned_wherever_what_is_not_plain_stands() {
    let changes = [
        ("<!-- </row> -->", "", ""),
        ("<?made up?>", "", ""),
        ("", r#"<!-- <c r="A1"/> -->"#, ""),
        ("", r#"<c r="Z9"><v>1<!-- 2 --></v></c>"#, ""),
        ("", r#"<c r="Z9" t="str"><v><![CDATA[</row>]]></v></c>"#, ""),
        ("", r#"<c r="Z9" t="s"><v>&#49;</v></c>"#, ""),
        ("", r#"<c r="Z9" t="&#115;"><v>5</v></c>"#, ""),
        ("", r#"<c r="Z9" xmlns:y="urn:made-up"/>"#, ""),
        ("", r#"<x:c t="s"><x:v>3</x:v></x:c>"#, ""),
        ("", r#"<c t="s"><v>4</v></c>"#, ""),
        ("", r#"<c r="F9"><v>1</v></c><c r="E9"/>"#, ""),
        ("", r#"<c r="Z09"/>"#, ""),
        ("", "<extLst/>", ""),
        ("", "", "<row><c><v>1</v></c></row>"),
        ("", "", r#"<x:row r="1000"><x:c r="A1000"/></x:row>"#),
        ("", "", r#"<row r="1"><c r="A1"/></row>"#),
    ];
    let mut dice = Dice(0x1234_5678);
    for (before, within, after) in changes {
        for place in [0, 12, 23] {
            let (mut rows, mut values) = rows(&mut dice, 24);
            let number = rows[place].split('"').nth(1).unwrap().to_owned();
            values.retain(|(cell, _)| cell.row.to_string() != number);
            let within = within.replace("9\"", &format!("{number}\""));
            rows[place] = format!("{before}<row r=\"{number}\">{within}</row>{after}");
            for window in [50, 100_000] {
                let plain = same(sheet(&rows).as_bytes(), &values, window);
                assert!(!plain, "{} at {place}", rows[place]);
            }
        }
    }
    let (rows, values) = rows(&mut dice, 24);
    let plain = sheet(&rows);
    let around = [
        plain.replace("<pageMargins", "<!-- a --><pageMargins"),
        plain.replace("<pageMargins", "<x:c t=\"s\"/><pageMargins"),
        plain.replace("<dimension", "<!-- a --><dimension"),
        plain
            .replace(" xmlns=", " xmlns:z=")
            .replace("worksheet", "x:worksheet"),
        plain.replace("sheetData", "x:sheetData"),
        plain.replace("<sheetData>", "<sheetData >"),
    ];
    for text in around {
        assert!(!same(text.as_bytes(), &values, READ), "{text}");
    }
    // other encodings
    let utf16 = format!("\u{FEFF}{}", plain.replace("UTF-8", "UTF-16"));
    let utf16: Vec<u8> = utf16.encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert!(!same(&utf16, &values, READ));
    let latin = plain.replace("UTF-8", "ISO-8859-1");
    let latin: Vec<u8> = latin.chars().filter_map(|c| u8::try_from(u32::from(c)).ok()).collect();
    assert!(!same(&latin, &values, READ));
    let marked = format!("\u{FEFF}{plain}");
    assert!(same(marked.as_bytes(), &values, 9), "a byte-order mark is plain");
    // a value of a cell that is not there
    let mut more = values;
    more.push((Cell { row: 900, column: 1 }, value(5)));
    assert!(!same(plain.as_bytes(), &more, READ));
}

/// Past the window a save reads at a time, whatever stands where one ends: a tag, an entity, a
/// character of more bytes than one.
#[test]
fn what_a_whole_window_ends_in_is_read_with_the_next() {
    let cells = [
        r#"<c r="A2" t="s"><f>B2</f><v>7</v></c>"#,
        r#"<c r="A2" t="str"><f>"&amp;&#233;&lt;"</f><v>&amp;&#233;</v></c>"#,
        r#"<c r="A2" t="str"><f>"😀é😀"</f><v>é😀é</v></c>"#,
    ];
    for cell in cells {
        let all = (0..cell.len() + 8).map(|back| (4_096, back));
        // and in the window a save reads: in the cell's tag, in its formula, in its value
        for (window, back) in all.chain([(READ, 9), (READ, 26), (READ, 48)]) {
            let build = |filler: usize| {
                let filler = "y".repeat(filler);
                let row = format!(r#"<row r="2">{cell}<c r="B2" t="s"><v>9</v></c></row>"#);
                let last = r#"<row r="3"><c r="A3" t="s"><v>8</v></c></row>"#.to_owned();
                sheet(&[
                    format!(r#"<row r="1"><c r="A1" t="str"><v>{filler}</v></c></row>"#),
                    row,
                    last,
                ])
            };
            let start = build(0).find("<c r=\"A2\"").unwrap();
            let text = build(window - start - back);
            assert_eq!(text.find("<c r=\"A2\""), Some(window - back));
            let values = vec![(Cell { row: 2, column: 1 }, value(1 + back % 6))];
            assert!(same(text.as_bytes(), &values, window), "{back}");
        }
    }
}

/// Says to stop from the look numbered on.
struct After(AtomicUsize);

impl Cancel for After {
    fn is_cancelled(&self) -> bool {
        self.0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
            .is_err()
    }
}

#[test]
fn a_sheet_stopped_halfway_leaves_the_package_as_it_was() {
    let (rows, values) = rows(&mut Dice(77), 40);
    let package = book(sheet(&rows).as_bytes());
    let before = package.save().unwrap();
    for looks in [0, 1, 5] {
        let stop = After(AtomicUsize::new(looks));
        let saving = Saving {
            cancel: &stop,
            ..saving(&values, 200)
        };
        let written = written_on_save(&package, saving);
        assert!(matches!(written, Err(SheetsError::Unsupported(_))));
    }
    assert_eq!(package.save().unwrap(), before);
}
