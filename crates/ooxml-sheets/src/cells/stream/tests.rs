//! A row at a time against the whole read: made-up sheets in order and out of it, every row
//! and its groups as [`read_area`] then `filled` give them, however early the reader stops.

use super::*;
use ooxml_base::Limits;
use ooxml_zip::{Method, NewEntry, Writer};
use std::cell::Cell as Count;
use std::sync::Arc;

thread_local! {
    /// The rows the pass of [`read_area_rows`] on this thread met.
    pub(super) static PASSED: Count<usize> = const { Count::new(0) };
}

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
    assert!(store.in_order(2).unwrap());
    same_rows(body, area(1, 1, 2, 2));
}

/// The answer a scan from the first row gives (the check as it was before the store kept
/// it): the oracle for [`SheetStore::in_order`].
fn scanned_from_first(store: &crate::store::SheetStore, area: Area) -> bool {
    use crate::items::local;
    use crate::store::Item;
    let mut last: Option<u32> = None;
    let mut ordered = true;
    store
        .items_from(0, true, &mut |item| match item {
            Item::Other(element) => {
                ordered = last.is_none() || local(element) != "cols";
                ordered
            }
            Item::Row(view) => {
                let number = view.entry.number();
                if last.is_some_and(|before| before >= number) {
                    ordered = false;
                    return false;
                }
                last = Some(number);
                for node in view.cells().filter(|node| !node.off_grid()) {
                    let row = node.row(view.entry);
                    if row > area.last.row {
                        return false;
                    }
                    if row != number {
                        ordered = false;
                        return false;
                    }
                }
                true
            }
        })
        .unwrap();
    ordered
}

#[test]
fn the_kept_order_answers_as_a_scan_from_the_first_row_in_any_order_of_questions() {
    let bodies = [
        ORDERED,
        // row 3 before row 2
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="3"><c r="A3"><v>3</v></c></row><row r="2"><c r="A2"><v>2</v></c></row></sheetData>"#,
        // a cell of row 8 inside row 5, after one of its own
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="5"><c r="A5"><v>5</v></c><c r="B8"><v>8</v></c></row><row r="9"><c r="A9"><v>9</v></c></row></sheetData>"#,
        // a cell of row 2 inside row 6
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="6"><c r="A2"><v>2</v></c></row></sheetData>"#,
        // `cols` after the rows; an empty row past the area before a fault
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="4"/><row r="3"><c r="A3"><v>3</v></c></row></sheetData><cols><col min="2" max="2" hidden="1"/></cols>"#,
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>2</v></c></row><row r="7"><c r="A7"><v>7</v></c></row><row r="1"><c r="B1"><v>9</v></c></row></sheetData>"#,
        r#"<sheetData/>"#,
    ];
    let lasts: [u32; 9] = [1, 2, 3, 4, 5, 7, 8, 9, 20];
    let orders: [Vec<u32>; 3] = [
        lasts.to_vec(),
        lasts.iter().rev().copied().collect(),
        vec![5, 1, 20, 2, 8, 3, 9, 4, 7],
    ];
    for body in bodies {
        let wanted: Vec<bool> = lasts
            .iter()
            .map(|&last| {
                let fresh = book(body);
                let store = fresh.store("xl/worksheets/sheet1.xml").unwrap().unwrap();
                scanned_from_first(&store, area(1, 1, last, 3))
            })
            .collect();
        for order in &orders {
            let kept = book(body);
            let store = kept.store("xl/worksheets/sheet1.xml").unwrap().unwrap();
            for &last in order {
                let at = lasts.iter().position(|l| *l == last).unwrap();
                assert_eq!(
                    store.in_order(last).unwrap(),
                    wanted[at],
                    "{body} last {last} in {order:?}"
                );
            }
        }
    }
}

/// A sheet of `rows` rows in order: A a number, B a shared formula group of its own row
/// (its first cell B, filled to D), every 50th row hidden, the C column hidden.
fn grouped(rows: u32) -> String {
    let mut body = String::from(r#"<cols><col min="3" max="3" hidden="1"/></cols><sheetData>"#);
    for r in 1..=rows {
        let hidden = if r % 50 == 0 { r#" hidden="1""# } else { "" };
        let si = r - 1;
        body.push_str(&format!(
            r#"<row r="{r}"{hidden}><c r="A{r}"><v>{r}</v></c><c r="B{r}"><f t="shared" si="{si}" ref="B{r}:D{r}">A{r}*2</f><v>1</v></c><c r="C{r}"><f t="shared" si="{si}"/><v>2</v></c><c r="D{r}"><f t="shared" si="{si}"/><v>3</v></c></row>"#
        ));
    }
    body.push_str(r#"</sheetData><mergeCells count="1"><mergeCell ref="A2:B2"/></mergeCells>"#);
    body
}

#[test]
fn a_page_below_dense_shared_groups_finds_its_rows_groups() {
    let body = grouped(120);
    // Pages that start below their rows' group cells (B), pages that hold them, again on one
    // store after a deeper page.
    for page in [
        area(60, 3, 75, 4),
        area(40, 1, 60, 4),
        area(100, 4, 120, 4),
        area(1, 3, 3, 3),
    ] {
        same_rows(&body, page);
    }
    let book = book(&body);
    for page in [area(90, 3, 95, 4), area(10, 3, 12, 4), area(90, 3, 95, 4)] {
        let (rows, groups) = whole(&book, page);
        let handed = streamed(&book, page, usize::MAX);
        assert_eq!(handed.iter().map(|(r, _)| r.clone()).collect::<Vec<_>>(), rows);
        let (row, seen) = &handed[0];
        let from = row[0].formula.as_ref().and_then(|f| f.shared_from.clone()).unwrap();
        assert_eq!(from, format!("Data!B{}", page.first.row));
        assert_eq!(seen.get(&from), groups.get(&from));
    }
}

#[test]
fn a_page_deep_in_a_sheet_passes_its_own_rows_only() {
    let rows = 100_000;
    let mut body = String::from("<sheetData>");
    for r in 1..=rows {
        body.push_str(&format!(
            r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c><c r="B{r}" t="inlineStr"><is><t>x{r}</t></is></c></row>"#
        ));
    }
    body.push_str("</sheetData>");
    let book = book(&body);
    let passed = |page: Area| {
        PASSED.with(|p| p.set(0));
        let handed = streamed(&book, page, usize::MAX);
        assert_eq!(handed.len(), 500);
        assert_eq!(
            handed[0].0[0].v,
            crate::cells::CellData::Integer(i128::from(page.first.row))
        );
        PASSED.with(Count::get)
    };
    // the first page reads the store and checks its order down to the area; the pages after
    // pass the area's rows and the one after them, wherever they are
    streamed(&book, area(1, 1, rows, 2), 1);
    for top in [99_000, 1, 50_000, 98_000] {
        assert!(passed(area(top, 1, top + 499, 2)) <= 501, "{top}");
    }
}
