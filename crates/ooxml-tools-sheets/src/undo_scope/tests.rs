// Tests may unwrap and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use std::sync::Arc;

/// Three sheets (Stock, Lists hidden, Totals), with shared strings, styles and a calc chain.
const BOOK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/155bae52529c383e3182a1a898c210ce41dc51474bfa5569ae81b2a9841f3841.xlsx"
);

fn book() -> Workbook {
    Workbook::from_package(Package::open(Arc::from(BOOK), &Limits::default()).unwrap()).unwrap()
}

fn scope(book: &Workbook, name: &str) -> Result<Vec<String>, ToolError> {
    sheet_scope(book, &Regions::of(book).unwrap(), name)
}

#[test]
fn a_sheet_scope_is_its_part_and_relationships_by_any_name_form() {
    let book = book();
    let stock = ["xl/worksheets/sheet1.xml", "xl/worksheets/_rels/sheet1.xml.rels"];
    for name in ["Stock", "stock", "'Stock'", " Stock "] {
        assert_eq!(scope(&book, name).unwrap(), stock, "{name}");
    }
    assert_eq!(scope(&book, "Lists").unwrap()[0], "xl/worksheets/sheet2.xml");
}

#[test]
fn a_scope_that_names_no_sheet_is_not_found_with_the_sheets() {
    let error = scope(&book(), "Nope").unwrap_err();
    assert_eq!(error.message(), "no sheet 'Nope' to undo in");
    assert_eq!(error.field(), Some("scope"));
    assert_eq!(error.code().as_str(), "not_found");
}

#[test]
fn every_sheet_shares_the_workbook_strings_styles_and_calc_chain() {
    assert_eq!(
        shared_parts(&book()),
        [
            "xl/workbook.xml",
            "xl/_rels/workbook.xml.rels",
            "[Content_Types].xml",
            "xl/styles.xml",
            "xl/sharedStrings.xml",
            "xl/calcChain.xml",
        ]
    );
}
