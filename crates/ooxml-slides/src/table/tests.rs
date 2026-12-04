#![allow(clippy::unwrap_used)]

use super::*;
use ooxml_xml::parse;

const A: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

/// A 2 x 3 table: its header's first two cells merged, a body cell of two paragraphs.
fn table() -> Element {
    let cell = |attrs: &str, text: &str| {
        let paragraphs: String = text
            .split('\n')
            .map(|t| format!("<a:p><a:r><a:t>{t}</a:t></a:r></a:p>"))
            .collect();
        format!("<a:tc{attrs}><a:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</a:txBody><a:tcPr/></a:tc>")
    };
    let xml = format!(
        concat!(
            r#"<a:tbl {}><a:tblPr firstRow="1" bandRow="true"><a:tableStyleId> {{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}} </a:tableStyleId></a:tblPr>"#,
            r#"<a:tblGrid><a:gridCol w="100"/><a:gridCol w="200"/><a:gridCol w="300"/></a:tblGrid>"#,
            r#"<a:tr h="10">{}{}{}</a:tr><a:tr>{}{}{}</a:tr></a:tbl>"#
        ),
        A,
        cell(r#" gridSpan="2""#, "Head"),
        cell(r#" hMerge="1""#, ""),
        cell("", "C"),
        cell("", "Row"),
        cell("", "one\ntwo"),
        cell("", ""),
    );
    Element::clone(parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap().root())
}

#[test]
fn a_table_reads_its_sizes_flags_style_and_regions() {
    let t = table();
    assert_eq!(row_heights(&t), [10, 0]);
    assert_eq!(column_widths(&t), [100, 200, 300]);
    assert_eq!(flags(&t).names(), ["first_row", "banded_rows"]);
    assert!(flags(&t).on("first_row") && !flags(&t).on("last_row"));
    assert_eq!(style_id(&t).as_deref(), Some("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"));
    let merged = Region {
        top: 0,
        left: 0,
        bottom: 0,
        right: 1,
    };
    assert_eq!(region_at(&t, 0, 1), merged);
    assert_eq!(
        region_at(&t, 1, 2),
        Region {
            top: 1,
            left: 2,
            bottom: 1,
            right: 2
        }
    );
    assert_eq!(regions(&t).len(), 5);
}

#[test]
fn labels_read_a_merged_position_from_its_regions_first_cell() {
    let t = table();
    assert_eq!(column_labels(&t, 0), ["Head", "Head", "C"]);
    assert_eq!(row_labels(&t, 1), ["Head", "one\ntwo"]);
    assert_eq!(cell_text(&t, 1, 1), "one\ntwo");
}

#[test]
fn sizes_and_text_size_are_written_where_0_1_writes_them() {
    let mut owned = Owned::open(&table());
    assert_eq!(set_column_width(&mut owned, 1, 250), Some(50));
    assert_eq!(set_column_width(&mut owned, 3, 250), None);
    set_row_heights(&mut owned, &[(1, 40), (5, 1)]);
    set_text_size(&mut owned, 1000);
    let t = owned.close();
    assert_eq!(column_widths(&t), [100, 250, 300]);
    assert_eq!(row_heights(&t), [10, 40]);
    let xml = String::from_utf8(t.write()).unwrap();
    assert!(
        xml.contains(r#"<a:r><a:rPr sz="1000"/><a:t>Head</a:t></a:r><a:endParaRPr sz="1000"/></a:p>"#),
        "{xml}"
    );
}
