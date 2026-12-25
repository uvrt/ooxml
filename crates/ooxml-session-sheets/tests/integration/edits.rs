//! Workbook edits through a session end to end: `xlsx_set_cells` served, undone and redone,
//! and undone by sheet (`undo`'s `scope`, the workbook's SheetScopes).

use crate::common::{call, opened, session};
use ooxml_session::DocKind;
use serde_json::{json, Value};
use std::sync::Arc;

/// Three sheets: Stock (sheet1), Lists (sheet2, hidden) and Totals (sheet3).
const BOOK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/155bae52529c383e3182a1a898c210ce41dc51474bfa5569ae81b2a9841f3841.xlsx"
);

fn write(s: &ooxml_session::Session, doc: &str, address: &str, number: i64) {
    let done = call(
        s,
        "xlsx_set_cells",
        json!({"doc": doc, "cells": [{"address": address, "number": number}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
}

fn shown(s: &ooxml_session::Session, doc: &str, address: &str) -> Value {
    let read = call(s, "xlsx_read", json!({"doc": doc, "target": address}));
    assert_eq!(read["ok"], json!(true), "{read}");
    read["data"].clone()
}

#[test]
fn set_cells_edits_are_undone_and_redone_in_order() {
    let s = session();
    let d = s.open(Arc::from(BOOK), DocKind::Xlsx, "book.xlsx").unwrap().to_string();
    let empty = shown(&s, &d, "Stock!K2");
    write(&s, &d, "Stock!K2", 2);
    write(&s, &d, "Totals!K2", 3);
    let (stock, totals) = (shown(&s, &d, "Stock!K2"), shown(&s, &d, "Totals!K2"));
    let undone = call(&s, "undo", json!({"doc": d}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_ne!(shown(&s, &d, "Totals!K2"), totals);
    assert_eq!(shown(&s, &d, "Stock!K2"), stock);
    let undone = call(&s, "undo", json!({"doc": d}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_eq!(shown(&s, &d, "Stock!K2"), empty);
    let redone = call(&s, "undo", json!({"doc": d, "redo": true, "steps": 2}));
    assert_eq!(redone["ok"], json!(true), "{redone}");
    assert_eq!((shown(&s, &d, "Stock!K2"), shown(&s, &d, "Totals!K2")), (stock, totals));
}

/// A redo with no caller of a change to a sheet a scoped redo changed since: `entangled`,
/// naming the sheet's part and what to do next; nothing changed. (A plain undo of a workbook
/// is never refused so: no other editor's version comes into one.)
#[test]
fn a_refused_redo_with_no_caller_says_entangled_and_what_changed() {
    let s = session();
    let d = s.open(Arc::from(BOOK), DocKind::Xlsx, "book.xlsx").unwrap().to_string();
    // (the first write changes the parts every sheet shares)
    write(&s, &d, "Totals!K2", 1);
    write(&s, &d, "Stock!K2", 2);
    let undo = |scope: Option<&str>, redo: bool| call(&s, "undo", json!({"doc": d, "scope": scope, "redo": redo}));
    let ok = |reply: Value| assert_eq!(reply["ok"], json!(true), "{reply}");
    ok(undo(Some("Stock"), false));
    write(&s, &d, "Stock!K2", 3);
    ok(undo(None, false));
    ok(undo(Some("Stock"), true));
    let two = shown(&s, &d, "Stock!K2");
    let refused = undo(None, true);
    assert_eq!(refused["error"]["code"], json!("entangled"), "{refused}");
    assert_eq!(
        refused["error"]["message"],
        json!(
            "this session's undone change to d1 (version 3) cannot come back: xl/worksheets/sheet1.xml changed since \
             the undo. Make the change again instead"
        )
    );
    assert_eq!(shown(&s, &d, "Stock!K2"), two, "nothing changed");
    assert_eq!(undo(None, true), refused, "the same answer again");
    write(&s, &d, "Stock!K2", 4);
}

#[test]
fn a_sheets_changes_are_undone_from_under_a_later_change_to_another_sheet() {
    let s = session();
    let d = s.open(Arc::from(BOOK), DocKind::Xlsx, "book.xlsx").unwrap().to_string();
    let empty = shown(&s, &d, "Stock!K3");
    // the first write invalidates the calculation (the workbook part, the chain): shared
    write(&s, &d, "Stock!K2", 2);
    let two = shown(&s, &d, "Stock!K2");
    write(&s, &d, "Stock!K3", 3);
    write(&s, &d, "Totals!K2", 4);
    let totals = shown(&s, &d, "Totals!K2");
    let undone = call(&s, "undo", json!({"doc": d, "scope": "Stock"}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_eq!(shown(&s, &d, "Stock!K3"), empty);
    assert_eq!(
        (shown(&s, &d, "Stock!K2"), shown(&s, &d, "Totals!K2")),
        (two, totals.clone())
    );
    // Stock's next latest change also changed the parts every sheet shares: entangled
    let again = call(&s, "undo", json!({"doc": d, "scope": "Stock"}));
    assert_eq!(again["error"]["code"], json!("entangled"), "{again}");
    assert_eq!(shown(&s, &d, "Totals!K2"), totals);
    let unknown = call(&s, "undo", json!({"doc": d, "scope": "Nope"}));
    assert_eq!(unknown["ok"], json!(false), "{unknown}");
}

#[test]
fn undo_takes_a_sheet_scope_described_for_workbooks() {
    let s = session();
    let spec = s.registry().undo_spec();
    let scope = spec.arguments.property("scope").unwrap();
    assert_eq!(scope.intent.kinds, vec!["xlsx".to_owned()]);
    assert_eq!(
        scope.schema.description.as_deref(),
        Some("A sheet's (Sales) changes only. Default: the latest, anywhere.")
    );
}

/// A sheet Stock whose Excel table's header row is row 1.
const TABLE_BOOK: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/026bcf8aac56258c170a1153b46297f22da9d8ecf02421e211d27bee5890b701.xlsx");

#[test]
fn a_tables_header_is_refused_with_the_read_of_it_as_way_out_and_nothing_changes() {
    // 0.1's guard (cells.py _guards): a header's text is its column's name, which no
    // set_cells write renames; a tool that renames a table column is a Phase 5+ candidate
    let s = session();
    let id = s.open(Arc::from(TABLE_BOOK), DocKind::Xlsx, "table.xlsx").unwrap();
    let d = id.to_string();
    let before = shown(&s, &d, "Stock!A1");
    let done = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "Stock!A1", "text": "Renamed"}]}),
    );
    assert_eq!(done["ok"], json!(false), "{done}");
    assert_eq!(done["error"]["details"]["code"], json!("table_header"), "{done}");
    assert_eq!(done["error"]["try_call"]["tool"], json!("xlsx_read"), "{done}");
    assert_eq!(
        done["error"]["try_call"]["arguments"]["target"],
        json!("Stock!A1"),
        "{done}"
    );
    assert_eq!(shown(&s, &d, "Stock!A1"), before);
    assert_eq!(s.snapshot(&id).unwrap().number(), 0);
}

/// Stock (an Excel table, C5 a formula), Notes (protected, no cell unlocked) and Returns.
const PROTECTED_BOOK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/af8d00178e71aa7ca550852fb14aeb923fc1217c5440b44fd2c650fa0b6cc2a8.xlsx"
);

fn refused_code(done: &Value) -> &str {
    assert_eq!(done["ok"], json!(false), "{done}");
    done["error"]["details"]["code"].as_str().unwrap_or_default()
}

#[test]
fn a_protected_sheets_locked_cells_are_refused_with_its_unlocked_cells_and_the_way_out() {
    // measured: Excel leaves a locked cell of a protected sheet as it is (protection-excel.json)
    let s = session();
    let id = s.open(Arc::from(PROTECTED_BOOK), DocKind::Xlsx, "book.xlsx").unwrap();
    let d = id.to_string();
    let done = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "Returns!B3", "number": 1}, {"address": "Notes!C3", "number": 1}]}),
    );
    assert_eq!(refused_code(&done), "protected");
    let message = done["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("(sheet Notes's sheetProtection): only unlocked cells are written; it has no unlocked cells"),
        "{message}"
    );
    assert!(message.ends_with("(Notes!C3)"), "{message}");
    assert_eq!(
        done["error"]["try_call"]["arguments"]["target"],
        json!("Notes!C3"),
        "{done}"
    );
    assert_eq!(s.snapshot(&id).unwrap().number(), 0);
}

