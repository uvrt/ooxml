//! Facts carried from version to version ([`SheetFacts::after`] through
//! [`SourceCache::carried`]) against a whole pass over each version: random sequences of
//! writes on made-up sheets, and after every step the carried facts, where any, equal a fresh
//! read.

use crate::cells::{read_cells, ReadSettings, SheetFacts};
use crate::source::AddressFormulas;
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
pub(in crate::cells) const PART: &str = "xl/worksheets/sheet1.xml";

/// A one-sheet workbook (`T`) whose sheet's root holds `sheet`, with a shared-string table of
/// `strings` items where given.
fn book(sheet: &str, strings: Option<usize>) -> Package {
    book_with(sheet, strings, None)
}

/// [`book`], with a second sheet (`U`) holding `other` where given.
pub(in crate::cells) fn book_with(sheet: &str, strings: Option<usize>, other: Option<&str>) -> Package {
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
    if let Some(other) = other {
        book_rels += &rel("rId3", "worksheet", "worksheets/sheet2.xml");
        parts.push((
            "xl/worksheets/sheet2.xml".into(),
            format!("<worksheet {NS}>{other}</worksheet>"),
        ));
        parts[2].1 = parts[2]
            .1
            .replace("</sheets>", r#"<sheet name="U" sheetId="2" r:id="rId3"/></sheets>"#);
    }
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

/// What a step does to a cell: a format alone (carries nothing), a move (as a totals row moves
/// down), or a write.
enum Op {
    Style,
    Move(Cell),
    Write(CellWrite),
}

/// `package` with its sheet read as a tree (saved as it was): written as a tree, its layout
/// carried.
fn as_tree(package: Package) -> Package {
    let tree = package.tree(PART).unwrap().unwrap();
    package.with_unwritten(PART, tree).unwrap()
}

#[test]
fn a_sheet_held_as_its_rows_carries_its_facts_without_its_tree() {
    let package = book(TOTALS, Some(1));
    let workbook = Workbook::from_package(package.clone()).unwrap();
    let cache = SourceCache::default();
    cache
        .facts(&workbook, &workbook.sheets()[0], &ReadSettings::default())
        .unwrap();
    let mut writer = WorkbookWriter::for_edit(package).unwrap();
    writer
        .write("T", Cell { row: 9, column: 2 }, &CellWrite::Number(1.0), None)
        .unwrap();
    let (written, writes) = writer.finish_written().unwrap().unwrap();
    let carried = cache.carried(writes, &written);
    assert_eq!(carried.parts().collect::<Vec<_>>(), [PART]);
    assert_eq!(
        carried.layout_parts().count(),
        0,
        "the pieces are the next writer's index"
    );
    assert!(!written.holds_tree(PART) && !workbook.package().holds_tree(PART));
    let next_book = Workbook::from_package(written).unwrap();
    let next_cache = SourceCache::default();
    assert!(next_cache.take_carried(next_book.package(), carried));
    assert_eq!(*next_cache.facts_held(PART).unwrap(), fresh(&next_book));
}

/// A sheet of `rows` rows (every third one apart from the next by a blank line), cells in B..D.
fn rows_sheet(rows: u32) -> String {
    let mut sheet = format!(r#"<dimension ref="B1:D{rows}"/><sheetData>"#);
    for r in 1..=rows {
        sheet += &format!(r#"<row r="{r}"><c r="B{r}"><v>{r}</v></c><c r="D{r}"><v>1</v></c></row>"#);
        if r % 3 == 0 {
            sheet += "\n";
        }
    }
    sheet + "</sheetData>"
}

#[test]
fn a_write_to_a_held_version_lists_no_row_and_rebuilds_only_the_chunks_it_touches() {
    use crate::write::row_walks;
    use ooxml_opc::PartVersion;
    let pieces = |p: &Package| match p.part(PART) {
        Some(PartVersion::Pieces(pieces)) => pieces.clone(),
        _ => panic!("the sheet is held as pieces"),
    };
    // two writers on the held sheet, then the same writes on its tree
    let calls: [&[(u32, u32)]; 3] = [&[(5, 2), (2900, 4)], &[(7, 3), (3100, 6)], &[(1500, 1), (6, 3)]];
    let write = |start: Package, cells: &[(u32, u32)]| {
        let mut writer = WorkbookWriter::for_edit(start).unwrap();
        for (i, (row, column)) in cells.iter().enumerate() {
            let value = CellWrite::Number(f64::from(*row) + i as f64);
            writer
                .write(
                    "T",
                    Cell {
                        row: *row,
                        column: *column,
                    },
                    &value,
                    None,
                )
                .unwrap();
        }
        writer.finish_written().unwrap().unwrap().0
    };
    // two books: a clone would share the parsed tree
    let mut held = book(&rows_sheet(3000), None);
    let mut tree = as_tree(book(&rows_sheet(3000), None));
    for (call, cells) in calls.iter().enumerate() {
        let before = row_walks::so_far();
        let next = write(held.clone(), cells);
        if call > 0 {
            assert_eq!(row_walks::so_far(), before, "call {call}: the rows were listed");
            let (old, new) = (pieces(&held), pieces(&next));
            // a chunk rebuilt for each row written (one more for a new row), the rest shared
            assert!(
                new.shared_chunks(&old) + 2 * cells.len() >= old.chunk_count(),
                "call {call}"
            );
        }
        assert!(!next.holds_tree(PART), "call {call}");
        held = next;
        tree = write(tree, cells);
        assert_eq!(
            held.save().unwrap(),
            tree.save().unwrap(),
            "call {call}: saved the same"
        );
    }
    let saved = String::from_utf8(held.read(PART).unwrap().unwrap().to_vec()).unwrap();
    assert!(
        saved.contains(r#"<dimension ref="A1:F3100"/>"#),
        "the dimension from the extent"
    );
}

fn fresh(workbook: &Workbook) -> SheetFacts {
    read_cells(workbook, &workbook.sheets()[0], &ReadSettings::default(), &mut |_| true).unwrap()
}

/// `steps` versions of `start`, each written by a few random writes (and, now and then, a
/// format alone, which carries nothing); after each, the facts carried, where any, equal a
/// fresh read, the shared-string index carried, where any, equals a fresh index, and the
/// formulas that refer by address carried, where any, equal a fresh scan. How many versions
/// carried their facts, layouts, index and formulas.
fn run(start: Package, seed: u64, steps: usize, rows: u64) -> (usize, usize, usize, usize) {
    let mut state = seed;
    let mut workbook = Workbook::from_package(start).unwrap();
    let mut cache = SourceCache::default();
    let (mut carried_versions, mut layouts, mut strings, mut formulas) = (0, 0, 0, 0);
    for step in 0..steps {
        let settings = ReadSettings::default();
        cache.facts(&workbook, &workbook.sheets()[0], &settings).unwrap();
        cache.address_formulas(PART, &root_of(&workbook));
        let cell_at = |state: &mut u64| Cell {
            row: u32::try_from(next(state, rows) + 1).unwrap_or(1),
            column: u32::try_from(next(state, 7) + 1).unwrap_or(1),
        };
        let ops: Vec<(Cell, Op)> = (0..=next(&mut state, 6))
            .map(|_| {
                let cell = cell_at(&mut state);
                let op = match next(&mut state, 25) {
                    0 => Op::Style,
                    1..=3 => Op::Move(cell_at(&mut state)),
                    _ => Op::Write(value(&mut state)),
                };
                (cell, op)
            })
            .collect();
        let apply = |mut writer: WorkbookWriter| {
            for (cell, op) in &ops {
                match op {
                    Op::Style => drop(writer.set_style("T", *cell, 0)),
                    Op::Move(to) => writer.move_cell("T", *cell, *to).unwrap(),
                    // a shared formula's master other cells use is refused, nothing written
                    Op::Write(value) => drop(writer.write("T", *cell, value, None)),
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
        // a move of nothing onto nothing changes no part: the tools commit nothing then
        let Some((package, writes)) = finished.filter(|(p, _)| !p.same_parts(workbook.package())) else {
            continue;
        };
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
        formulas += usize::from(formulas_agree(&next_cache, &next_book, (seed, step)));
        (workbook, cache) = (next_book, next_cache);
    }
    (carried_versions, layouts, strings, formulas)
}

/// Whether `cache` holds the formulas that refer by address of `workbook`'s sheet, carried;
/// where it does, they equal a fresh scan.
fn formulas_agree(cache: &SourceCache, workbook: &Workbook, (seed, step): (u64, usize)) -> bool {
    let Some((_, held)) = cache.formulas_held().into_iter().find(|(p, _)| p == PART) else {
        return false;
    };
    let root = root_of(workbook);
    assert!(held.is_for(&root), "seed {seed}, step {step}");
    let fresh = AddressFormulas::scan(&root);
    assert_eq!(
        held.iter().collect::<Vec<_>>(),
        fresh.iter().collect::<Vec<_>>(),
        "seed {seed}, step {step}"
    );
    true
}

/// The sheet's root in `workbook`.
fn root_of(workbook: &Workbook) -> Arc<ooxml_xml::Element> {
    Arc::clone(workbook.package().tree(PART).unwrap().unwrap().root())
}

#[test]
fn facts_carried_by_plain_writes_equal_a_fresh_read_after_every_step() {
    let (mut carried, mut layouts, mut indexed, mut formulas, mut steps) = (0, 0, 0, 0, 0);
    for seed in 0..20 {
        for (sheet, strings, rows) in [(EXCEL, Some(1), 12), (EMPTY, Some(0), 30), (EMPTY, None, 6)] {
            let (facts, known, index, found) = run(book(sheet, strings), seed, 25, rows);
            (carried, layouts, indexed) = (carried + facts, layouts + known, indexed + index);
            formulas += found;
            steps += 25;
        }
    }
    assert!(formulas * 2 > steps, "{formulas} of {steps}");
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
    // a cell written in row 1 carries; once row 2 is written, nothing does (the sheet read as a
    // tree: its layout carries too)
    let package = as_tree(book(UNNUMBERED_CELLS, Some(0)));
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

/// A table's rows and its totals row (a label as a shared string, an inline label, a formula)
/// with a formula beside it, as an append finds them.
const TOTALS: &str = r#"<dimension ref="A1:F4"/><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"><v>1</v></c><c r="F1"><f>SUM(B:B)</f><v>3</v></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>x</t></is></c><c r="B2"><v>2</v></c></row><row r="3"><c r="A3" t="s"><v>0</v></c><c r="B3"><f>SUBTOTAL(109,B1:B2)</f><v>3</v></c><c r="C3" t="str"><v>t</v></c></row></sheetData>"#;

#[test]
fn a_totals_row_moved_down_and_its_row_written_again_carries() {
    let mut workbook = Workbook::from_package(as_tree(book(TOTALS, Some(1)))).unwrap();
    let mut cache = SourceCache::default();
    for call in 0..6u32 {
        cache
            .facts(&workbook, &workbook.sheets()[0], &ReadSettings::default())
            .unwrap();
        let totals = 3 + 2 * call;
        let mut writer = WorkbookWriter::for_edit_carrying(workbook.package().clone(), cache.take_strings())
            .unwrap()
            .with_layouts(cache.layouts());
        for column in (1..=3).rev() {
            writer
                .move_cell(
                    "T",
                    Cell { row: totals, column },
                    Cell {
                        row: totals + 2,
                        column,
                    },
                )
                .unwrap();
        }
        for row in totals..totals + 2 {
            for column in 1..=3 {
                let value = CellWrite::Number(f64::from(row * column));
                writer.write("T", Cell { row, column }, &value, None).unwrap();
            }
        }
        let (package, writes) = writer.finish_written().unwrap().unwrap();
        let carried = cache.carried(writes, &package);
        assert_eq!(carried.parts().collect::<Vec<_>>(), [PART], "call {call}");
        assert_eq!(carried.layout_parts().collect::<Vec<_>>(), [PART], "call {call}");
        let next_book = Workbook::from_package(package).unwrap();
        let next_cache = SourceCache::default();
        assert!(next_cache.take_carried(next_book.package(), carried));
        assert_eq!(*next_cache.facts_held(PART).unwrap(), fresh(&next_book), "call {call}");
        let layout = next_cache.layout(PART).unwrap();
        let again = SheetLayout::read(next_book.package(), PART).unwrap().unwrap();
        assert!(layout.knows_area() && layout.agrees(&again), "call {call}");
        (workbook, cache) = (next_book, next_cache);
    }
}

#[test]
fn a_cell_moved_off_the_edge_or_of_a_kind_its_text_decides_carries_nothing() {
    // the totals row moved down and its old row left empty: the used range may shrink
    let package = book(TOTALS, Some(1));
    let workbook = Workbook::from_package(package.clone()).unwrap();
    let cache = SourceCache::default();
    cache
        .facts(&workbook, &workbook.sheets()[0], &ReadSettings::default())
        .unwrap();
    let mut writer = WorkbookWriter::for_edit(package.clone()).unwrap();
    writer
        .move_cell("T", Cell { row: 1, column: 6 }, Cell { row: 1, column: 5 })
        .unwrap();
    let (written, writes) = writer.finish_written().unwrap().unwrap();
    assert!(cache.carried(writes, &written).parts().next().is_none());
    // a number moved: only its text tells whether it holds a value
    let mut writer = WorkbookWriter::for_edit(package).unwrap();
    writer
        .move_cell("T", Cell { row: 2, column: 2 }, Cell { row: 2, column: 3 })
        .unwrap();
    let (_, writes) = writer.finish_written().unwrap().unwrap();
    assert!(writes.sheets[0].cells.is_none() && writes.sheets[0].layout.is_none());
}

#[test]
fn what_refers_to_a_totals_row_is_read_alike_from_formulas_carried() {
    // the totals row (row 3 on), moved down two rows at a time: a formula on the other sheet
    // refers to where it starts, and the rows written refer by address to the rows around them
    let other = r#"<sheetData><row r="1"><c r="A1"><f>T!B3+1</f><v>4</v></c><c r="B1"><f>SUM(T!B:B)</f><v>4</v></c></row></sheetData>"#;
    let mut workbook = Workbook::from_package(book_with(TOTALS, Some(1), Some(other))).unwrap();
    let mut cache = SourceCache::default();
    let mut carried_steps = 0;
    for call in 0..6u32 {
        let totals = 3 + 2 * call;
        let area = crate::Area {
            first: Cell { row: totals, column: 1 },
            last: Cell { row: totals, column: 3 },
        };
        let sheet = &workbook.sheets()[0];
        let fresh = crate::source::referring(&workbook, &SourceCache::default(), sheet, area, 50).unwrap();
        assert_eq!(
            crate::source::referring(&workbook, &cache, sheet, area, 50).unwrap(),
            fresh,
            "call {call}"
        );
        // the other sheet's formula refers to the first totals row; each later one, the row
        // written above it
        let expected = if call == 0 {
            "U!A1".to_owned()
        } else {
            format!("T!C{}", totals - 1)
        };
        assert!(fresh.contains(&expected), "call {call}: {fresh:?}");
        cache.facts(&workbook, sheet, &ReadSettings::default()).unwrap();
        let mut writer = WorkbookWriter::for_edit_carrying(workbook.package().clone(), cache.take_strings())
            .unwrap()
            .with_layouts(cache.layouts());
        for column in (1..=3).rev() {
            writer
                .move_cell(
                    "T",
                    Cell { row: totals, column },
                    Cell {
                        row: totals + 2,
                        column,
                    },
                )
                .unwrap();
        }
        for row in totals..totals + 2 {
            writer
                .write("T", Cell { row, column: 1 }, &CellWrite::Number(1.0), None)
                .unwrap();
            let above = CellWrite::Formula {
                text: format!("A{row}+B{}", row - 1),
                cached: None,
            };
            writer.write("T", Cell { row, column: 2 }, &above, None).unwrap();
            let below = CellWrite::Formula {
                text: format!("B{}*2", row + 1),
                cached: None,
            };
            writer.write("T", Cell { row, column: 3 }, &below, None).unwrap();
        }
        let (package, writes) = writer.finish_written().unwrap().unwrap();
        let carried = cache.carried(writes, &package);
        let parts: Vec<&str> = carried.formula_parts().collect();
        carried_steps += usize::from(parts.len() == 2);
        let next_book = Workbook::from_package(package).unwrap();
        let next_cache = SourceCache::default();
        assert!(next_cache.take_carried(next_book.package(), carried));
        (workbook, cache) = (next_book, next_cache);
    }
    assert_eq!(carried_steps, 6, "each version read carries both sheets on");
}
