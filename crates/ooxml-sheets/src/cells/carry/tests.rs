//! Facts carried from version to version ([`SheetFacts::after`] through
//! [`SourceCache::carried`]) against a whole pass over each version: random sequences of
//! writes on made-up sheets, and after every step the carried facts, where any, equal a fresh
//! read.

use crate::cells::{read_cells, ReadSettings, SheetFacts};
use crate::source::SourceCache;
use crate::write::{Cached, CellWrite, RichRun, SharedStrings, SheetLayout};
use crate::{Cell, Workbook, WorkbookWriter};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;
const PART: &str = "xl/worksheets/sheet1.xml";

/// A one-sheet workbook (`T`) whose sheet's root holds `sheet`, with a shared-string table of
/// `strings` items where given.
fn book(sheet: &str, strings: Option<usize>) -> Package {
    let rel = |id: &str, kind: &str, target: &str| {
        format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"/>"#)
    };
    let mut book_rels = rel("rId1", "worksheet", "worksheets/sheet1.xml");
    let mut parts: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#.into()),
        ("_rels/.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "officeDocument", "xl/workbook.xml"))),
        ("xl/workbook.xml".into(), format!(r#"<workbook {NS}><sheets><sheet name="T" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
        (PART.into(), format!("<worksheet {NS}>{sheet}</worksheet>")),
    ];
    if let Some(n) = strings {
        book_rels += &rel("rId2", "sharedStrings", "sharedStrings.xml");
        let items: String = (0..n).map(|i| format!("<si><t>s{i}</t></si>")).collect();
        parts.push((
            "xl/sharedStrings.xml".into(),
            format!(r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="{n}" uniqueCount="{n}">{items}</sst>"#),
        ));
    }
    parts.push((
        "xl/_rels/workbook.xml.rels".into(),
        format!("{RELS}{book_rels}</Relationships>"),
    ));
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
    Package::open(Arc::from(writer.finish(b"").unwrap()), &Limits::default()).unwrap()
}

/// As Excel writes a sheet: every row and cell numbered, a merge, an array block, a shared
/// formula, a hyperlink, a rule, protection.
const EXCEL: &str = r#"<dimension ref="B2:E6"/><sheetData><row r="2"><c r="B2"><v>1</v></c><c r="C2" t="s"><v>0</v></c></row><row r="3"><c r="C3"><f t="array" ref="C3:D4">A1:B2*2</f><v>2</v></c><c r="E3"><f t="shared" ref="E3:E5" si="0">B2+1</f><v>2</v></c></row><row r="4"><c r="E4"><f t="shared" si="0"/><v>1</v></c></row><row r="5"><c r="E5"><f t="shared" si="0"/></c></row><row r="6"><c r="B6" t="b"><v>1</v></c><c r="E6" s="0"/></row></sheetData><sheetProtection sheet="0"/><mergeCells count="1"><mergeCell ref="B8:C9"/></mergeCells><hyperlinks><hyperlink ref="B2" location="T!A1"/></hyperlinks><dataValidations count="1"><dataValidation type="whole" sqref="F1:F9"><formula1>1</formula1></dataValidation></dataValidations>"#;

/// A row without its number: nothing can be carried (a row put before it renumbers it).
const UNNUMBERED_ROW: &str = r#"<dimension ref="A1:B3"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row><c r="B2"><v>2</v></c></row><row r="3"><c r="A3"><v>3</v></c></row></sheetData>"#;

/// Cells without their reference in row 2: nothing is carried once row 2 is written.
const UNNUMBERED_CELLS: &str = r#"<dimension ref="A1:C2"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c><v>1</v></c><c><v>2</v></c><c><v>3</v></c></row></sheetData>"#;

/// A shared string the table lacks (index 5 of 3): nothing is carried.
const MISSING_STRING: &str =
    r#"<sheetData><row r="1"><c r="A1" t="s"><v>5</v></c><c r="B1"><v>1</v></c></row></sheetData>"#;

/// A sheet with nothing in it but a dimension.
const EMPTY: &str = r#"<dimension ref="A1"/><sheetData/>"#;

fn next(state: &mut u64, n: u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 33) % n
}

/// A random value: numbers, texts (some empty), booleans, formulas, rich text, blanks.
fn value(state: &mut u64) -> CellWrite {
    match next(state, 9) {
        0 | 1 => CellWrite::Blank,
        2 => CellWrite::Text(format!("w{}", next(state, 6))),
        3 => CellWrite::Text(String::new()),
        4 => CellWrite::Bool(next(state, 2) == 0),
        5 => CellWrite::Formula {
            text: "B2*2".to_owned(),
            cached: (next(state, 2) == 0).then_some(Cached::Number(4.0)),
        },
        6 => CellWrite::Rich(vec![RichRun {
            text: format!("r{}", next(state, 3)),
            bold: true,
            italic: false,
            strike: false,
        }]),
        _ => CellWrite::Number(f64::from(u32::try_from(next(state, 1000)).unwrap_or(0)) / 4.0),
    }
}

fn fresh(workbook: &Workbook) -> SheetFacts {
    read_cells(workbook, &workbook.sheets()[0], &ReadSettings::default(), &mut |_| true).unwrap()
}

/// `steps` versions of `start`, each written by a few random writes (and, now and then, a
/// format alone, which carries nothing); after each, the facts carried, where any, equal a
/// fresh read, and the shared-string index carried, where any, equals a fresh index. How many
/// versions carried their facts, layouts and index.
fn run(start: Package, seed: u64, steps: usize, rows: u64) -> (usize, usize, usize) {
    let mut state = seed;
    let mut workbook = Workbook::from_package(start).unwrap();
    let mut cache = SourceCache::default();
    let (mut carried_versions, mut layouts, mut strings) = (0, 0, 0);
    for step in 0..steps {
        let settings = ReadSettings::default();
        cache.facts(&workbook, &workbook.sheets()[0], &settings).unwrap();
        let ops: Vec<(Cell, Option<CellWrite>)> = (0..=next(&mut state, 6))
            .map(|_| {
                let cell = Cell {
                    row: u32::try_from(next(&mut state, rows) + 1).unwrap_or(1),
                    column: u32::try_from(next(&mut state, 7) + 1).unwrap_or(1),
                };
                (cell, (next(&mut state, 25) != 0).then(|| value(&mut state)))
            })
            .collect();
        let apply = |mut writer: WorkbookWriter| {
            for (cell, op) in &ops {
                match op {
                    None => drop(writer.set_style("T", *cell, 0)),
                    // a shared formula's master other cells use is refused, nothing written
                    Some(value) => drop(writer.write("T", *cell, value, None)),
                }
            }
            writer.finish_written().unwrap()
        };
        let plain = apply(WorkbookWriter::for_edit(workbook.package().clone()).unwrap());
        let finished = apply(
            WorkbookWriter::for_edit_carrying(workbook.package().clone(), cache.take_strings())
                .unwrap()
                .with_layouts(cache.layouts()),
        );
        let read = |p: &Package| (p.read(PART).unwrap(), p.read("xl/sharedStrings.xml").unwrap());
        assert_eq!(
            plain.as_ref().map(|(p, _)| read(p)),
            finished.as_ref().map(|(p, _)| read(p)),
            "a writer on a carried layout and index writes what one opened afresh does (seed {seed}, step {step})"
        );
        let Some((package, writes)) = finished else { continue };
        let carried = cache.carried(writes, &package);
        let next_book = Workbook::from_package(package).unwrap();
        let next_cache = SourceCache::default();
        assert!(next_cache.take_carried(next_book.package(), carried.clone()));
        assert!(
            !SourceCache::default().take_carried(workbook.package(), carried),
            "facts carried to one package are not kept by another"
        );
        if let Some(facts) = next_cache.facts_held(PART) {
            assert_eq!(*facts, fresh(&next_book), "seed {seed}, step {step}");
            carried_versions += 1;
        }
        if let Some(index) = next_cache.strings_held() {
            let fresh = SharedStrings::fresh(next_book.package()).map(|s| s.view());
            assert_eq!(Some(index.view()), fresh, "seed {seed}, step {step}");
            strings += 1;
        }
        if let Some(layout) = next_cache.layout(PART) {
            let again = SheetLayout::read(next_book.package(), PART).unwrap().unwrap();
            assert!(layout.agrees(&again), "seed {seed}, step {step}: {layout:?} {again:?}");
            layouts += usize::from(layout.knows_area());
        }
        (workbook, cache) = (next_book, next_cache);
    }
    (carried_versions, layouts, strings)
}

#[test]
fn facts_carried_by_plain_writes_equal_a_fresh_read_after_every_step() {
    let (mut carried, mut layouts, mut indexed, mut steps) = (0, 0, 0, 0);
    for seed in 0..20 {
        for (sheet, strings, rows) in [(EXCEL, Some(1), 12), (EMPTY, Some(0), 30), (EMPTY, None, 6)] {
            let (facts, known, index) = run(book(sheet, strings), seed, 25, rows);
            (carried, layouts, indexed) = (carried + facts, layouts + known, indexed + index);
            steps += 25;
        }
    }
    // the index carries whenever the workbook has a table: two books in three
    assert!(indexed * 3 > steps, "{indexed} of {steps}");
    // most versions carry: an emptied cell on the used range's edge, a write in the array
    // block or a format alone is what does not
    assert!(
        carried * 2 > steps && layouts * 2 > steps,
        "{carried} and {layouts} of {steps}"
    );
}

#[test]
fn nothing_is_carried_where_a_write_could_move_or_retype_a_cell_it_did_not_write() {
    // the first version made carries nothing (a later one may: the write may have numbered
    // the row, or replaced the cell)
    for (sheet, strings) in [(UNNUMBERED_ROW, Some(0)), (MISSING_STRING, Some(3))] {
        for seed in 0..20 {
            assert_eq!(run(book(sheet, strings), seed, 1, 5).0, 0, "{sheet}");
        }
        for seed in 0..10 {
            run(book(sheet, strings), seed, 8, 5);
        }
    }
    // a cell written in row 1 carries; once row 2 is written, nothing does
    let package = book(UNNUMBERED_CELLS, Some(0));
    let workbook = Workbook::from_package(package.clone()).unwrap();
    let cache = SourceCache::default();
    cache
        .facts(&workbook, &workbook.sheets()[0], &ReadSettings::default())
        .unwrap();
    let mut writer = WorkbookWriter::for_edit(package.clone()).unwrap();
    writer
        .write("T", Cell { row: 1, column: 4 }, &CellWrite::Number(1.0), None)
        .unwrap();
    let (written, writes) = writer.finish_written().unwrap().unwrap();
    let carried = cache.carried(writes, &written);
    assert_eq!(carried.parts().collect::<Vec<_>>(), [PART]);
    assert_eq!(carried.layout_parts().collect::<Vec<_>>(), [PART]);
    let mut writer = WorkbookWriter::for_edit(package).unwrap();
    writer
        .write("T", Cell { row: 2, column: 4 }, &CellWrite::Number(1.0), None)
        .unwrap();
    let (_, writes) = writer.finish_written().unwrap().unwrap();
    assert!(writes.sheets[0].cells.is_none() && writes.sheets[0].layout.is_none());
}