#[test]
fn the_hosts_write_policy_refuses_cells_and_formulas_outside_it() {
    use ooxml_tools_sheets::config::{policy, SessionConfig};
    let s = session();
    let config = SessionConfig {
        tables: None,
        policies: vec![
            policy(&json!({"cells": ["Stock!C2:C5", "Returns!"], "formulas": false})).unwrap(),
            policy(&json!({"cells": ["Stock!C:C"], "replace_formulas": false})).unwrap(),
        ],
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(config));
    let id = s.open(Arc::from(PROTECTED_BOOK), DocKind::Xlsx, "book.xlsx").unwrap();
    let d = id.to_string();
    let set = |cell: Value| call(&s, "xlsx_set_cells", json!({"doc": d, "cells": [cell]}));
    // narrowed: Returns is in the first policy only
    assert_eq!(
        refused_code(&set(json!({"address": "Returns!B3", "number": 1}))),
        "not_writable"
    );
    assert_eq!(
        refused_code(&set(json!({"address": "Stock!B3", "text": "x"}))),
        "not_writable"
    );
    assert_eq!(
        refused_code(&set(json!({"address": "Stock!C3", "formula": "=1+1"}))),
        "formulas_not_allowed"
    );
    let over = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "replace_formulas": true, "cells": [{"address": "Stock!C5", "number": 1}]}),
    );
    assert_eq!(refused_code(&over), "formulas_not_allowed");
    assert!(
        over["error"]["message"]
            .as_str()
            .unwrap()
            .contains("the policy writes over none"),
        "{over}"
    );
    assert_eq!(s.snapshot(&id).unwrap().number(), 0);
    write(&s, &d, "Stock!C3", 7);
    assert_eq!(s.snapshot(&id).unwrap().number(), 1);
}

