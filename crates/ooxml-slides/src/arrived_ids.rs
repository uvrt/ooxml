//! Owns: a sheet part's shape ids where another editor's version of it lands (co-authoring
//! refresh, phase 4 CF-D2), as PowerPoint leaves them (probe `shape_ids_probe.py`,
//! observations `shape-ids.json`):
//! - [`copies_unstamped`]: PowerPoint copies a shape's stamp with the shape when it
//!   duplicates it (the copy gets a new `cNvPr@id` and the original's stamp). The stamp stays
//!   on the original and is dropped on the copy (decision
//!   `deck-copied-stamp-dropped-2026-12-09`), so each stamp names one shape;
//! - [`one_each`]: where a shape of ours and one of theirs share a `cNvPr@id` or an address
//!   (each side added a shape under the same free id), PowerPoint gives the later one a new id
//!   on its next save, and leaves what named it at the other (observations
//!   `id-references.json`). So ours is renumbered where theirs lands, past every id seen,
//!   whatever sheet and however deep in groups it is, and what of ours refers to it by its id
//!   in the part follows ([`REFERENCES`]).
//!
//! Must not: know the ledger (the ids taken are the caller's), or change a shape of theirs or
//! one the base had.

use crate::cell_bond;
use crate::copies::{with_attribute, without_extensions};
use crate::ids::{creation_id, stamp, Indexed, ShapeIndex, STAMP_URI};
use crate::reshape::{element_at, replaced_at};
use crate::stamp::{properties_at, properties_nodes, stamp_on};
use ooxml_xml::view::{attr, local};
use ooxml_xml::{Children, Element, Node};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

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

/// What names a shape of a sheet by its `cNvPr@id` in the sheet's own part, each with the
/// attribute that does: a connector's ends, an animation's or media's target (a shape's, an ink
/// drawing's), a build entry, an icon's bond to a table's cell (the icon and the table). An event of
/// a recorded show (`p14:playEvt@objId` and the like) is told by its name's end ([`references`]). (A
/// VML id, `p:oleObj@spid` or `p:control@spid`, is no `cNvPr@id`.)
const REFERENCES: [(&str, &str); 10] = [
    ("stCxn", "id"),
    ("endCxn", "id"),
    ("spTgt", "spid"),
    ("inkTgt", "spid"),
    ("bldP", "spid"),
    ("bldDgm", "spid"),
    ("bldOleChart", "spid"),
    ("bldGraphic", "spid"),
    (cell_bond::RECORD, cell_bond::ICON),
    (cell_bond::RECORD, cell_bond::TABLE),
];

/// The attributes by which `element` names a shape, its own `p:cNvPr` among them.
fn references(element: &Element) -> impl Iterator<Item = &'static str> + '_ {
    let name = local(element);
    let listed = REFERENCES
        .iter()
        .filter(move |(tag, _)| *tag == name)
        .map(|(_, at)| *at);
    let event = name.ends_with("Evt").then_some("objId");
    listed.chain(event).chain((name == "cNvPr").then_some("id"))
}

/// The shapes a version of a sheet's part has: their local ids, and their `cNvPr@id`s.
#[derive(Debug, Clone, Default)]
pub struct Had {
    locals: HashSet<String>,
    ids: HashSet<String>,
}

impl Had {
    /// Those of `index`.
    #[must_use]
    pub fn of(index: &ShapeIndex) -> Had {
        let shapes = index.shapes();
        Had {
            locals: shapes.iter().map(|s| s.local.clone()).collect(),
            ids: shapes.iter().filter_map(|s| s.cnv_id.clone()).collect(),
        }
    }

    /// Whether `shape` was made since: neither its local id nor, where that is made of its
    /// place, its `cNvPr@id` is here.
    #[must_use]
    pub fn lacks(&self, shape: &Indexed) -> bool {
        let id_here = || shape.cnv_id.as_ref().is_some_and(|id| self.ids.contains(id));
        !self.locals.contains(&shape.local) && !(shape.local.contains('#') && id_here())
    }
}

/// A sheet's part with each id once ([`one_each`]).
#[derive(Debug)]
pub struct OneEach {
    /// Its root.
    pub root: Element,
    /// Each shape of ours renumbered, by its local id before and after, in document order.
    pub shapes: Vec<(String, String)>,
    /// Their `cNvPr@id`s before, and after.
    pub ids: BTreeMap<String, u64>,
}

