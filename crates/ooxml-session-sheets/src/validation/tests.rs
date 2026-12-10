//! A version's structure issues against those its workbook opened with: new on a changed
//! sheet, not new where the sheet had it as opened, fixed once gone (0.1's
//! `test_save_document_refuses_a_new_structure_issue_only`, its gate's comparison).

use super::{baseline, unreadable, validation};
use ooxml_base::Limits;
use ooxml_sheets::structure::Checker;
use ooxml_sheets::{NewBook, NewCell, NewValue, Workbook};
use std::sync::Arc;

const SHEET: &str = "xl/worksheets/sheet1.xml";
const TYPES: &str = "[Content_Types].xml";

fn opened() -> Workbook {
    let number = |column, n| NewCell {
        column,
        value: NewValue::Number(n),
        style: 0,
    };
    let bytes = NewBook {
        sheet: "Stock".into(),
        rows: vec![(1, vec![number(1, 1.0), number(2, 2.0)]), (2, vec![number(1, 3.0)])],
        dimension: "A1:B2".into(),
        formats: Vec::new(),
    }
    .write()
    .unwrap();
    Workbook::open(Arc::from(bytes), &Limits::default()).unwrap()
}

/// `book` with `from` replaced by `to` once in `part`.
fn changed(book: &Workbook, part: &str, from: &str, to: &str) -> Workbook {
    let text = String::from_utf8(book.package().read(part).unwrap().unwrap().to_vec()).unwrap();
    assert!(text.contains(from), "{part}: {from}");
    let package = book
        .package()
        .with_bytes(part, Arc::from(text.replacen(from, to, 1).into_bytes()));
    Workbook::from_package(package).unwrap()
}

fn words(problems: &[ooxml_session::problems::Problem]) -> Vec<&str> {
    problems.iter().map(|p| p.message.as_str()).collect()
}

#[test]
fn an_issue_a_changed_sheet_did_not_open_with_is_new() {
    let book = opened();
    let base = baseline(&Checker::default(), &book).unwrap();
    assert!(base.is_empty());
    assert_eq!(
        validation(&Checker::default(), &book, &base, &book).unwrap(),
        Default::default()
    );
    let now = changed(&book, SHEET, r#"r="B1""#, r#"r="B1" s="99""#);
    let found = validation(&Checker::default(), &book, &base, &now).unwrap();
    assert_eq!(words(&found.new), ["[style] Stock!B1"]);
    let problem = &found.new[0];
    assert_eq!(
        (problem.code.as_str(), problem.part.as_str(), problem.element.as_str()),
        ("style", SHEET, "Stock!B1")
    );
}

#[test]
fn an_issue_the_sheet_opened_with_is_not_new_when_it_changes() {
    let damaged = changed(&opened(), SHEET, r#"r="B1""#, r#"r="B1" s="99""#);
    let base = baseline(&Checker::default(), &damaged).unwrap();
    // the baseline reads no sheet's cells
    assert!(base.is_empty());
    let now = changed(&damaged, SHEET, "<v>3</v>", "<v>4</v>");
    assert_eq!(validation(&Checker::default(), &damaged, &base, &now).unwrap().new, []);
    // issues are compared by code and first address, as 0.1 compared them: a second one
    // after it on the sheet is counted with it; one before it moves the first address
    let after = changed(&now, SHEET, r#"r="A2""#, r#"r="A2" s="98""#);
    assert_eq!(
        validation(&Checker::default(), &damaged, &base, &after).unwrap().new,
        []
    );
    let before = changed(&now, SHEET, r#"r="A1""#, r#"r="A1" s="98""#);
    assert_eq!(
        words(&validation(&Checker::default(), &damaged, &base, &before).unwrap().new),
        ["[style] Stock!A1 (2 times)"]
    );
}

#[test]
fn a_workbook_wide_issue_is_in_the_baseline_and_fixed_once_gone() {
    let stray = r#"<Override PartName="/xl/gone.xml" ContentType="application/xml"/></Types>"#;
    let damaged = changed(&opened(), TYPES, "</Types>", stray);
    let base = baseline(&Checker::default(), &damaged).unwrap();
    assert_eq!(words(&base), ["[stray_override] xl/gone.xml"]);
    // still there after a sheet changed: neither new nor fixed (0.1 listed it as fixed)
    let now = changed(&damaged, SHEET, "<v>3</v>", "<v>4</v>");
    let found = validation(&Checker::default(), &damaged, &base, &now).unwrap();
    assert_eq!((found.new.len(), found.fixed.len(), found.baseline), (0, 0, 1));
    let now = changed(
        &now,
        TYPES,
        r#"<Override PartName="/xl/gone.xml" ContentType="application/xml"/>"#,
        "",
    );
    assert_eq!(
        words(&validation(&Checker::default(), &damaged, &base, &now).unwrap().fixed),
        ["[stray_override] xl/gone.xml"]
    );
}

#[test]
fn a_changed_sheet_that_cannot_be_read_is_a_new_problem_naming_it_never_a_check_skipped() {
    let book = opened();
    let base = baseline(&Checker::default(), &book).unwrap();
    let now = changed(&book, SHEET, "<sheetData>", "<sheetData><row");
    let error = validation(&Checker::default(), &book, &base, &now).unwrap_err();
    let found = unreadable(&book, &base, &error);
    assert_eq!(
        words(&found.new),
        [format!(
            "[unreadable_part] {SHEET}: it cannot be read, so it was not checked"
        )]
    );
    let problem = &found.new[0];
    assert_eq!(
        (problem.code.as_str(), problem.part.as_str(), problem.element.as_str()),
        ("unreadable_part", SHEET, SHEET)
    );
    assert_eq!((found.fixed.len(), found.baseline), (0, 0));
    // an error naming no part names the workbook's main part
    let other = unreadable(&book, &base, &ooxml_sheets::SheetsError::NotAWorkbook);
    assert_eq!(other.new[0].part, book.part());
}
