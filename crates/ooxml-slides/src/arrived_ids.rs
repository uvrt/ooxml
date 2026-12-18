//! Owns: a sheet part's shape ids where another editor's version of it lands (co-authoring
//! refresh, phase 4 CF-D2), as PowerPoint leaves them (probe `shape_ids_probe.py`,
//! observations `shape-ids.json`):
//! - [`copies_unstamped`]: PowerPoint copies a shape's stamp with the shape when it
//!   duplicates it (the copy gets a new `cNvPr@id` and the original's stamp). The stamp stays
//!   on the original and is dropped on the copy (decision
//!   `deck-copied-stamp-dropped-2026-12-09`), so each stamp names one shape;
//! - [`renumbered`]: where one of ours and one of theirs share a `cNvPr@id` (each side added
//!   a shape under the same free id), PowerPoint gives the later one the highest id plus one
//!   on its next save. Ours is renumbered so where theirs lands ([`renumbered`]: its id, and
//!   the stamp that keeps its address), and the connectors of ours glued to it follow
//!   ([`reglued`]).
//!
//! Must not: draw an id (the caller's, from the ledger) or decide which shape is ours.

use crate::copies::{rebuilt, with_attribute, without_extensions};
use crate::ids::{stamp, ShapeIndex, STAMP_URI};
use crate::reshape::{element_at, replaced_at};
use crate::stamp::{properties_at, properties_nodes, properties_place, stamp_on};
use ooxml_xml::view::{attr, local};
use ooxml_xml::Element;
use std::collections::BTreeMap;

/// A stamped shape: its index path and its `cNvPr@id`.
type Stamped = (Vec<usize>, Option<String>);

/// `theirs` (a slide's, layout's or master's root, another editor's version) with the stamp
/// dropped on each copy of a stamped shape: where one stamp is on several shapes, it stays on
/// the one whose `cNvPr@id` the shape with that stamp has in `base` (the version their save
/// was made from), else on the first in document order. `None` where no stamp is repeated.
#[must_use]
pub fn copies_unstamped(base: Option<&Element>, theirs: &Element) -> Option<Element> {
    // each stamp's shapes: their index paths and ids
    let mut by_stamp: BTreeMap<String, Vec<Stamped>> = BTreeMap::new();
    for shape in ShapeIndex::of_part(theirs).shapes() {
        if let Some(value) = properties_at(theirs, &shape.path).and_then(stamp) {
            by_stamp
                .entry(value.to_owned())
                .or_default()
                .push((shape.path.clone(), shape.cnv_id.clone()));
        }
    }
    let was: BTreeMap<String, Option<String>> = base
        .map(|base| {
            ShapeIndex::of_part(base)
                .shapes()
                .iter()
                .filter_map(|s| {
                    let value = properties_at(base, &s.path).and_then(stamp)?;
                    Some((value.to_owned(), s.cnv_id.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut copies = Vec::new();
    for (value, shapes) in by_stamp.into_iter().filter(|(_, shapes)| shapes.len() > 1) {
        let kept = was
            .get(&value)
            .and_then(|id| shapes.iter().position(|(_, cnv)| cnv == id))
            .unwrap_or(0);
        copies.extend(
            shapes
                .into_iter()
                .enumerate()
                .filter(|(k, _)| *k != kept)
                .map(|(_, (path, _))| path),
        );
    }
    if copies.is_empty() {
        return None;
    }
    let mut root = theirs.clone();
    for path in copies {
        let Some(nodes) = properties_nodes(&root, &path) else {
            continue;
        };
        let Some(properties) = element_at(&root, &nodes) else {
            continue;
        };
        let without = without_extensions(properties, &[STAMP_URI]);
        if let Some(next) = replaced_at(&root, &nodes, without) {
            root = next;
        }
    }
    Some(root)
}

/// `shape` (a member of the part `root`'s shape tree) given the `cNvPr@id` `id` and the
/// stamp `stamp_value` (its own kept where it is that already); `None` where it has no
/// `p:cNvPr`.
#[must_use]
pub fn renumbered(root: &Element, shape: &Element, id: u64, stamp_value: &str) -> Option<Element> {
    let place = properties_place(shape)?;
    let properties = element_at(shape, &place)?;
    let mut with = with_attribute(properties, "id", &id.to_string());
    if stamp(&with) != Some(stamp_value) {
        with = stamp_on(root, &without_extensions(&with, &[STAMP_URI]), stamp_value);
    }
    replaced_at(shape, &place, with)
}

/// `connector` (a `p:cxnSp`) with each end glued to the id `old` glued to `new`; `None`
/// where none is.
#[must_use]
pub fn reglued(connector: &Element, old: &str, new: u64) -> Option<Element> {
    if local(connector) != "cxnSp" {
        return None;
    }
    let mut changed = false;
    let made = rebuilt(connector, &mut Vec::new(), &mut |e, _| {
        let glue = matches!(local(e), "stCxn" | "endCxn") && attr(e, "id") == Some(old);
        changed |= glue;
        glue.then(|| with_attribute(e, "id", &new.to_string()))
    });
    changed.then_some(made)
}

#[cfg(test)]
mod tests;