/// Stock: Item and Qty, three rows (Kettle, Lamp, Mug), declared `stock` with room for ten
/// data rows (rows 2 to 11).
fn stock_session() -> (ooxml_session::Session, String) {
    use ooxml_sheets::{NewBook, NewCell, NewValue};
    use ooxml_tools_sheets::config::{declarations, SessionConfig};
    let text = |column, t: &str| NewCell {
        column,
        value: NewValue::Text(t.into()),
        style: 0,
    };
    let number = |column, n| NewCell {
        column,
        value: NewValue::Number(n),
        style: 0,
    };
    let mut rows = vec![(1, vec![text(1, "Item"), text(2, "Qty")])];
    for (row, item) in [(2, "Kettle"), (3, "Lamp"), (4, "Mug")] {
        rows.push((row, vec![text(1, item), number(2, f64::from(row))]));
    }
    let bytes = NewBook {
        sheet: "Stock".into(),
        rows,
        dimension: "A1:B4".into(),
        formats: Vec::new(),
    }
    .write()
    .unwrap();
    let s = session();
    let config = SessionConfig {
        tables: Some(
            declarations(&json!({"name": "stock", "sheets": "Stock", "header_row": 1, "key": "Item", "capacity": 10}))
                .unwrap(),
        ),
        policies: Vec::new(),
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(config));
    let d = s
        .open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "stock.xlsx")
        .unwrap()
        .to_string();
    (s, d)
}

