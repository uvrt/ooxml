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

/// A pretty-printed 2 x 2 table (white space between its elements), with PowerPoint's ids.
fn printed() -> Element {
    let xml = format!(
        concat!(
            "<a:tbl {}>\n <a:tblGrid>\n  <a:gridCol w=\"100\"/>\n  <a:gridCol w=\"200\"/>\n </a:tblGrid>\n",
            " <a:tr h=\"10\">\n  <a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr b=\"1\"/><a:t>A</a:t></a:r>",
            "</a:p><a:p><a:r><a:t>more</a:t></a:r></a:p></a:txBody><a:tcPr><a:solidFill/></a:tcPr></a:tc>\n",
            "  <a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p/></a:txBody></a:tc>\n",
            "  <a:extLst><a:ext uri=\"x\"><a16:rowId xmlns:a16=\"http://schemas.microsoft.com/office/drawing/2014/main\" val=\"10007\"/></a:ext></a:extLst>\n",
            " </a:tr>\n</a:tbl>"
        ),
        A
    );
    Element::clone(parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap().root())
}

#[test]
fn a_row_put_in_is_the_row_above_emptied_with_a_fresh_id_and_its_tail() {
    let mut owned = Owned::open(&printed());
    assert_eq!(structure::insert_row(&mut owned, "256.3", None, None), Ok(1));
    let xml = String::from_utf8(owned.close().write()).unwrap();
    // the copy after the last row, white space as the rows had it
    assert!(xml.contains("</a:tr>\n<a:tr h=\"10\">\n  <a:tc>"), "{xml}");
    assert!(xml.ends_with("</a:tr>\n</a:tbl>"), "{xml}");
    // emptied: its first paragraph, the end given the first run's properties; its fill kept
    assert!(
        xml.contains("<a:p><a:endParaRPr b=\"1\"/></a:p></a:txBody><a:tcPr><a:solidFill/></a:tcPr>"),
        "{xml}"
    );
    assert!(xml.contains("val=\"10008\""), "{xml}");
}

#[test]
fn structure_refusals_are_0_1s() {
    let mut owned = Owned::open(&table());
    assert_eq!(
        structure::insert_row(&mut owned, "256.3", Some(3), None),
        Err(structure::StructureError::Outside(
            "256.3: cannot insert a row at 3".into()
        ))
    );
    assert_eq!(
        structure::delete_column(&mut owned, "256.3", 3),
        Err(structure::StructureError::Outside(
            "256.3: no column 3 in a 3-column table".into()
        ))
    );
    assert_eq!(
        structure::split(&mut owned, "256.3", 2, 0),
        Err(structure::StructureError::Outside(
            "256.3: no cell (2,0) in the 2x3 table".into()
        ))
    );
    // a merge cutting through the header's
    let cut = Region {
        top: 0,
        left: 1,
        bottom: 1,
        right: 2,
    };
    assert!(matches!(
        structure::merge(&mut owned, "256.3", cut),
        Err(structure::StructureError::Refused(_))
    ));
    // the merge around it is made: the texts moved into its first cell
    let whole = Region {
        top: 0,
        left: 0,
        bottom: 1,
        right: 2,
    };
    assert_eq!(structure::merge(&mut owned, "256.3", whole), Ok(()));
    let t = owned.close();
    assert_eq!(cell_text(&t, 0, 0), "Head\nC\nRow\none\ntwo");
    assert_eq!(regions(&t).len(), 1);
}

thread_local! {
    /// How often a table's regions were read on this thread ([`regions`]).
    pub(super) static READINGS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A table of `rows` x 3: its first two labels of column 1 merged, and row 0's first two.
fn tall(rows: usize) -> Element {
    let cell = |r: usize, c: usize| {
        let merge = match (r, c) {
            (0, 0) => r#" gridSpan="2""#,
            (0, 1) => r#" hMerge="1""#,
            (1, 1) => r#" rowSpan="2""#,
            (2, 1) => r#" vMerge="1""#,
            _ => "",
        };
        format!("<a:tc{merge}><a:txBody><a:p><a:r><a:t>{r}.{c}</a:t></a:r></a:p></a:txBody></a:tc>")
    };
    let row = |r: usize| format!("<a:tr>{}{}{}</a:tr>", cell(r, 0), cell(r, 1), cell(r, 2));
    let rows: String = (0..rows).map(row).collect();
    let xml = format!("<a:tbl {A}><a:tblGrid><a:gridCol/><a:gridCol/><a:gridCol/></a:tblGrid>{rows}</a:tbl>");
    Element::clone(parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap().root())
}

#[test]
fn every_position_is_covered_as_the_first_region_that_holds_it() {
    let t = tall(5);
    let merged = Merged::of(&t);
    for row in 0..6 {
        for column in 0..4 {
            let first = regions(&t).into_iter().find(|r| r.contains(row, column));
            let alone = Region {
                top: row,
                left: column,
                bottom: row,
                right: column,
            };
            assert_eq!(merged.at(row, column), first.unwrap_or(alone), "{row},{column}");
        }
    }
    assert_eq!(row_labels(&t, 1), ["0.0", "1.1", "1.1", "3.1", "4.1"]);
    assert_eq!(row_labels(&t, 2), ["0.2", "1.2", "2.2", "3.2", "4.2"]);
    assert_eq!(column_labels(&t, 2), ["2.0", "1.1", "2.2"]);
    let own: Vec<(usize, usize)> = own_cells(&t).map(|(at, _)| at).collect();
    assert_eq!(own.len(), 13);
    assert!(!own.contains(&(0, 1)) && !own.contains(&(2, 1)));
}

/// The regions are read once a reading, however tall the table.
#[test]
fn a_reading_reads_the_regions_once() {
    for rows in [5, 50] {
        let t = tall(rows);
        for read in [
            |t: &Element| row_labels(t, 0).len(),
            |t: &Element| column_labels(t, 0).len(),
            |t: &Element| own_cells(t).count(),
        ] {
            READINGS.set(0);
            assert!(read(&t) > 0);
            assert_eq!(READINGS.get(), 1, "{rows} rows");
        }
    }
}
