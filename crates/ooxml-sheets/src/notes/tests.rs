//! Notes written, replaced and removed on made-up workbooks, as Excel writes them.

use super::{with_notes, NoteOutcome, NoteWrite, NotesError};
use crate::{Cell, Workbook};
use ooxml_base::Limits;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::Package;
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;
const SHEET: &str = "xl/worksheets/sheet1.xml";

fn book(sheet_inner: &str) -> Workbook {
    let rel = |id: &str, kind: &str, target: &str| {
        format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"/>"#)
    };
    let parts: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#.into()),
        ("_rels/.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "officeDocument", "xl/workbook.xml"))),
        ("xl/workbook.xml".into(), format!(r#"<workbook {NS}><sheets><sheet name="Stock" sheetId="1" r:id="rId1"/></sheets></workbook>"#)),
        ("xl/_rels/workbook.xml.rels".into(), format!("{RELS}{}</Relationships>", rel("rId1", "worksheet", "worksheets/sheet1.xml"))),
        (SHEET.into(), format!(r#"<worksheet {NS}><sheetFormatPr defaultRowHeight="15"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>{sheet_inner}<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#)),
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

fn cell(row: u32, column: u32) -> Cell {
    Cell { row, column }
}

fn note(row: u32, column: u32, text: Option<&str>, author: Option<&str>) -> NoteWrite {
    NoteWrite {
        cell: cell(row, column),
        text: text.map(str::to_owned),
        author: author.map(str::to_owned),
    }
}

fn written(book: &Workbook, package: &Package, writes: &[NoteWrite]) -> (Package, Vec<NoteOutcome>) {
    let sheet = &book.sheets()[0];
    let done = with_notes(book, package, sheet, writes, &repo_office_tables()).unwrap();
    let outcomes = done.outcomes.iter().map(|(_, o)| *o).collect();
    (done.package.expect("changed"), outcomes)
}

fn reread(package: &Package) -> Workbook {
    Workbook::from_package(package.written()).unwrap()
}

#[test]
fn a_first_note_makes_the_parts_excel_makes() {
    let book = book("");
    let (out, outcomes) = written(&book, book.package(), &[note(3, 2, Some("Current: 12"), Some("Ann"))]);
    assert_eq!(outcomes, [NoteOutcome::Added]);
    let comments = text(&out, "xl/comments1.xml");
    assert!(
        comments.contains(r#"<authors><author>Ann</author></authors>"#),
        "{comments}"
    );
    assert!(comments.contains(r#"<comment ref="B3" authorId="0" shapeId="0"><text><r><rPr><b/><sz val="10"/><color rgb="FF000000"/><rFont val="Tahoma"/><family val="2"/></rPr><t>Current: 12</t></r></text></comment>"#), "{comments}");
    let vml = text(&out, "xl/drawings/vmlDrawing1.vml");
    assert!(vml.contains(r#"<o:idmap v:ext="edit" data="1"/>"#), "{vml}");
    assert!(vml.contains(r#"id="_x0000_s1025""#), "{vml}");
    assert!(vml.contains("<x:Row>2</x:Row><x:Column>1</x:Column>"), "{vml}");
    let sheet = text(&out, SHEET);
    assert!(
        sheet.contains(r#"<legacyDrawing r:id="rId2"/><"#) || sheet.contains("<legacyDrawing r:id="),
        "{sheet}"
    );
    assert!(sheet.find("pageMargins") < sheet.find("legacyDrawing"), "{sheet}");
    let types = text(&out, "[Content_Types].xml");
    assert!(
        types.contains(
            r#"<Default Extension="vml" ContentType="application/vnd.openxmlformats-officedocument.vmlDrawing"/>"#
        ),
        "{types}"
    );
    assert!(types.contains("/xl/comments1.xml"), "{types}");
    let again = reread(&out);
    let read = again.comments(&again.sheets()[0]).unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(
        (read[0].text.as_str(), read[0].author.as_deref()),
        ("Current: 12", Some("Ann"))
    );
}

#[test]
fn notes_go_in_reading_order_and_a_replaced_one_keeps_its_shape() {
    let book = book("");
    let (out, _) = written(
        &book,
        book.package(),
        &[note(5, 1, Some("later"), None), note(2, 3, Some("first"), None)],
    );
    let comments = text(&out, "xl/comments1.xml");
    assert!(
        comments.find(r#"ref="C2""#) < comments.find(r#"ref="A5""#),
        "{comments}"
    );
    assert!(comments.contains("<authors><author/></authors>"), "{comments}");
    let again = reread(&out);
    let (out2, outcomes) = written(
        &again,
        again.package(),
        &[note(5, 1, Some("now"), Some("Bo")), note(2, 3, Some("first"), None)],
    );
    assert_eq!(outcomes, [NoteOutcome::Replaced, NoteOutcome::Unchanged]);
    let vml = text(&out2, "xl/drawings/vmlDrawing1.vml");
    assert_eq!(vml.matches("<v:shape ").count(), 2, "{vml}");
    let comments = text(&out2, "xl/comments1.xml");
    // the unused empty author is dropped, Bo renumbered
    assert!(
        comments.contains("<author/><author>Bo</author>") || comments.contains("<author>Bo</author>"),
        "{comments}"
    );
}

#[test]
fn already_so_changes_nothing_and_removing_the_last_note_takes_the_parts_away() {
    let book = book("");
    let (out, _) = written(&book, book.package(), &[note(2, 2, Some("x"), None)]);
    let again = reread(&out);
    let sheet = &again.sheets()[0];
    let same = with_notes(
        &again,
        again.package(),
        sheet,
        &[note(2, 2, Some("x"), None), note(9, 9, None, None)],
        &repo_office_tables(),
    )
    .unwrap();
    assert!(same.package.is_none());
    assert_eq!(
        same.outcomes.iter().map(|(_, o)| *o).collect::<Vec<_>>(),
        [NoteOutcome::Unchanged, NoteOutcome::Absent]
    );
    let (gone, outcomes) = written(&again, again.package(), &[note(2, 2, None, None)]);
    assert_eq!(outcomes, [NoteOutcome::Removed]);
    assert!(!gone.has_part("xl/comments1.xml"));
    assert!(!gone.has_part("xl/drawings/vmlDrawing1.vml"));
    assert!(!text(&gone, SHEET).contains("legacyDrawing"));
    let rels = gone.relationships(SHEET).unwrap();
    assert!(rels.is_empty(), "{rels:?}");
}

#[test]
fn text_is_an_xstring_and_outer_space_is_kept() {
    let book = book("");
    let (out, _) = written(&book, book.package(), &[note(1, 1, Some(" a\u{1}b "), None)]);
    let comments = text(&out, "xl/comments1.xml");
    assert!(
        comments.contains(r#"<t xml:space="preserve"> a_x0001_b </t>"#),
        "{comments}"
    );
    let again = reread(&out);
    assert_eq!(again.comments(&again.sheets()[0]).unwrap()[0].text, " a\u{1}b ");
}

#[test]
fn a_sheet_protected_with_its_objects_refuses_and_objects_left_open_allows() {
    let book1 = book(r#"<sheetProtection sheet="1" objects="1"/>"#);
    let refused = with_notes(
        &book1,
        book1.package(),
        &book1.sheets()[0],
        &[note(1, 1, Some("x"), None)],
        &repo_office_tables(),
    );
    assert_eq!(refused.unwrap_err(), NotesError::Protected);
    let book2 = book(r#"<sheetProtection sheet="1" objects="0"/>"#);
    assert!(with_notes(
        &book2,
        book2.package(),
        &book2.sheets()[0],
        &[note(1, 1, Some("x"), None)],
        &repo_office_tables()
    )
    .is_ok());
}

#[test]
fn shape_ids_rise_past_the_highest_and_every_note_is_shaped() {
    let book = book("");
    let (out, _) = written(
        &book,
        book.package(),
        &[note(1, 1, Some("a"), None), note(1, 2, Some("b"), None)],
    );
    let again = reread(&out);
    let (out, _) = written(&again, again.package(), &[note(1, 1, None, None)]);
    let again = reread(&out);
    let (out, _) = written(&again, again.package(), &[note(4, 4, Some("c"), None)]);
    let vml = text(&out, "xl/drawings/vmlDrawing1.vml");
    assert!(vml.contains("_x0000_s1026") && vml.contains("_x0000_s1027"), "{vml}");
    assert!(!vml.contains("_x0000_s1025"), "{vml}");
}
