//! Sheets written as their rows' bytes (efficiency step E3) against the same writes made to
//! the sheet's tree: made-up workbooks, every kind of write the writer makes, saved byte for
//! byte the same; the sheet's tree never built where the rows are held, and each sheet
//! written as a tree for the reason the writer names.

use super::write_formats::book_of;
use ooxml_opc::{Limits, Package};
use ooxml_sheets::write::{Cached, CellWrite, RichRun, TreeReason, WorkbookWriter};
use ooxml_sheets::{Cell, Write};
use std::sync::Arc;

const PART: &str = "xl/worksheets/sheet1.xml";
const STYLES: &str = r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="4" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/></cellXfs>"#;

/// Rows 1, 3 and 5 (5 empty), a formula, a row format, columns and merged cells around.
const PLAIN: &str = r#"<dimension ref="A1:C3"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="2" max="2" width="12" style="1" customWidth="1"/></cols><sheetData><row r="1" spans="1:3"><c r="A1" t="s"><v>0</v></c><c r="C1"><v>2</v></c></row><row r="3" s="1" customFormat="1"><c r="C3"><f>A1*2</f><v>4</v></c></row><row r="5"/></sheetData><mergeCells count="1"><mergeCell ref="E1:F1"/></mergeCells><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#;

/// Rows with text between them, and an attribute with a prefix `sheetData` declares.
const SPACED: &str = "<dimension ref=\"A2:B4\"/><sheetData xmlns:x=\"urn:made-up\">\n  <row r=\"2\" x:h=\"1\"><c r=\"A2\"><v>1</v></c></row>\n  <row r=\"4\"><c r=\"B4\" t=\"str\"><v>a &amp; b</v></c></row>\n</sheetData>";

/// A shared formula over D1:D3.
const SHARED: &str = r#"<dimension ref="A1:D3"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="D1"><f t="shared" ref="D1:D3" si="0">A1+1</f><v>2</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="D2"><f t="shared" si="0"/><v>3</v></c></row><row r="3"><c r="D3"><f t="shared" si="0"/><v>1</v></c></row></sheetData>"#;

