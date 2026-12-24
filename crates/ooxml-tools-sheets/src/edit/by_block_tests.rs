//! Planning by block against planning each cell by itself (phase 5, A3 PR2): the same calls on
//! the same made-up workbooks give the same replies, the same refusals and the same package,
//! byte for byte. The workbooks have row and column formats (a date's, an unlocked one), rows
//! the block meets and rows it does not, a row of a fixed height, a shared formula, a merged
//! area, a data validation, a protected sheet, write policies, a table to append to and a
//! declared table written by key.

// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{BookEdit, BookEditor, Edited, Head};
use crate::args::{XlsxSetCells, XlsxWriteTable};
use crate::call::{BookCall, Noted};
use crate::config::{declarations, policy, Declared};
use ooxml_base::NeverCancel;
use ooxml_opc::Package;
use ooxml_sheets::calculated::Versions;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::config::WritePolicy;
use ooxml_sheets::declare::declare_tables;
use ooxml_sheets::source::{Regions, SourceCache};
use ooxml_sheets::{NewBook, NewCell, NewValue, Workbook};
use ooxml_tools::{Limits, ToolArgs};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::sync::Arc;

/// The cell formats: 0 none, 1 a date's (14), 2 two decimals (4), 3 unlocked, 4 text (49).
const XFS: &str = concat!(
    r#"<cellXfs count="5"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
    r#"<xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>"#,
    r#"<xf numFmtId="4" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>"#,
    r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyProtection="1"><protection locked="0"/></xf>"#,
    r#"<xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs>"#,
);

/// Column B a date's format, D:E unlocked; row 3 formatted; cells in rows 3, 5, 9 and 10 (a
/// shared formula), row 6 of a fixed height.
const SHEET_DATA: &str = concat!(
    r#"<cols><col min="2" max="2" width="12" style="1" customWidth="1"/>"#,
    r#"<col min="4" max="5" width="9" style="3" customWidth="1"/></cols><sheetData>"#,
    r#"<row r="3" s="2" customFormat="1"><c r="A3"><v>1</v></c></row>"#,
    r#"<row r="5"><c r="C5"><v>7</v></c><c r="E5" s="4"><f>1+1</f><v>2</v></c></row>"#,
    r#"<row r="6" ht="30" customHeight="1"/>"#,
    r#"<row r="9"><c r="B9"><f t="shared" ref="B9:B10" si="0">A9+1</f><v>1</v></c></row>"#,
    r#"<row r="10"><c r="B10"><f t="shared" si="0"/><v>1</v></c></row></sheetData>"#,
);

/// What follows the cells: H2:I2 merged and D1:D60 a whole number from 1 to 10.
const AFTER: &str = concat!(
    r#"<mergeCells count="1"><mergeCell ref="H2:I2"/></mergeCells>"#,
    r#"<dataValidations count="1"><dataValidation type="whole" allowBlank="1" sqref="D1:D60">"#,
    r#"<formula1>1</formula1><formula2>10</formula2></dataValidation></dataValidations><pageMargins"#,
);

/// The made-up workbook, its sheet protected where `protected`.
fn sheet_book(protected: bool) -> Vec<u8> {
    let bytes = ooxml_sheets::write::blank::blank(None, None, "2026-01-05T09:00:00Z").unwrap();
    let mut package = Package::open(Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap();
    let protection = if protected {
        r#"</sheetData><sheetProtection sheet="1"/>"#
    } else {
        "</sheetData>"
    };
    let edits = [
        (
            "xl/styles.xml",
            r#"<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#,
            XFS.to_owned(),
        ),
        ("xl/worksheets/sheet1.xml", "<sheetData/>", SHEET_DATA.to_owned()),
        ("xl/worksheets/sheet1.xml", "</sheetData>", protection.to_owned()),
        ("xl/worksheets/sheet1.xml", "<pageMargins", AFTER.to_owned()),
    ];
    for (part, from, to) in edits {
        let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        assert!(text.contains(from), "{part} lacks {from}");
        package = package.with_bytes(part, Arc::from(text.replacen(from, &to, 1).into_bytes()));
    }
    package.save().unwrap()
}

/// `Stock`: Item and Qty, three rows (Kettle, Lamp, Mug).
fn stock_book() -> Vec<u8> {
    let text = |column, t: &str| NewCell {
        column,
        value: NewValue::Text(t.into()),
        style: 0,
    };
    let mut rows = vec![(1, vec![text(1, "Item"), text(2, "Qty")])];
    for (row, item) in [(2, "Kettle"), (3, "Lamp"), (4, "Mug")] {
        rows.push((
            row,
            vec![
                text(1, item),
                NewCell {
                    column: 2,
                    value: NewValue::Number(f64::from(row)),
                    style: 0,
                },
            ],
        ));
    }
    NewBook {
        sheet: "Stock".into(),
        rows,
        dimension: "A1:B4".into(),
        formats: Vec::new(),
    }
    .write()
    .unwrap()
}

/// The session's side of a call: the head's workbook, what it declares and the policies.
struct Doc {
    bytes: Vec<u8>,
    declared: Vec<Declared>,
    policies: Vec<WritePolicy>,
    limits: Limits,
}

/// An editor that works the edit out on the head it holds and keeps the package it leaves.
struct Direct<'a> {
    book: &'a Arc<Workbook>,
    regions: &'a Regions,
    settings: &'a ReadSettings,
    left: RefCell<Option<Package>>,
}

