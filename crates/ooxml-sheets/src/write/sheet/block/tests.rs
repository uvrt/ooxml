//! Rows written whole ([`WorkbookWriter::write_row`]) against the same cells written one at a
//! time ([`WorkbookWriter::write`]): on made-up sheets (empty, rows with gaps and text between
//! them, rows out of order, rows without numbers, a prefixed namespace, with and without a
//! shared-string table), random rows of blanks, texts, numbers, booleans, formats, now and
//! then rich text, a formula, columns out of order or a value refused; numbers whole and not,
//! near 10^15 and past it; texts enough for shared-string indexes past the shared small
//! ones; columns past Z, AZ and up to XFD (phase 5 A3d: cells built at once). Every finished part
//! is the same byte for byte, and so are the counts, the plain-write log, the layout and the
//! shared-string index the writer leaves.

use crate::write::{Cached, CellWrite, RichRun, RowCell};
use crate::{Cell, WorkbookWriter};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const SML: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;
const PART: &str = "xl/worksheets/sheet1.xml";

/// A one-sheet workbook (`T`) whose worksheet part is `sheet`, with a shared-string table of
/// three items where `strings`.
fn book(sheet: &str, strings: bool) -> Package {
    let rel = |id: &str, kind: &str, target: &str| {
        format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"/>"#)
    };
    let mut book_rels = rel("rId1", "worksheet", "worksheets/sheet1.xml");
    let mut parts: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#.into()),
        ("_rels/.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "officeDocument", "xl/workbook.xml"))),
        ("xl/workbook.xml".into(), format!(r#"<workbook xmlns="{SML}" xmlns:r="{REL}"><sheets><sheet name="T" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
        (PART.into(), sheet.to_owned()),
    ];
    if strings {
        book_rels += &rel("rId2", "sharedStrings", "sharedStrings.xml");
        parts.push((
            "xl/sharedStrings.xml".into(),
            format!(r#"<sst xmlns="{SML}" count="3" uniqueCount="3"><si><t>t0</t></si><si><t>t1</t></si><si><r><t>t2</t></r></si><extLst/></sst>"#),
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

/// The made-up sheets the rows are written into.
fn sheets() -> Vec<String> {
    let plain = |data: &str| {
        format!(r#"<worksheet xmlns="{SML}"><dimension ref="A1"/><sheetData>{data}</sheetData><extLst/></worksheet>"#)
    };
    vec![
        plain(""),
        format!(r#"<worksheet xmlns="{SML}"><sheetData/></worksheet>"#),
        plain(
            "\n  <row r=\"2\"><c r=\"A2\"><v>1</v></c></row>\n  <row r=\"5\" spans=\"2:3\"><c r=\"B5\" t=\"s\"><v>0</v></c><c \
             r=\"C5\"><v>3</v></c></row>\n  <row r=\"9\" s=\"1\" customFormat=\"1\"><c r=\"C9\"><v>4</v></c></row>\n",
        ),
        plain("<row r=\"7\"><c r=\"A7\"><v>1</v></c></row><row r=\"3\"><c r=\"B3\"><v>2</v></c></row>"),
        plain("<row><c><v>1</v></c><c><v>2</v></c></row><row><c r=\"B2\"><v>3</v></c></row>"),
        format!(
            r#"<x:worksheet xmlns:x="{SML}"><x:dimension ref="A1"/><x:sheetData><x:row r="4"><x:c r="D4"><x:v>1</x:v></x:c></x:row></x:sheetData></x:worksheet>"#
        ),
    ]
}

fn next(state: &mut u64, n: u64) -> u64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 33) % n
}

fn value(state: &mut u64) -> CellWrite {
    match next(state, 40) {
        0..=5 => CellWrite::Blank,
        6..=15 => CellWrite::Text(
            ["t0", "t1", "t2", " lead", "two\nlines", "new", "x_x000D_"][usize::try_from(next(state, 7)).unwrap()]
                .into(),
        ),
        16..=24 => {
            CellWrite::Number([0.0, -0.0, 1.5, 42.0, 1e20, 3.25e-7, -12.0][usize::try_from(next(state, 7)).unwrap()])
        }
        25 => CellWrite::Number(
            [
                999_999_999_999_999.0,
                1e15,
                -1e15,
                1023.0,
                1024.0,
                0.1,
                5e-324,
                123_456_789.0,
            ][usize::try_from(next(state, 8)).unwrap()],
        ),
        26 => CellWrite::Number(f64::from(u32::try_from(next(state, 3000)).unwrap()) - 1500.0),
        27 => CellWrite::Text(format!("n{}", next(state, 1400))),
        28..=34 => CellWrite::Bool(next(state, 2) == 0),
        35 => CellWrite::Rich(vec![RichRun {
            text: "bold".into(),
            bold: true,
            italic: false,
            strike: false,
        }]),
        36 => CellWrite::Formula {
            text: "A1+1".into(),
            cached: Some(Cached::Number(2.0)),
        },
        // (a refused value now and then: rows are wider than they were)
        37 if next(state, 3) == 0 => CellWrite::Number(f64::NAN),
        37 => CellWrite::Number(7.0),
        _ => CellWrite::Text("t1".into()),
    }
}

/// A random row: ascending columns from A to XFD, now and then one out of order.
fn row(state: &mut u64) -> (u32, Vec<RowCell>) {
    let number = u32::try_from(next(state, 12) + 1).unwrap();
    let mut cells: Vec<RowCell> = Vec::new();
    for column in [1, 2, 3, 4, 5, 6, 26, 27, 52, 53, 702, 703, 16_384] {
        if next(state, 3) == 0 {
            continue;
        }
        let style = match next(state, 4) {
            0 => Some(0),
            1 => Some(u32::try_from(next(state, 3) + 1).unwrap()),
            _ => None,
        };
        cells.push((column, value(state), style));
    }
    if next(state, 15) == 0 && cells.len() > 1 {
        cells.swap(0, 1);
    }
    (number, cells)
}

/// What a writer leaves, every part as text, with what it logged; or the error it met.
type Left = Result<(Vec<usize>, Vec<(String, Vec<u8>)>, String), String>;

fn finish(writer: WorkbookWriter, counts: Vec<usize>) -> Left {
    let Some((package, writes)) = writer.finish_written().map_err(|e| e.to_string())? else {
        return Ok((counts, Vec::new(), String::new()));
    };
    let mut names = package.part_names();
    names.sort();
    let parts = names
        .into_iter()
        .map(|name| {
            let bytes = package.read(&name).unwrap().map(|b| b.to_vec()).unwrap_or_default();
            (name, bytes)
        })
        .collect();
    let logged = writes
        .sheets
        .iter()
        .map(|s| {
            let layout = s.layout.as_ref().map(|l| format!("{:?}", l.index()));
            format!("{} {:?} {:?}", s.part, s.cells, layout)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let strings = writes.strings.map(|s| format!("{:?}", s.view())).unwrap_or_default();
    Ok((counts, parts, format!("{logged}\n{strings}")))
}

fn open(package: &Package, compact: bool) -> WorkbookWriter {
    match compact {
        true => WorkbookWriter::of(package.clone()).unwrap(),
        false => WorkbookWriter::for_edit(package.clone()).unwrap(),
    }
}

fn whole(package: &Package, rows: &[(u32, Vec<RowCell>)], compact: bool) -> Left {
    let mut writer = open(package, compact);
    let mut counts = Vec::new();
    for (number, cells) in rows {
        counts.push(writer.write_row("T", *number, cells).map_err(|e| e.to_string())?);
    }
    finish(writer, counts)
}

fn one_by_one(package: &Package, rows: &[(u32, Vec<RowCell>)], compact: bool) -> Left {
    let mut writer = open(package, compact);
    let mut counts = Vec::new();
    for (number, cells) in rows {
        let mut changed = 0;
        for (column, value, style) in cells {
            let cell = Cell {
                row: *number,
                column: *column,
            };
            changed += usize::from(writer.write("T", cell, value, *style).map_err(|e| e.to_string())?);
        }
        counts.push(changed);
    }
    finish(writer, counts)
}

#[test]
fn rows_written_whole_equal_their_cells_written_one_at_a_time() {
    let mut refused = 0;
    let mut runs = 0;
    for (k, sheet) in sheets().iter().enumerate() {
        for strings in [true, false] {
            let package = book(sheet, strings);
            for seed in 0..60u64 {
                let mut state = seed * 7919 + u64::try_from(k).unwrap();
                let rows: Vec<(u32, Vec<RowCell>)> = (0..next(&mut state, 6) + 1).map(|_| row(&mut state)).collect();
                let compact = seed % 3 == 0;
                let a = whole(&package, &rows, compact);
                let b = one_by_one(&package, &rows, compact);
                if a.is_err() {
                    refused += 1;
                }
                runs += 1;
                assert!(
                    a == b,
                    "sheet {k}, strings {strings}, seed {seed}: rows {rows:?}\nwhole {a:?}\none at a time {b:?}"
                );
            }
        }
    }
    // the rows refused are a few, the rest written
    assert!(refused > 0 && refused * 3 < runs, "{refused} of {runs} refused");
}

#[test]
fn many_rows_written_whole_equal_their_cells_one_at_a_time() {
    // enough texts for shared-string indexes past the small ones shared, on an empty sheet
    // (its area known from the start) and on one with rows
    for (k, sheet) in sheets().iter().enumerate().filter(|(k, _)| [0, 2, 5].contains(k)) {
        for strings in [true, false] {
            let package = book(sheet, strings);
            let mut state = 11 + u64::try_from(k).unwrap();
            let rows: Vec<(u32, Vec<RowCell>)> = (20..1520u32)
                .map(|number| {
                    let cells = [1u32, 2, 3, 27, 703]
                        .into_iter()
                        .map(|column| {
                            let value = match next(&mut state, 6) {
                                0 | 5 => CellWrite::Text(format!("n{}", next(&mut state, 1800))),
                                1 => CellWrite::Number(f64::from(u32::try_from(next(&mut state, 5000)).unwrap()) / 4.0),
                                2 => CellWrite::Bool(next(&mut state, 2) == 0),
                                3 => CellWrite::Blank,
                                _ => CellWrite::Number(f64::from(number)),
                            };
                            (column, value, (column == 27).then_some(2))
                        })
                        .collect();
                    (number, cells)
                })
                .collect();
            let a = whole(&package, &rows, false);
            let b = one_by_one(&package, &rows, false);
            let Ok((_, parts, _)) = &a else { panic!("{a:?}") };
            if strings {
                // indexes past the small ones shared were written
                let table = parts
                    .iter()
                    .find(|(name, _)| name.ends_with("sharedStrings.xml"))
                    .unwrap();
                assert!(String::from_utf8_lossy(&table.1).matches("<si>").count() > 1100);
            }
            assert!(a == b, "sheet {k}, strings {strings}");
        }
    }
}

#[test]
fn a_row_the_sheet_lacks_is_made_once_with_its_cells_in_order() {
    let sheet = format!(
        r#"<worksheet xmlns="{SML}"><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>"#
    );
    let package = book(&sheet, true);
    let mut writer = WorkbookWriter::for_edit(package).unwrap();
    let cells: Vec<RowCell> = vec![
        (1, CellWrite::Number(2.5), None),
        (2, CellWrite::Text("t1".into()), Some(3)),
        (3, CellWrite::Blank, None),
        (4, CellWrite::Bool(true), None),
        (5, CellWrite::Blank, Some(2)),
    ];
    assert_eq!(writer.write_row("T", 3, &cells).unwrap(), 4);
    // a row of blanks without formats makes no row
    assert_eq!(writer.write_row("T", 4, &[(1, CellWrite::Blank, None)]).unwrap(), 0);
    let (package, _) = writer.finish_written().unwrap().unwrap();
    let text = String::from_utf8(package.read(PART).unwrap().unwrap().to_vec()).unwrap();
    assert!(
        text.contains(
            r#"<row r="3"><c r="A3"><v>2.5</v></c><c r="B3" s="3" t="s"><v>1</v></c><c r="D3" t="b"><v>1</v></c><c r="E3" s="2"/></row></sheetData>"#
        ),
        "{text}"
    );
}
