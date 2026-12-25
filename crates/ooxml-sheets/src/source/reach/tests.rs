// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{filled, references, Bound, Reference};

fn cell(row: u32, column: u32, moves: bool) -> Bound {
    Bound {
        row: Some(row),
        column: Some(column),
        row_moves: moves,
        column_moves: moves,
    }
}

#[test]
fn cells_ranges_and_sheets_are_found_and_strings_name_nothing() {
    let found = references("=SUM('Area 1'!$D$2:D9)+Log!B2&\"Log!C3\"");
    assert_eq!(
        found[0],
        Reference::Cells {
            sheets: Some(vec!["Area 1".into()]),
            first: cell(2, 4, false),
            last: cell(9, 4, true),
        }
    );
    assert_eq!(
        found[1],
        Reference::Cells {
            sheets: Some(vec!["Log".into()]),
            first: cell(2, 2, true),
            last: cell(2, 2, true),
        }
    );
    assert_eq!(found.len(), 2);
}

#[test]
fn names_tables_three_d_and_anywhere_are_found() {
    let found = references("=NoteCells+Checks[[#This Row],[Note]]+[@Item]+North:South!A1+_xlfn.OFFSET(A1,1,1)+TRUE");
    assert_eq!(
        found[0],
        Reference::Name {
            sheets: None,
            name: "NoteCells".into()
        }
    );
    assert_eq!(
        found[1],
        Reference::Table {
            name: Some("Checks".into()),
            columns: vec!["Note".into()]
        }
    );
    assert_eq!(
        found[2],
        Reference::Table {
            name: None,
            columns: vec!["Item".into()]
        }
    );
    assert!(
        matches!(&found[3], Reference::Cells { sheets: Some(s), .. } if s == &vec!["North".to_owned(), "South".to_owned()])
    );
    assert_eq!(found[4], Reference::Anywhere);
    assert_eq!(found.len(), 6);
}

#[test]
fn another_workbooks_reference_reaches_nothing_here() {
    assert!(references("=[1]Log!D2+'[2]My sheet'!A1").is_empty());
}

#[test]
fn a_fill_reaches_as_far_as_its_moving_ends() {
    let area = filled(cell(2, 1, true), cell(2, 1, true), 3, 0);
    assert_eq!((area.first.row, area.last.row), (2, 5));
}

#[test]
fn what_lies_between_two_references_is_anywhere() {
    for text in [
        "=SUM(Sales[Qty]:Sales[Total])",
        "=SUM(A1:INDEX(C1:C3,2))",
        "=Log!A1:Log!C3",
    ] {
        assert!(references(text).contains(&Reference::Anywhere), "{text}");
    }
    for text in [
        "=SUM(A1:C3,Log!D:D)+Jan:Mar!A1",
        "='Jan:Mar'!A1&\"a:b\"&Sales[x:y]&[1]Log!D2:D9",
    ] {
        assert!(!references(text).contains(&Reference::Anywhere), "{text}");
    }
}
