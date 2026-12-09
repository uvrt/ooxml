//! Each operation on a made-up workbook: what xlsx-agent 0.1.43's `edit/sheets.py` writes
//! for it (E5-3a differential, 2026-12-08).

use super::sites::{sites, SiteKind};
use super::{
    add_sheet, clear_sheet, delete_sheet, name_problems, referents, rename_sheet, set_sheet_state, Managed, Refused,
};
use crate::Workbook;
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;
const BOOK: &str = "xl/workbook.xml";

fn book(workbook_extra: &str) -> Workbook {
    let rel = |id: &str, kind: &str, target: &str| {
        format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"/>"#)
    };
    let parts: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#.into()),
        ("_rels/.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "officeDocument", "xl/workbook.xml"))),
        (BOOK.into(), format!(r#"<workbook {NS}>{workbook_extra}<bookViews><workbookView activeTab="1"/></bookViews><sheets><sheet name="Stock" sheetId="1" r:id="rId1"/><sheet name="Lists" sheetId="3" r:id="rId2"/></sheets><definedNames><definedName name="Rates">Lists!$A$1:$A$3</definedName><definedName name="Local" localSheetId="1">Lists!$B$1</definedName></definedNames></workbook>"#)),
        ("xl/_rels/workbook.xml.rels".into(), format!("{RELS}{}{}</Relationships>", rel("rId1", "worksheet", "worksheets/sheet1.xml"), rel("rId2", "worksheet", "worksheets/sheet2.xml"))),
        ("xl/worksheets/sheet1.xml".into(), format!(r#"<worksheet {NS}><sheetFormatPr baseColWidth="10" defaultRowHeight="16"/><sheetData><row r="1"><c r="A1"><f>SUM(Lists!A1:A3)</f><v>6</v></c><c r="B1"><f>"Lists!A1"</f></c></row></sheetData><dataValidations count="1"><dataValidation type="list" sqref="C1:C9 D1"><formula1>Lists!$A$1:$A$3</formula1></dataValidation></dataValidations><hyperlinks><hyperlink ref="D2" location="Lists!A1"/></hyperlinks></worksheet>"#)),
        ("xl/worksheets/sheet2.xml".into(), format!(r#"<worksheet {NS}><sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>"#)),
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
    let bytes: Arc<[u8]> = Arc::from(writer.finish(b"").unwrap());
    Workbook::open(bytes, &Limits::default()).unwrap()
}

fn text(package: &Package, part: &str) -> String {
    String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
}

fn done(result: Result<Managed, Refused>) -> Managed {
    match result {
        Ok(managed) => managed,
        Err(Refused::Sheet(e)) => panic!("refused {}: {:?}", e.code, e.detail),
        Err(Refused::Unreadable(e)) => panic!("{e}"),
    }
}

fn code(result: Result<Managed, Refused>) -> &'static str {
    match result {
        Err(Refused::Sheet(e)) => e.code,
        _ => panic!("not refused"),
    }
}

#[test]
fn a_name_is_checked_as_excel_checks_one() {
    let wb = book("");
    assert!(name_problems(&wb, "Rota", None).is_empty());
    assert_eq!(name_problems(&wb, "a/b", None), ["Excel refuses / in a sheet's name"]);
    assert_eq!(
        name_problems(&wb, &"x".repeat(32), None),
        ["32 characters; a sheet's name has at most 31"]
    );
    assert_eq!(
        name_problems(&wb, "'q", None),
        ["a sheet's name does not start or end with '"]
    );
    assert_eq!(name_problems(&wb, "a\nb", None).len(), 1);
    assert_eq!(name_problems(&wb, "a_x0041_", None).len(), 1);
    assert_eq!(
        name_problems(&wb, "LISTS", None),
        ["the workbook has a sheet 'Lists' already, which Excel takes for the same name"]
    );
    assert!(name_problems(&wb, "LISTS", Some(1)).is_empty());
}

#[test]
fn a_sheet_is_added_as_excel_makes_one() {
    let wb = book("");
    let added = done(add_sheet(&wb, "Rota", Some(0)));
    assert_eq!((added.change.id, added.change.sheet.as_str()), (Some(4), "Rota"));
    let out = added.package.unwrap();
    let workbook = text(&out, BOOK);
    assert!(
        workbook.contains(r#"<sheets><sheet name="Rota" sheetId="4" r:id="rId3"/><sheet name="Stock""#),
        "{workbook}"
    );
    assert!(workbook.contains(r#"<workbookView activeTab="2"/>"#));
    assert!(workbook.contains(r#"localSheetId="2""#));
    let sheet = text(&out, "xl/worksheets/sheet3.xml");
    assert!(sheet.contains(r#"<sheetFormatPr baseColWidth="10" defaultRowHeight="16"/><sheetData/>"#));
    assert!(text(&out, "[Content_Types].xml").contains("/xl/worksheets/sheet3.xml"));
    assert!(text(&out, "xl/_rels/workbook.xml.rels").contains(r#"Id="rId3""#));
    assert_eq!(code(add_sheet(&wb, "stock", None)), "sheet_exists");
    assert_eq!(code(add_sheet(&wb, "a", Some(3))), "bad_index");
    let locked = book(r#"<workbookProtection lockStructure="1"/>"#);
    assert_eq!(code(add_sheet(&locked, "Rota", None)), "structure_locked");
}

#[test]
fn the_formulas_naming_a_sheet_are_found() {
    let wb = book("");
    let found = sites(&wb, &["Lists"]).unwrap();
    let kinds: Vec<(SiteKind, &str)> = found.iter().map(|s| (s.kind, s.address.as_str())).collect();
    assert_eq!(
        kinds,
        [
            (SiteKind::Name, "Rates"),
            (SiteKind::Name, "Lists!Local"),
            (SiteKind::Formula, "Stock!A1"),
            (SiteKind::Formula, "Stock!B1"),
            (SiteKind::Validation, "Stock!C1:C9"),
            (SiteKind::Hyperlink, "Stock!D2"),
        ]
    );
}

#[test]
fn a_rename_rewrites_every_reference_but_hyperlinks() {
    let wb = book("");
    let renamed = done(rename_sheet(&wb, 1, "Tax rates", None));
    let change = &renamed.change;
    let rewritten: Vec<(&str, &str)> = change.rewritten.iter().map(|r| (r.kind, r.address.as_str())).collect();
    assert_eq!(
        rewritten,
        [
            ("name", "Rates"),
            ("name", "'Tax rates'!Local"),
            ("formula", "Stock!A1"),
            ("validation", "Stock!C1:C9")
        ]
    );
    assert_eq!(change.not_rewritten[0].address, "Stock!D2");
    let out = renamed.package.unwrap();
    assert!(text(&out, BOOK).contains(r#"<sheet name="Tax rates" sheetId="3""#));
    assert!(text(&out, BOOK).contains("'Tax rates'!$A$1:$A$3"));
    let sheet = text(&out, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains("SUM('Tax rates'!A1:A3)") && sheet.contains(r#""Lists!A1""#),
        "{sheet}"
    );
    assert!(sheet.contains(r#"location="Lists!A1""#));
    let same = done(rename_sheet(&wb, 1, "Lists", None));
    assert!(!same.change.changed && same.package.is_none());
    assert_eq!(code(rename_sheet(&wb, 1, "stock", None)), "sheet_exists");
}

#[test]
fn hiding_the_active_sheet_moves_the_selection() {
    let wb = book("");
    let hidden = done(set_sheet_state(&wb, 1, "hidden", None));
    let out = hidden.package.unwrap();
    let workbook = text(&out, BOOK);
    assert!(workbook.contains(r#"<workbookView/>"#), "{workbook}");
    assert!(
        workbook.contains(r#"<sheet name="Lists" sheetId="3" state="hidden" r:id="rId2"/>"#),
        "{workbook}"
    );
    assert!(text(&out, "xl/worksheets/sheet1.xml")
        .contains(r#"<sheetViews><sheetView workbookViewId="0" tabSelected="1"/></sheetViews><sheetFormatPr"#));
    assert!(text(&out, "xl/worksheets/sheet2.xml").contains(r#"<sheetView workbookViewId="0"/>"#));
    let wb = Workbook::from_package(out).unwrap();
    assert_eq!(code(set_sheet_state(&wb, 0, "hidden", None)), "last_visible");
    let again = done(set_sheet_state(&wb, 1, "hidden", None));
    assert_eq!(again.change.note.as_deref(), Some("the sheet is hidden"));
    let shown = done(set_sheet_state(&wb, 1, "visible", None)).package.unwrap();
    assert!(text(&shown, BOOK).contains(r#"<sheet name="Lists" sheetId="3" r:id="rId2"/>"#));
}

#[test]
fn a_delete_is_refused_while_referred_and_forced_writes_ref() {
    let wb = book("");
    let found: Vec<(&str, String)> = referents(&wb, 1, true, true)
        .unwrap()
        .into_iter()
        .map(|r| (r.kind, r.address))
        .collect();
    assert_eq!(
        found,
        [
            ("name", "Rates".to_owned()),
            ("formula", "Stock!A1".to_owned()),
            ("validation", "Stock!C1:C9".to_owned()),
            ("hyperlink", "Stock!D2".to_owned())
        ]
    );
    match delete_sheet(&wb, 1, false, None) {
        Err(Refused::Sheet(e)) => assert_eq!((e.code, e.referents.len()), ("referred", 4)),
        _ => panic!("not refused"),
    }
    let deleted = done(delete_sheet(&wb, 1, true, None));
    let change = &deleted.change;
    assert_eq!(change.removed, ["name:Local"]);
    assert_eq!(change.rewritten.len(), 3);
    assert_eq!(change.not_rewritten[0].address, "Stock!D2");
    let out = deleted.package.unwrap();
    let workbook = text(&out, BOOK);
    assert!(
        workbook.contains(r#"<workbookView/></bookViews><sheets><sheet name="Stock" sheetId="1" r:id="rId1"/></sheets><definedNames><definedName name="Rates">#REF!</definedName></definedNames><calcPr fullCalcOnLoad="1"/>"#),
        "{workbook}"
    );
    assert!(!out.has_part("xl/worksheets/sheet2.xml"));
    assert!(!text(&out, "xl/_rels/workbook.xml.rels").contains("rId2"));
    let sheet = text(&out, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains("<f>SUM(#REF!)</f>") && sheet.contains("<formula1>#REF!</formula1>"),
        "{sheet}"
    );
    assert!(
        sheet.contains(r#"<sheetView workbookViewId="0" tabSelected="1"/>"#),
        "{sheet}"
    );
    let wb = Workbook::from_package(out).unwrap();
    assert_eq!(code(delete_sheet(&wb, 0, true, None)), "last_sheet");
}

#[test]
fn a_clear_removes_cells_and_what_is_on_them_and_keeps_references() {
    let wb = book("");
    let cleared = done(clear_sheet(&wb, 0, false, None));
    assert_eq!(cleared.change.cells, 2);
    assert_eq!(cleared.change.removed, ["dataValidations", "hyperlinks"]);
    let out = cleared.package.unwrap();
    let sheet = text(&out, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<sheetFormatPr baseColWidth="10" defaultRowHeight="16"/><sheetData/></worksheet>"#),
        "{sheet}"
    );
    assert!(text(&out, BOOK).contains("Lists!$A$1:$A$3"));
    let wb = Workbook::from_package(out).unwrap();
    let again = done(clear_sheet(&wb, 0, false, None));
    assert_eq!(again.change.note.as_deref(), Some("the sheet holds nothing to clear"));
}