impl BookEditor for Direct<'_> {
    fn run(&self, edit: &dyn BookEdit) -> Result<Edited, ooxml_tools::ToolError> {
        let sources = SourceCache::default();
        let head = Head {
            versions: &Versions::default(),
            cancel: &NeverCancel,
            book: self.book,
            regions: self.regions,
            settings: self.settings,
            sources: &sources,
            package: self.book.package(),
            version: 0,
            office: ooxml_fonts::testing::repo_office(),
        };
        let prepared = edit.prepare(&head)?;
        let changed = prepared.package.is_some();
        *self.left.borrow_mut() = prepared.package;
        Ok(Edited {
            out: prepared.out,
            changed,
        })
    }
}

/// The reply of `tool` called with `arguments` on `doc`, and the workbook it leaves (its
/// bytes, saved), planned by block or each cell by itself.
fn called(doc: &Doc, tool: &str, arguments: &Value, by_block: bool) -> (Value, Option<Vec<u8>>) {
    let book = Arc::new(Workbook::open(Arc::from(doc.bytes.as_slice()), &ooxml_base::Limits::default()).unwrap());
    let settings = ReadSettings::default();
    let tables: Vec<_> = doc
        .declared
        .iter()
        .filter_map(|d| match d {
            Declared::Table(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    let regions = match tables.is_empty() {
        true => Regions::of(&book).unwrap(),
        false => {
            let (cache, versions) = (SourceCache::default(), Versions::default());
            let on = (&settings, &cache);
            let made = declare_tables(&book, &tables, &[], on, &versions, &ooxml_base::NeverCancel);
            made.unwrap().regions
        }
    };
    let editor = Direct {
        book: &book,
        regions: &regions,
        settings: &settings,
        left: RefCell::new(None),
    };
    let sources = SourceCache::default();
    let map: Map<String, Value> = arguments.as_object().cloned().unwrap();
    let call = BookCall {
        book: &book,
        regions: &regions,
        sources: &sources,
        versions: &ooxml_sheets::calculated::Versions::default(),
        cancel: &ooxml_base::NeverCancel,
        seen: &ooxml_sheets::calculated::Seen::default(),
        settings: &settings,
        limits: &doc.limits,
        noted: &Noted::default(),
        doc: "d1",
        version: 0,
        name: "book.xlsx",
        policies: &doc.policies,
        tool,
        arguments: &map,
        datasets: None,
        others: &[],
        editor: Some(&editor),
        opened: None,
        office: ooxml_fonts::testing::repo_office(),
    };
    let reply = match tool {
        "xlsx_write_table" => {
            let (args, _) = XlsxWriteTable::accept(arguments.clone(), None).unwrap();
            super::write_table::write_table(&args, &call, by_block).to_json()
        }
        _ => {
            let (args, _) = XlsxSetCells::accept(arguments.clone(), None).unwrap();
            super::set_cells::set_cells(&args, &call, by_block).to_json()
        }
    };
    let left = editor.left.borrow_mut().take().map(|p| p.save().unwrap());
    (Value::Object(reply), left)
}

/// Each call on `doc` planned both ways, the same reply and workbook asserted; the workbook
/// each leaves is the next one's.
fn same_both_ways(mut doc: Doc, calls: &[(&str, Value)]) {
    for (n, (tool, arguments)) in calls.iter().enumerate() {
        let (block, left) = called(&doc, tool, arguments, true);
        let (each, each_left) = called(&doc, tool, arguments, false);
        assert_eq!(block, each, "call {n} ({tool}): the replies differ");
        assert!(left == each_left, "call {n} ({tool}): the workbooks differ");
        if let Some(bytes) = left {
            doc.bytes = bytes;
        }
    }
}

/// A made-up row of the block: an item, a date, a quantity (now and then outside the
/// validation's 1 to 10), a note (lines, an escape-like text, Markdown), a flag; a short
/// row and blanks now and then.
fn row(n: u64) -> Value {
    let note = match n % 5 {
        0 => json!({"markdown": format!("**Note** {n}\nsecond line")}),
        1 => json!({"text": format!("two\nlines {n}")}),
        2 => json!({"text": "_x0041_ kept"}),
        3 => json!({}),
        _ => json!({"formula": format!("=D{}*2", n + 3)}),
    };
    let mut cells = vec![
        json!({"text": format!("Item {n}")}),
        json!({"date": format!("2026-01-{:02}", n % 28 + 1)}),
        json!({"number": if n.is_multiple_of(4) { 50 } else { n % 10 + 1 }}),
        note,
        json!({"date": format!("2026-02-{:02}T10:30", n % 28 + 1)}),
        json!({"bool": n.is_multiple_of(2)}),
    ];
    if n % 7 == 3 {
        cells.truncate(4);
    }
    if n % 6 == 5 {
        cells[2] = json!({"blank": true});
    }
    Value::Array(cells)
}

fn sheet_doc(protected: bool, policies: Vec<WritePolicy>) -> Doc {
    Doc {
        bytes: sheet_book(protected),
        declared: Vec::new(),
        policies,
        limits: Limits {
            list_items: 3,
            ..Limits::DEFAULT
        },
    }
}

#[test]
fn a_block_over_formatted_rows_and_columns_is_planned_alike_both_ways() {
    let rows: Vec<Value> = (0..40).map(row).collect();
    let headers = json!(["Item", "When", "Qty", "Note", "At", "Flag"]);
    same_both_ways(
        sheet_doc(false, Vec::new()),
        &[
            // over cells, a formula and a shared formula's master: refused, then written over
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Sheet1!B2", "headers": headers, "rows": rows}),
            ),
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Sheet1!B2", "headers": headers, "rows": rows, "overwrite": true}),
            ),
            // a merged area met, then a block past the others
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Sheet1!G2", "rows": [[{"number": 1}, {"number": 2}, {"number": 3}]]}),
            ),
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Sheet1!H1", "rows": [[{"number": 1}, {"number": 2}, {"number": 3}]]}),
            ),
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Sheet1!B50", "rows": (40..55).map(row).collect::<Vec<_>>()}),
            ),
            // a table made, then rows appended to it
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Sheet1!K1", "headers": ["Item", "Qty"], "table": true, "name": "Orders",
                       "rows": [[{"text": "Pan"}, {"number": 2}], [{"text": "Pot"}, {"number": 3}]]}),
            ),
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "t:Orders", "rows": [[{"text": "Cup"}, {"number": 1}], [{}, {"number": 4}], [{"text": "Jug"}]]}),
            ),
            // cells by address: a date's given format, an expectation, a cell named twice
            (
                "xlsx_set_cells",
                json!({"doc": "d1", "cells": [
                    {"address": "Sheet1!C70", "date": "2026-03-04", "format": "yyyy-mm-dd"},
                    {"address": "Sheet1!D70", "number": 4, "expect": "empty"},
                    {"address": "Sheet1!E70", "text": "three\nlines\nhere"},
                    {"address": "Sheet1!B70", "date": "2026-03-05"}]}),
            ),
            (
                "xlsx_set_cells",
                json!({"doc": "d1", "cells": [
                    {"address": "Sheet1!C71", "number": 1}, {"address": "Sheet1!C71", "number": 2},
                    {"address": "Sheet1!D70", "number": 5, "expect": "empty"}]}),
            ),
        ],
    );
}