#[test]
fn values_by_key_find_their_row_and_new_keys_start_the_rows_the_call_names() {
    let (s, d) = stock_session();
    let set = |cells: Value| call(&s, "xlsx_set_cells", json!({"doc": d, "cells": cells}));
    let done = set(json!([{"address": "t:stock/Lamp/Qty", "number": 9}]));
    assert_eq!(
        done["data"]["cells"],
        json!([{"a": "Stock!B3", "old": "number"}]),
        "{done}"
    );
    // a key no row has starts the row the item names, its key cell first
    let done = set(json!([{"address": "t:stock/Pan/Qty", "number": 5, "row": 5}]));
    assert_eq!(done["data"]["new_rows"], json!(["Stock!A5"]), "{done}");
    assert_eq!(done["data"]["written"], json!(2), "{done}");
    let pan = shown(&s, &d, "Stock!A5");
    assert!(pan.to_string().contains("Pan"), "{pan}");
    // the next version holds the row: the key is found, the capacity's next free row is 6
    let done = set(json!([{"address": "t:stock/Pan/Qty", "number": 6}]));
    assert_eq!(
        done["data"]["cells"],
        json!([{"a": "Stock!B5", "old": "number"}]),
        "{done}"
    );
    let gap = set(json!([{"address": "t:stock/Cup/Qty", "number": 1, "row": 7}]));
    assert_eq!(refused_code(&gap), "capacity_gap");
    assert!(
        gap["error"]["message"]
            .as_str()
            .unwrap()
            .contains("the next free row of t:stock is 6"),
        "{gap}"
    );
    assert_eq!(gap["error"]["details"]["addresses"], json!(["allocate[0]"]), "{gap}");
    assert_eq!(
        refused_code(&set(json!([{"address": "t:stock/Cup/Qty", "number": 1, "row": 5}]))),
        "data_row"
    );
    assert_eq!(
        refused_code(&set(json!([{"address": "t:stock/Cup/Qty", "number": 1, "row": 30}]))),
        "not_capacity"
    );
    assert_eq!(
        refused_code(&set(json!([{"address": "t:stock/Mug/Qty", "number": 1, "row": 6}]))),
        "existing_key"
    );
    // a key is cell content: the refusal names the item by its place, and reads the table
    let missing = set(json!([{"address": "Stock!B2", "number": 1}, {"address": "t:stock/Cup/Qty", "number": 1}]));
    assert_eq!(refused_code(&missing), "missing_key");
    assert_eq!(
        missing["error"]["details"]["addresses"],
        json!(["cells[1]"]),
        "{missing}"
    );
    assert_eq!(
        missing["error"]["try_call"]["arguments"]["target"],
        json!("t:stock"),
        "{missing}"
    );
    assert_eq!(
        refused_code(&set(json!([{"address": "t:stock/#2/Qty", "number": 1}]))),
        "positional"
    );
    assert_eq!(
        refused_code(&set(json!([{"address": "Stock!A7", "text": "x"}]))),
        "capacity_row"
    );
    let row = set(json!([{"address": "Stock!B2", "number": 1, "row": 5}]));
    assert_eq!(row["error"]["field"], json!("cells[0].row"), "{row}");
    // undone, the new row leaves the table: its key is missing again
    for _ in 0..2 {
        assert_eq!(call(&s, "undo", json!({"doc": d}))["ok"], json!(true));
    }
    assert_eq!(
        refused_code(&set(json!([{"address": "t:stock/Pan/Qty", "number": 1}]))),
        "missing_key"
    );
}

#[test]
fn a_save_reads_back_the_cells_the_session_changed_and_refuses_what_its_kind_cannot_carry() {
    let s = session();
    let d = s.open(Arc::from(BOOK), DocKind::Xlsx, "book.xlsx").unwrap().to_string();
    let save = |name: &str, format: &str| call(&s, "save_document", json!({"doc": d, "name": name, "format": format}));
    // nothing changed: nothing to read back
    let saved = save("book.xlsx", "xlsx");
    assert_eq!(saved["data"]["saved"]["verified"], json!(0), "{saved}");
    write(&s, &d, "Stock!K2", 2);
    write(&s, &d, "Totals!K2", 3);
    let saved = save("book.xlsx", "xlsx");
    assert_eq!(saved["data"]["saved"]["verified"], json!(2), "{saved}");
    assert_eq!(saved["data"]["saved"]["calculation"], json!("invalidated"), "{saved}");
    assert!(
        saved["summary"]
            .as_str()
            .unwrap()
            .starts_with("Saved book.xlsx (xlsx, "),
        "{saved}"
    );
    // an undone write changed nothing: the net change is read back
    assert_eq!(call(&s, "undo", json!({"doc": d}))["ok"], json!(true));
    assert_eq!(save("book.xltx", "xltx")["data"]["saved"]["verified"], json!(1));
    let named = save("book.xlsm", "xlsx");
    assert_eq!(named["error"]["field"], json!("name"), "{named}");
    assert_eq!(
        named["error"]["try_call"]["arguments"]["name"],
        json!("book.xlsx"),
        "{named}"
    );
    let deck = save("book.pptx", "pptx");
    assert_eq!(deck["error"]["field"], json!("format"), "{deck}");
}

