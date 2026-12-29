//! Owns: the ids a table's rows and columns carry (`a16:rowId`, `a16:colId`), which name one while
//! others are put in and taken out: read ([`of_rows`], [`of_columns`]), and given where a table of
//! another program has none, or one twice ([`give`]), as PowerPoint gives them when it saves such a
//! table: rows from 10000, columns from 20000, and of two alike the later a new one
//! (`ooxml-oracle/powerpoint/observations/cell-icons.json`, `unnumbered` and `repeated`).
//!
//! Must not: put in or take out a row or a column ([`super::structure`]).

use super::{grid_columns, rows};
use crate::new_shapes::{A16, COLUMN_ID_URI, ROW_ID_URI};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, children};
use ooxml_xml::Element;
use std::collections::BTreeSet;

/// The extension a row or a column carries its id in, the id's element, and the first PowerPoint
/// gives.
type Kind = (&'static str, &'static str, u64);
const ROW: Kind = (ROW_ID_URI, "rowId", 10_000);
const COLUMN: Kind = (COLUMN_ID_URI, "colId", 20_000);

/// Each row's id; `None` where it has none.
#[must_use]
pub fn of_rows(table: &Element) -> Vec<Option<u64>> {
    rows(table).map(|row| id(row, ROW)).collect()
}

/// Each grid column's id, as [`of_rows`].
#[must_use]
pub fn of_columns(table: &Element) -> Vec<Option<u64>> {
    grid_columns(table).map(|column| id(column, COLUMN)).collect()
}

/// `table` (an `a:tbl`, opened) with an id on every row and column, each once: those it has stay,
/// the first of two alike too.
pub fn give(table: &mut Owned) {
    given(table, "tr", ROW);
    if let Some(grid) = table.child("tblGrid") {
        given(grid, "gridCol", COLUMN);
    }
}

fn id(element: &Element, (uri, tag, _): Kind) -> Option<u64> {
    let extensions = children(child(element, "extLst")?, "ext").filter(|ext| attr(ext, "uri") == Some(uri));
    extensions
        .filter_map(|ext| ext.child_elements().find(|e| e.name().is(Some(A16), tag)))
        .find_map(|id| attr(id, "val")?.trim().parse().ok())
}

/// The children `name` of `parent` with an id each.
fn given(parent: &mut Owned, name: &str, kind: Kind) {
    let places = parent.places(name);
    let mut taken = BTreeSet::new();
    let mut without = Vec::new();
    for place in places {
        let own = parent.read(place).and_then(|child| id(&child, kind));
        if !own.is_some_and(|id| taken.insert(id)) {
            without.push(place);
        }
    }
    let mut next = kind.2;
    for place in without {
        while taken.contains(&next) {
            next += 1;
        }
        taken.insert(next);
        if let Some(child) = parent.at(place) {
            write(child, kind, next);
        }
    }
}

fn write(element: &mut Owned, (uri, tag, _): Kind, value: u64) {
    let like = element.name().clone();
    let id = Owned::named(Some("a16"), tag, Some(A16))
        .declaring("a16", A16)
        .with_attr("val", &value.to_string());
    let extension = Owned::like(&like, "ext").with_attr("uri", uri).with(id);
    let list = element.child_or_insert("extLst", None, || Owned::like(&like, "extLst"));
    for place in list.places("ext") {
        if let Some(held) = list.at(place).filter(|ext| ext.attr("uri") == Some(uri)) {
            *held = extension;
            return;
        }
    }
    list.push(extension);
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use ooxml_xml::{parse, Limits};

    /// An `a:tbl` of three rows and two columns with the ids given; "" where one has none.
    pub(crate) fn numbered(rows: [&str; 3], columns: [&str; 2]) -> String {
        let one = |id: &str, (uri, tag, _): Kind| {
            let id = format!(r#"<n:{tag} xmlns:n="{A16}" val="{id}"/>"#);
            format!(r#"<a:extLst><a:ext uri="other"/><a:ext uri="{uri}">{id}</a:ext></a:extLst>"#)
        };
        let one = |id: &str, kind: Kind| if id.is_empty() { String::new() } else { one(id, kind) };
        let columns = columns.map(|id| format!(r#"<a:gridCol w="1">{}</a:gridCol>"#, one(id, COLUMN)));
        let rows = rows.map(|id| format!(r#"<a:tr h="1"><a:tc/><a:tc/>{}</a:tr>"#, one(id, ROW)));
        let (columns, rows) = (columns.concat(), rows.concat());
        format!(
            r#"<a:tbl xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:tblGrid>{columns}</a:tblGrid>{rows}</a:tbl>"#
        )
    }

    /// The table `xml`, and as [`give`] leaves it.
    fn given(xml: &str) -> (Element, Element) {
        let table = Element::clone(parse(xml.as_bytes(), &Limits::default()).unwrap().root());
        let mut owned = Owned::open(&table);
        give(&mut owned);
        (table, owned.close())
    }

    #[test]
    fn a_table_without_ids_gets_powerpoints_and_keeps_those_it_has() {
        let (bare, table) = given(&numbered([""; 3], [""; 2]));
        assert_eq!(of_rows(&bare), [None; 3]);
        assert_eq!(of_rows(&table), [10_000, 10_001, 10_002].map(Some));
        assert_eq!(of_columns(&table), [20_000, 20_001].map(Some));
        // one twice, or that is no number, is given anew, past the others
        let (_, table) = given(&numbered(["10001", "10001", "x"], ["7", ""]));
        assert_eq!(of_rows(&table), [10_001, 10_000, 10_002].map(Some));
        assert_eq!(of_columns(&table), [7, 20_000].map(Some));
        let (own, same) = given(&numbered(["10001", "4294967295", "3"], ["10001", "10002"]));
        assert_eq!(own, same);
    }
}
