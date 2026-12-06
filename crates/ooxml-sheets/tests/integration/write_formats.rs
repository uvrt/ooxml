//! Cell formats and rich text as the writer gives them (lane ph4-e2, E5-1b), against what
//! ooxml-edit 0.1 writes on the same made-up parts (worked out with `ooxml_edit.sheets`,
//! 2026-12-06): a built-in number format and a code given, an identical format reused,
//! wrapping added, and runs written with the cell's whole font, the font's own `b val="0"`
//! no mark; and a cell that is there keeping its own format where a new one takes its row's.

use super::write::part;
use ooxml_opc::{Limits, Package};
use ooxml_sheets::write::{CellWrite, NumberFormatRef, RichRun, WorkbookWriter};
use ooxml_sheets::Cell;
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;
const T: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn book() -> Vec<u8> {
    book_of(
        r#"<fonts count="1"><font><b val="0"/><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font></fonts><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="4" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/></cellXfs>"#,
        r#"<sheetData><row r="1" s="1" customFormat="1"><c r="A1" t="s"><v>0</v></c></row></sheetData>"#,
    )
}

/// A one-sheet workbook (sheet `S`) whose style sheet holds `styles` and whose worksheet
/// holds `sheet`.
pub(crate) fn book_of(styles: &str, sheet: &str) -> Vec<u8> {
    let parts = [
        (
            "_rels/.rels".to_owned(),
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml".to_owned(),
            format!(r#"<workbook {NS}><sheets><sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels".to_owned(),
            format!(
                r#"<Relationships {RELS}><Relationship Id="rId1" Type="{T}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{T}/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rId3" Type="{T}/styles" Target="styles.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/sharedStrings.xml".to_owned(),
            format!(r#"<sst {NS} count="1" uniqueCount="1"><si><t>x</t></si></sst>"#),
        ),
        (
            "xl/styles.xml".to_owned(),
            format!(r#"<styleSheet {NS}>{styles}</styleSheet>"#),
        ),
        (
            "xl/worksheets/sheet1.xml".to_owned(),
            format!(r#"<worksheet {NS}>{sheet}</worksheet>"#),
        ),
    ];
    let mut w = Writer::new();
    for (name, data) in parts {
        let entry = NewEntry {
            name,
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

fn run(text: &str, bold: bool, italic: bool) -> RichRun {
    RichRun {
        text: text.into(),
        bold,
        italic,
        strike: false,
    }
}

#[test]
fn formats_and_rich_text_as_ooxml_edit_writes_them() {
    let package = Package::open(Arc::from(book()), &Limits::default()).unwrap();
    let mut writer = WorkbookWriter::for_edit(package).unwrap();
    assert_eq!(writer.style_count().unwrap(), Some(2));
    // a cell that is there keeps its own format (none); a position without one takes its row's
    let (a1, b1) = (Cell::parse("A1").unwrap(), Cell::parse("B1").unwrap());
    assert_eq!(
        [
            writer.style("S", a1, true).unwrap(),
            writer.style("S", b1, true).unwrap()
        ],
        [0, 1]
    );
    let date = NumberFormatRef::Id(14);
    assert_eq!(
        [
            writer.with_number_format(0, &date).unwrap(),
            writer.with_number_format(0, &date).unwrap(),
            writer.with_number_format(1, &date).unwrap()
        ],
        [2, 2, 2]
    );
    let code = NumberFormatRef::Code("yyyy-mm-dd".into());
    assert_eq!(
        [
            writer.with_number_format(1, &code).unwrap(),
            writer.with_number_format(0, &code).unwrap()
        ],
        [3, 3]
    );
    let wrapped = writer.with_wrap_text(1).unwrap();
    assert_eq!([wrapped, writer.with_wrap_text(wrapped).unwrap()], [4, 4]);
    let rich = CellWrite::Rich(vec![
        run("Total", true, false),
        run(" due ", false, false),
        run("now", false, true),
    ]);
    let a2 = Cell::parse("A2").unwrap();
    assert!(writer.write("S", a2, &rich, Some(1)).unwrap());
    assert!(!writer.write("S", a2, &rich, Some(1)).unwrap());
    assert!(writer.write("S", Cell::parse("A3").unwrap(), &rich, None).unwrap());
    let saved = writer.finish().unwrap().unwrap();
    let styles = part(&saved, "xl/styles.xml");
    assert!(
        styles.contains(r#"<numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy-mm-dd"/></numFmts><fonts"#),
        "{styles}"
    );
    assert!(styles.contains(r#"<cellXfs count="5"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="4" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/><xf numFmtId="14" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/><xf numFmtId="4" fontId="0" fillId="0" borderId="0" applyNumberFormat="1" applyAlignment="1"><alignment wrapText="1"/></xf></cellXfs>"#), "{styles}");
    let strings = part(&saved, "xl/sharedStrings.xml");
    let font = r#"<sz val="11"/><color theme="1"/><rFont val="Calibri"/><family val="2"/><scheme val="minor"/>"#;
    let item = format!(
        r#"<si><r><rPr><b/>{font}</rPr><t>Total</t></r><r><rPr>{font}</rPr><t xml:space="preserve"> due </t></r><r><rPr><i/>{font}</rPr><t>now</t></r></si></sst>"#
    );
    assert!(
        strings.contains(&format!(r#"count="3" uniqueCount="2"><si><t>x</t></si>{item}"#)),
        "{strings}"
    );
    let sheet = part(&saved, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<c r="A2" s="1" t="s"><v>1</v></c>"#) && sheet.contains(r#"<c r="A3" t="s"><v>1</v></c>"#),
        "{sheet}"
    );
}
