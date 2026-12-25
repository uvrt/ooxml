//! A workbook source (X1): the rows a `t:` address names in a made-up workbook, with each
//! value's source, type, format and text as Excel shows it; and saved formula values Excel
//! would not keep on open (saved-values-excel.json) served all the same, each reason counted
//! with the cells (`stale-saved-values-served-2026-12-12`); a workbook last saved by a
//! current Excel has none.

use crate::calculated::open;
use ooxml_base::NeverCancel;
use ooxml_sheets::address::{parse_address, Address, TableAddress};
use ooxml_sheets::book::{Cache, StaleReason};
use ooxml_sheets::calculated::Versions;
use ooxml_sheets::cells::{CellData, ReadSettings};
use ooxml_sheets::config::TableSpec;
use ooxml_sheets::declare::{declare_tables, DeclareError};
use ooxml_sheets::source::{
    read_cached, read_source, Regions, SourceCache, SourceError, SourceErrorKind, SourceRows, TableReading,
    Uncalculable, Uncalculated, Unverified,
};
use ooxml_sheets::Workbook;
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
const BOOK_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
const SHEET_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#;
const TABLE: &str = r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Sales" displayName="Sales" ref="A1:C4"><autoFilter ref="A1:C4"/><tableColumns count="3"><tableColumn id="1" name="Region"/><tableColumn id="2" name="Units"/><tableColumn id="3" name="Revenue"/></tableColumns></table>"#;
const STYLES: &str = r##"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="#,##0.00"/></numFmts><fonts count="1"><font/></fonts><fills count="1"><fill/></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="164" applyNumberFormat="1"/></cellXfs></styleSheet>"##;
/// What Excel 16.106 writes of a workbook it saved: its version, calculation and features.
const CURRENT: &str = r#"<fileVersion appName="xl" lastEdited="7" lowestEdited="7" rupBuild="28526"/>"#;
const CALC_FEATURES: &str = r#"<extLst><ext uri="{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}" xmlns:xcalcf="http://schemas.microsoft.com/office/spreadsheetml/2018/calcfeatures"><xcalcf:calcFeatures><xcalcf:feature name="microsoft.com:RD"/></xcalcf:calcFeatures></ext></extLst>"#;

/// A workbook with the table `Sales` (`A1:C4`): Region, Units, and Revenue a formula with
/// its saved value (`last` without one); Units repeat, so Region is the one key column; `version` and `calc` as the workbook part holds them.
fn workbook(version: &str, calc: &str, last: &str) -> Workbook {
    formulas(version, calc, last, "PRODUCT")
}

/// [`workbook`], its formulas of a function not calculated.
fn uncalculated(version: &str, calc: &str, last: &str) -> Workbook {
    formulas(version, calc, last, "NOPE")
}

fn formulas(version: &str, calc: &str, last: &str, function: &str) -> Workbook {
    let book = format!(
        r#"<workbook {NS}>{version}<sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets>{calc}{}</workbook>"#,
        if version.is_empty() { "" } else { CALC_FEATURES }
    );
    let sheet = format!(
        r#"<worksheet {NS}><sheetData>
<row r="1"><c r="A1" t="inlineStr"><is><t>Region</t></is></c><c r="B1" t="inlineStr"><is><t>Units</t></is></c><c r="C1" t="inlineStr"><is><t>Revenue</t></is></c></row>
<row r="2"><c r="A2" t="inlineStr"><is><t>North</t></is></c><c r="B2"><v>120</v></c><c r="C2" s="1"><f>{function}(B2,10.5)</f><v>1260</v></c></row>
<row r="3"><c r="A3" t="inlineStr"><is><t>South</t></is></c><c r="B3"><v>120</v></c><c r="C3" s="1"><f>{function}(B3,10.5)</f><v>1260</v></c></row>
<row r="4"><c r="A4" t="inlineStr"><is><t>West</t></is></c><c r="B4"><v>15</v></c><c r="C4" s="1"><f>{function}(B4,10.5)</f>{last}</c></row>
</sheetData><tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>"#
    );
    let parts = [
        ("_rels/.rels", ROOT_RELS.to_owned()),
        ("xl/workbook.xml", book),
        ("xl/_rels/workbook.xml.rels", BOOK_RELS.to_owned()),
        ("xl/styles.xml", STYLES.to_owned()),
        ("xl/worksheets/sheet1.xml", sheet),
        ("xl/worksheets/_rels/sheet1.xml.rels", SHEET_RELS.to_owned()),
        ("xl/tables/table1.xml", TABLE.to_owned()),
    ];
    open(parts.iter().map(|(name, data)| (*name, data.as_str())))
}