#[test]
fn a_protected_sheet_and_write_policies_are_planned_alike_both_ways() {
    let rows: Vec<Value> = (0..12).map(row).collect();
    let unlocked = |n: u64| json!([{"number": n}, {"text": format!("u{n}")}]);
    same_both_ways(
        sheet_doc(true, Vec::new()),
        &[
            // locked B:C refused, the unlocked D:E written
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Sheet1!B20", "rows": rows}),
            ),
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Sheet1!D20", "rows": (0..9).map(unlocked).collect::<Vec<_>>()}),
            ),
        ],
    );
    let narrowed = vec![
        policy(&json!({"cells": ["Sheet1!B20:D40"], "formulas": false})).unwrap(),
        policy(&json!({"cells": ["Sheet1!A:D"]})).unwrap(),
    ];
    same_both_ways(
        sheet_doc(false, narrowed),
        &[
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Sheet1!B20", "rows": rows}),
            ),
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Sheet1!B20", "rows": (0..12).map(|n| json!([{"text": format!("i{n}")}, {"date": "2026-01-02"}, {"number": n}])).collect::<Vec<_>>()}),
            ),
        ],
    );
}

#[test]
fn a_declared_table_written_by_key_and_by_block_is_planned_alike_both_ways() {
    let declared =
        declarations(&json!({"name": "stock", "sheets": "Stock", "header_row": 1, "key": "Item", "capacity": 10}))
            .unwrap();
    let doc = Doc {
        bytes: stock_book(),
        declared,
        policies: Vec::new(),
        limits: Limits::DEFAULT,
    };
    same_both_ways(
        doc,
        &[
            (
                "xlsx_set_cells",
                json!({"doc": "d1", "cells": [
                    {"address": "t:stock/Lamp/Qty", "number": 9},
                    {"address": "t:stock/Pan/Qty", "number": 1, "row": 5}]}),
            ),
            // a free capacity row met by a block, then a block beside the table
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Stock!A8", "rows": [[{"text": "Cup"}, {"number": 1}]]}),
            ),
            (
                "xlsx_write_table",
                json!({"doc": "d1", "at": "Stock!D1", "headers": ["Note"], "rows": (0..6).map(|n| json!([{"text": format!("n{n}")}])).collect::<Vec<_>>()}),
            ),
        ],
    );
}
