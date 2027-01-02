#![allow(clippy::unwrap_used)]

use super::*;
use ooxml_colour::spec::{parse as colour, ColourSpec};
use ooxml_drawingml::shape_props::OutlineColour;
use ooxml_xml::{parse, Element};

const A: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

/// A 2 x 2 table, `properties` its `a:tblPr`; its first cell has a margin and an `a:tcPr`
/// holding only an `extLst`.
fn table(properties: &str) -> Element {
    let cell = |pr: &str| format!("<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p/></a:txBody>{pr}</a:tc>");
    let xml = format!(
        r#"<a:tbl {A}>{properties}<a:tblGrid><a:gridCol w="10"/><a:gridCol w="10"/></a:tblGrid><a:tr h="1">{}{}</a:tr><a:tr h="1">{}{}</a:tr></a:tbl>"#,
        cell(r#"<a:tcPr marL="1"><a:extLst/></a:tcPr>"#),
        cell(""),
        cell(""),
        cell(""),
    );
    Element::clone(parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap().root())
}

fn written(element: Element) -> String {
    String::from_utf8(element.write()).unwrap()
}

fn hex(value: &str) -> ColourSpec {
    colour(value, &[]).unwrap()
}

#[test]
fn a_cells_properties_come_in_the_schemas_order_lines_then_fill() {
    let mut owned = Owned::open(&table(""));
    let line = Outline {
        colour: Some(OutlineColour::Solid(hex("FF0000"))),
        width: Some(12700),
        ..Outline::default()
    };
    let borders = [
        Border {
            side: Side::Bottom,
            line: Some(line.clone()),
            bare: None,
        },
        Border {
            side: Side::Left,
            line: Some(line),
            bare: None,
        },
    ];
    format_cells(&mut owned, &[(0, 0)], Some(&Fill::Solid(hex("00FF00"))), &borders);
    let xml = written(owned.close());
    // CT_TableCellProperties: lnL, lnR, lnT, lnB, lnTlToBr, lnBlToTr, cell3D, the fill,
    // headers, extLst
    assert!(
        xml.contains(concat!(
            r#"<a:tcPr marL="1"><a:lnL w="12700"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnL>"#,
            r#"<a:lnB w="12700"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnB>"#,
            r#"<a:solidFill><a:srgbClr val="00FF00"/></a:solidFill><a:extLst/></a:tcPr>"#
        )),
        "{xml}"
    );
    // the shared edge: the cell below gets its top; column 0 has no cell to its left
    assert!(
        xml.contains(
            r#"<a:tcPr><a:lnT w="12700"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnT></a:tcPr>"#
        ),
        "{xml}"
    );
    assert_eq!(xml.matches("<a:lnR").count(), 0, "{xml}");
}

#[test]
fn flags_are_written_in_the_schemas_order_and_an_off_flag_goes() {
    let mut owned = Owned::open(&table(r#"<a:tblPr bandRow="1" x="y" firstRow="true" rtl="0"/>"#));
    set_flags(
        &mut owned,
        &[("first_row", false), ("last_column", true), ("banded_columns", true)],
    );
    let xml = written(owned.close());
    assert!(
        xml.contains(r#"<a:tblPr rtl="0" lastCol="1" bandRow="1" bandCol="1" x="y"/>"#),
        "{xml}"
    );
    // a table without a:tblPr gets one, first
    let mut owned = Owned::open(&table(""));
    set_flags(&mut owned, &[("first_row", true)]);
    let xml = written(owned.close());
    assert!(xml.contains(r#"<a:tblPr firstRow="1"/><a:tblGrid>"#), "{xml}");
}

#[test]
fn a_style_id_replaces_an_inline_style_where_the_schema_puts_it() {
    let mut owned = Owned::open(&table("<a:tblPr><a:tableStyle/><a:extLst/></a:tblPr>"));
    set_style_id(&mut owned, "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}");
    let xml = written(owned.close());
    assert!(
        xml.contains(
            "<a:tblPr><a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId><a:extLst/></a:tblPr>"
        ),
        "{xml}"
    );
}
