//! The store against made-up sheet parts: what a block holds of each cell for both readers,
//! reads that read on from where the last one stopped, faults met only by the reads that get
//! to them (the part's XML, its encoding, its entry's corruption), a part read from its zip
//! entry as it is inflated, and one store read and read on from several threads.

use super::*;
use crate::store::Kind;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
const STRICT: &str = "http://purl.oclc.org/ooxml/spreadsheetml/main";

fn store(body: &str) -> Arc<SheetStore> {
    let xml = format!("<worksheet {NS}>{body}</worksheet>");
    Arc::new(SheetStore::build(
        "sheet.xml",
        std::io::Cursor::new(xml.into_bytes()),
        &Limits::default(),
    ))
}

/// Each row's number and its cells' (column, v, is, edit value), from the row at `from`.
type Seen = Vec<(u32, Vec<(u32, Option<String>, Option<String>, Option<String>)>)>;

fn seen(store: &SheetStore, from: usize) -> Seen {
    let mut out = Vec::new();
    let all = store
        .rows_from(from, &mut |row| {
            let cells = row
                .cells()
                .map(|c| {
                    (
                        c.column(),
                        c.v().map(str::to_owned),
                        c.is().map(str::to_owned),
                        c.edit_value().map(str::to_owned),
                    )
                })
                .collect();
            out.push((row.entry.number(), cells));
            true
        })
        .unwrap();
    assert!(all);
    out
}

#[test]
fn a_cell_holds_its_last_children_for_0_1() {
    let s = store(
        r#"<sheetData><row r="3" hidden="1"><c r="A3" s="2"><f t="shared" si="0">B3*2</f><v>4</v><v>5</v></c><extLst><c r="Z9"/></extLst><c r="B3" t="inlineStr"><is><t>x</t></is><is><r><t>y</t></r></is><v/></c></row><row><c><v>7</v></c></row></sheetData>"#,
    );
    let mut checked = 0;
    s.rows_from(0, &mut |row| {
        let cells: Vec<CellRef<'_>> = row.cells().collect();
        if row.index == 0 {
            assert!(row.entry.hidden());
            assert_eq!(
                cells.len(),
                2,
                "a `c` outside the row's own children is not one of its cells"
            );
            let (a, b) = (cells[0], cells[1]);
            assert_eq!(
                (a.column(), a.style(), a.kind(), a.v()),
                (1, 2, Kind::Number, Some("5"))
            );
            let f = a.formula().unwrap();
            assert_eq!(
                (f.kind(), f.group(), f.reference(), f.text()),
                (FormulaKind::Shared, Some("0"), None, Some("B3*2"))
            );
            assert_eq!(
                (b.kind(), b.v(), b.is(), b.formula().is_none()),
                (Kind::Inline, None, Some("y"), true)
            );
            // ooxml-edit reads the first `v` and the first `is`
            assert_eq!((a.edit_value(), b.edit_value()), (Some("4"), Some("x")));
        } else {
            assert_eq!((row.entry.number(), cells[0].column(), cells[0].v()), (4, 1, Some("7")));
        }
        checked += 1;
        true
    })
    .unwrap();
    assert_eq!(checked, 2);
}

#[test]
fn ooxml_edit_reads_its_own_cells() {
    let s = store(&format!(
        r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>a</t><r><t>b</t></r></is></c><c r="B1" t="inlineStr"><is><r><r><t>n</t></r><t>w</t></r></is></c><c r="C1"><v xmlns="{STRICT}">9</v></c><c r="D1"><v></v></c><c r="$E$1"><v>1</v></c><c xmlns="{STRICT}" r="F1"><v>2</v></c><c r="g1" t="inlineStr"><v>v</v></c></row><row xmlns="{STRICT}" r="2"><c r="A2"><v>3</v></c></row></sheetData>"#
    ));
    let edit: Vec<_> = seen(&s, 0)
        .into_iter()
        .flat_map(|(_, cells)| cells.into_iter().map(|c| c.3))
        .collect();
    let read: Vec<_> = seen(&s, 0)
        .into_iter()
        .flat_map(|(_, cells)| cells.into_iter().map(|c| c.2.or(c.1)))
        .collect();
    let some = |t: &str| Some(t.to_owned());
    // 0.1: the `t` and the runs' `t` joined; the runs' own `t`; the strict `v`; ...
    assert_eq!(
        read,
        [
            some("ab"),
            some("w"),
            some("9"),
            some(""),
            some("1"),
            some("2"),
            some("v"),
            some("3")
        ]
    );
    // ooxml-edit: the runs' `t` alone; nested runs' `t` too; no transitional `v`; an empty
    // `v` is no value; an inline string with no `is` has none
    assert_eq!(
        edit,
        [some("b"), some("nw"), None, None, some("1"), some("2"), None, some("3")]
    );
    s.rows_from(0, &mut |row| {
        let hidden: Vec<bool> = row.cells().map(|c| c.edit_hidden()).collect();
        if row.index == 0 {
            assert_eq!(hidden, [false, false, false, false, false, true, false]);
            let refs: Vec<String> = row
                .cells()
                .map(|c| match c.edit_ref() {
                    EditRef::Next => "next".to_owned(),
                    EditRef::Column(at) => at.to_string(),
                    EditRef::Text(text) => text.to_owned(),
                })
                .collect();
            assert_eq!(refs, ["1", "2", "3", "4", "$E$1", "6", "g1"]);
        } else {
            assert!(row.entry.strict());
        }
        true
    })
    .unwrap();
}

