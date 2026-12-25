//! The whole-sheet facts found without typing ([`sheet_facts`]) against a typing pass over the
//! same sheet ([`read_cells`]): every field equal, or the same error, on made-up sheets --
//! fixed ones for each kind of cell and section, and random ones.

use super::sheet_facts;
use crate::cells::carry::tests::{book_with, PART};
use crate::cells::{read_cells, ReadSettings};
use crate::store::facts::{scan, Fact};
use crate::store::rows::{SheetRows, TreeReason, TEXT};
use crate::Workbook;
use ooxml_xml::{Limits, XmlError};
use std::sync::Arc;

/// Both passes over the one sheet `body` (with a table of `strings` shared strings): equal;
/// what they found.
fn same(body: &str, strings: Option<usize>) -> Result<crate::cells::SheetFacts, crate::SheetsError> {
    let workbook = Workbook::from_package(book_with(body, strings, None)).unwrap();
    let sheet = &workbook.sheets()[0];
    let settings = ReadSettings::default();
    let typed = read_cells(&workbook, sheet, &settings, &mut |_| true);
    // a fresh workbook: the scan must not lean on a store the typing pass read
    let fresh = Workbook::from_package(book_with(body, strings, None)).unwrap();
    let found = sheet_facts(&fresh, &fresh.sheets()[0], &settings);
    assert_eq!(found, typed, "{body}");
    found
}

const SECTIONS: &str = r#"<sheetPr/><dimension ref="A1:Z99"/><cols><col min="2" max="3" width="20.5" customWidth="1"/><col min="4" max="4" width="9" customWidth="1" hidden="1"/></cols><sheetData><row r="2" hidden="1"><c r="B2"><v>1</v></c></row><row r="4" customHeight="1" ht="0"><c r="C4" t="s"><v>1</v></c></row></sheetData><sheetProtection sheet="1" formatCells="0" hashValue="x"/><autoFilter ref="B2:C4"><filterColumn colId="0"><filters><filter val="1"/></filters></filterColumn></autoFilter><mergeCells count="2"><mergeCell ref="E5:F6"/><mergeCell ref="bad"/></mergeCells><hyperlinks><hyperlink ref="B2" r:id="rId9"/><hyperlink ref="C3:C4" location="T!A1"/></hyperlinks><dataValidations count="1"><dataValidation type="list" operator="between" allowBlank="1" sqref="G1:G9  H1"><formula1>"a,b"</formula1></dataValidation></dataValidations><extLst><ext uri="{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:dataValidations count="1" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:dataValidation type="list"><x14:formula1><xm:f>T!$A$1:$A$3</xm:f></x14:formula1><xm:sqref>J1:J4</xm:sqref></x14:dataValidation></x14:dataValidations></ext></extLst>"#;

/// Every kind of value, held or blank as typing finds it.
const KINDS: &str = r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>9</v></c><c r="C1" t="s"/><c r="D1" t="s"><v>x</v></c><c r="E1" t="s"><v> 1 </v></c></row><row r="2"><c r="A2" t="inlineStr"><is><t></t></is></c><c r="B2" t="inlineStr"/><c r="C2" t="inlineStr"><v>v</v></c><c r="D2" t="str"><v></v></c><c r="E2" t="str"/></row><row r="3"><c r="A3" t="b"><v>true</v></c><c r="B3" t="b"><v>2</v></c><c r="C3" t="b"/><c r="D3" t="e"><v> </v></c><c r="E3" t="e"><v>#N/A</v></c></row><row r="4"><c r="A4" t="d"><v>2026-12-18</v></c><c r="B4" t="d"><v>18/12/2026</v></c><c r="C4" t="d"><v>10:30:00Z</v></c><c r="D4" t="d"><v>2026-12-18T10:30</v></c></row><row r="5"><c r="A5"><v></v></c><c r="B5"><v>1e999</v></c><c r="C5"><v> 12 </v></c><c r="D5"><v>١٢</v></c><c r="E5"><v>+7</v></c><c r="F5"><v>.5</v></c><c r="G5" t="zz"><v>3</v></c><c r="H5" s="4"/></row><row r="9"><c r="Z9" s="1"/></row></sheetData>"#;