/// `merged` (a sheet's root, theirs landed on `here`, the root as ours left it: every node of
/// ours in it is `here`'s own) with each shape of ours made since the base (`had`) that has the
/// `cNvPr@id` or the local id of one in `theirs` under a new id, the highest of `taken` (asked
/// with `merged`'s index) and theirs plus one, each in turn. It keeps its address, by a stamp,
/// unless theirs has that too. What of ours names it by its id follows ([`REFERENCES`]).
/// `None` where none of ours meets theirs.
#[must_use]
pub fn one_each(
    (merged, here, theirs): (&Element, &Element, &Element),
    had: &Had,
    taken: impl FnOnce(&ShapeIndex) -> BTreeSet<u64>,
) -> Option<OneEach> {
    let ours = ShapeIndex::of_part(here);
    let mut ours = ours.shapes().iter().filter(|s| had.lacks(s)).peekable();
    ours.peek()?;
    let mut theirs_have = Had::of(&ShapeIndex::of_part(theirs));
    // (every id: the branch of an `mc:AlternateContent` not drawn, too)
    every(theirs, &mut |element| {
        if local(element) == "cNvPr" {
            theirs_have.ids.extend(attr(element, "id").map(str::to_owned));
        }
    });
    let meeting: HashMap<*const Element, &Indexed> = ours
        .filter(|s| {
            let id = s.cnv_id.as_ref().is_some_and(|id| theirs_have.ids.contains(id));
            id || theirs_have.locals.contains(&s.local)
        })
        .filter_map(|s| Some((std::ptr::from_ref(properties_at(here, &s.path)?), s)))
        .collect();
    if meeting.is_empty() {
        return None;
    }
    let index = ShapeIndex::of_part(merged);
    let mut taken = taken(&index);
    taken.extend(theirs_have.ids.iter().filter_map(|id| id.parse::<u64>().ok()));
    let met: HashSet<Option<&str>> = meeting.values().map(|s| s.cnv_id.as_deref()).collect();
    let mut renaming = Renaming {
        own: HashSet::new(),
        shapes: BTreeMap::new(),
        ids: BTreeMap::new(),
    };
    let mut moved = Vec::new();
    for shape in index.shapes().iter().filter(|s| met.contains(&s.cnv_id.as_deref())) {
        let Some(nodes) = properties_nodes(merged, &shape.path) else {
            continue;
        };
        let Some(properties) = element_at(merged, &nodes) else {
            continue;
        };
        let Some(was) = meeting.get(&std::ptr::from_ref(properties)) else {
            continue;
        };
        let id = next(&taken);
        taken.insert(id);
        let mut with = with_attribute(properties, "id", &id.to_string());
        let address = if theirs_have.locals.contains(&was.local) || was.local.contains('#') {
            Some(id.to_string())
        } else if stamp(properties).is_none() && creation_id(properties).is_none() {
            Some(was.local.clone())
        } else {
            None
        };
        if let Some(address) = address {
            with = stamp_on(merged, &without_extensions(&with, &[STAMP_URI]), &address);
        }
        renaming.shapes.insert(nodes, with);
        if let Some(old) = &was.cnv_id {
            renaming.ids.entry(old.clone()).or_insert(id);
        }
        moved.push((was.local.clone(), shape.path.clone()));
    }
    every(here, &mut |element| {
        renaming.own.insert(std::ptr::from_ref(element));
    });
    let root = renaming.of(merged, &mut Vec::new())?;
    let index = ShapeIndex::of_part(&root);
    let now = |path: &[usize]| index.local_at(path).unwrap_or_default().to_owned();
    Some(OneEach {
        shapes: moved.into_iter().map(|(was, path)| (was, now(&path))).collect(),
        root,
        ids: renaming.ids,
    })
}

/// The id a shape renumbered takes: the highest of `taken` plus one; past what an id may be (`xsd:unsignedInt`), the lowest free from 2.
fn next(taken: &BTreeSet<u64>) -> u64 {
    let high = taken.last().copied().unwrap_or(1).saturating_add(1);
    if u32::try_from(high).is_ok() {
        return high;
    }
    (2..).find(|id| !taken.contains(id)).unwrap_or(high)
}

/// `visit` handed `element` and every element in it.
fn every(element: &Element, visit: &mut impl FnMut(&Element)) {
    visit(element);
    for child in element.child_elements() {
        every(child, visit);
    }
}

/// What [`one_each`] renames in a part.
struct Renaming {
    /// Every element of ours, by identity (their version's nodes are never ours: it was
    /// parsed on its own).
    own: HashSet<*const Element>,
    /// The `p:cNvPr` of each shape renumbered, as it is to be, by its place in the part.
    shapes: BTreeMap<Vec<usize>, Element>,
    /// The ids they had, and have.
    ids: BTreeMap<String, u64>,
}

impl Renaming {
    /// `element`, at the child-node places `at`, renamed; `None` where nothing in it is.
    fn of(&self, element: &Element, at: &mut Vec<usize>) -> Option<Element> {
        let made = self.shapes.get(at).cloned().or_else(|| self.referring(element));
        // (a shape's new `p:cNvPr` has a stamp of its own, and an icon's bond in it)
        let children = made.as_ref().unwrap_or(element).children();
        let mut nodes: Option<Vec<Node>> = None;
        for (k, node) in children.iter().enumerate() {
            let Some(child) = node.as_element() else { continue };
            at.push(k);
            let renamed = self.of(child, at);
            at.pop();
            if let Some(renamed) = renamed {
                let nodes = nodes.get_or_insert_with(|| children.to_vec());
                if let Some(slot) = nodes.get_mut(k) {
                    *slot = Node::Element(Arc::new(renamed));
                }
            }
        }
        match nodes {
            Some(nodes) => Some(
                made.as_ref()
                    .unwrap_or(element)
                    .with_children(Children::from_vec(nodes)),
            ),
            None => made,
        }
    }

    /// `element` naming what it named under its new id, where it is ours and names one
    /// renumbered: a reference, or the same shape in a branch that is not drawn.
    fn referring(&self, element: &Element) -> Option<Element> {
        let ids = references(element).filter_map(|name| Some((name, self.ids.get(attr(element, name)?)?)));
        let named = ids.fold(None, |made: Option<Element>, (name, id)| {
            Some(with_attribute(made.as_ref().unwrap_or(element), name, &id.to_string()))
        });
        named.filter(|_| self.own.contains(&std::ptr::from_ref(element)))
    }
}

#[cfg(test)]
mod tests;
