//! Regions as sources (E2): a defined name over a range, a name local to a sheet, and the
//! regions detected at a header cell, in a made-up workbook -- found on a sheet as 0.1's
//! `Regions.find` finds them (a title over a region, a key-value block, a merged header left
//! unclear, a merged data cell filled), and read through `t:` addresses as tables are.

use ooxml_base::NeverCancel;
use ooxml_opc::Limits;
use ooxml_sheets::address::{parse_address, Address, TableAddress};
use ooxml_sheets::calculated::Versions;
use ooxml_sheets::cells::{CellData, ReadSettings};
use ooxml_sheets::source::{
    read_cached, read_source, Block, Regions, SourceCache, SourceError, SourceErrorKind, SourceRows, TableReading,
};
use ooxml_sheets::Workbook;
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
const BOOK_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;

fn text(cell: &str, value: &str) -> String {
    format!(r#"<c r="{cell}" t="inlineStr"><is><t>{value}</t></is></c>"#)
}

fn number(cell: &str, value: &str) -> String {
    format!(r#"<c r="{cell}"><v>{value}</v></c>"#)
}

/// `Stock`: a title (A1) over a region at A3 (SKU, Name, Qty; B4:B5 merged), a block at H3
/// whose data row is merged across (unclear), and a key-value block at E9:F10. Names:
/// `Prices` (Stock!C4:C6), `Local` (local to Stock, A4:A6) and `Rate` (a constant).
fn workbook() -> Workbook {
    let book = format!(
        r#"<workbook {NS}><sheets><sheet name="Stock" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="Prices">Stock!$C$4:$C$6</definedName><definedName name="Local" localSheetId="0">Stock!$A$4:$A$6</definedName><definedName name="Rate">0.21</definedName></definedNames></workbook>"#
    );
    let rows = [
        format!(r#"<row r="1">{}</row>"#, text("A1", "Inventory")),
        format!(
            r#"<row r="3">{}{}{}{}{}</row>"#,
            text("A3", "SKU"),
            text("B3", "Name"),
            text("C3", "Qty"),
            text("H3", "Code"),
            text("I3", "Val")
        ),
        format!(
            r#"<row r="4">{}{}{}{}</row>"#,
            text("A4", "S-1"),
            text("B4", "Bolt"),
            number("C4", "4"),
            text("H4", "x")
        ),
        format!(r#"<row r="5">{}{}</row>"#, text("A5", "S-2"), number("C5", "4")),
        format!(
            r#"<row r="6">{}{}{}</row>"#,
            text("A6", "S-3"),
            text("B6", "Nut"),
            number("C6", "6")
        ),
        format!(
            r#"<row r="9">{}{}</row>"#,
            text("E9", "report_date"),
            number("F9", "46000")
        ),
        format!(r#"<row r="10">{}{}</row>"#, text("E10", "owner"), text("F10", "Ann")),
    ];
    let sheet = format!(
        r#"<worksheet {NS}><sheetData>{}</sheetData><mergeCells count="2"><mergeCell ref="B4:B5"/><mergeCell ref="H4:I4"/></mergeCells></worksheet>"#,
        rows.join("")
    );
    let parts = [
        ("_rels/.rels", ROOT_RELS.to_owned()),
        ("xl/workbook.xml", book),
        ("xl/_rels/workbook.xml.rels", BOOK_RELS.to_owned()),
        ("xl/worksheets/sheet1.xml", sheet),
    ];
    let mut w = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name: name.into(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 0x21,
            external_attr: 0,
            create_system: 0,
        };
        w.add(&entry, data.as_bytes()).unwrap();
    }
    Workbook::open(Arc::from(w.finish(b"").unwrap()), &Limits::default()).unwrap()
}

fn table(text: &str) -> TableAddress {
    match parse_address(text).unwrap() {
        Address::Table(t) => t,
        other => panic!("{other:?}"),
    }
}

fn read(book: &Workbook, address: &str) -> Result<SourceRows, SourceError> {
    read_source(book, &table(address), &ReadSettings::default(), None)
}

fn texts(rows: &SourceRows) -> Vec<Vec<String>> {
    rows.rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|v| match &v.v {
                    CellData::Text(t) => t.clone(),
                    CellData::Integer(n) => n.to_string(),
                    CellData::Float(f) => f.to_string(),
                    other => format!("{other:?}"),
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_sheet_s_blocks_are_found_as_0_1_finds_them() {
    let book = workbook();
    let regions = Regions::of(&book).unwrap();
    let blocks = regions
        .blocks(&book, "Stock", &SourceCache::default(), &ReadSettings::default())
        .unwrap();
    let [Block::Region(first), Block::Unclear { address, reason }, Block::Region(pairs)] = blocks.as_slice() else {
        panic!("{blocks:?}")
    };
    assert_eq!(first.whole_text(), "t:Stock!A3");
    assert_eq!(first.title.as_deref(), Some("Inventory"));
    assert_eq!(first.columns, ["SKU", "Name", "Qty"]);
    assert_eq!(first.whereabouts(), "Stock!A3:C6");
    assert_eq!(
        first.problems(),
        [("merged_cells_filled".to_owned(), "Stock!B4:B5".to_owned(), 1)]
    );
    assert_eq!((address.as_str(), *reason), ("t:Stock!H3", "merged_header"));
    assert_eq!(pairs.whole_text(), "t:Stock!E9");
    assert_eq!(pairs.shape.as_str(), "key_value");
    assert_eq!(pairs.columns, ["field", "value"]);
    assert_eq!(pairs.rows(), 2);
}

#[test]
fn a_detected_region_reads_as_a_table_its_merged_cells_filled() {
    let book = workbook();
    let rows = read(&book, "t:Stock!A3").unwrap();
    assert_eq!(rows.columns, ["SKU", "Name", "Qty"]);
    assert_eq!(texts(&rows)[1], ["S-2", "Bolt", "4"]);
    assert_eq!(rows.sources[0][1], "t:Stock!A3/S-1/Name");
    let row = read(&book, "t:Stock!E9/owner").unwrap();
    assert_eq!(texts(&row), [["owner", "Ann"]]);
}

#[test]
fn an_unclear_header_is_refused_with_its_reason() {
    let error = read(&workbook(), "t:Stock!H3").unwrap_err();
    assert_eq!(error.kind, SourceErrorKind::Region("header_unclear"));
    assert_eq!(error.reason, Some("merged_header"));
    assert_eq!(
        error.message,
        "t:Stock!H3: the header is not a simple single row (merged_header); declare the region with declare_region and its header names"
    );
    let nothing = read(&workbook(), "t:Stock!D2").unwrap_err();
    assert_eq!(nothing.kind, SourceErrorKind::Region("no_header"));
}

#[test]
fn a_defined_name_reads_its_range_by_column_letter() {
    let book = workbook();
    let rows = read(&book, "t:Prices").unwrap();
    assert_eq!(rows.columns, ["Column C"]);
    assert_eq!(texts(&rows), [["4"], ["4"], ["6"]]);
    let local = read(&book, "t:Stock!Local").unwrap();
    assert_eq!(texts(&local), [["S-1"], ["S-2"], ["S-3"]]);
}

#[test]
fn a_name_s_refusals_carry_the_way_out() {
    let book = workbook();
    let scoped = read(&book, "t:Local").unwrap_err();
    assert_eq!(scoped.kind, SourceErrorKind::Region("scoped_name"));
    assert_eq!(scoped.valid_options, ["t:Stock!Local"]);
    let constant = read(&book, "t:Rate").unwrap_err();
    assert_eq!(constant.kind, SourceErrorKind::Region("not_a_range"));
    assert_eq!(constant.reason, Some("formula"));
    let missing = read(&book, "t:Stock!Nope").unwrap_err();
    assert_eq!(missing.message, "no name 'Nope' local to sheet Stock");
    let sheet = read(&book, "t:Nowhere!A1").unwrap_err();
    assert_eq!(sheet.kind, SourceErrorKind::NotFound { what: "sheet" });
}

#[test]
fn a_version_detects_a_region_once() {
    let book = workbook();
    let regions = Regions::of(&book).unwrap();
    let cache = SourceCache::default();
    let settings = ReadSettings::default();
    let address = table("t:Stock!A3[Qty]");
    let versions = Versions::default();
    let on = TableReading::new((&book, &regions), (&settings, &cache), &versions, &NeverCancel);
    let first = read_cached(on, &address, None).unwrap();
    let again = read_cached(on, &address, None).unwrap();
    assert_eq!(first, again);
    assert!(format!("{cache:?}").contains("sheets: 1"), "{cache:?}");
}

#[test]
fn a_write_policy_may_name_a_detected_region_or_a_name() {
    use ooxml_sheets::config::{TableEntry, WritePolicy};
    use ooxml_sheets::policy::Allowed;
    use ooxml_sheets::Cell;
    let book = workbook();
    let regions = Regions::of(&book).unwrap();
    let (cache, settings) = (SourceCache::default(), ReadSettings::default());
    let entry = |table: &str, columns: &[&str]| TableEntry {
        table: table.into(),
        columns: Some(columns.iter().map(|c| (*c).to_owned()).collect()),
        new_rows: false,
    };
    let policy = WritePolicy {
        cells: Vec::new(),
        tables: vec![entry("t:Stock!A3", &["Qty"]), entry("t:Prices", &["Column C"])],
        formulas: false,
        replace_formulas: false,
    };
    let allowed = Allowed::resolve(&book, (&regions, &cache, &settings), &[policy]).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    assert!(allowed.allows(part, Cell { row: 4, column: 3 }));
    assert!(!allowed.allows(part, Cell { row: 3, column: 3 }) && !allowed.allows(part, Cell { row: 4, column: 2 }));
}
