//! Each code on a made-up workbook damaged for it; the issues expected are what xlsx-agent
//! 0.1.43's `Workbook.validate` gives on the same parts (e52b differential, 2026-12-08).

use super::{issues, Checker, CODES};
use crate::{SheetsError, Workbook};
use ooxml_base::Limits;
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;
const S1: &str = "xl/worksheets/sheet1.xml";
const T1: &str = "xl/tables/table1.xml";
const CT: &str = "[Content_Types].xml";
const BOOK_RELS: &str = "xl/_rels/workbook.xml.rels";

fn parts() -> Vec<(String, String)> {
    let rel = |id: &str, kind: &str, target: &str| {
        format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"/>"#)
    };
    vec![
        (CT.into(), r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#.into()),
        ("_rels/.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "officeDocument", "xl/workbook.xml"))),
        ("xl/workbook.xml".into(), format!(r#"<workbook {NS}><sheets><sheet name="Stock" sheetId="1" r:id="rId1"/><sheet name="Q3 sales" sheetId="2" r:id="rId2"/></sheets><definedNames><definedName name="Total">Stock!$B$2:$B$3</definedName><definedName name="Local" localSheetId="1">'Q3 sales'!$A$1</definedName></definedNames></workbook>"#)),
        (BOOK_RELS.into(), format!("{RELS}{}{}{}{}{}</Relationships>", rel("rId1", "worksheet", "worksheets/sheet1.xml"), rel("rId2", "worksheet", "worksheets/sheet2.xml"), rel("rId3", "sharedStrings", "sharedStrings.xml"), rel("rId4", "styles", "styles.xml"), rel("rId5", "calcChain", "calcChain.xml"))),
        ("xl/sharedStrings.xml".into(), format!(r#"<sst {NS} count="4" uniqueCount="3"><si><t>Item</t></si><si><t>Qty</t></si><si><r><t>Wid</t></r><r><t>get</t></r></si></sst>"#)),
        ("xl/styles.xml".into(), format!(r#"<styleSheet {NS}><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>"#)),
        (S1.into(), format!(r#"<worksheet {NS}><dimension ref="A1:C3"/><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2" s="1"><v>5</v></c><c r="C2"><f>B2*2</f><v>10</v></c></row><row r="3"><c r="A3" t="inlineStr"><is><t>Bolt</t></is></c><c r="B3"><v>7</v></c><c r="C3"><f>B3*2</f><v>14</v></c></row></sheetData><tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>"#)),
        ("xl/worksheets/_rels/sheet1.xml.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "table", "../tables/table1.xml"))),
        (T1.into(), format!(r#"<table {NS} id="1" name="Items" displayName="Items" ref="A1:B3"><tableColumns count="2"><tableColumn id="1" name="Item"/><tableColumn id="2" name="Qty"/></tableColumns></table>"#)),
        ("xl/worksheets/sheet2.xml".into(), format!(r#"<worksheet {NS}><dimension ref="A1"/><sheetData><row r="1"><c r="A1" t="s"><v>1</v></c></row></sheetData></worksheet>"#)),
        ("xl/calcChain.xml".into(), format!(r#"<calcChain {NS}><c r="C2" i="1"/><c r="C3"/></calcChain>"#)),
    ]
}

/// The made-up workbook with each `(part, from, to)` replaced once (a part added when it
/// has no `from`).
fn damaged(changes: &[(&str, &str, &str)]) -> Workbook {
    let mut parts = parts();
    for (part, from, to) in changes {
        match parts.iter_mut().find(|(name, _)| name == part) {
            Some((_, text)) => {
                assert!(text.contains(from), "{part}: {from}");
                *text = text.replacen(from, to, 1);
            }
            None => parts.push(((*part).into(), (*to).into())),
        }
    }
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
    Workbook::open(Arc::from(writer.finish(b"").unwrap()), &Limits::default()).unwrap()
}

fn found(book: &Workbook, sheets: Option<&[String]>) -> Vec<(String, String, usize)> {
    issues(book, sheets)
        .unwrap()
        .into_iter()
        .map(|i| (i.code.to_owned(), i.address, i.count))
        .collect()
}

fn expect(changes: &[(&str, &str, &str)], want: &[(&str, &str, usize)]) {
    let want: Vec<(String, String, usize)> = want.iter().map(|(c, a, n)| ((*c).into(), (*a).into(), *n)).collect();
    assert_eq!(found(&damaged(changes), None), want, "{changes:?}");
}

#[test]
fn a_clean_workbook_has_no_issue() {
    expect(&[], &[]);
    // what reads alike in another form: a reversed dimension, `$` and lower case, no `r`
    expect(&[(S1, "A1:C3", "C3:A1"), (S1, r#"<c r="B3">"#, r#"<c r="$b$3">"#)], &[]);
    expect(&[(S1, r#"<c r="B3">"#, "<c>"), (S1, r#"<row r="3">"#, "<row>")], &[]);
    expect(&[(S1, r#"<row r="3">"#, r#"<row r=" 03">"#)], &[]);
}

#[test]
fn rows_and_cells_out_of_order_or_misnamed() {
    expect(
        &[(S1, r#"<row r="3">"#, r#"<row r="2">"#)],
        &[
            ("row_order", "Stock!2:2", 1),
            ("cell_row", "Stock!A3", 3),
            ("calc_chain", "Stock!C3", 1),
        ],
    );
    expect(
        &[(S1, r#"<c r="B2" s="1">"#, r#"<c r="A2" s="1">"#)],
        &[("cell_order", "Stock!A2", 1)],
    );
    expect(
        &[(S1, r#"<c r="B3">"#, r#"<c r="B4">"#)],
        &[("cell_row", "Stock!B4", 1)],
    );
    expect(
        &[(S1, r#"<c r="B3">"#, r#"<c r="B03x">"#)],
        &[("bad_reference", "Stock!B3", 1)],
    );
    expect(
        &[(S1, r#"<row r="3">"#, r#"<row r="0">"#)],
        &[("bad_reference", "Stock!0", 1)],
    );
}

#[test]
fn shared_strings_and_styles() {
    let cell = r#"<c r="A2" t="s"><v>2</v></c>"#;
    expect(
        &[(S1, cell, r#"<c r="A2" t="s"><v>9</v></c>"#)],
        &[("shared_string", "Stock!A2", 1)],
    );
    expect(
        &[(S1, cell, r#"<c r="A2" t="s"/>"#)],
        &[("shared_string", "Stock!A2", 1)],
    );
    expect(&[(S1, cell, r#"<c r="A2" t="s"><v> 2 </v></c>"#)], &[]);
    let sst = "xl/sharedStrings.xml";
    expect(
        &[(sst, r#"uniqueCount="3""#, r#"uniqueCount="4""#)],
        &[("shared_string_count", sst, 1)],
    );
    expect(
        &[(sst, r#"count="4""#, r#"count="5""#)],
        &[("shared_string_count", sst, 1)],
    );
    expect(&[(S1, r#"s="1""#, r#"s="2""#)], &[("style", "Stock!B2", 1)]);
    expect(&[(S1, r#"s="1""#, r#"s="x""#)], &[("style", "Stock!B2", 1)]);
    let formats = r#"<cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs>"#;
    expect(&[("xl/styles.xml", formats, "")], &[("style", "Stock!B2", 1)]);
    // without a styles part no style is checked; without a table every `t="s"` is an issue
    let styles = format!(r#"<Relationship Id="rId4" Type="{REL}/styles" Target="styles.xml"/>"#);
    expect(&[(BOOK_RELS, &styles, ""), (S1, r#"s="1""#, r#"s="9""#)], &[]);
    let strings = format!(r#"<Relationship Id="rId3" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/>"#);
    expect(
        &[(BOOK_RELS, &strings, "")],
        &[("shared_string", "Stock!A1", 3), ("shared_string", "'Q3 sales'!A1", 1)],
    );
}

#[test]
fn the_dimension_holds_every_cell() {
    expect(&[(S1, "A1:C3", "A1:B2")], &[("dimension", "Stock!", 1)]);
    expect(&[(S1, "A1:C3", "nope")], &[("dimension", "Stock!", 1)]);
    expect(
        &[(S1, "</row></sheetData>", r#"</row><c r="D3"><v>1</v></c></sheetData>"#)],
        &[("dimension", "Stock!", 1)],
    );
}

#[test]
fn tables() {
    let table2 = |more: &str| {
        format!(
            r#"<table {NS} {more}><tableColumns count="2"><tableColumn id="1" name="A"/><tableColumn id="2" name="B"/></tableColumns></table>"#
        )
    };
    let rel = format!(r#"<Relationship Id="rId2" Type="{REL}/table" Target="../tables/table2.xml"/></Relationships>"#);
    let with = |table: String, want: &[(&str, &str, usize)]| {
        expect(
            &[
                ("xl/worksheets/_rels/sheet1.xml.rels", "</Relationships>", &rel),
                ("xl/tables/table2.xml", "", &table),
            ],
            want,
        );
    };
    let t2 = "xl/tables/table2.xml";
    with(
        table2(r#"id="2" name="Other" ref="B2:C3""#),
        &[("table_overlap", t2, 1)],
    );
    with(table2(r#"id="2" name="items" ref="E1:F3""#), &[("table_name", t2, 1)]);
    with(table2(r#"id="1" name="Other" ref="E1:F3""#), &[("table_name", t2, 1)]);
    expect(&[(T1, r#"ref="A1:B3""#, r#"ref="bad""#)], &[("table_ref", T1, 1)]);
    expect(&[(T1, r#"ref="A1:B3""#, r#"ref="A1:C3""#)], &[("table_columns", T1, 1)]);
    let header = r#"<c r="B1" t="s"><v>1</v></c>"#;
    expect(
        &[(S1, header, r#"<c r="B1" t="s"><v>2</v></c>"#)],
        &[("table_header", "Stock!B1", 1)],
    );
    expect(
        &[(S1, header, r#"<c r="B1" t="inlineStr"><is><t>Qty </t></is></c>"#)],
        &[
            ("shared_string_count", "xl/sharedStrings.xml", 1),
            ("table_header", "Stock!B1", 1),
        ],
    );
    expect(
        &[(S1, header, r#"<c r="B1" t="str"><f>"Qty"</f><v>Qty</v></c>"#)],
        &[("shared_string_count", "xl/sharedStrings.xml", 1)],
    );
}

#[test]
fn names_and_the_package() {
    let book = "xl/workbook.xml";
    let names = "</definedNames>";
    let twice = r#"<definedName name="TOTAL">Stock!$A$1</definedName></definedNames>"#;
    expect(&[(book, names, twice)], &[("name_duplicate", "TOTAL", 1)]);
    let scoped = r#"<definedName name="total" localSheetId="0">Stock!$A$1</definedName></definedNames>"#;
    expect(&[(book, names, scoped)], &[]);
    expect(
        &[(book, r#"localSheetId="1""#, r#"localSheetId="7""#)],
        &[("name_scope", "Local", 1)],
    );
    let theme = format!(r#"<Relationship Id="rId9" Type="{REL}/theme" Target="theme/theme1.xml"/></Relationships>"#);
    expect(
        &[(BOOK_RELS, "</Relationships>", &theme)],
        &[("missing_part", "xl/_rels/workbook.xml.rels#rId9", 1)],
    );
    let link = format!(
        r#"<Relationship Id="rId9" Type="{REL}/hyperlink" Target="http://x/y" TargetMode="External"/></Relationships>"#
    );
    expect(&[(BOOK_RELS, "</Relationships>", &link)], &[]);
    expect(
        &[("xl/media/image1.png", "", "x")],
        &[("no_content_type", "xl/media/image1.png", 1)],
    );
    let stray = r#"<Override PartName="/a.xml" ContentType="x"/><Override PartName="/b.xml" ContentType="x"/></Types>"#;
    expect(&[(CT, "</Types>", stray)], &[("stray_override", "a.xml", 2)]);
}

#[test]
fn the_calculation_chain_names_formulas() {
    expect(
        &[(
            "xl/calcChain.xml",
            r#"<c r="C3"/>"#,
            r#"<c r="C3"/><c r="B3"/><c r="A1" i="2"/>"#,
        )],
        &[("calc_chain", "Stock!B3", 1), ("calc_chain", "'Q3 sales'!A1", 1)],
    );
}

#[test]
fn the_calculation_chain_is_read_only_for_a_checked_sheet() {
    // an entry nested deeper, or of a sheet not checked, is not compared
    let book = damaged(&[(
        "xl/calcChain.xml",
        r#"<c r="C3"/>"#,
        r#"<c r="C3"/><x><c r="B3" i="1"/></x><c r="A1" i="2"/><c r="B3" i="1"/>"#,
    )]);
    let s1 = [S1.to_owned()];
    assert_eq!(
        found(&book, Some(&s1)),
        vec![("calc_chain".into(), "Stock!B3".into(), 1)]
    );
    // with no sheet checked (the open's baseline) the chain is not read: one that is no XML
    // fails only a check of a sheet (decision xlsx-calc-chain-at-open-2026-12-10)
    let broken = damaged(&[("xl/calcChain.xml", r#"<c r="C3"/>"#, r#"<c r="C3">"#)]);
    assert_eq!(found(&broken, Some(&[])), vec![]);
    let error = issues(&broken, Some(&s1)).unwrap_err();
    assert!(
        matches!(&error, SheetsError::Package(ooxml_opc::OpcError::Xml { part, .. }) if part == "xl/calcChain.xml"),
        "{error:?}"
    );
}

#[test]
fn a_checker_reads_a_chain_again_only_once_an_edit_wrote_it() {
    let book = damaged(&[("xl/calcChain.xml", r#"<c r="C3"/>"#, r#"<c r="C3"/><c r="B3"/>"#)]);
    let s1 = [S1.to_owned()];
    let checker = Checker::default();
    let codes = |book: &Workbook| -> Vec<(String, String, usize)> {
        let issues = checker.issues(book, Some(&s1)).unwrap();
        issues
            .into_iter()
            .map(|i| (i.code.to_owned(), i.address, i.count))
            .collect()
    };
    let b3 = vec![("calc_chain".to_owned(), "Stock!B3".to_owned(), 1)];
    assert_eq!(codes(&book), b3);
    // a version sharing the chain, read from what the checker kept
    let same = Workbook::from_package(
        book.package()
            .with_bytes(BOOK_RELS, book.package().read(BOOK_RELS).unwrap().unwrap()),
    )
    .unwrap();
    assert_eq!(codes(&same), b3);
    // a version whose edit wrote the chain is read again
    let chain = format!(r#"<calcChain {NS}><c r="C2" i="1"/><c r="A3"/></calcChain>"#);
    let written = Workbook::from_package(
        book.package()
            .with_bytes("xl/calcChain.xml", Arc::from(chain.into_bytes())),
    )
    .unwrap();
    assert_eq!(
        codes(&written),
        vec![("calc_chain".to_owned(), "Stock!A3".to_owned(), 1)]
    );
    assert_eq!(codes(&book), b3);
    assert_eq!(found(&written, Some(&s1)), codes(&written));
}

#[test]
fn issues_are_counted_by_sheet_and_listed_by_code() {
    expect(
        &[
            (S1, r#"s="1""#, r#"s="9""#),
            (S1, r#"<c r="B3">"#, r#"<c r="B3" s="8">"#),
            (
                "xl/worksheets/sheet2.xml",
                r#"<c r="A1" t="s">"#,
                r#"<c r="A1" t="s" s="5">"#,
            ),
            ("xl/workbook.xml", r#"localSheetId="1""#, r#"localSheetId="7""#),
        ],
        &[
            ("style", "Stock!B2", 2),
            ("style", "'Q3 sales'!A1", 1),
            ("name_scope", "Local", 1),
        ],
    );
    assert_eq!(CODES.len(), 19);
}

#[test]
fn sheets_limit_the_cell_checks_and_the_string_count() {
    let book = damaged(&[
        (S1, r#"s="1""#, r#"s="9""#),
        ("xl/sharedStrings.xml", r#"count="4""#, r#"count="5""#),
        ("xl/calcChain.xml", r#"<c r="C3"/>"#, r#"<c r="C3"/><c r="B3"/>"#),
        ("xl/workbook.xml", r#"localSheetId="1""#, r#"localSheetId="7""#),
    ]);
    assert_eq!(found(&book, Some(&[])), vec![("name_scope".into(), "Local".into(), 1)]);
    let s1 = [S1.to_owned()];
    assert_eq!(
        found(&book, Some(&s1)),
        vec![
            ("style".into(), "Stock!B2".into(), 1),
            ("name_scope".into(), "Local".into(), 1),
            ("calc_chain".into(), "Stock!B3".into(), 1)
        ]
    );
}

#[test]
fn a_strict_workbook_is_checked_alike() {
    let strict = "http://purl.oclc.org/ooxml/spreadsheetml/main";
    let transitional = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let mut changes: Vec<(&str, &str, &str)> = [
        "xl/workbook.xml",
        "xl/sharedStrings.xml",
        "xl/styles.xml",
        S1,
        "xl/worksheets/sheet2.xml",
        T1,
        "xl/calcChain.xml",
    ]
    .into_iter()
    .map(|p| (p, transitional, strict))
    .collect();
    changes.push((S1, r#"s="1""#, r#"s="4""#));
    expect(&changes, &[("style", "Stock!B2", 1)]);
}