/// Formulas: array blocks (written, defaulted, bad), shared groups, a formula without a value.
const FORMULAS: &str = r#"<sheetData><row r="3"><c r="C3"><f t="array" ref="C3:D4">A1*2</f><v>2</v></c><c r="E3"><f t="array">B1</f></c><c r="F3"><f t="array" ref="zz">B1</f></c><c r="G3"><f t="shared" ref="G3:G5" si="0">B1+1</f></c></row><row r="4"><c r="G4"><f t="shared" si="0"/></c><c r="H4"><f>NOW()</f></c><c r="I4"><f t="dataTable" ref="I4:J5" dt2D="1" r1="A1"/></c></row></sheetData>"#;

/// What only the order of the file tells: rows not in order, cells off their row, unnumbered
/// rows and cells, cells off the grid, a strict row, something else in `sheetData`.
const ORDER: &str = r#"<sheetData><row r="5"><c r="B5"><v>1</v></c></row><row r="2"><c r="C7"><v>2</v></c><c><v>3</v></c></row><row><c><v>4</v></c></row><row r="0"><c r="XFE1"><v>5</v></c><c r="A0"><v>6</v></c><c r="$D$3"><v>7</v></c></row><x:row xmlns:x="http://purl.oclc.org/ooxml/spreadsheetml/main" r="12"><x:c r="A12"><x:v>8</x:v></x:c></x:row><other/></sheetData>"#;

#[test]
fn every_fact_is_the_typing_pass_s() {
    for body in [
        SECTIONS,
        KINDS,
        FORMULAS,
        ORDER,
        "",
        "<sheetData/>",
        r#"<dimension ref="A1"/><sheetData/>"#,
    ] {
        for strings in [None, Some(0), Some(3)] {
            same(body, strings).unwrap();
        }
    }
    let kinds = same(KINDS, Some(3)).unwrap();
    assert!(kinds.strings_missing);
    let corner = |row, column| crate::Cell { row, column };
    assert_eq!(
        kinds.used,
        Some(crate::Area {
            first: corner(1, 1),
            last: corner(5, 7)
        })
    );
    let formulas = same(FORMULAS, None).unwrap();
    assert_eq!(formulas.arrays.len(), 3, "two arrays and a data table");
}

/// One cell as both readers give it: row, column, off the grid, kind, `v`, `is`, `f`'s kind
/// and `ref`.
type Seen = (
    u32,
    u32,
    bool,
    String,
    Option<String>,
    bool,
    Option<(String, Option<String>)>,
);

/// Each cell of the sheet part `text` as the facts scan reads it and as the store reads it.
fn both_readers(text: &str) -> (Vec<Seen>, Vec<Seen>) {
    let mut scanned = Vec::new();
    let read = scan(
        PART,
        std::io::Cursor::new(text.as_bytes().to_vec()),
        &Limits::default(),
        &mut |fact| {
            if let Fact::Cell(c) = fact {
                scanned.push((
                    c.row,
                    c.column,
                    c.off_grid,
                    format!("{:?}", c.kind),
                    c.v.map(str::to_owned),
                    c.is,
                    c.formula.map(|(k, r)| (format!("{k:?}"), r.map(str::to_owned))),
                ));
            }
        },
    );
    let store =
        crate::store::SheetStore::build(PART, std::io::Cursor::new(text.as_bytes().to_vec()), &Limits::default());
    let mut stored = Vec::new();
    let whole = store.items_from(0, false, &mut |item| {
        if let crate::store::Item::Row(view) = item {
            for node in view.cells() {
                stored.push((
                    node.row(view.entry),
                    node.column(),
                    node.off_grid(),
                    format!("{:?}", node.kind()),
                    node.v().map(str::to_owned),
                    node.is().is_some(),
                    node.formula()
                        .map(|f| (format!("{:?}", f.kind()), f.reference().map(str::to_owned))),
                ));
            }
        }
        true
    });
    assert_eq!(read.is_ok(), whole.is_ok(), "{text}");
    (scanned, stored)
}

/// `body` as a sheet part's text.
fn part(body: &str) -> String {
    format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{body}</worksheet>"#
    )
}

