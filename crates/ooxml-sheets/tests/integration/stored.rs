//! A sheet's cells as stored, for the cell compare (`cells::stored_cells`): a data table's
//! formula with its attributes and its block's other cells, a shared group's members, texts in
//! every form; and a workbook holding a data table read through the store and written round
//! trip, its data table's `f` kept byte for byte.

use ooxml_opc::{Limits, Package};
use ooxml_sheets::cells::{read_cells, stored_sheet, ReadSettings, Stored, StoredValue};
use ooxml_sheets::write::{CellWrite, WorkbookWriter};
use ooxml_sheets::{Cell, Workbook};
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
const T: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DATA_TABLE: &str = r#"<f t="dataTable" ref="B2:B3" dt2D="0" dtr="1" r1="A1"/>"#;

fn with_data_table() -> Vec<u8> {
    let sheet = format!(
        r#"<worksheet {NS}><sheetData><row r="1"><c r="A1"><v>2</v></c><c r="B1" t="inlineStr"><is><t>x_x000D_y</t></is></c></row><row r="2"><c r="A2" t="str"><f>"a"&amp;"b"</f><v>ab</v></c><c r="B2">{DATA_TABLE}<v>4</v></c><c r="C2"><f t="shared" ref="C2:C3" si="0">A1*2</f><v>4</v></c></row><row r="3"><c r="B3"><v>6</v></c><c r="C3"><f t="shared" si="0"/><v>0</v></c><c r="D3" t="e"><v> #N/A </v></c></row></sheetData></worksheet>"#
    );
    let parts = [
        (
            "_rels/.rels",
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(r#"<workbook {NS}><sheets><sheet name="One" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#
            ),
        ),
        ("xl/worksheets/sheet1.xml", sheet),
    ];
    let mut w = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name: name.to_owned(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 0x21,
            external_attr: 0,
            create_system: 0,
        };
        w.add(&entry, data.as_bytes()).unwrap();
    }
    w.finish(b"").unwrap()
}

#[test]
fn cells_are_read_as_stored() {
    let book = Workbook::open(Arc::from(with_data_table()), &Limits::default()).unwrap();
    let cells = stored_sheet(&book, &book.sheets()[0]).unwrap().cells;
    let opt = |s: &str| Some(s.to_owned());
    assert_eq!(
        cells[&(2, 2)].formula,
        Some(Stored::DataTable {
            reference: "B2:B3".into(),
            attributes: vec![opt("A1"), None, opt("0"), opt("1"), None, None],
            text: String::new(),
        })
    );
    assert_eq!(cells[&(3, 2)].formula, Some(Stored::Block("B2:B3".into())));
    assert_eq!(
        cells[&(3, 3)].formula,
        Some(Stored::Member {
            text: "A1*2".into(),
            rows: 1,
            columns: 0
        })
    );
    assert_eq!(cells[&(1, 2)].value, Some(StoredValue::Text("x\ry".into())));
    assert_eq!(cells[&(2, 1)].value, Some(StoredValue::Text("ab".into())));
    assert_eq!(cells[&(3, 4)].value, Some(StoredValue::Error("#N/A".into())));
}

#[test]
fn a_workbook_with_a_data_table_round_trips() {
    let before = with_data_table();
    let book = Workbook::open(Arc::from(before.clone()), &Limits::default()).unwrap();
    let mut formulas = Vec::new();
    read_cells(&book, &book.sheets()[0], &ReadSettings::default(), &mut |cell| {
        formulas.push(cell.formula.is_some());
        true
    })
    .unwrap();
    assert_eq!(formulas.iter().filter(|f| **f).count(), 4);
    let unwritten = WorkbookWriter::open(Arc::from(before.clone()), &Limits::default()).unwrap();
    assert_eq!(unwritten.finish().unwrap(), None);
    let mut writer = WorkbookWriter::open(Arc::from(before), &Limits::default()).unwrap();
    writer
        .write("One", Cell::parse("E5").unwrap(), &CellWrite::Number(1.0), None)
        .unwrap();
    let after = writer.finish().unwrap().unwrap();
    let package = Package::open(Arc::from(after), &Limits::default()).unwrap();
    let sheet = String::from_utf8(package.read("xl/worksheets/sheet1.xml").unwrap().unwrap().to_vec()).unwrap();
    assert!(sheet.contains(DATA_TABLE), "{sheet}");
}
