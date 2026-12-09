//! Staged rows ([`SheetEdit::flush`]) against rows written in place: the same writes, in
//! any order, give the same sheet; every reader of `sheetData` as a whole sees the staged
//! rows.

use super::super::strings::Strings;
use super::super::Write;
use super::SheetEdit;
use crate::{Cell, Value};
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

fn tree(xml: &str) -> Arc<ooxml_xml::Element> {
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).expect("well formed");
    Arc::clone(tree.root())
}

/// A sheet of rows 2, 5 and 9 (text between them, `spans` on row 5), staged or not.
fn sheet(staged: bool) -> SheetEdit {
    let xml = format!(
        "<worksheet {NS}><dimension ref=\"A2:C9\"/><sheetData>\n  <row r=\"2\"><c r=\"A2\"><v>1</v></c></row>\n  \
         <row r=\"5\" spans=\"1:3\"><c r=\"B5\" t=\"s\"><v>0</v></c><c r=\"C5\"><v>3</v></c></row>\n  \
         <row r=\"9\"><c r=\"C9\"><v>4</v></c></row>\n</sheetData></worksheet>"
    );
    let mut edit = SheetEdit::new("xl/worksheets/sheet1.xml".to_owned(), "Sheet1", tree(&xml)).expect("a sheet");
    assert!(edit.staged.is_some(), "rows that ascend are staged");
    if !staged {
        edit.staged = None;
    }
    edit
}

fn strings() -> Option<Strings> {
    Some(Strings::new(
        "xl/sharedStrings.xml".to_owned(),
        tree(&format!(
            "<sst {NS} count=\"1\" uniqueCount=\"1\"><si><t>a</t></si><extLst/></sst>"
        )),
    ))
}

/// A made-up sequence of writes: cells over rows 1 to 12, columns A to D, numbers, texts and
/// blanks (some emptying a row), a cell moved, the order shuffled by `seed`.
fn writes(seed: u64) -> Vec<(Cell, Write)> {
    let mut state = seed;
    let mut next = move |n: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % n
    };
    (0..60)
        .map(|_| {
            let cell = Cell {
                row: u32::try_from(next(12) + 1).unwrap_or(1),
                column: u32::try_from(next(4) + 1).unwrap_or(1),
            };
            let value = match next(4) {
                0 => Write::Blank,
                1 => Write::Text(format!("t{}", next(5))),
                _ => Write::Number(f64::from(u32::try_from(next(100)).unwrap_or(0))),
            };
            (cell, value)
        })
        .collect()
}

fn written(staged: bool, seed: u64, flush_at: Option<usize>) -> (Vec<u8>, Vec<u8>) {
    let mut edit = sheet(staged);
    let mut table = strings();
    for (n, (cell, value)) in writes(seed).iter().enumerate() {
        edit.set_value(*cell, value, None, &mut table).expect("written");
        if flush_at == Some(n) {
            edit.flush().expect("flushed");
        }
        if n == 30 {
            edit.move_cell(Cell { row: 5, column: 3 }, Cell { row: 11, column: 4 })
                .expect("moved");
        }
    }
    edit.measure().expect("measured");
    let sheet = edit.root().expect("flushed").write();
    let table = table.map(|mut t| t.root().write()).unwrap_or_default();
    (sheet, table)
}

#[test]
fn staged_rows_give_the_sheet_rows_written_in_place_give() {
    for seed in 0..200 {
        let direct = written(false, seed, None);
        let text = |(a, b): (Vec<u8>, Vec<u8>)| (String::from_utf8(a), String::from_utf8(b));
        assert_eq!(text(written(true, seed, None)), text(direct.clone()), "seed {seed}");
        assert_eq!(
            text(written(true, seed, Some(17))),
            text(direct),
            "seed {seed}, flushed between"
        );
    }
}

#[test]
fn rows_out_of_order_are_written_in_place() {
    let xml = format!("<worksheet {NS}><sheetData><row r=\"4\"/><row r=\"2\"/></sheetData></worksheet>");
    let edit = SheetEdit::new("p".to_owned(), "S", tree(&xml)).expect("a sheet");
    assert!(edit.staged.is_none());
    let xml = format!("<worksheet {NS}><sheetData><row r=\"2\"/><!-- x --></sheetData></worksheet>");
    let edit = SheetEdit::new("p".to_owned(), "S", tree(&xml)).expect("a sheet");
    assert!(edit.staged.is_none(), "a node other than a row or text");
}

#[test]
fn every_reader_of_the_rows_sees_the_staged_ones() {
    let new = Cell { row: 7, column: 2 };
    let mut edit = sheet(true);
    let mut table = strings();
    edit.set_value(new, &Write::Number(8.0), None, &mut table)
        .expect("written");
    assert_eq!(
        edit.value(new, table.as_ref()).expect("read"),
        Some(Value::Integer(8.0))
    );
    assert!(!edit.staged.as_ref().is_some_and(super::Staged::is_empty));
    // the shared formula scan flushes (a cell holding one: row 3's)
    let xml = format!(
        "<worksheet {NS}><sheetData><row r=\"3\"><c r=\"A3\"><f t=\"shared\" ref=\"A3:A4\" si=\"0\">B3</f><v>1</v></c></row></sheetData></worksheet>"
    );
    let mut shared = SheetEdit::new("p".to_owned(), "S", tree(&xml)).expect("a sheet");
    shared
        .set_value(new, &Write::Number(8.0), None, &mut table)
        .expect("written");
    let master = Cell { row: 3, column: 1 };
    assert!(shared.shared_group(master).expect("scanned").is_some());
    assert!(shared.staged.as_ref().is_some_and(super::Staged::is_empty));
    // the locked-cell scan flushes
    edit.set_value(Cell { row: 12, column: 1 }, &Write::Number(1.0), None, &mut table)
        .expect("written");
    let locks = super::Locked::of(std::iter::empty::<&ooxml_xml::Element>());
    edit.unlocked(&locks, "Sheet1", 10).expect("scanned");
    assert!(edit.staged.as_ref().is_some_and(super::Staged::is_empty));
    // the dimension and the root flush
    edit.set_value(Cell { row: 14, column: 5 }, &Write::Number(1.0), None, &mut table)
        .expect("written");
    edit.measure().expect("measured");
    assert!(edit.staged.as_ref().is_some_and(super::Staged::is_empty));
    let text = String::from_utf8(edit.root().expect("flushed").write()).expect("utf-8");
    assert!(text.contains(r#"<dimension ref="A2:E14"/>"#), "{text}");
    assert!(text.contains(r#"<row r="14"><c r="E14"><v>1</v></c></row>"#), "{text}");
    edit.set_value(Cell { row: 15, column: 1 }, &Write::Number(1.0), None, &mut table)
        .expect("written");
    let text = String::from_utf8(edit.root().expect("flushed").write()).expect("utf-8");
    assert!(text.contains(r#"<row r="15">"#), "{text}");
}

#[test]
fn added_strings_go_in_before_the_extension_list_at_once() {
    let mut table = strings();
    let table = table.as_mut().expect("a table");
    assert_eq!(table.add("b"), 1);
    assert_eq!(table.add("c"), 2);
    assert_eq!(table.add("b"), 1);
    assert_eq!(table.item(2).map(|e| crate::items::item_text(e)), Some("c".to_owned()));
    let text = String::from_utf8(table.root().write()).expect("utf-8");
    assert!(
        text.ends_with("<si><t>a</t></si><si><t>b</t></si><si><t>c</t></si><extLst/></sst>"),
        "{text}"
    );
}