#[test]
fn a_workbook_with_a_vba_project_is_saved_only_as_one_that_carries_it() {
    use ooxml_base::Limits;
    use ooxml_opc::write::with_retyped;
    use ooxml_opc::Package;
    let package = Package::open(Arc::from(BOOK), &Limits::default()).unwrap();
    let package = package.with_bytes("xl/vbaProject.bin", Arc::from(&b"vba"[..]));
    let package = with_retyped(&package, "xl/vbaProject.bin", "application/vnd.ms-office.vbaProject").unwrap();
    let bytes = package.save().unwrap();
    let s = session();
    let d = s
        .open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "book.xlsx")
        .unwrap()
        .to_string();
    let refused = call(
        &s,
        "save_document",
        json!({"doc": d, "name": "book.xlsx", "format": "xlsx"}),
    );
    assert_eq!(refused_code(&refused), "vba_project");
    assert_eq!(
        refused["error"]["try_call"]["arguments"]["format"],
        json!("xlsm"),
        "{refused}"
    );
    let saved = call(
        &s,
        "save_document",
        json!({"doc": d, "name": "book.xlsm", "format": "xlsm"}),
    );
    assert_eq!(saved["ok"], json!(true), "{saved}");
}

#[test]
fn a_workbook_that_relates_no_shared_strings_is_written_and_saved() {
    use ooxml_base::Limits;
    use ooxml_opc::Package;
    // its t="s" cells name no table: the part is there, the relationship to it gone (E5-2c)
    let package = Package::open(Arc::from(BOOK), &Limits::default()).unwrap();
    let rels = String::from_utf8(package.read("xl/_rels/workbook.xml.rels").unwrap().unwrap().to_vec()).unwrap();
    let strings = r#"<Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>"#;
    assert!(rels.contains(strings));
    let package = package.with_bytes(
        "xl/_rels/workbook.xml.rels",
        Arc::from(rels.replace(strings, "").into_bytes()),
    );
    let s = session();
    let d = s
        .open(
            Arc::from(package.save().unwrap().as_slice()),
            DocKind::Xlsx,
            "book.xlsx",
        )
        .unwrap()
        .to_string();
    let done = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [
            {"address": "Stock!K2", "text": "new"},
            {"address": "Stock!A2", "text": "over a cell naming no item"},
            {"address": "Stock!K3", "number": 3},
        ]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    let saved = call(
        &s,
        "save_document",
        json!({"doc": d, "name": "book.xlsx", "format": "xlsx"}),
    );
    assert_eq!(saved["ok"], json!(true), "{saved}");
    assert_eq!(saved["data"]["saved"]["verified"], json!(3), "{saved}");
}

#[test]
fn a_format_code_excel_does_not_open_and_a_protected_sheet_are_refused_together() {
    // measured: Excel for Mac 16.106 shows an alert for a workbook holding `[Red`
    // (format-excel.json, decision xlsx-numfmt-checked-2026-12-09); Notes is protected
    let s = session();
    let id = s.open(Arc::from(PROTECTED_BOOK), DocKind::Xlsx, "book.xlsx").unwrap();
    let d = id.to_string();
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Notes!A1:B2"], "number_format": "[Red"}),
    );
    assert_eq!(refused_code(&done), "bad_format", "{done}");
    let message = done["error"]["message"].as_str().unwrap();
    assert!(message.contains("a bracket is not closed"), "{message}");
    assert!(
        message.contains("Notes!A1:B2: unprotect the sheet first (xlsx_manage_sheets action unprotect)"),
        "{message}"
    );
    assert_eq!(s.snapshot(&id).unwrap().number(), 0);
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Stock!A1:B2"], "bold": true}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["changed"], json!(4), "{done}");
}

