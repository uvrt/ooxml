//! A row at a time against the whole read: made-up sheets in order and out of it, every row
//! and its groups as [`read_area`] then `filled` give them, however early the reader stops.

use super::*;
use ooxml_base::Limits;
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;

/// A workbook of one sheet, `Data`, whose worksheet holds `body`.
fn book(body: &str) -> Workbook {
    let rel = |id: &str, kind: &str, target: &str| {
        format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"/>"#)
    };
    let parts: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#.into()),
        ("_rels/.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "officeDocument", "xl/workbook.xml"))),
        ("xl/workbook.xml".into(), format!(r#"<workbook {NS}><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
        ("xl/_rels/workbook.xml.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "worksheet", "worksheets/sheet1.xml"))),
        ("xl/worksheets/sheet1.xml".into(), format!("<worksheet {NS}>{body}</worksheet>")),
    ];
    let mut writer = Writer::new();
    for (name, data) in &parts {
        let entry = NewEntry {
            name: name.clone(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 0x21,
            external_attr: 0,
            create_system: 0,
        };
        writer.add(&entry, data.as_bytes()).unwrap();
    }
    let bytes: Arc<[u8]> = Arc::from(writer.finish(b"").unwrap());
    Workbook::open(bytes, &Limits::default()).unwrap()
}

fn area(top: u32, left: u32, bottom: u32, right: u32) -> Area {
    Area {
        first: Cell { row: top, column: left },
        last: Cell {
            row: bottom,
            column: right,
        },
    }
}

/// The rows handed and the groups with each, the reader stopping after `most`.
fn streamed(book: &Workbook, area: Area, most: usize) -> Vec<(Vec<TypedCell>, SharedGroups)> {
    let settings = ReadSettings::default();
    let mut out = Vec::new();
    read_area_rows(book, &book.sheets()[0], area, &settings, &mut |row, groups| {
        out.push((row, groups.clone()));
        out.len() < most
    })
    .unwrap();
    out
}

/// The whole read's rows and groups.
fn whole(book: &Workbook, area: Area) -> (Vec<Vec<TypedCell>>, SharedGroups) {
    let mut read = read_area(book, &book.sheets()[0], area, &ReadSettings::default()).unwrap();
    let groups = std::mem::take(&mut read.groups);
    (read.filled(), groups)
}

/// Every row handed is the whole read's, however early the reader stops; a shown row's
/// shared formula anchor is in the groups handed with it whenever the whole read has it.
fn same_rows(body: &str, area: Area) {
    let book = book(body);
    let (rows, groups) = whole(&book, area);
    for most in 1..=rows.len() {
        let handed = streamed(&book, area, most);
        assert_eq!(handed.len(), most, "the reader stopped after {most}");
        for ((row, seen), expected) in handed.iter().zip(&rows) {
            assert_eq!(row, expected);
            for anchor in row.iter().filter_map(|c| c.formula.as_ref()?.shared_from.clone()) {
                assert_eq!(seen.get(&anchor), groups.get(&anchor), "{anchor}");
            }
        }
    }
    let all = streamed(&book, area, usize::MAX);
    assert_eq!(all.iter().map(|(r, _)| r.clone()).collect::<Vec<_>>(), rows);
}

const ORDERED: &str = r#"<cols><col min="3" max="3" hidden="1"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" si="0" ref="B1:B5">A1*2</f><v>2</v></c></row><row r="2" hidden="1"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" si="0"/><v>4</v></c></row><row r="4"><c r="A4" t="inlineStr"><is><t>x</t></is></c><c r="B4"><f t="shared" si="0"/><v>8</v></c><c r="D4"><v>9</v></c></row><row r="5"><c r="B5"><f t="shared" si="0"/><v>10</v></c></row><row r="9"><c r="A9"><v>3</v></c></row></sheetData><mergeCells count="1"><mergeCell ref="A6:B6"/></mergeCells>"#;

#[test]
fn an_ordered_sheet_hands_the_whole_reads_rows_one_at_a_time() {
    same_rows(ORDERED, area(1, 1, 5, 4));
    same_rows(ORDERED, area(1, 1, 9, 4));
}

#[test]
fn a_page_below_its_shared_formula_anchor_keeps_the_anchors_group() {
    // B1 holds the group; the page starts below it, so the anchor is never a shown row's.
    same_rows(ORDERED, area(2, 2, 5, 3));
    let book = book(ORDERED);
    let handed = streamed(&book, area(4, 2, 5, 2), 1);
    let from = handed[0].0[0].formula.as_ref().and_then(|f| f.shared_from.clone());
    assert_eq!(from.as_deref(), Some("Data!B1"));
    assert!(handed[0].1.contains_key("Data!B1"));
}

#[test]
fn a_sheet_out_of_order_is_read_whole_first() {
    // Row 3 comes before row 2; a cell of row 2 is written inside row 5; `cols` after the rows.
    let swapped = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="3"><c r="A3"><v>3</v></c></row><row r="2"><c r="A2"><v>2</v></c></row></sheetData>"#;
    same_rows(swapped, area(1, 1, 3, 2));
    let elsewhere = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="5"><c r="A2"><v>2</v></c><c r="A5"><v>5</v></c></row></sheetData>"#;
    same_rows(elsewhere, area(1, 1, 5, 1));
    let late_cols = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><cols><col min="2" max="2" hidden="1"/></cols>"#;
    same_rows(late_cols, area(1, 1, 2, 2));
}

#[test]
fn disorder_past_the_area_is_not_read() {
    // The whole read stops at the first cell past the area, so what follows does not count.
    let body = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>2</v></c></row><row r="7"><c r="A7"><v>7</v></c></row><row r="1"><c r="B1"><v>9</v></c></row></sheetData>"#;
    let book = book(body);
    let store = book.store("xl/worksheets/sheet1.xml").unwrap().unwrap();
    assert!(in_order(&store, area(1, 1, 2, 2)).unwrap());
    same_rows(body, area(1, 1, 2, 2));
}