#[test]
fn cells_off_their_row_and_the_grid_are_placed_as_0_1_places_them() {
    let s = store(
        r#"<sheetData><row r="2"><c r="B5"><v>1</v></c><c><v>2</v></c><c r="XFE2"><v>3</v></c><c><v>4</v></c></row><row r="0"><c><v>5</v></c></row></sheetData>"#,
    );
    let mut placed = Vec::new();
    s.rows_from(0, &mut |row| {
        for c in row.cells() {
            placed.push((c.row(row.entry), c.column(), c.off_grid()));
        }
        true
    })
    .unwrap();
    // a row numbered off the grid is the one after the one before
    assert_eq!(
        placed,
        [
            (5, 2, false),
            (2, 3, false),
            (2, 16_385, true),
            (2, 16_386, true),
            (3, 1, false)
        ]
    );
    let decoded = s.decoded().unwrap();
    let mut at_five = Vec::new();
    decoded.cells_at(5, &mut |row, c| {
        at_five.push((row.entry.number(), c.v().map(str::to_owned)))
    });
    assert_eq!(at_five, [(2, Some("1".to_owned()))]);
    assert_eq!(decoded.rows_between(1, 9), [2, 3, 5]);
}

/// A sheet of `rows` rows, with what can sit between rows: whitespace, comments, elements
/// that are not rows, a namespace redeclared on a row.
fn long_sheet(rows: u32) -> String {
    let mut body = String::from("<sheetData>\n");
    for r in 1..=rows {
        match r % 7 {
            0 => body.push_str(&format!(r#"<!-- {r} --><row r="{r}"><c r="A{r}"><v>{r}</v></c></row>"#)),
            1 => body.push_str(&format!(
                r#"<x:row xmlns:x="{STRICT}" r="{r}"><x:c><x:v>{r}</x:v></x:c></x:row>"#
            )),
            2 => body.push_str(&format!(
                r#"<other/><row><c r="B{r}" t="inlineStr"><is><t>t{r}</t></is></c></row>"#
            )),
            _ => body.push_str(&format!("<row r=\"{r}\"><c><v>{r}</v></c><c><v>-{r}</v></c></row>\n")),
        }
    }
    body.push_str("</sheetData><mergeCells><mergeCell ref=\"A1:B2\"/></mergeCells>");
    body
}

#[test]
fn every_block_reads_on_from_where_the_scan_stopped() {
    let rows = 3 * MAX_BLOCK_ROWS as u32 + 17;
    let s = store(&long_sheet(rows));
    let all = seen(&s, 0);
    assert_eq!(all.len(), rows as usize);
    let sizes: Vec<usize> = s.state().blocks.iter().map(|b| b.rows()).collect();
    assert_eq!(sizes.iter().sum::<usize>(), rows as usize);
    assert!(sizes.iter().all(|&n| (1..=MAX_BLOCK_ROWS).contains(&n)));
    assert!(sizes.len() < 50, "a long read takes few steps: {sizes:?}");
    assert_eq!(seen(&store(&long_sheet(rows)), 0), all);
    let whole = store(&long_sheet(rows));
    whole.decoded().unwrap();
    let sizes: Vec<usize> = whole.state().blocks.iter().map(|b| b.rows()).collect();
    assert_eq!(
        sizes[..5],
        [64, 64, 128, 256, 512],
        "a read to the end reads whole blocks"
    );
    for (number, (row, cells)) in (1..).zip(&all) {
        assert_eq!(*row, number);
        let text = number.to_string();
        assert_eq!(
            cells[0]
                .1
                .as_deref()
                .or(cells[0].2.as_deref())
                .map(|v| v.trim_start_matches('t')),
            Some(&*text)
        );
    }
    // a fresh store read from a later row reads what the whole read read there
    for from in [0, 1, 63, 64, 65, 700, 1024, 1025, 2048, rows as usize - 1] {
        assert_eq!(seen(&store(&long_sheet(rows)), from), all[from..], "from {from}");
    }
    assert_eq!(s.others().len(), 1);
    assert_eq!(s.others()[0].0, rows as usize);
}

#[test]
fn a_read_reads_a_few_rows_past_what_it_needs() {
    let s = store(&long_sheet(2000));
    let mut first = Vec::new();
    let all = s
        .rows_from(0, &mut |row| {
            first.push(row.entry.number());
            first.len() < 10
        })
        .unwrap();
    assert!(!all);
    assert_eq!(first, (1..=10).collect::<Vec<u32>>());
    assert_eq!(
        (s.state().rows, s.state().end.is_none()),
        (18, true),
        "a few rows past the 10th"
    );
    // the rows read are not read again; the next read reads on from where this one stopped
    let before = Arc::clone(&s.state().blocks[0].block);
    assert_eq!(seen(&s, 100).len(), 1900);
    assert!(Arc::ptr_eq(&before, &s.state().blocks[0].block));
    assert_eq!(s.state().rows, 2000);
    assert_eq!(s.others().len(), 1, "the `mergeCells` after the rows");
}

#[test]
fn one_sheet_is_read_from_several_threads() {
    let s = store(&long_sheet(5 * MAX_BLOCK_ROWS as u32));
    let expected = seen(&store(&long_sheet(5 * MAX_BLOCK_ROWS as u32)), 0);
    std::thread::scope(|scope| {
        let readers: Vec<_> = (0..8)
            .map(|k| {
                let s = Arc::clone(&s);
                scope.spawn(move || seen(&s, (k * 97) % 300))
            })
            .collect();
        for (k, reader) in readers.into_iter().enumerate() {
            assert_eq!(reader.join().unwrap(), expected[(k * 97) % 300..]);
        }
    });
}

#[test]
fn two_threads_read_on_at_once() {
    for _ in 0..20 {
        let s = store(&long_sheet(3000));
        let expected = seen(&store(&long_sheet(3000)), 0);
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let readers: Vec<_> = [0, 2500]
                .into_iter()
                .map(|from| {
                    let (s, start) = (Arc::clone(&s), &start);
                    scope.spawn(move || {
                        start.wait();
                        (from, seen(&s, from))
                    })
                })
                .collect();
            for reader in readers {
                let (from, rows) = reader.join().unwrap();
                assert_eq!(rows, expected[from..]);
            }
        });
        let firsts: Vec<usize> = s.state().blocks.iter().map(|b| b.first).collect();
        assert!(firsts.windows(2).all(|w| w[0] < w[1]), "no block read twice");
    }
}

