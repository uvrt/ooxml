//! Owns: what ties an icon to a table's cell in the file ([`CellBond`]): made ([`CellBond::to`]), read
//! ([`CellBond::of`]), found again on its sheet ([`CellBond::cell`]), written and taken away
//! ([`with_bond`]). It is an extension of our own in the `p:cNvPr/a:extLst` of the icon, or of the
//! group it is one with its tile in, which PowerPoint keeps when it saves, edits and copies
//! (`ooxml-oracle/powerpoint/observations/cell-icons.json`). It names
//!
//! - the icon and the table by their `p:cNvPr@id`: what PowerPoint duplicates or pastes keeps the
//!   original's stamp, record and row ids, and gets a `p:cNvPr@id` of its own. So the copy of an
//!   icon is tied to nothing, and that of a table has no icons;
//! - the cell by the ids of its row and column ([`crate::table::grid_ids`]), which stay while
//!   others are put in and taken out;
//! - where in the cell the icon stands, how far from there where a person moved it, and where it and
//!   the table stood when it was put there, by which one moved since is told.
//!
//! Where an edit of ours gives a shape another `p:cNvPr@id`, the bond follows it as a connector's
//! glue does ([`crate::arrived_ids`], [`crate::copies`]). The record comes from a file: what it says
//! beyond this is passed over (a later version may say more), and one with a number that is none, an
//! id left out, or an icon, a table, a row or a column that is not there is no bond.
//!
//! Must not: place an icon, or decide what becomes of one whose cell is gone (the tools do).

use crate::copies::{with_attribute, without_extensions};
use crate::ids::{extensions, ShapeIndex};
use crate::new_parts::a;
use crate::reshape::{element_at, replaced_at, shape_at};
use crate::stamp::{properties_of, properties_place};
use crate::table::{grid_ids, table_of};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::Element;
use std::collections::HashMap;

/// The extension's `uri`, and the namespace of the element holding the record.
pub const BOND_URI: &str = "urn:uvrt:pptx-agent:on-cell:v1";
/// The element holding the record, and its attributes that name the icon and the table.
pub(crate) const RECORD: &str = "onCell";
pub(crate) const ICON: &str = "icon";
pub(crate) const TABLE: &str = "table";
/// The prefix it is written with.
const PREFIX: &str = "uvc";
/// Where in its cell an icon can stand.
const ANCHORS: &str = "top_left top top_right left center right bottom_left bottom bottom_right";
/// The farthest from the slide's corner a place is read, EMU: past it no slide is.
const FAR: i64 = 1 << 40;

/// An icon's cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellBond {
    /// The table's `p:cNvPr@id`.
    pub table: u64,
    /// The row's `a16:rowId`.
    pub row: u64,
    /// The column's `a16:colId`.
    pub column: u64,
    /// Where in the cell the icon stands: `center`, or a side or a corner (`top`, `top_left`).
    pub anchor: &'static str,
    /// Where it was put: its frame's left and top on the slide, EMU.
    pub at: (i64, i64),
    /// Where the table's frame was then.
    pub table_at: (i64, i64),
    /// How far that was from where the cell puts it at `anchor`, EMU: a place chosen by hand.
    pub nudge: (i64, i64),
}

/// The cell a bond names, as its sheet has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bonded {
    /// The table's local id.
    pub table: String,
    /// The cell's row, from 0.
    pub row: usize,
    /// Its column.
    pub column: usize,
}

impl CellBond {
    /// What ties an icon at `anchor` of `cell`, of the sheet `root`, to it, put `at` with the table at
    /// `table_at`; `None` where the cell's ids do not name it alone.
    #[must_use]
    pub fn to(
        cell: &Bonded,
        (root, index): (&Element, &ShapeIndex),
        anchor: &str,
        (at, table_at): ((i64, i64), (i64, i64)),
    ) -> Option<CellBond> {
        let found = index.find(&cell.table)?;
        let table = table_of(shape_at(root, &found.path)?)?;
        let bond = CellBond {
            table: found.cnv_id.as_deref()?.parse().ok()?,
            row: grid_ids::of_rows(table).get(cell.row).copied()??,
            column: grid_ids::of_columns(table).get(cell.column).copied()??,
            anchor: ANCHORS.split(' ').find(|word| *word == anchor)?,
            at,
            table_at,
            nudge: (0, 0),
        };
        (bond.cell(root, index).as_ref() == Some(cell)).then_some(bond)
    }

    /// The bond of `shape`, an icon or its group; `None` where it has none, or none that says a
    /// cell.
    #[must_use]
    pub fn of(shape: &Element) -> Option<CellBond> {
        let properties = properties_of(shape)?;
        let record = extensions(properties, BOND_URI).find_map(record_in)?;
        let id = |name: &str| attr(record, name)?.parse::<u64>().ok();
        let place = |name: &str| {
            let emu = attr(record, name)?.parse::<i64>().ok()?;
            (-FAR..=FAR).contains(&emu).then_some(emu)
        };
        let anchor = attr(record, "anchor").unwrap_or("center");
        (attr(record, ICON)? == attr(properties, "id")?).then_some(())?;
        Some(CellBond {
            table: id(TABLE)?,
            row: id("row")?,
            column: id("column")?,
            anchor: ANCHORS.split(' ').find(|word| *word == anchor)?,
            at: (place("x")?, place("y")?),
            table_at: (place("tableX")?, place("tableY")?),
            // (left out where there is none)
            nudge: (place("dx").unwrap_or(0), place("dy").unwrap_or(0)),
        })
    }

