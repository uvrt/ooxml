//! The shared strings of a workbook written, saved as Excel saves them (lane fix-sst; Excel's
//! answers in crates/ooxml-oracle/excel/observations/shared-strings-excel.json): the items no
//! cell uses dropped, the others kept in their order with their rich text and phonetic runs,
//! every sheet's indices renumbered (a sheet not written too), `count` and `uniqueCount`
//! brought up to date; a text blanked or written over is in no part of the package, and every
//! other cell reads back as it was.
//!
//! `excel-saved-strings.xlsx` is the made-up workbook of that observation as Excel saved it
//! (sheets Data and More; its author's name replaced).

use ooxml_opc::{Limits, Package};
use ooxml_sheets::cells::{read_cells, ReadSettings};
use ooxml_sheets::write::{outside_footprint, CellWrite, WorkbookWriter};
use ooxml_sheets::{Cell, Workbook};
use ooxml_zip::{Method, NewEntry, Writer};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
const T: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn excel_saved() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/excel-saved-strings.xlsx"
    ))
    .unwrap()
}

fn at(reference: &str) -> Cell {
    Cell::parse(reference).unwrap()
}

/// Every cell of every sheet as a reader sees it: its type, value and runs, by address.
fn cells(bytes: &[u8]) -> BTreeMap<String, String> {
    let book = Workbook::open(Arc::from(bytes.to_vec()), &Limits::default()).unwrap();
    let mut out = BTreeMap::new();
    for sheet in book.sheets() {
        read_cells(&book, sheet, &ReadSettings::default(), &mut |cell| {
            let runs = book.text_runs(&cell).unwrap();
            out.insert(cell.address.clone(), format!("{:?} {:?} {runs:?}", cell.t, cell.v));
            true
        })
        .unwrap();
    }
    out
}

/// The parts of a package holding `text`.
fn parts_holding(bytes: &[u8], text: &str) -> Vec<String> {
    let package = Package::open(Arc::from(bytes.to_vec()), &Limits::default()).unwrap();
    package
        .part_names()
        .into_iter()
        .filter(|name| {
            let data = package.read(name).unwrap().unwrap();
            data.windows(text.len()).any(|w| w == text.as_bytes())
        })
        .collect()
}

fn part(bytes: &[u8], name: &str) -> String {
    let package = Package::open(Arc::from(bytes.to_vec()), &Limits::default()).unwrap();
    String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap()
}

/// `writes` (sheet, cell, value) made to `before` and saved; the cells written, by sheet.
fn written(before: &[u8], writes: &[(&str, &str, CellWrite)]) -> (Vec<u8>, HashMap<String, Vec<String>>) {
    let mut book = WorkbookWriter::open(Arc::from(before.to_vec()), &Limits::default()).unwrap();
    let mut cells: HashMap<String, Vec<String>> = HashMap::new();
    for (sheet, cell, value) in writes {
        book.write(sheet, at(cell), value, None).unwrap();
        cells.entry((*sheet).to_owned()).or_default().push((*cell).to_owned());
    }
    (book.finish().unwrap().unwrap(), cells)
}

/// The team's acceptance test, on an Excel-saved workbook: after `writes`, none of `gone` is in
/// any part, every cell not written reads back as it was, and the footprint holds.
fn accepted(writes: &[(&str, &str, CellWrite)], gone: &[&str]) -> Vec<u8> {
    let before = excel_saved();
    for text in gone {
        assert!(!parts_holding(&before, text).is_empty(), "{text}");
    }
    let (after, written) = written(&before, writes);
    for text in gone {
        assert_eq!(parts_holding(&after, text), Vec::<String>::new(), "{text}");
    }
    let (mut old, new) = (cells(&before), cells(&after));
    for (sheet, refs) in &written {
        for r in refs {
            old.remove(&format!("{sheet}!{r}"));
        }
    }
    for (address, value) in &old {
        assert_eq!(new.get(address), Some(value), "{address}");
    }
    assert_eq!(
        outside_footprint(&before, &after, Some(&written)).unwrap(),
        Vec::<String>::new()
    );
    after
}