/// The rows a read of `s` hands out until it reads `wanted` of them, and how it ends.
fn read_until(s: &SheetStore, wanted: usize) -> (usize, Result<bool, SheetsError>) {
    let mut handed = 0;
    let end = s.rows_from(0, &mut |_| {
        handed += 1;
        handed < wanted
    });
    (handed, end)
}

#[test]
fn a_fault_is_met_only_by_the_reads_that_get_to_it() {
    // a malformed part past the rows read: the rows before it are read, as a streaming
    // read reads them
    let mut body = long_sheet(300);
    body.push_str("<bad>");
    let s = store(&body);
    assert!(matches!(read_until(&s, 5), (5, Ok(false))));
    assert!(matches!(read_until(&s, 300), (300, Ok(false))));
    assert!(matches!(
        read_until(&s, usize::MAX),
        (300, Err(SheetsError::Package(_)))
    ));
    assert!(s.decoded().is_err());
    // a malformed row: the rows before it are handed out, then the error
    let s = store(&format!(
        "{}<row r=\"301\"><c><v>1</v></row></sheetData>",
        long_sheet(300).split("</sheetData>").next().unwrap()
    ));
    assert!(matches!(read_until(&s, 100), (100, Ok(false))));
    assert!(matches!(
        read_until(&s, usize::MAX),
        (300, Err(SheetsError::Package(_)))
    ));
    // a limit is met where a full read meets it
    let limits = Limits {
        max_nodes: 6,
        ..Limits::default()
    };
    let xml = format!("<worksheet {NS}><sheetData><row><c><v>1</v></c></row><row/></sheetData></worksheet>");
    let s = Arc::new(SheetStore::build(
        "sheet.xml",
        std::io::Cursor::new(xml.into_bytes()),
        &limits,
    ));
    assert!(matches!(read_until(&s, 1), (1, Ok(false))));
    assert!(matches!(read_until(&s, 2), (1, Err(SheetsError::Package(_)))));
}