fn package(body: &str) -> Package {
    let bytes = book_of(STYLES, body);
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

/// `package` with its sheet read as a tree (saved as it was): the writer's tree path.
fn as_tree(package: &Package) -> Package {
    let tree = package.tree(PART).unwrap().unwrap();
    package.with_unwritten(PART, tree).unwrap()
}

type Edit = fn(&mut WorkbookWriter);

fn n(v: f64) -> CellWrite {
    CellWrite::Number(v)
}

fn at(row: u32, column: u32) -> Cell {
    Cell { row, column }
}

/// Every kind of write the writer makes, one script each.
fn edits() -> Vec<(&'static str, Edit)> {
    vec![
        ("replace", |w| {
            w.write("S", at(1, 3), &n(7.0), None).unwrap();
        }),
        ("new cell between", |w| {
            w.write("S", at(1, 2), &CellWrite::Text("new".into()), None).unwrap();
        }),
        ("rows in gaps and after", |w| {
            w.write("S", at(4, 1), &n(1.0), None).unwrap();
            w.write("S", at(2, 2), &CellWrite::Bool(true), None).unwrap();
            w.write("S", at(9, 6), &n(2.5), None).unwrap();
            w.write("S", at(6, 1), &n(3.0), Some(1)).unwrap();
        }),
        ("blank empties a row", |w| {
            w.write("S", at(1, 3), &CellWrite::Blank, None).unwrap();
            w.clear("S", at(1, 1)).unwrap();
        }),
        ("formula and rich", |w| {
            let formula = CellWrite::Formula {
                text: "SUM(A1:A3)".into(),
                cached: Some(Cached::Number(6.0)),
            };
            w.write("S", at(3, 3), &formula, None).unwrap();
            let rich = CellWrite::Rich(vec![RichRun {
                text: "bold".into(),
                bold: true,
                italic: false,
                strike: false,
            }]);
            w.write("S", at(3, 1), &rich, None).unwrap();
        }),
        ("style and move", |w| {
            w.set_style("S", at(1, 1), 1).unwrap();
            w.move_cell("S", at(1, 3), at(7, 2)).unwrap();
        }),
        ("a whole row", |w| {
            let cells = vec![
                (1, n(1.0), None),
                (2, CellWrite::Text("x".into()), Some(1)),
                (4, n(4.0), None),
            ];
            w.write_row("S", 8, &cells).unwrap();
            w.write_row("S", 1, &[(2, n(9.0), None)]).unwrap();
        }),
        ("chart value", |w| {
            w.set_value("S", at(2, 1), &Write::Number(5.0), Some(at(1, 1))).unwrap();
            w.set_value("S", at(1, 1), &Write::Text("y".into()), None).unwrap();
        }),
        ("shared group", |w| {
            let _ = w.shared_group("S", at(2, 4)).unwrap();
            w.write("S", at(2, 1), &n(8.0), None).unwrap();
        }),
    ]
}

/// The bytes saved after `edit` on `package`, and the reasons the writer wrote a tree.
fn saved(package: Package, edit: Edit) -> (Option<Vec<u8>>, Vec<TreeReason>, Option<Package>) {
    let mut writer = WorkbookWriter::for_edit(package).unwrap();
    edit(&mut writer);
    let reasons = writer.tree_reasons().into_iter().map(|(_, r)| r).collect();
    let made = writer.finish_package().unwrap();
    (made.as_ref().map(|p| p.save().unwrap()), reasons, made)
}

#[test]
fn held_rows_save_as_the_tree_saves() {
    for body in [PLAIN, SPACED, SHARED] {
        for (name, edit) in edits() {
            let base = package(body);
            let (held, reasons, made) = saved(base.clone(), edit);
            let built = base.holds_tree(PART);
            let (tree, tree_reasons, _) = saved(as_tree(&base), edit);
            assert_eq!(held, tree, "{name} on {body}");
            assert_eq!(tree_reasons, [TreeReason::HeldAsTree], "{name}");
            let shared_read = body == SHARED && name == "shared group";
            if shared_read {
                assert_eq!(reasons, [TreeReason::SharedFormula], "{name}");
            } else {
                assert!(reasons.is_empty(), "{name} on {body}: {reasons:?}");
                assert!(!built, "{name}: the sheet's tree was built");
                if let Some(made) = made {
                    assert!(!made.holds_tree(PART), "{name}: the written sheet's tree was built");
                }
            }
        }
    }
}

#[test]
fn a_second_edit_starts_from_the_first_ones_pieces() {
    let edits = edits();
    for (first, one) in &edits {
        for (second, two) in &edits {
            let base = package(PLAIN);
            let (_, _, held) = saved(base.clone(), *one);
            let (_, _, tree) = saved(as_tree(&base), *one);
            let (Some(held), Some(tree)) = (held, tree) else {
                continue;
            };
            assert!(matches!(held.part(PART), Some(ooxml_opc::PartVersion::Pieces(_))));
            let (again, reasons, _) = saved(held.clone(), *two);
            let (want, _, _) = saved(as_tree(&tree), *two);
            assert_eq!(again, want, "{first} then {second}");
            assert!(reasons.is_empty(), "{first} then {second}: {reasons:?}");
            assert!(!held.holds_tree(PART), "{first} then {second}");
            // what a reader reads of the pieces is what the tree writes
            assert_eq!(
                held.read(PART).unwrap().unwrap().to_vec(),
                tree.read(PART).unwrap().unwrap().to_vec()
            );
        }
    }
}

#[test]
fn sheets_not_held_are_written_as_trees_for_their_reason() {
    let cases = [
        (
            "<sheetData><row r='1'><c r=\"A1\"><v>1</v></c></row></sheetData>",
            TreeReason::NotVerbatim,
        ),
        (
            "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row ></sheetData>",
            TreeReason::NotVerbatim,
        ),
        (
            "<sheetData><row r=\"3\"><c r=\"A3\"><v>1</v></c></row><row r=\"1\"/></sheetData>",
            TreeReason::Unordered,
        ),
        (
            "<sheetData><row><c r=\"A1\"><v>1</v></c></row></sheetData>",
            TreeReason::Unordered,
        ),
        ("<sheetData><!--c--><row r=\"1\"/></sheetData>", TreeReason::Unordered),
        (
            "<sheetData><row r=\"1\"><c r=\"1A\"><v>1</v></c></row></sheetData>",
            TreeReason::CellReference,
        ),
        (
            "<sheetData><row r=\"1\"><c r=\"A1\"><v><![CDATA[1]]></v></c></row></sheetData>",
            TreeReason::NotVerbatim,
        ),
    ];
    for (body, reason) in cases {
        let edit: Edit = |w| {
            let _ = w.write("S", at(2, 2), &n(1.0), None);
        };
        let base = package(body);
        let (held, reasons, _) = saved(base.clone(), edit);
        let (tree, _, _) = saved(as_tree(&base), edit);
        assert_eq!(held, tree, "{body}");
        assert_eq!(reasons, [reason], "{body}");
    }
    // a sheet without rows is held, and written whole
    for body in ["<sheetData/>", "<sheetData></sheetData>"] {
        let edit: Edit = |w| {
            w.write("S", at(2, 2), &n(1.0), None).unwrap();
        };
        let (held, reasons, _) = saved(package(body), edit);
        let (tree, _, _) = saved(as_tree(&package(body)), edit);
        assert_eq!(held, tree, "{body}");
        assert!(reasons.is_empty());
    }
}
