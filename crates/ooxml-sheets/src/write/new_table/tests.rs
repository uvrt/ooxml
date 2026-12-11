//! A table made over a block as xlsx-agent 0.1.43's `edit/tables.py` makes one, on a made-up
//! workbook: its name, its style, the part, its relationship and its place in the sheet.

use super::{default_name, name_problem, sheet_filter, suggest_name, taken_names, with_table, NewTable, TableStyles};
use crate::{Area, Cell, Workbook};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_zip::{Method, NewEntry, Writer};
use std::collections::HashSet;
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;
const TABLE_CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";

/// Two sheets: `Stock` (a table `Sales` over A1:B3, an `extLst`) and `Log` (no `r` prefix, an
/// AutoFilter over A1:C9); a defined name `Rates`; a styles part with `Mine` as the default.
fn book() -> Workbook {
    let rel = |id: &str, kind: &str, target: &str| {
        format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"/>"#)
    };
    let parts: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), format!(r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/tables/table1.xml" ContentType="{TABLE_CT}"/></Types>"#)),
        ("_rels/.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "officeDocument", "xl/workbook.xml"))),
        ("xl/workbook.xml".into(), format!(r#"<workbook {NS}><sheets><sheet name="Stock" sheetId="1" r:id="rId1"/><sheet name="Log" sheetId="2" r:id="rId2"/></sheets><definedNames><definedName name="Rates">Stock!$A$1</definedName></definedNames></workbook>"#)),
        ("xl/_rels/workbook.xml.rels".into(), format!("{RELS}{}{}{}</Relationships>", rel("rId1", "worksheet", "worksheets/sheet1.xml"), rel("rId2", "worksheet", "worksheets/sheet2.xml"), rel("rId3", "styles", "styles.xml"))),
        ("xl/styles.xml".into(), r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><tableStyles count="1" defaultTableStyle="Mine"><tableStyle name="Mine" count="0"/></tableStyles></styleSheet>"#.into()),
        ("xl/worksheets/sheet1.xml".into(), format!(r#"<worksheet {NS}><sheetData/><tableParts count="1"><tablePart r:id="rId1"/></tableParts><extLst/></worksheet>"#)),
        ("xl/worksheets/_rels/sheet1.xml.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "table", "../tables/table1.xml"))),
        ("xl/tables/table1.xml".into(), r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="7" name="Sales" displayName="Sales" ref="A1:B3"><tableColumns count="2"><tableColumn id="1" name="a"/><tableColumn id="2" name="b"/></tableColumns></table>"#.into()),
        ("xl/worksheets/sheet2.xml".into(), r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/><autoFilter ref="A1:C9"/><extLst/></worksheet>"#.into()),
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
    Workbook::open(Arc::from(writer.finish(b"").unwrap()), &Limits::default()).unwrap()
}

fn text(package: &Package, part: &str) -> String {
    String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
}

fn area(text: &str) -> Area {
    Area::parse(text).unwrap()
}

#[test]
fn a_name_is_checked_as_excel_checks_one() {
    let taken: HashSet<String> = ["sales".to_owned()].into();
    for name in [
        "XFE1",
        "XFD1048577",
        "ABCD1",
        "a€uro",
        "_x",
        "\\back",
        "TRUE",
        "Stock",
        "a.b?",
    ] {
        assert_eq!(name_problem(name, &taken), None, "{name}");
    }
    let refused = [
        ("", "a table's name is text"),
        ("A1", "it reads as a cell reference"),
        ("xfd1", "it reads as a cell reference"),
        ("R", "it reads as an R1C1 reference"),
        ("c", "it reads as an R1C1 reference"),
        ("R5C", "it reads as an R1C1 reference"),
        ("R1C1", "it reads as an R1C1 reference"),
        ("1abc", "it must start with a letter, _ or \\"),
        ("€uro", "it must start with a letter, _ or \\"),
        (
            "has space",
            "only letters, digits, _, \\, . and ? (no spaces or other punctuation)",
        ),
        (
            "a-b",
            "only letters, digits, _, \\, . and ? (no spaces or other punctuation)",
        ),
        ("SALES", "another table or a defined name has it"),
    ];
    for (name, why) in refused {
        assert_eq!(name_problem(name, &taken), Some(why), "{name}");
    }
    assert_eq!(name_problem(&"a".repeat(255), &taken), None);
    assert_eq!(
        name_problem(&"a".repeat(256), &taken),
        Some("longer than 255 characters")
    );
}

/// What Excel for Mac (en_US) did with each name (excel/probes/table_name_probe.py, round 61):
/// a name its Table Name box refuses is also one it repairs in a file, and is refused here,
/// with a name that is taken (`T2` gets `T2_`, which Excel takes).
#[test]
fn a_name_excel_refuses_or_repairs_is_refused_with_one_it_takes() {
    let observed: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../ooxml-oracle/excel/observations/table-names-excel.json"
    ))
    .unwrap();
    let taken = HashSet::new();
    let cases = observed["cases"].as_object().unwrap();
    assert!(cases.len() >= 20);
    for (name, seen) in cases {
        let takes = seen["rename"]["outcome"] == "ok";
        assert_eq!(takes, seen["file"]["outcome"] == "ok", "{name}: {seen}");
        assert_eq!(name_problem(name, &taken).is_none(), takes, "{name}: {seen}");
        if !takes && name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            let instead = suggest_name(name, &taken);
            let accepted = cases.get(&instead).map(|c| c["rename"]["outcome"] == "ok");
            assert!(name_problem(&instead, &taken).is_none(), "{name} -> {instead}");
            assert_ne!(accepted, Some(false), "{name} -> {instead}");
        }
    }
    assert_eq!(suggest_name("T2", &taken), "T2_");
}

#[test]
fn a_refused_name_comes_with_one_that_is_taken() {
    let taken: HashSet<String> = ["sales".to_owned(), "sales_".to_owned()].into();
    assert_eq!(suggest_name("has space!", &taken), "has_space");
    assert_eq!(suggest_name("A1", &taken), "A1_");
    assert_eq!(suggest_name("1abc", &taken), "_1abc");
    assert_eq!(suggest_name("Sales", &taken), "_Sales");
    assert_eq!(suggest_name("", &taken), "Table");
    assert_eq!(suggest_name("€uro", &taken), "uro");
    assert_eq!(default_name(&taken), "Table1");
    assert_eq!(default_name(&["table1".to_owned()].into()), "Table2");
}

#[test]
fn the_style_is_the_workbooks_default_or_one_it_has() {
    let styles = TableStyles::of(&book()).unwrap();
    assert_eq!(styles.style(None).unwrap(), "Mine");
    assert_eq!(styles.style(Some("TableStyleLight9")).unwrap(), "TableStyleLight9");
    assert_eq!(styles.style(Some("Mine")).unwrap(), "Mine");
    assert_eq!(
        styles.style(Some("TableStyleLight123")).unwrap_err(),
        "not a table style: one the workbook defines (Mine) or a built-in, as TableStyleMedium2, TableStyleLight1, \
         TableStyleDark1"
    );
    assert_eq!(TableStyles::default().style(None).unwrap(), "TableStyleMedium2");
}

#[test]
fn the_names_taken_are_tables_and_defined_names() {
    let taken = taken_names(&book()).unwrap();
    assert!(taken.contains("sales") && taken.contains("rates"), "{taken:?}");
}

#[test]
fn a_table_is_made_as_excel_makes_one_from_a_range() {
    let wb = book();
    let columns = ["Item".to_owned(), "Qty & <n>\t".to_owned()];
    let table = NewTable {
        name: "Stock2",
        area: area("D2:E4"),
        columns: &columns,
        style: "Mine",
    };
    let (package, part) = with_table(wb.package(), "xl/worksheets/sheet1.xml", &table).unwrap();
    assert_eq!(part, "xl/tables/table2.xml");
    assert_eq!(
        text(&package, &part),
        "<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<table \
         xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" id=\"8\" name=\"Stock2\" \
         displayName=\"Stock2\" ref=\"D2:E4\" totalsRowShown=\"0\"><autoFilter ref=\"D2:E4\"/><tableColumns \
         count=\"2\"><tableColumn id=\"1\" name=\"Item\"/><tableColumn id=\"2\" name=\"Qty &amp; &lt;n&gt;&#9;\"/>\
         </tableColumns><tableStyleInfo name=\"Mine\" showFirstColumn=\"0\" showLastColumn=\"0\" \
         showRowStripes=\"1\" showColumnStripes=\"0\"/></table>"
    );
    let sheet = text(&package, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.ends_with(r#"<tableParts count="2"><tablePart r:id="rId1"/><tablePart r:id="rId2"/></tableParts><extLst/></worksheet>"#),
        "{sheet}"
    );
    assert!(text(&package, "xl/worksheets/_rels/sheet1.xml.rels").contains(r#"Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table2.xml""#));
    assert!(text(&package, "[Content_Types].xml").contains(&format!(
        r#"<Override PartName="/xl/tables/table2.xml" ContentType="{TABLE_CT}"/>"#
    )));
}

#[test]
fn a_sheet_without_tables_gets_its_table_parts_before_its_extension_list() {
    let wb = book();
    let columns = ["A".to_owned(), "B".to_owned()];
    let table = NewTable {
        name: "Fresh",
        area: Area {
            first: Cell { row: 20, column: 1 },
            last: Cell { row: 21, column: 2 },
        },
        columns: &columns,
        style: "TableStyleMedium2",
    };
    assert_eq!(
        sheet_filter(wb.package(), "xl/worksheets/sheet2.xml").unwrap(),
        Some(area("A1:C9"))
    );
    let (package, _) = with_table(wb.package(), "xl/worksheets/sheet2.xml", &table).unwrap();
    let sheet = text(&package, "xl/worksheets/sheet2.xml");
    assert!(
        sheet.contains(r#"<autoFilter ref="A1:C9"/><tableParts count="1"><tablePart xmlns:ns0="http://schemas.openxmlformats.org/officeDocument/2006/relationships" ns0:id="rId1"/></tableParts><extLst/>"#),
        "{sheet}"
    );
    assert!(text(&package, "xl/worksheets/_rels/sheet2.xml.rels").contains("../tables/table2.xml"));
}
