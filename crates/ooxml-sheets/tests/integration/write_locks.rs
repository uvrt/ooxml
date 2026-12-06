//! Locked and unlocked cells of a protected sheet as the writer reads them (lane ph4-e2,
//! E5-1c): a position's format, its row's or its column's locks it unless it says
//! `locked="0"`, as Excel measured (excel/observations/protection-excel.json); and the
//! sheet's unlocked cells listed as xlsx-agent 0.1.43's `Locks.unlocked` lists them (its
//! words on the same made-up sheet, worked out with 0.1 on 2026-12-06).

use super::write_formats::book_of;
use ooxml_opc::{Limits, Package};
use ooxml_sheets::write::WorkbookWriter;
use ooxml_sheets::Cell;
use std::sync::Arc;

const STYLES: &str = r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><cellStyleXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" applyProtection="1"><protection locked="0"/></xf></cellStyleXfs><cellXfs count="6"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyProtection="1"><protection locked="0"/></xf><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"><protection locked="false"/></xf><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="1"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyProtection="1"><protection locked="1"/></xf><xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyProtection="1"><protection locked="0"/></xf></cellXfs>"#;

const SHEET: &str = r#"<cols><col min="5" max="5" width="10" style="1" customWidth="1"/><col min="8" max="9" width="10" style="2" customWidth="1"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><v>2</v></c><c r="C1" s="2"/><c r="D1" s="3"/><c r="F1"><f>B1*2</f><v>4</v></c><c r="G1" s="4"/></row><row r="2"><c r="E2"/><c r="F2" s="1"><f>A1+1</f><v>2</v></c></row><row r="3"><c r="B3" s="1"/><c r="C3" s="1"/></row><row r="4"><c r="B4" s="1"/><c r="C4" s="1"/><c r="D4" s="5"/></row><row r="5"><c r="B5" s="1"/><c r="J5" s="2"/></row><row r="10" s="1" customFormat="1"/><row r="11" s="1"/><row r="12" s="4" customFormat="1"><c r="B12" s="1"/></row></sheetData><sheetProtection sheet="1"/>"#;

fn writer() -> WorkbookWriter {
    let package = Package::open(Arc::from(book_of(STYLES, SHEET)), &Limits::default()).unwrap();
    WorkbookWriter::for_edit(package).unwrap()
}

#[test]
fn a_position_is_locked_unless_its_format_its_rows_or_its_columns_unlocks_it() {
    let mut w = writer();
    let locks = w.locks().unwrap();
    let locked = |w: &mut WorkbookWriter, address: &str| w.locked("S", Cell::parse(address).unwrap(), &locks).unwrap();
    for address in ["A1", "D1", "G1", "E2", "A11", "C12", "K40"] {
        assert!(locked(&mut w, address), "{address}");
    }
    for address in ["B1", "C1", "E1", "E9", "A10", "B12", "H7", "I1", "J5", "D4"] {
        assert!(!locked(&mut w, address), "{address}");
    }
}

#[test]
fn the_unlocked_cells_are_listed_as_0_1_lists_them() {
    let mut w = writer();
    let locks = w.locks().unwrap();
    let (shown, more) = w.unlocked("S", &locks, "S", 8).unwrap();
    assert_eq!(
        shown,
        ["S!E:E", "S!H:I", "S!10:10", "S!B1:C1", "S!F2", "S!B3:C3", "S!B4:D4", "S!B5"]
    );
    assert!(more);
    let (all, more) = w.unlocked("S", &locks, "S", 20).unwrap();
    assert_eq!(all.len(), 10, "{all:?}");
    assert!(!more);
    assert_eq!(&all[8..], ["S!J5", "S!B12"]);
}