#[test]
fn a_blanked_unique_text_leaves_no_trace() {
    let after = accepted(&[("Data", "A1", CellWrite::Blank)], &["Beta unique"]);
    let strings = part(&after, "xl/sharedStrings.xml");
    // as Excel saved it after clearing the cell: 13 uses less one, 13 items less one
    assert!(strings.contains(r#"count="13" uniqueCount="12""#), "{strings}");
    // the items after it, rich text and phonetic runs among them, move up one, as they are
    let before = part(&excel_saved(), "xl/sharedStrings.xml");
    let item = |s: &str, n: usize| s.split("<si>").nth(n + 1).unwrap().to_owned();
    assert_eq!(item(&strings, 1), item(&before, 2));
    assert_eq!(item(&strings, 2), item(&before, 3));
    // the sheet not written is renumbered: More!A1 "Shared" was 4, More!A2 "More only" 6
    let more = part(&after, "xl/worksheets/sheet2.xml");
    assert!(more.contains(r#"<v>3</v>"#) && more.contains(r#"<v>5</v>"#), "{more}");
}

#[test]
fn a_text_written_over_leaves_no_trace() {
    let after = accepted(
        &[("Data", "A7", CellWrite::Text("Fresh text".into()))],
        &["Overwrite me"],
    );
    let strings = part(&after, "xl/sharedStrings.xml");
    assert!(strings.contains(r#"count="14" uniqueCount="13""#), "{strings}");
    assert!(strings.contains("<si><t>Fresh text</t></si></sst>"), "{strings}");
}

#[test]
fn a_range_blanked_in_one_step_leaves_no_trace() {
    let after = accepted(
        &[
            ("Data", "B1", CellWrite::Blank),
            ("Data", "B2", CellWrite::Blank),
            ("Data", "B3", CellWrite::Blank),
        ],
        &["Range one", "Range two", "Range three"],
    );
    let strings = part(&after, "xl/sharedStrings.xml");
    assert!(strings.contains(r#"count="11" uniqueCount="10""#), "{strings}");
}

#[test]
fn a_text_used_elsewhere_stays() {
    // "Shared" is in Data!A5 and More!A1: blanking one keeps it, for the other
    let before = excel_saved();
    let (after, _) = written(&before, &[("Data", "A5", CellWrite::Blank)]);
    assert!(parts_holding(&after, "Shared").contains(&"xl/sharedStrings.xml".to_owned()));
    let strings = part(&after, "xl/sharedStrings.xml");
    assert!(strings.contains(r#"count="13" uniqueCount="13""#), "{strings}");
}

#[test]
fn a_workbook_opened_and_finished_unwritten_is_unchanged() {
    let book = WorkbookWriter::open(Arc::from(excel_saved()), &Limits::default()).unwrap();
    assert_eq!(book.finish().unwrap(), None);
}

/// A workbook whose table holds items no cell used even before (one rich), with a sheet not
/// written, and `extra` relationships from the workbook.
fn made_up(extra: &str) -> Vec<u8> {
    let parts = [
        (
            "_rels/.rels",
            format!(r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
        ),
        (
            "xl/workbook.xml",
            format!(r#"<workbook {NS}><sheets><sheet name="One" sheetId="1" r:id="rId1"/><sheet name="Two" sheetId="2" r:id="rId2"/></sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{T}/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="{T}/sharedStrings" Target="sharedStrings.xml"/>{extra}</Relationships>"#
            ),
        ),
        (
            "xl/sharedStrings.xml",
            format!(
                r#"<sst {NS} count="9" uniqueCount="9"><si><t>stale</t></si><si><t>a</t></si><si><r><rPr><b/></rPr><t>old rich</t></r></si><si><t>b</t></si><extLst><ext uri="{{x}}"/></extLst></sst>"#
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!(r#"<worksheet {NS}><sheetData><row r="1"><c r="A1" t="s"><v>1</v></c><c r="B1" t="s"><v>3</v></c></row></sheetData></worksheet>"#),
        ),
        (
            "xl/worksheets/sheet2.xml",
            format!("\u{feff}<worksheet {NS}><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>3</v></c></row></sheetData></worksheet>"),
        ),
    ];
    zipped(&parts)
}

/// `parts` (name, XML) as a package.
fn zipped(parts: &[(&str, String)]) -> Vec<u8> {
    let mut w = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name: (*name).to_owned(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 0x21,
            external_attr: 0,
            create_system: 0,
        };
        w.add(&entry, data.as_bytes()).unwrap();
    }
    w.finish(b"").unwrap()
}

#[test]
fn items_no_cell_used_before_go_too_and_the_rest_stays_in_place() {
    let before = made_up("");
    let (after, written) = written(&before, &[("One", "A1", CellWrite::Number(2.0))]);
    let strings = part(&after, "xl/sharedStrings.xml");
    assert!(
        strings.ends_with(r#"count="2" uniqueCount="1"><si><t>b</t></si><extLst><ext uri="{x}"/></extLst></sst>"#),
        "{strings}"
    );
    // the sheet not written keeps its byte-order mark and every byte but its index
    let two = Package::open(Arc::from(after.clone()), &Limits::default())
        .unwrap()
        .read("xl/worksheets/sheet2.xml")
        .unwrap()
        .unwrap();
    assert_eq!(
        String::from_utf8(two.to_vec()).unwrap(),
        format!("\u{feff}<worksheet {NS}><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c></row></sheetData></worksheet>")
    );
    assert_eq!(
        outside_footprint(&before, &after, Some(&written)).unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn cells_the_writer_does_not_renumber_keep_every_item() {
    let macros = r#"<Relationship Id="rId9" Type="http://schemas.microsoft.com/office/2006/relationships/xlMacrosheet" Target="macrosheets/sheet1.xml"/>"#;
    let (after, _) = written(&made_up(macros), &[("One", "A1", CellWrite::Number(2.0))]);
    let strings = part(&after, "xl/sharedStrings.xml");
    assert!(
        strings.contains(r#"count="2" uniqueCount="4"><si><t>stale</t></si>"#),
        "{strings}"
    );
}

#[test]
fn the_footprint_sees_an_item_a_cell_not_written_uses_change() {
    let before = made_up("");
    let (after, written) = written(&before, &[("One", "A1", CellWrite::Number(2.0))]);
    let changed = rewrite(&after, "xl/sharedStrings.xml", "<t>b</t>", "<t>c</t>");
    let found = outside_footprint(&before, &changed, Some(&written)).unwrap();
    assert!(found.iter().any(|f| f.contains("cell B1")), "{found:?}");
    assert!(found.iter().any(|f| f.contains("sheet2.xml: cell A1")), "{found:?}");
}

/// `bytes` with `old` replaced by `new` in `name`.
fn rewrite(bytes: &[u8], name: &str, old: &str, new: &str) -> Vec<u8> {
    let package = Package::open(Arc::from(bytes.to_vec()), &Limits::default()).unwrap();
    let text = part(bytes, name).replace(old, new);
    package.with_bytes(name, Arc::from(text.into_bytes())).save().unwrap()
}

/// A workbook whose `t="s"` cells name no table: its `xl/sharedStrings.xml` is there but the
/// workbook does not relate it (E5-2c; e52b/books/no_sst.xlsx made up again). Sheet One: A1
/// and B1 the headers of a table over A1:B2, A2 one more such cell, B2 a number.
fn unrelated_strings() -> Vec<u8> {
    zipped(&[
        (
            "_rels/.rels",
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(r#"<workbook {NS}><sheets><sheet name="One" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/sharedStrings.xml",
            format!(
                r#"<sst {NS} count="3" uniqueCount="3"><si><t>Item</t></si><si><t>Qty</t></si><si><t>Bolt</t></si></sst>"#
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!(
                r#"<worksheet {NS}><dimension ref="A1:B2"/><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2"><v>5</v></c></row></sheetData><tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>"#
            ),
        ),
        (
            "xl/worksheets/_rels/sheet1.xml.rels",
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/table" Target="../tables/table1.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/tables/table1.xml",
            format!(
                r#"<table {NS} id="1" name="Stock" displayName="Stock" ref="A1:B2"><tableColumns count="2"><tableColumn id="1" name="Item"/><tableColumn id="2" name="Qty"/></tableColumns></table>"#
            ),
        ),
    ])
}

#[test]
fn shared_strings_the_workbook_does_not_relate_read_as_no_value_and_are_written_over() {
    let before = unrelated_strings();
    let mut book = WorkbookWriter::open(Arc::from(before.clone()), &Limits::default()).unwrap();
    // as the reader reads them (missing_string): no value, so not a header to name a column by
    assert_eq!(book.value("One", at("A1")).unwrap(), None);
    assert!(book.is_empty("One", at("A2")).unwrap());
    assert_eq!(book.content("One", at("A2")).unwrap().held(), "blank");
    assert!(book
        .write("One", at("C3"), &CellWrite::Text("new".into()), None)
        .unwrap());
    assert!(book
        .write("One", at("A1"), &CellWrite::Text("Name".into()), None)
        .unwrap());
    // cleared: the cell names no item any more (a change, though it read as no value)
    assert!(book.write("One", at("A2"), &CellWrite::Blank, None).unwrap());
    book.sync_tables("One").unwrap();
    let after = book.finish().unwrap().unwrap();
    let sheet = part(&after, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<c r="A1" t="inlineStr"><is><t>Name</t></is></c><c r="B1" t="s"><v>1</v></c>"#),
        "{sheet}"
    );
    assert!(
        sheet.contains(r#"<c r="C3" t="inlineStr"><is><t>new</t></is></c>"#),
        "{sheet}"
    );
    assert!(!sheet.contains(r#"r="A2" t="s""#), "{sheet}");
    // the header written names its column; the one still naming no item keeps the column's name
    let table = part(&after, "xl/tables/table1.xml");
    assert!(
        table.contains(r#"<tableColumn id="1" name="Name"/><tableColumn id="2" name="Qty"/>"#),
        "{table}"
    );
    // still no table: the rest left as it was, B1 stored with no value (a save's read-back)
    assert_eq!(
        part(&after, "xl/_rels/workbook.xml.rels"),
        part(&before, "xl/_rels/workbook.xml.rels")
    );
    let stored = Workbook::open(Arc::from(after), &Limits::default())
        .unwrap()
        .stored_cells("xl/worksheets/sheet1.xml")
        .unwrap();
    assert_eq!(stored[&at("B1")].value, None);
}