/// A package of one sheet part, `xml`, stored or deflated; `change` alters the package's bytes.
fn package(xml: &[u8], method: ooxml_zip::Method, change: impl FnOnce(&mut Vec<u8>)) -> ooxml_opc::Package {
    let mut w = ooxml_zip::Writer::new();
    let entry = ooxml_zip::NewEntry {
        name: "xl/worksheets/sheet1.xml".into(),
        method,
        dos_time: 0,
        dos_date: 33,
        external_attr: 0,
        create_system: 3,
    };
    w.add(&entry, xml).unwrap();
    let mut bytes = w.finish(b"").unwrap();
    change(&mut bytes);
    ooxml_opc::Package::open(Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap()
}

fn from_package(package: &ooxml_opc::Package) -> Arc<SheetStore> {
    let source = package.reader("xl/worksheets/sheet1.xml").unwrap().unwrap();
    Arc::new(SheetStore::build(
        "xl/worksheets/sheet1.xml",
        source,
        &Limits::default(),
    ))
}

#[test]
fn a_part_is_read_from_its_entry_as_it_is_inflated() {
    // about 3 MB of text: several windows of the scan
    let rows = 60_000;
    let xml = format!("<worksheet {NS}>{}</worksheet>", long_sheet(rows));
    assert!(xml.len() > 5 << 19, "{}", xml.len());
    let expected = seen(&store(&long_sheet(rows)), 0);
    for method in [ooxml_zip::Method::Deflated, ooxml_zip::Method::Stored] {
        let package = package(xml.as_bytes(), method, |_| {});
        let s = from_package(&package);
        assert_eq!(seen(&s, 0), expected, "{method:?}");
        let s = from_package(&package);
        assert_eq!(seen(&s, 40_000), expected[40_000..], "{method:?}");
        let s = from_package(&package);
        assert!(!s.rows_from(0, &mut |row| row.index < 30_000).unwrap());
        // the part's text is held a window at a time, never whole
        let held = s.held().text;
        assert!(held > 0 && held <= 2 << 20, "{method:?}: {held} bytes of {}", xml.len());
        s.decoded().unwrap();
        assert_eq!(s.held().text, 0, "let go at the end");
    }
}

#[test]
fn a_corrupt_entry_is_met_by_the_reads_that_get_to_its_end() {
    let xml = format!("<worksheet {NS}>{}</worksheet>", long_sheet(3000));
    // a digit of the last row's value changed in the stored data: its CRC-32 is wrong
    let at = xml.rfind("<v>").unwrap() + 3;
    let package = package(xml.as_bytes(), ooxml_zip::Method::Stored, |bytes| {
        let start = bytes.windows(xml.len()).position(|w| w == xml.as_bytes()).unwrap();
        bytes[start + at] = if bytes[start + at] == b'1' { b'2' } else { b'1' };
    });
    let s = from_package(&package);
    assert!(matches!(read_until(&s, 100), (100, Ok(false))));
    // the rows before the fault, less those of the text read ahead with it
    let (handed, end) = read_until(&s, usize::MAX);
    assert!((100..3000).contains(&handed), "{handed}");
    let error = end.unwrap_err().to_string();
    assert!(
        error.starts_with("xl/worksheets/sheet1.xml: ") && error.contains("is corrupt: bad CRC-32"),
        "{error}"
    );
    assert!(s.decoded().is_err());
}

#[test]
fn bytes_not_in_the_parts_encoding_are_met_by_the_reads_that_get_to_them() {
    let mut xml = format!("<worksheet {NS}>{}", long_sheet(3000)).into_bytes();
    xml.extend_from_slice(b"<x>\xFF</x></worksheet>");
    let at = xml.len() - 18;
    xml[at] = 0xFF;
    for method in [ooxml_zip::Method::Deflated, ooxml_zip::Method::Stored] {
        let s = from_package(&package(&xml, method, |_| {}));
        assert!(matches!(read_until(&s, 100), (100, Ok(false))));
        let (handed, end) = read_until(&s, usize::MAX);
        assert!((100..=3000).contains(&handed), "{method:?}: {handed}");
        let error = end.unwrap_err();
        assert!(
            matches!(
                &error,
                SheetsError::Package(ooxml_opc::OpcError::Xml { part, error: ooxml_xml::XmlError::Encoding(_) })
                    if part == "xl/worksheets/sheet1.xml"
            ),
            "{error:?}"
        );
    }
}