#[test]
fn the_scan_reads_each_cell_as_the_store_does() {
    let mut state = 0x3c6e_f372_fe94_f82bu64;
    let mut bodies: Vec<String> = [SECTIONS, KINDS, FORMULAS, ORDER]
        .iter()
        .map(|b| (*b).to_owned())
        .collect();
    bodies.push(
        r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><v>x</v><is><t>y</t></is></c><c r="B1" t="s"><is><t>z</t></is><v>1</v><v>2</v></c><c r="C1"><v>a<b/>c</v><f t="array" ref="">1</f><f>2</f></c><c r="D1"><v><![CDATA[7]]>&#56;</v></c><c r="E1"><v>1<!--n-->2</v></c></row></sheetData>"#
            .to_owned(),
    );
    for round in 0..40u32 {
        let mut body = String::from("<sheetData>");
        for r in 1..=1 + round % 9 {
            body += &format!(r#"<row r="{r}">"#);
            for c in 0..(round + r) % 6 {
                body += &cell(
                    &mut state,
                    &format!("{}{r}", ["A", "B", "C", "D", "E", "F"][c as usize]),
                );
            }
            body += "</row>";
        }
        bodies.push(body + "</sheetData>");
    }
    for body in &bodies {
        let (scanned, stored) = both_readers(&part(body));
        assert!(!scanned.is_empty(), "{body}");
        assert_eq!(scanned, stored, "{body}");
    }
}

#[test]
fn a_malformed_sheet_is_refused_as_the_typing_pass_refuses_it() {
    for body in [
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></row></sheetData>"#,
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><mergeCells><mergeCell ref="A1:B2"></mergeCells>"#,
        r#"<sheetData><row r="1"><c r="A1" t="s" t="n"><v>1</v></c></row></sheetData>"#,
        r#"<sheetData><row r="1"><c r="A1"><v>&bad;</v></c></row></sheetData>"#,
    ] {
        assert!(same(body, Some(1)).is_err(), "{body}");
    }
}

/// A made-up value of a random kind.
fn cell(state: &mut u64, at: &str) -> String {
    let mut next = |n: u64| {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (*state >> 33) % n
    };
    match next(12) {
        0 => format!(r#"<c r="{at}" t="s"><v>{}</v></c>"#, next(5)),
        1 => format!(
            r#"<c r="{at}" t="inlineStr"><is><r><rPr><b/></rPr><t>i{}</t></r></is></c>"#,
            next(9)
        ),
        2 => format!(r#"<c r="{at}" t="b"><v>{}</v></c>"#, ["0", "1", "x"][next(3) as usize]),
        3 => format!(r#"<c r="{at}"><f t="array" ref="{at}">B1</f><v>1</v></c>"#),
        4 => format!(r#"<c r="{at}"><f>A1+{}</f></c>"#, next(9)),
        5 => format!(r#"<c r="{at}" s="2"/>"#),
        6 => format!(r#"<c r="{at}" t="e"><v>{}</v></c>"#, ["#REF!", ""][next(2) as usize]),
        7 => format!(
            r#"<c r="{at}" t="d"><v>{}</v></c>"#,
            ["2026-01-02", "soon"][next(2) as usize]
        ),
        8 => format!(r#"<c r="{at}" t="str"/>"#),
        _ => format!(r#"<c r="{at}"><v>{}</v></c>"#, ["1.5", "", "x", "-3"][next(4) as usize]),
    }
}

#[test]
fn random_sheets_find_the_typing_pass_s_facts() {
    let mut state = 0x6a09_e667_f3bc_c908u64;
    for round in 0..60u32 {
        let mut body = String::from("<sheetData>");
        let rows = 1 + round % 17;
        for r in 1..=rows {
            let row = r * (1 + round % 3);
            body += &format!(r#"<row r="{row}"{}>"#, if r % 4 == 0 { r#" hidden="1""# } else { "" });
            for c in 0..(round + r) % 7 {
                let letters = ["A", "B", "C", "D", "E", "F", "G"][c as usize];
                body += &cell(&mut state, &format!("{letters}{row}"));
            }
            body += "</row>";
        }
        body += "</sheetData>";
        if round % 5 == 0 {
            body += r#"<mergeCells count="1"><mergeCell ref="A1:B2"/></mergeCells>"#;
        }
        same(&body, Some(3)).unwrap();
    }
}

/// A sheet of `rows` rows of two cells.
fn rows(rows: usize) -> String {
    let rows: String = (1..=rows)
        .map(|r| format!(r#"<row r="{r}"><c r="A{r}"><v>1</v></c><c r="B{r}"><v>2</v></c></row>"#))
        .collect();
    format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#
    )
}

/// What [`scan`] meets of `part`'s text within `limits`: its cells, or its error.
fn scanned(text: &str, limits: &Limits) -> Result<usize, crate::SheetsError> {
    let mut met = 0;
    scan(
        PART,
        std::io::Cursor::new(text.as_bytes().to_vec()),
        limits,
        &mut |fact| {
            if let Fact::Cell(_) = fact {
                met += 1;
            }
        },
    )?;
    Ok(met)
}

#[test]
fn the_scan_counts_the_node_limit_per_chunk_of_rows() {
    // a row of two cells is 7 nodes (row, 2 c, 2 v, 2 texts); 1,024 rows 7,168
    let text = rows(3 * 1024);
    let limits = Limits {
        max_nodes: 8 * 1024,
        ..Limits::default()
    };
    assert_eq!(scanned(&text, &limits).unwrap(), 2 * 3 * 1024);
    // past the limit within one chunk: refused as the store refuses it
    let tight = Limits {
        max_nodes: 6 * 1024,
        ..Limits::default()
    };
    let refused = scanned(&text, &tight).unwrap_err();
    assert!(
        matches!(&refused, crate::SheetsError::Package(ooxml_opc::OpcError::Xml { part, error: XmlError::Limit { .. } }) if part == PART),
        "{refused:?}"
    );
    // the store keeps what it reads: it counts the limit per part
    let store = crate::store::SheetStore::build(PART, std::io::Cursor::new(text.into_bytes()), &limits);
    assert!(store.items_from(0, false, &mut |_| true).is_err());
}

/// What rows a pass found, comparable: `sheetData`'s place and the skeleton as written, and
/// each piece's key, span and bytes; or why the sheet is a tree.
type Shape = Result<(usize, Vec<u8>, Found), TreeReason>;

/// Each piece's key, span and bytes.
type Found = Vec<(i64, Option<(u32, u32)>, Vec<u8>)>;

fn shape(rows: &Result<SheetRows, TreeReason>) -> Shape {
    let rows = rows.as_ref().map_err(|r| *r)?;
    let pieces = rows
        .children
        .iter()
        .map(|p| (p.key(), p.span(), p.bytes().unwrap().into_owned()))
        .collect();
    Ok((rows.data, rows.skeleton.write(), pieces))
}

/// What the rows of the sheet part `text` must be, read from the whole text: the bytes
/// between `sheetData`'s tags cut at each row's start and end, each row keyed by its `r` and
/// spanning its cells' columns; the skeleton the part without them.
fn expected(text: &[u8]) -> (Vec<u8>, Found) {
    let find = |what: &[u8], from: usize| {
        text[from..]
            .windows(what.len())
            .position(|w| w == what)
            .map(|i| i + from)
    };
    let Some(open) = find(b"<sheetData>", 0).map(|at| at + b"<sheetData>".len()) else {
        return (text.to_vec(), Vec::new());
    };
    let close = find(b"</sheetData>", open).unwrap();
    let mut skeleton = text[..open].to_vec();
    skeleton.extend_from_slice(&text[close..]);
    let mut pieces = Vec::new();
    let mut at = open;
    while at < close {
        let start = find(b"<row", at).filter(|&s| s < close).unwrap_or(close);
        if start > at {
            pieces.push((TEXT, None, text[at..start].to_vec()));
        }
        if start == close {
            break;
        }
        let end = find(b"</row>", start).unwrap() + b"</row>".len();
        let row = std::str::from_utf8(&text[start..end]).unwrap();
        let number: i64 = row
            .split("r=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let columns: Vec<u32> = row
            .split("<c r=\"")
            .skip(1)
            .map(|c| crate::Cell::parse(c.split('"').next().unwrap()).unwrap().column)
            .collect();
        let span = columns.iter().min().copied().zip(columns.iter().max().copied());
        pieces.push((number, span, text[start..end].to_vec()));
        at = end;
    }
    (skeleton, pieces)
}

/// The rows of the one sheet of `package` ([`SheetRows::of`]: the plain pass where it takes
/// the part), the token pass finding the same, their array blocks those [`sheet_facts`] finds.
fn passed(package: &ooxml_opc::Package) -> Shape {
    let workbook = Workbook::from_package(package.clone()).unwrap();
    let rows = SheetRows::of(package, PART).unwrap();
    let text = package.read_saved(PART).unwrap().unwrap();
    crate::store::quick::agree(&text, &package.limits().xml, 4).unwrap();
    if let Ok(found) = &rows {
        let facts = sheet_facts(&workbook, &workbook.sheets()[0], &ReadSettings::default()).unwrap();
        let cells = found.cells.as_ref().unwrap();
        assert_eq!(&*cells.arrays, facts.arrays.as_slice());
        let strings = workbook.strings().unwrap().len();
        assert_eq!(cells.sheet_facts(found.skeleton.root(), strings), Some(facts));
    }
    shape(&rows)
}

/// `package` with its sheet part's bytes `text`, as stored (`stored`) or as bytes put.
fn with_part(package: &ooxml_opc::Package, text: &[u8], stored: bool) -> ooxml_opc::Package {
    let put = package.with_bytes(PART, Arc::from(text));
    if stored {
        ooxml_opc::Package::open(Arc::from(put.save().unwrap()), put.limits()).unwrap()
    } else {
        put
    }
}

#[test]
fn the_one_pass_finds_the_rows_the_whole_text_holds_and_refuses_what_it_refused() {
    let base = book_with(KINDS, Some(3), None);
    let ns = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#;
    let long: String = (1..=1500)
        .map(|r| format!(r#"<row r="{r}"><c r="B{r}"><v>{r}</v></c><c r="E{r}" t="inlineStr"><is><t>made-up {r}</t></is></c></row>"#))
        .collect();
    let good = [
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{ns}<dimension ref="A1"/><sheetData>{long}</sheetData><mergeCells count="1"><mergeCell ref="A1:B2"/></mergeCells></worksheet>"#),
        format!("\u{feff}<?xml version=\"1.0\"?>\n{ns}<sheetData>\n<row r=\"2\"><c r=\"C2\"><v>1</v></c></row>\n</sheetData></worksheet>\n"),
        format!("{ns}<sheetData/></worksheet>"),
        format!("{ns}<sheetData></sheetData></worksheet>"),
    ];
    for text in &good {
        let (skeleton, pieces) = expected(text.as_bytes());
        for stored in [true, false] {
            let package = with_part(&base, text.as_bytes(), stored);
            let (data, written, found) = passed(&package).unwrap();
            assert_eq!(found, pieces, "{stored}");
            let tree = ooxml_xml::parse(&skeleton, &ooxml_xml::Limits::default()).unwrap();
            assert_eq!(
                (written, data),
                (tree.write(), usize::from(text.contains("<dimension")))
            );
        }
    }
    let refused = [
        ("<row r=\"1\"/><!-- a note --><row r=\"2\"/>", TreeReason::Unordered),
        ("<row r=\"2\"/><row r=\"1\"/>", TreeReason::Unordered),
        ("<row/>", TreeReason::Unordered),
        ("<other/>", TreeReason::Unordered),
        ("<row r=\"1\"><c r=\"1A\"><v>1</v></c></row>", TreeReason::CellReference),
        (
            "<row r=\"1\"><c r=\"A1\"><v><![CDATA[1]]></v></c></row>",
            TreeReason::NotVerbatim,
        ),
        ("<row r='1'><c r=\"A1\"><v>1</v></c></row>", TreeReason::NotVerbatim),
        (
            "<row r=\"1\"><c r=\"A1\"><v>&#49;</v></c></row>",
            TreeReason::NotVerbatim,
        ),
    ];
    for (rows, reason) in refused {
        let text = format!("{ns}<sheetData>{rows}</sheetData></worksheet>");
        for stored in [true, false] {
            assert_eq!(
                passed(&with_part(&base, text.as_bytes(), stored)),
                Err(reason),
                "{rows}"
            );
        }
    }
    let none = format!("{ns}<dimension ref=\"A1\"/></worksheet>");
    assert_eq!(
        passed(&with_part(&base, none.as_bytes(), true)),
        Err(TreeReason::NoSheetData)
    );
    // the part's node limit counts for the rows as for a pass that keeps them: past it, a tree
    let limits = ooxml_opc::Limits {
        xml: ooxml_xml::Limits {
            max_nodes: 10_000,
            ..ooxml_xml::Limits::default()
        },
        ..ooxml_opc::Limits::default()
    };
    let tight = ooxml_opc::Package::open(
        Arc::from(with_part(&base, good[0].as_bytes(), false).save().unwrap()),
        &limits,
    )
    .unwrap();
    assert_eq!(
        shape(&SheetRows::of(&tight, PART).unwrap()),
        Err(TreeReason::Unreadable)
    );
}