fn sheet_xml(s: &ooxml_session::Session, id: &ooxml_session::DocId, part: &str) -> String {
    let bytes = s.snapshot(id).unwrap().package().read(part).unwrap().unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn widths_heights_panes_and_gridlines_are_written_as_excel_writes_them_and_undone() {
    // panes as Excel for Mac 16.106 writes them (layout-excel.json); C5 is a formula with no
    // cached value: listed (decision xlsx-fit-no-cache-listed-2026-12-09)
    let s = session();
    let id = s.open(Arc::from(PROTECTED_BOOK), DocKind::Xlsx, "book.xlsx").unwrap();
    let d = id.to_string();
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Stock!A1:C5"], "fit": true, "height": 20, "freeze": "B2", "gridlines": false}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["skipped"], json!({"no_cache": ["Stock!C5"]}), "{done}");
    assert_eq!(done["data"]["heights"]["Stock!5"], json!(20.0), "{done}");
    let xml = sheet_xml(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(
            r#"<sheetViews><sheetView showGridLines="0" workbookViewId="0"><pane xSplit="1" ySplit="1" topLeftCell="B2" activePane="bottomRight" state="frozen"/><selection pane="topRight" activeCell="B1" sqref="B1"/><selection pane="bottomLeft" activeCell="A2" sqref="A2"/><selection pane="bottomRight" activeCell="B2" sqref="B2"/></sheetView></sheetViews>"#
        ),
        "{xml}"
    );
    assert!(xml.contains(r#"bestFit="1" customWidth="1"/>"#), "{xml}");
    assert!(xml.contains(r#"<row r="5" ht="20" customHeight="1">"#), "{xml}");
    let again = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Stock!A1"], "freeze": "none"}),
    );
    assert_eq!(again["ok"], json!(true), "{again}");
    let xml = sheet_xml(&s, &id, "xl/worksheets/sheet1.xml");
    // decision xlsx-unfreeze-keeps-active-cell-2026-12-09: Excel keeps the active pane's cell
    assert!(
        xml.contains(
            r#"<sheetView showGridLines="0" workbookViewId="0"><selection activeCell="B2" sqref="B2"/></sheetView>"#
        ),
        "{xml}"
    );
    for _ in 0..2 {
        let undone = call(&s, "undo", json!({"doc": d}));
        assert_eq!(undone["ok"], json!(true), "{undone}");
    }
    assert!(!sheet_xml(&s, &id, "xl/worksheets/sheet1.xml").contains("sheetView"));
}

#[test]
fn a_width_on_a_sheet_and_freeze_without_one_are_refused_with_the_way_out() {
    let s = session();
    let id = s.open(Arc::from(PROTECTED_BOOK), DocKind::Xlsx, "book.xlsx").unwrap();
    let d = id.to_string();
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Stock!A1"], "width": 300}),
    );
    assert_eq!(refused_code(&done), "bad_format", "{done}");
    assert_eq!(done["error"]["try_call"]["fill"], json!(["width"]), "{done}");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Stock!2:3"], "fit": true}),
    );
    assert_eq!(refused_code(&done), "bad_target", "{done}");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Nowhere!A1"], "freeze": "A2"}),
    );
    assert_eq!(done["ok"], json!(false), "{done}");
    assert_eq!(done["error"]["code"], json!("invalid_arguments"), "{done}");
    assert_eq!(s.snapshot(&id).unwrap().number(), 0);
}

/// Excel fills a data table's cells as one, and refuses a write into one of them.
#[test]
fn no_cell_of_a_data_table_is_written_by_itself() {
    let rows = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="B2"><f t="dataTable" ref="B2:C3" dt2D="1" dtr="1" r1="A1" r2="A2"/><v>7</v></c><c r="C2"><v>8</v></c></row></sheetData>"#;
    let s = session();
    let d = opened(&s, &[("S", rows.to_owned())], r#"<calcPr calcId="191029"/>"#);
    let write = |at: &str| {
        let cells = json!([{"address": at, "number": 5}]);
        call(
            &s,
            "xlsx_set_cells",
            json!({"doc": d, "cells": cells, "replace_formulas": true}),
        )
    };
    for at in ["S!B2", "S!C2", "S!C3"] {
        assert_eq!(write(at)["error"]["details"]["code"], json!("array_formula"), "{at}");
    }
    // the next edit keeps the block's cells
    for (at, ok) in [("S!A1", true), ("S!C2", false), ("S!D3", true), ("S!B3", false)] {
        assert_eq!(write(at)["ok"], json!(ok), "{at}");
    }
}