    /// The cell on the sheet `root`, whose shapes `index` lists; `None` where no shape, or more than
    /// one, has the table's id, or the one is no table with that row and column.
    #[must_use]
    pub fn cell(&self, root: &Element, index: &ShapeIndex) -> Option<Bonded> {
        let has = |id: &Option<String>| id.as_deref().and_then(|id| id.parse().ok()) == Some(self.table);
        let mut named = index.shapes().iter().filter(|shape| has(&shape.cnv_id));
        let (found, None) = (named.next()?, named.next()) else {
            return None;
        };
        let table = table_of(shape_at(root, &found.path)?)?;
        let at = |ids: Vec<Option<u64>>, wanted: u64| ids.iter().position(|id| *id == Some(wanted));
        Some(Bonded {
            table: found.local.clone(),
            row: at(grid_ids::of_rows(table), self.row)?,
            column: at(grid_ids::of_columns(table), self.column)?,
        })
    }

    /// The record on the icon whose id is `icon`.
    fn record(&self, icon: &str) -> Owned {
        let record = Owned::named(Some(PREFIX), RECORD, Some(BOND_URI)).declaring(PREFIX, BOND_URI);
        let mut record = record
            .with_attr(ICON, icon)
            .with_attr(TABLE, &self.table.to_string())
            .with_attr("row", &self.row.to_string())
            .with_attr("column", &self.column.to_string())
            .with_attr("anchor", self.anchor)
            .with_attr("x", &self.at.0.to_string())
            .with_attr("y", &self.at.1.to_string())
            .with_attr("tableX", &self.table_at.0.to_string())
            .with_attr("tableY", &self.table_at.1.to_string());
        for (name, by) in [("dx", self.nudge.0), ("dy", self.nudge.1)] {
            if by != 0 {
                record.set_attr(name, &by.to_string());
            }
        }
        record
    }
}

/// The record an extension of ours holds.
fn record_in(extension: &Element) -> Option<&Element> {
    let mut held = extension.child_elements().map(|e| &**e);
    held.find(|e| e.name().is(Some(BOND_URI), RECORD))
}

/// Whether any shape on the sheet `root` has a bond, in a group too.
#[must_use]
pub fn any_bond(root: &Element) -> bool {
    let tree = child(root, "cSld").and_then(|common| child(common, "spTree"));
    tree.is_some_and(|tree| tree.child_elements().any(|shape| !bonds_in(shape).is_empty()))
}

/// The bonds on the sheet `root`, in document order.
#[must_use]
pub fn bonds_on(root: &Element) -> Vec<CellBond> {
    let tree = child(root, "cSld").and_then(|common| child(common, "spTree"));
    let shapes = tree.into_iter().flat_map(|tree| tree.child_elements());
    shapes.flat_map(|shape| bonds_in(shape)).collect()
}

/// The bond of `shape` and those of the shapes in it, where it is a group.
#[must_use]
pub fn bonds_in(shape: &Element) -> Vec<CellBond> {
    let mut found: Vec<CellBond> = CellBond::of(shape).into_iter().collect();
    if local(shape) == "grpSp" {
        found.extend(shape.child_elements().flat_map(|member| bonds_in(member)));
    }
    found
}

/// `shape` with `bond` in place of the one it had (`None`: without one); `None` where that changes
/// nothing, or it has no `p:cNvPr`.
#[must_use]
pub fn with_bond(shape: &Element, bond: Option<&CellBond>) -> Option<Element> {
    let place = properties_place(shape)?;
    let properties = element_at(shape, &place)?;
    let mut with = without_extensions(properties, &[BOND_URI]);
    if let Some(bond) = bond {
        let mut owned = Owned::open(&with);
        let record = bond.record(attr(properties, "id")?);
        let extension = a("ext").with_attr("uri", BOND_URI).with(record);
        owned.child_or_insert("extLst", None, || a("extLst")).push(extension);
        with = owned.close();
    }
    (with != *properties)
        .then(|| replaced_at(shape, &place, with))
        .flatten()
}

/// `element` of a copy, whose shapes had the ids `ids` names and have those it gives: a bond's
/// record names the icon's copy and the table's; a `p:cNvPr` whose bond names a table not copied
/// with it loses the bond, which would tie the copy to the original's cell. `None` where neither.
pub(crate) fn copied(element: &Element, ids: &HashMap<String, String>) -> Option<Element> {
    let renamed = |record: &Element| {
        let id = |name: &str| ids.get(attr(record, name)?);
        Some(with_attribute(
            &with_attribute(record, ICON, id(ICON)?),
            TABLE,
            id(TABLE)?,
        ))
    };
    if element.name().is(Some(BOND_URI), RECORD) {
        return renamed(element);
    }
    let alone = |ext: &Element| record_in(ext).and_then(renamed).is_none();
    let alone = local(element) == "cNvPr" && extensions(element, BOND_URI).any(alone);
    alone.then(|| without_extensions(element, &[BOND_URI]))
}

#[cfg(test)]
mod tests;
