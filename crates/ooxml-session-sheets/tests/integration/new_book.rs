//! `new_document` of a workbook (lane ph4-xf PR3): blank as 0.1 made one (its parts the
//! frozen reference's, its core properties those asked), from a template saved as the
//! workbook it makes, a size refused with the call without it, and a title or author given
//! with a template ignored with a warning (`xlsx-template-ignores-properties-2026-12-09`).
//! The replies are the frozen streams' (`tests/test_write_table`).

use crate::common::session;
use ooxml_base::Limits;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::write::with_retyped;
use ooxml_opc::Package;
use ooxml_session::{DocKind, Format, NewDocument, Session};
use ooxml_session_sheets::SheetsFormat;
use ooxml_tools::TryCall;
use serde_json::{json, Map, Value};
use std::sync::Arc;

const CREATED: &str = "2026-01-05T09:00:00Z";
const MAIN: &str = "xl/workbook.xml";
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const XLTX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml";

/// `new_document` of a workbook with `arguments` (`size`, `title`, `author`) and `template`.
fn made(s: &Session, arguments: &Value, template: Option<&[u8]>) -> (Result<Vec<u8>, Value>, Vec<String>) {
    let text = |name: &str| arguments.get(name).and_then(Value::as_str);
    let retry = TryCall {
        tool: "new_document".to_owned(),
        arguments: arguments.as_object().cloned().unwrap_or_default(),
        fill: Vec::new(),
    };
    let new = NewDocument {
        size: text("size"),
        title: text("title"),
        author: text("author"),
        template,
        created: CREATED,
        locale: None,
        retry: &retry,
    };
    let format = SheetsFormat::new(repo_office_tables());
    let bytes = format.new_document(&new, &s.open_env()).map_err(|e| e.to_json());
    (bytes, format.new_document_warnings(&new))
}

fn package(bytes: &[u8]) -> Package {
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

fn text(package: &Package, part: &str) -> String {
    String::from_utf8(package.read_saved(part).unwrap().unwrap().to_vec()).unwrap()
}

#[test]
fn a_blank_workbook_is_0_1s_with_the_properties_asked_and_replies_its_sheets() {
    let s = session();
    let (bytes, warnings) = made(&s, &json!({"kind": "xlsx", "title": "Stock", "author": "Ann"}), None);
    let bytes = bytes.unwrap();
    assert!(warnings.is_empty());
    let book = package(&bytes);
    assert_eq!(
        book.part_names(),
        [
            "[Content_Types].xml",
            "_rels/.rels",
            "docProps/app.xml",
            "docProps/core.xml",
            "xl/_rels/workbook.xml.rels",
            "xl/styles.xml",
            "xl/theme/theme1.xml",
            "xl/workbook.xml",
            "xl/worksheets/sheet1.xml",
        ]
    );
    let core = text(&book, "docProps/core.xml");
    assert!(core
        .contains("<dc:title>Stock</dc:title><dc:creator>Ann</dc:creator><cp:lastModifiedBy>Ann</cp:lastModifiedBy>"));
    assert!(core.contains(&format!(
        r#"<dcterms:created xsi:type="dcterms:W3CDTF">{CREATED}</dcterms:created>"#
    )));
    let id = s.open(Arc::from(bytes), DocKind::Xlsx, "stock.xlsx").unwrap();
    let opened = s.snapshot(&id).unwrap();
    let mut described = Map::new();
    described.insert("name".into(), json!("stock.xlsx"));
    let (summary, data) = s
        .format_doc(&id)
        .unwrap()
        .made(opened.any(), &id.to_string(), &described)
        .unwrap();
    assert_eq!(summary, format!("Made stock.xlsx as {id}"));
    assert_eq!(Value::Object(data), json!({"name": "stock.xlsx", "sheets": ["Sheet1"]}));
}

#[test]
fn a_template_is_saved_as_the_workbook_it_makes_and_another_workbook_as_it_is() {
    let s = session();
    let blank = made(&s, &json!({"kind": "xlsx"}), None).0.unwrap();
    let template = with_retyped(&package(&blank), MAIN, XLTX).unwrap().save().unwrap();
    let (bytes, warnings) = made(&s, &json!({"kind": "xlsx", "template_blob": "b1"}), Some(&template));
    assert!(warnings.is_empty());
    let workbook = package(&bytes.unwrap());
    let given = package(&template);
    assert_eq!(workbook.part_names(), given.part_names());
    assert_eq!(workbook.content_types().unwrap().of(MAIN), Some(XLSX));
    for part in given.part_names().into_iter().filter(|p| p != "[Content_Types].xml") {
        assert_eq!(
            workbook.read_saved(&part).unwrap(),
            given.read_saved(&part).unwrap(),
            "{part}"
        );
    }
    let (again, _) = made(&s, &json!({"kind": "xlsx", "template_blob": "b2"}), Some(&blank));
    assert_eq!(again.unwrap(), blank);
}

#[test]
fn a_title_or_author_with_a_template_is_ignored_with_a_warning() {
    let s = session();
    let blank = made(&s, &json!({"kind": "xlsx"}), None).0.unwrap();
    let arguments = json!({"kind": "xlsx", "template_blob": "b1", "title": "Plan", "author": "Ann"});
    let (bytes, warnings) = made(&s, &arguments, Some(&blank));
    assert_eq!(bytes.unwrap(), blank);
    assert_eq!(
        warnings,
        ["title and author ignored: a workbook made from a template keeps the template's properties"]
    );
    let placeholders = json!({"kind": "xlsx", "template_blob": "b1", "title": "", "author": "Ann"});
    assert_eq!(
        made(&s, &placeholders, Some(&blank)).1,
        ["author ignored: a workbook made from a template keeps the template's properties"]
    );
}

#[test]
fn a_size_is_refused_with_the_call_without_it_and_a_template_that_is_no_workbook_too() {
    let s = session();
    let refused = made(&s, &json!({"kind": "xlsx", "size": "A4", "title": "Plan"}), None)
        .0
        .unwrap_err();
    assert_eq!(refused["code"], "invalid_arguments");
    assert_eq!(refused["field"], "size");
    assert_eq!(
        refused["message"],
        "a workbook has no page or slide size: leave size out"
    );
    assert_eq!(
        refused["try_call"],
        json!({"tool": "new_document", "arguments": {"kind": "xlsx", "title": "Plan"}})
    );
    assert!(made(&s, &json!({"kind": "xlsx", "size": ""}), None).0.is_ok());
    let not_a_book = made(&s, &json!({"kind": "xlsx", "template_blob": "b1"}), Some(b"plain text"))
        .0
        .unwrap_err();
    assert_eq!(not_a_book["field"], "template_blob");
    assert!(not_a_book["message"]
        .as_str()
        .unwrap()
        .starts_with("the template is not a workbook: "));
}