const SAVED: &str = "<v>157.5</v>";

fn current() -> Workbook {
    workbook(CURRENT, r#"<calcPr calcId="191029"/>"#, SAVED)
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

/// The rows of `t:Sales`, read, and what they say of saved values Excel would not keep.
fn unverified(book: &Workbook) -> (SourceRows, Unverified) {
    let rows = read(book, "t:Sales").unwrap();
    let unverified = rows.unverified.clone().expect("unverified values");
    (rows, unverified)
}

/// `cells` each with `cache`.
fn with(cells: &[&str], cache: Cache) -> Vec<(String, Cache)> {
    cells.iter().map(|c| ((*c).to_owned(), cache)).collect()
}

#[test]
fn a_current_excel_workbooks_saved_values_are_read() {
    let rows = read(&current(), "t:Sales").unwrap();
    assert_eq!(rows.unverified, None);
    assert_eq!(rows.columns, ["Region", "Units", "Revenue"]);
    assert_eq!(rows.rows.len(), 3);
    let revenue = &rows.rows[2][2];
    assert_eq!(revenue.v, CellData::Float(157.5));
    assert_eq!(revenue.format.as_deref(), Some("#,##0.00"));
    assert_eq!(revenue.shown.as_deref(), Some("157.50"));
    assert_eq!(rows.rows[0][2].shown.as_deref(), Some("1,260.00"));
    // Region is the one key column: each value's source is its cell by key
    assert!(rows.key_first);
    assert_eq!(rows.sources[1][1], "t:Sales/South/Units");
    assert_eq!(rows.types, [Some("text"), Some("number"), Some("number")]);
    assert_eq!(rows.formats, [None, None, Some("#,##0.00".to_owned())]);
    assert_eq!(rows.cache, [("cached_unverified", 3)]);
}

#[test]
fn addresses_select_as_0_1_resolves_them() {
    let book = current();
    let column = read(&book, "t:Sales[units]").unwrap();
    assert_eq!(
        (column.address.as_str(), column.columns.as_slice()),
        ("t:Sales[Units]", &["Units".to_owned()][..])
    );
    let keys = read(&book, "t:Sales/{West,North}").unwrap();
    assert_eq!(
        keys.rows.iter().map(|r| r[0].v.clone()).collect::<Vec<_>>(),
        [CellData::Text("West".into()), CellData::Text("North".into())]
    );
    assert_eq!(read(&book, "t:Sales/#2:").unwrap().rows.len(), 2);
    let one = read(&book, "t:Sales/North/Units").unwrap_err();
    assert_eq!(one.kind, SourceErrorKind::Region("not_rows"));
    let missing = read(&book, "t:Sales/north").unwrap_err();
    assert_eq!(missing.kind, SourceErrorKind::NotFound { what: "key" });
    assert_eq!(missing.valid_options, ["t:Sales/#1"]);
    let past = read(&book, "t:Sales/#9").unwrap_err();
    assert_eq!(past.message, "t:Sales has 3 data rows; there is no row #9");
    let table = read(&book, "t:Sale").unwrap_err();
    assert_eq!(table.message, "no table, name or region t:Sale; there are ['t:Sales']");
    assert_eq!(table.valid_options, ["t:Sales"]);
}

/// Why `count` cells from `at` are not calculated, `old` of them with a saved value.
fn uncalculable(at: &str, count: usize, old: usize) -> Uncalculable {
    Uncalculable {
        reason: "unknown_function",
        name: "NOPE".into(),
        at: at.into(),
        count,
        old,
        outdated: 0,
    }
}

#[test]
fn a_value_excel_would_not_keep_is_calculated_and_nothing_said() {
    let calc = r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#;
    let rows = read(&workbook(CURRENT, calc, "<v>1</v>"), "t:Sales").unwrap();
    assert_eq!(rows.rows[2][2].v, CellData::Float(157.5));
    assert_eq!((rows.cache, rows.unverified), (vec![("calculated", 3)], None));
}

#[test]
fn full_calculation_on_load_is_served_and_said() {
    let (rows, unverified) = unverified(&uncalculated(
        CURRENT,
        r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#,
        SAVED,
    ));
    let cache = Cache::Stale(StaleReason::FullCalcOnLoad);
    assert_eq!(
        unverified,
        Unverified {
            states: vec![(cache, 3)],
            cells: with(&["Data!C2", "Data!C3", "Data!C4"], cache),
            count: 3,
            why: Uncalculated {
                entries: vec![uncalculable("Data!C2", 3, 3)],
                more: 0,
            },
        }
    );
    // the saved values, as saved
    assert_eq!(rows.rows[2][2].v, CellData::Float(157.5));
    assert_eq!(rows.cache, [("invalidated", 3)]);
}

#[test]
fn manual_calculation_is_served_and_said() {
    let (_, unverified) = unverified(&uncalculated(
        CURRENT,
        r#"<calcPr calcId="191029" calcMode="manual"/>"#,
        SAVED,
    ));
    assert_eq!(unverified.states, [(Cache::Stale(StaleReason::ManualCalculation), 3)]);
}

#[test]
fn values_excel_recalculates_on_open_are_served_and_said() {
    // saved by another application (no fileVersion), or by an older Excel's engine
    for book in [
        uncalculated("", r#"<calcPr calcId="191029"/>"#, SAVED),
        uncalculated(CURRENT, r#"<calcPr calcId="152511"/>"#, SAVED),
    ] {
        let (rows, unverified) = unverified(&book);
        assert_eq!(unverified.states, [(Cache::Stale(StaleReason::RecalculatedOnOpen), 3)]);
        assert_eq!(rows.rows[0][2].v, CellData::Integer(1260));
    }
}

#[test]
fn a_formula_without_a_saved_value_is_placed_blank_and_said() {
    let (rows, unverified) = unverified(&uncalculated(CURRENT, r#"<calcPr calcId="191029"/>"#, ""));
    assert_eq!(
        unverified,
        Unverified {
            states: vec![(Cache::Absent, 1)],
            cells: with(&["Data!C4"], Cache::Absent),
            count: 1,
            why: Uncalculated {
                entries: vec![uncalculable("Data!C4", 1, 0)],
                more: 0,
            },
        }
    );
    assert_eq!(rows.rows[2][2].v, CellData::Blank);
}

#[test]
fn sources_merge_as_0_1_merged_them() {
    // each case and what xlsx-agent 0.1's dataset.merge_sources gave
    let cases: [(&[&str], &[&str]); 4] = [
        (
            &["Sales!C2", "Sales!C3", "Sales!C5", "Sales!B2", "Sales!C4"],
            &["Sales!C2:C5", "Sales!B2"],
        ),
        (
            &[
                "t:Sales/S-01/Amount",
                "t:Sales/S-02/Amount",
                "t:Sales/S-01/Amount",
                "t:Sales/{S-03,S-04}/Amount",
                "x",
                "x",
                "t:Sales[Amount]",
            ],
            &["t:Sales/{S-01,S-02,S-03,S-04}/Amount", "x", "t:Sales[Amount]"],
        ),
        (
            &["'My data'!A1", "'my data'!a2", "Other!A1:A3", "Other!A4", "Other!A1:B2"],
            &["'My data'!A1", "'my data'!A2", "Other!A1:A4", "Other!A1:B2"],
        ),
        (
            &["t:Sales/120/Region", "t:Sales/135/Region", "t:Sales/120/Units"],
            &["t:Sales/{120,135}/Region", "t:Sales/120/Units"],
        ),
    ];
    for (given, merged) in cases {
        let given: Vec<String> = given.iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(ooxml_sheets::source::merge_sources(given.clone()), merged, "{given:?}");
    }
}

/// The rows `address` names in `book` among `regions`.
fn served_rows(book: &Workbook, regions: &Regions, address: &str) -> SourceRows {
    let (settings, cache, versions) = (ReadSettings::default(), SourceCache::default(), Versions::default());
    let on = TableReading::new((book, regions), (&settings, &cache), &versions, &NeverCancel);
    read_cached(on, &table(address), None).unwrap()
}

/// A field of `regions` by its header, hidden or not.
fn field(header: &str, hidden: bool) -> ooxml_sheets::config::FieldSpec {
    ooxml_sheets::config::FieldSpec {
        path: "tables[0].fields[0]".into(),
        header: Some(header.into()),
        column: None,
        id: None,
        description: None,
        hidden,
        clean: None,
        from_field: None,
    }
}

/// The table `regions` declared on sheet Data with `key`, its Units hidden.
fn regions_spec(key: Option<&str>) -> ooxml_sheets::config::TableSpec {
    use ooxml_sheets::config::{TableSpec, TableType};
    TableSpec {
        path: "tables[0]".into(),
        name: "regions".into(),
        sheets: vec!["Data".into()],
        kind: TableType::Rows,
        header_row: 1,
        first_row: None,
        last_row: None,
        columns: None,
        key: key.map(str::to_owned),
        description: Some("By region".into()),
        fields: vec![field("Units", true)],
        optional: false,
        header_match: Vec::new(),
        header_within: None,
        capacity: None,
    }
}

/// A table the application declares over the Excel table `Sales`, hiding its Units: kept
/// with its own columns and span, it replaces `Sales` (`t:Sales` refused toward it), its
/// hidden column is withheld and left out of its rows as a source, each value's source its
/// cell by key; a key two rows share is refused at the declaration, naming the cells.
#[test]
fn a_declared_table_replaces_the_excel_table_it_covers_and_is_served_without_its_hidden_column() {
    let book = workbook(CURRENT, "", "<v>1260</v>");
    let spec = regions_spec;
    let settings = ReadSettings::default();
    let regions = declare(&book, spec(Some("Region")), &settings).unwrap();
    let declared = &regions.declared()[0];
    assert_eq!(declared.columns, ["Region", "Revenue"]);
    assert_eq!(declared.key.as_deref(), Some("Region"));
    assert_eq!(declared.whereabouts(), "Data!A1:C4");
    assert_eq!(declared.span.as_ref().unwrap().hidden, [2]);
    assert_eq!(regions.tables().count(), 0);
    assert_eq!(regions.withheld("Data")[0].first.column, 2);

    let refused = regions
        .find(&book, &table("t:Sales"), &SourceCache::default(), &settings)
        .unwrap_err();
    assert_eq!(
        refused.message,
        "t:Sales lies in t:regions, a declared table: address it as t:regions"
    );
    assert_eq!(refused.valid_options, ["t:regions"]);
    let served = served_rows(&book, &regions, "t:regions");
    assert_eq!(served.columns, ["Region", "Revenue"]);
    assert_eq!(served.rows.len(), 3);
    assert!(served.key_first);
    assert_eq!(served.sources[0], ["t:regions/North/Region", "t:regions/North/Revenue"]);
    assert!(served.cleaned.is_none() && served.warnings.is_empty());

    let Err(DeclareError::Refused(shared)) = declare(&book, spec(Some("Revenue")), &settings) else {
        panic!("a key two rows share is refused");
    };
    assert_eq!(shared.code, "duplicate_key");
    assert_eq!(shared.valid_options, ["Data!C2", "Data!C3", "Data!C4"]);
}

/// A field derived from Region by a rule: its cells read again, each value cleaned, counted
/// and said in the warnings, by key.
#[test]
fn a_declared_tables_derived_field_is_served_cleaned_and_counted() {
    let book = workbook(CURRENT, "", "<v>1260</v>");
    let settings = ReadSettings::default();
    let initial = ooxml_sheets::config::FieldSpec {
        path: "tables[0].fields[1]".into(),
        header: None,
        column: None,
        id: Some("initial".into()),
        description: None,
        hidden: false,
        clean: Some(ooxml_sheets::config::Clean {
            strip: None,
            extract: Some(r"^(\w)".into()),
            after: Vec::new(),
            split: None,
            collapse_space: false,
            on: ooxml_sheets::config::CleanOn::Text,
        }),
        from_field: Some("Region".into()),
    };
    let mut derived = regions_spec(Some("Region"));
    derived.fields.push(initial);
    let regions_derived = declare(&book, derived, &settings).unwrap();
    let served = served_rows(&book, &regions_derived, "t:regions");
    assert_eq!(served.columns, ["Region", "initial", "Revenue"]);
    let initials: Vec<&CellData> = served.rows.iter().map(|r| &r[1].v).collect();
    assert_eq!(
        initials,
        [
            &CellData::Text("N".into()),
            &CellData::Text("S".into()),
            &CellData::Text("W".into())
        ]
    );
    assert_eq!(served.sources[1][1], "t:regions/South/initial");
    let cleaned = served.cleaned.as_ref().unwrap();
    assert_eq!(cleaned.count, 3);
    assert_eq!(cleaned.cells, ["Data!A2", "Data!A3", "Data!A4"]);
    assert_eq!(
        served.warnings,
        ["t:regions: 3 values were cleaned by the table's declared rules, the first at Data!A2, Data!A3, Data!A4; a list is placed as its items, one line each"]
    );
}

/// `current()` giving every text with `terms` redacted by `[x]`.
fn redacted(terms: &[&str]) -> Workbook {
    use ooxml_sheets::redact::{Redaction, Rule};
    let terms: Vec<String> = terms.iter().map(|t| (*t).to_owned()).collect();
    let rule = Rule::new(&terms, "[x]", false).unwrap();
    current().with_redaction(Some(Arc::new(Redaction::new(vec![rule]))))
}

#[test]
fn a_redacted_workbook_gives_its_texts_sheet_names_and_formats_redacted() {
    let book = redacted(&["north", "re:0\\.0", "Dat", "Units"]);
    // the sheet is shown by its name redacted, and keeps the name the file stores
    let sheet = &book.sheets()[0];
    assert_eq!((sheet.name.as_str(), sheet.stored_name()), ("[x]a", "Data"));
    let rows = read_source(&book, &table("t:Sales"), &ReadSettings::default(), None).unwrap();
    assert_eq!(rows.columns, ["Region", "[x]", "Revenue"]);
    assert_eq!(rows.rows[0][0].v, CellData::Text("[x]".into()));
    assert_eq!(rows.rows[1][0].v, CellData::Text("South".into()));
    assert_eq!(rows.sources[0][0], "t:Sales/[x]/Region");
    assert_eq!(rows.formats[2].as_deref(), Some("#,##[x]0"));
}

#[test]
fn a_table_named_by_a_redacted_term_is_no_table_and_a_formula_holding_one_is_withheld() {
    use ooxml_sheets::cells::read_cells;
    let book = redacted(&["Sales", "B2,"]);
    let error = read_source(&book, &table("t:Sales"), &ReadSettings::default(), None).unwrap_err();
    assert!(matches!(error.kind, SourceErrorKind::NotFound { .. }), "{error:?}");
    assert!(error.message.ends_with("there are []"), "{}", error.message);
    let mut formulas = Vec::new();
    read_cells(&book, &book.sheets()[0], &ReadSettings::default(), &mut |cell| {
        if let Some(f) = cell.formula {
            formulas.push((cell.address, f.text, f.withheld.is_some()));
        }
        true
    })
    .unwrap();
    assert_eq!(formulas[0], ("Data!C2".to_owned(), None, true));
    assert_eq!(
        formulas[1],
        ("Data!C3".to_owned(), Some("PRODUCT(B3,10.5)".to_owned()), false)
    );
}

#[test]
fn a_write_policy_lets_its_cells_and_table_columns_be_written_and_refuses_what_is_not_there() {
    use ooxml_sheets::config::{TableEntry, WritePolicy};
    use ooxml_sheets::policy::{Allowed, PolicyError};
    use ooxml_sheets::source::Regions;
    use ooxml_sheets::Cell;
    let book = current();
    let regions = Regions::of(&book).unwrap();
    let (cache, settings) = (ooxml_sheets::source::SourceCache::default(), ReadSettings::default());
    let regions = (&regions, &cache, &settings);
    let policy = |cells: &[&str], tables: Vec<TableEntry>| WritePolicy {
        cells: cells.iter().map(|c| (*c).to_owned()).collect(),
        tables,
        formulas: true,
        replace_formulas: false,
    };
    let units = || TableEntry {
        table: "t:Sales".into(),
        columns: Some(vec!["units".into()]),
        new_rows: false,
    };
    let part = "xl/worksheets/sheet1.xml";
    let at = |row, column| Cell { row, column };
    let allowed = Allowed::resolve(&book, regions, &[policy(&["Data!A2:A3"], vec![units()])]).unwrap();
    assert!(allowed.allows(part, at(2, 1)) && allowed.allows(part, at(4, 2)));
    assert!(!allowed.allows(part, at(4, 1)) && !allowed.allows(part, at(1, 2)) && !allowed.allows(part, at(2, 3)));
    assert!(allowed.formulas && !allowed.replace_formulas);
    // a second policy narrows: a cell must pass both
    let both = Allowed::resolve(
        &book,
        regions,
        &[policy(&["Data!A2:B9"], Vec::new()), policy(&["Data!B3"], Vec::new())],
    )
    .unwrap();
    assert!(both.allows(part, at(3, 2)) && !both.allows(part, at(2, 1)));
    // nothing written without a destination
    let none = Allowed::resolve(&book, regions, &[policy(&[], Vec::new())]).unwrap();
    assert!(!none.allows(part, at(2, 1)));
    let refused = |p: WritePolicy| match Allowed::resolve(&book, regions, &[p]) {
        Err(PolicyError::Refused(e)) => (e.code, e.message, e.valid_options),
        other => panic!("{other:?}"),
    };
    let (code, message, _) = refused(policy(&["Nope!A1"], Vec::new()));
    assert_eq!(
        (code.as_str(), message.as_str()),
        ("bad_policy", "write policy cells[0]: names no sheet of the workbook")
    );
    let mut column = units();
    column.columns = Some(vec!["Price".into()]);
    let (_, message, options) = refused(policy(&[], vec![column]));
    assert_eq!(
        message,
        "write policy tables[0].columns[0]: t:Sales has no column 'Price'"
    );
    assert_eq!(options, ["Region", "Units", "Revenue"]);
    let (_, message, options) = refused(policy(
        &[],
        vec![TableEntry {
            table: "t:Stock".into(),
            columns: None,
            new_rows: false,
        }],
    ));
    assert_eq!(
        message,
        "write policy tables[0].table: t:Stock is no table, name or region of the workbook"
    );
    assert_eq!(options, ["t:Sales"]);
    let mut grows = units();
    grows.new_rows = true;
    let (_, message, _) = refused(policy(&[], vec![grows]));
    assert_eq!(
        message,
        "write policy tables[0].new_rows: t:Sales has no capacity to take new rows: declare one (capacity)"
    );
}

/// What a reader builds over a whole version is kept once per type: a repeat gets the same
/// value without making it again, another type its own, and a failure is not kept.
#[test]
fn a_version_keeps_one_of_each_type_made_once() {
    use std::cell::Cell;

    #[derive(Debug, PartialEq)]
    struct Index(u32);
    #[derive(Debug, PartialEq)]
    struct Other(&'static str);

    let cache = SourceCache::default();
    let made = Cell::new(0);
    let failed: Result<Arc<Index>, &str> = cache.kept(|| Err("unreadable"));
    assert_eq!(failed, Err("unreadable"));
    let make = || {
        made.set(made.get() + 1);
        Ok::<_, &str>(Index(7))
    };
    let first = cache.kept(make).unwrap_or_else(|e| panic!("{e}"));
    let again = cache.kept(make).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(made.get(), 1);
    assert!(Arc::ptr_eq(&first, &again));
    let other = cache
        .kept(|| Ok::<_, &str>(Other("rows")))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(*other, Other("rows"));
    assert_eq!(
        *cache.kept(|| Ok::<_, &str>(Index(8))).unwrap_or_else(|e| panic!("{e}")),
        Index(7)
    );
}

/// Readers on several threads share what one of them made.
#[test]
fn a_kept_value_is_shared_across_threads() {
    let cache = SourceCache::default();
    let all: Vec<Arc<u64>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| cache.kept(|| Ok::<_, ()>(42_u64))))
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().and_then(Result::ok))
            .collect()
    });
    assert_eq!(all.len(), 4);
    let kept = cache.kept(|| Ok::<_, ()>(0_u64)).unwrap_or_else(|()| panic!("kept"));
    assert!(all.iter().all(|a| Arc::ptr_eq(a, &kept)));
}

/// `table` declared on `book`, whose every key is known.
fn declare(book: &Workbook, table: TableSpec, settings: &ReadSettings) -> Result<Regions, DeclareError> {
    let (cache, versions) = (SourceCache::default(), Versions::default());
    let never = ooxml_base::NeverCancel;
    let made = declare_tables(book, &[table], &[], (settings, &cache), &versions, &never)?;
    assert_eq!(made.unchecked, []);
    Ok(made.regions)
}
