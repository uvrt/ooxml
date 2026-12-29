#![allow(clippy::unwrap_used)]

use super::*;
use crate::copies::{new_ids, renumbered, renumbered_beside};
use crate::table::grid_ids::tests::numbered;
use ooxml_xml::{parse, Limits};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const BOND: CellBond = CellBond {
    table: 4,
    row: 10_002,
    column: 10_001,
    anchor: "left",
    at: (-12_700, 254_000),
    table_at: (0, 127_000),
    nudge: (0, 0),
};
/// What [`BOND`]'s record on the picture 9 says.
const SAID: &str =
    r#"icon="9" table="4" row="10002" column="10001" anchor="left" x="-12700" y="254000" tableX="0" tableY="127000""#;

fn element(xml: &str) -> Element {
    Element::clone(parse(xml.as_bytes(), &Limits::default()).unwrap().root())
}

/// The picture 9, with a record of the attributes `said` where any are.
fn icon(said: &str) -> String {
    // (as PowerPoint writes it back)
    let record = format!(r#"<b:onCell xmlns:b="{BOND_URI}" xmlns="" {said}/>"#);
    let list = format!(r#"<a:extLst><a:ext uri="{BOND_URI}">{record}</a:ext></a:extLst>"#);
    let list = if said.is_empty() { "" } else { &list };
    format!(r#"<p:pic {NS}><p:nvPicPr><p:cNvPr id="9" name="Icon">{list}</p:cNvPr></p:nvPicPr></p:pic>"#)
}

/// A table with the id `id`, its rows' ids from 10001 and its columns' too.
fn table(id: u32) -> String {
    let own = numbered(["10001", "10002", "10003"], ["10001", "10002"]);
    let named = format!(r#"<p:nvGraphicFramePr><p:cNvPr id="{id}" name="Table"/></p:nvGraphicFramePr>"#);
    let data = r#"<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table">"#;
    format!("<p:graphicFrame>{named}<a:graphic>{data}{own}</a:graphicData></a:graphic></p:graphicFrame>")
}

/// The cell `bond` names on a sheet of `shapes`; what ties an icon to it is the bond again.
fn cell(shapes: &[String], bond: &CellBond) -> Option<(usize, usize)> {
    let root = element(&format!(
        "<p:sld {NS}><p:cSld><p:spTree>{}</p:spTree></p:cSld></p:sld>",
        shapes.concat()
    ));
    let index = ShapeIndex::of_part(&root);
    let found = bond.cell(&root, &index)?;
    let again = CellBond::to(&found, (&root, &index), bond.anchor, (bond.at, bond.table_at));
    assert_eq!(again, Some(*bond));
    Some((found.row, found.column))
}

#[test]
fn a_bond_is_read_as_it_was_written_and_taken_away() {
    let plain = element(&icon(""));
    assert_eq!((CellBond::of(&plain), with_bond(&plain, None)), (None, None));
    let made = with_bond(&plain, Some(&BOND)).unwrap();
    assert_eq!(CellBond::of(&made), Some(BOND));
    assert_eq!(with_bond(&made, Some(&BOND)), None, "it has it");
    let moved = CellBond {
        at: (1, 2),
        nudge: (0, -38_100),
        ..BOND
    };
    let again = with_bond(&made, Some(&moved)).unwrap();
    assert_eq!(CellBond::of(&again), Some(moved));
    assert_eq!(with_bond(&again, None), Some(plain), "it had one record");
}

#[test]
fn a_record_that_says_no_cell_is_no_bond() {
    let read = |said: &str| CellBond::of(&element(&icon(said)));
    // (and what a later version may say more; a nudge is said where there is one)
    let nudged = CellBond { nudge: (3, 0), ..BOND };
    assert_eq!(read(&format!(r#"{SAID} dx="3" other="x""#)), Some(nudged));
    assert_eq!(read(SAID), Some(BOND), "as written before there were nudges");
    assert_eq!(read(&SAID.replace(r#" anchor="left""#, "")).unwrap().anchor, "center");
    for (was, is) in [
        (r#"icon="9""#, r#"icon="3""#),
        (r#"table="4""#, ""),
        (r#"row="10002""#, r#"row="-1""#),
        (r#"column="10001""#, r#"column="99999999999999999999999""#),
        (r#"anchor="left""#, r#"anchor="outside""#),
        (r#"x="-12700""#, r#"x="-9223372036854775808""#),
        (r#"tableY="127000""#, r#"tableY="12.5""#),
    ] {
        assert_eq!(read(&SAID.replace(was, is)), None, "{is}");
    }
}

#[test]
fn a_bond_names_one_table_with_its_row_and_column() {
    assert_eq!(cell(&[icon(""), table(4)], &BOND), Some((1, 0)));
    for gone in [
        CellBond { table: 5, ..BOND },
        CellBond { row: 7, ..BOND },
        CellBond { column: 7, ..BOND },
    ] {
        assert_eq!(cell(&[table(4)], &gone), None, "{gone:?}");
    }
    // an id two shapes have, or that is no table's
    assert_eq!(cell(&[table(4), table(4)], &BOND), None);
    assert_eq!(cell(&[table(5), icon("")], &CellBond { table: 9, ..BOND }), None);
}

#[test]
fn a_copy_without_its_table_loses_the_bond_and_one_with_it_names_the_tables_copy() {
    let copy = |shapes: &[String], ids: &[u64]| {
        let named = r#"<p:nvGrpSpPr><p:cNvPr id="2" name="G"/></p:nvGrpSpPr>"#;
        let group = element(&format!("<p:grpSp {NS}>{named}{}</p:grpSp>", shapes.concat()));
        String::from_utf8(renumbered(&group, ids).write()).unwrap()
    };
    let said = format!(r#"{SAID} later="kept""#);
    let alone = copy(&[icon(&said)], &[20, 21]);
    assert!(!alone.contains("onCell"), "{alone}");
    let both = copy(&[table(4), icon(&said)], &[20, 21, 22]);
    let said = said.replace(r#"icon="9" table="4""#, r#"icon="22" table="21""#);
    assert!(both.contains(&said), "{both}");
    // (copied beside it, not in one group)
    let table = element(&table(4).replacen("<p:graphicFrame>", &format!("<p:graphicFrame {NS}>"), 1));
    let beside = new_ids(&table, &[31]);
    let icon = renumbered_beside(&element(&icon(SAID)), &[30], &beside);
    let bond = CellBond::of(&icon).map(|bond| bond.table);
    assert_eq!(bond, Some(31));
}
