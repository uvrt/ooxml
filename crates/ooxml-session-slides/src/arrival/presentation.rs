//! Owns: the presentation part merged where another editor's version lands (co-authoring
//! refresh, phase 4 CF-D1): three ways, from the version their save was made from (the base),
//! theirs, and the part here. Each root attribute and each child is theirs where they changed
//! it, else as it is here; the slide list (`p:sldIdLst`) is merged by slide and the master
//! list (`p:sldMasterIdLst`, phase 4 CF-D3) by master ([`by_entry`]) -- theirs and ours both
//! kept (theirs first where both added entries at one place), the order of whichever side
//! did not reorder the base's entries; a `sldId` of ours that theirs gives another slide
//! drawn anew (a master's id clashing is renumbered once everything landed,
//! `super::templates`). And what a version changed in the part ([`changed`]), by which a step
//! of ours that changed what theirs changed is handed back: adding to a list is not a change
//! that meets, reordering what both have is.
//!
//! Must not: decide what is handed back (the arrival does), or read another part: the
//! relationships the lists name are merged by `ooxml_opc::merge`, and the masters' entries
//! are told apart by the parts their relationships name, which the caller gives
//! ([`Targets`]).

use super::templates::{keyed, Targets};
use ooxml_xml::view::{attr, local};
use ooxml_xml::{Attribute, Element, Node, Tree};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The slide list.
const SLIDE_LIST: &str = "sldIdLst";
/// The master list.
const MASTER_LIST: &str = "sldMasterIdLst";
/// The key [`changed`] names a change of the base's slides' order by.
const ORDER: &str = "order";
/// The key [`changed`] names a change of the base's masters' order by.
const MASTER_ORDER: &str = "masterOrder";

/// The part merged where it lands.
#[derive(Debug)]
pub(crate) struct Merged {
    /// The part.
    pub(crate) tree: Tree,
    /// Each `sldId` of ours drawn anew, as (was, is).
    pub(crate) renumbered: Vec<(u32, u32)>,
}

/// One entry of a list merged by entry ([`by_entry`]): what tells it apart on the three
/// sides, and whose it is.
#[derive(Clone)]
pub(crate) struct Entry {
    /// Its key: a slide's `sldId`, the part a master's or layout's relationship names.
    pub(crate) key: Option<String>,
    /// The entry.
    pub(crate) element: Arc<Element>,
    /// Whether it is here's (ours), not the base's or theirs.
    pub(crate) ours: bool,
}

/// The parts the master list's relationships name, on each side.
pub(crate) struct Masters<'a> {
    /// The base's.
    pub(crate) base: &'a Targets,
    /// Here's.
    pub(crate) here: &'a Targets,
    /// Theirs.
    pub(crate) theirs: &'a Targets,
}

/// `here`, the part where theirs lands, merged with `theirs` (made from `base`). `fresh`
/// draws a `sldId` none of the ids it is given holds; `masters` tells the masters apart.
pub(crate) fn merged(
    here: &Tree,
    base: Option<&Tree>,
    theirs: &Tree,
    masters: &Masters<'_>,
    fresh: &mut dyn FnMut(&BTreeSet<u32>) -> Option<u32>,
) -> Merged {
    let (h, t) = (here.root(), theirs.root());
    let b = base.map(Tree::root);
    let mut renumbered = Vec::new();
    let mut head = (**t.head()).clone();
    head.attributes = attributes(b.map(|b| b.attributes()), h.attributes(), t.attributes()).into();
    let mut namespaces = t.namespaces().to_vec();
    for declared in h.namespaces() {
        if !namespaces.iter().any(|n| n.prefix == declared.prefix) {
            namespaces.push(declared.clone());
        }
    }
    head.namespaces = namespaces.into();
    let mut kids: Vec<Arc<Element>> = Vec::new();
    for theirs_child in t.child_elements() {
        let name = local(theirs_child);
        let here_child = named(h, name);
        let base_child = b.and_then(|b| named(b, name));
        if name == SLIDE_LIST {
            let list = slide_list(
                base_child,
                here_child,
                Some(theirs_child),
                theirs_child,
                fresh,
                &mut renumbered,
            );
            kids.push(list);
            continue;
        }
        if name == MASTER_LIST {
            kids.push(master_list(base_child, here_child, theirs_child, masters));
            continue;
        }
        if same(base_child, Some(theirs_child)) {
            kids.extend(here_child.cloned());
        } else {
            kids.push(Arc::clone(theirs_child));
        }
    }
    // the children ours added (neither the base nor theirs has one so named), each after the
    // child before it here
    let mut before: Option<&str> = None;
    for here_child in h.child_elements() {
        let name = local(here_child);
        let added = named(t, name).is_none() && b.is_none_or(|b| named(b, name).is_none());
        if added {
            let made = if name == SLIDE_LIST {
                slide_list(None, Some(here_child), None, here_child, fresh, &mut renumbered)
            } else {
                Arc::clone(here_child)
            };
            let at = before
                .and_then(|p| kids.iter().position(|k| local(k) == p))
                .map_or(0, |i| i + 1);
            kids.insert(at, made);
        }
        before = Some(name);
    }
    if !renumbered.is_empty() {
        kids = kids
            .into_iter()
            .map(|kid| {
                let theirs_kid = t.child_elements().any(|e| Arc::ptr_eq(e, &kid));
                if local(&kid) == "extLst" && !theirs_kid {
                    Arc::new(renamed_ids(&kid, &renumbered))
                } else {
                    kid
                }
            })
            .collect();
    }
    let children: Vec<Node> = kids.into_iter().map(Node::Element).collect();
    let root = Element::from_head(Arc::new(head), children.into_iter().collect());
    Merged {
        tree: theirs.with_root(Arc::new(root)),
        renumbered,
    }
}

/// What a version changed in the part against `before`: each root attribute and child it
/// changed (by name), and [`ORDER`] or [`MASTER_ORDER`] where it moved the slides or the
/// masters both have (an entry added or removed is not a change that meets).
pub(crate) fn changed(before: Option<&Tree>, after: Option<&Tree>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let (b, a) = (before.map(Tree::root), after.map(Tree::root));
    let attributes_of = |e: Option<&Arc<Element>>| e.map(|e| e.attributes().to_vec()).unwrap_or_default();
    let (ab, aa) = (attributes_of(b), attributes_of(a));
    for attribute in ab.iter().chain(&aa) {
        let find = |list: &[Attribute]| list.iter().find(|x| x.name == attribute.name).map(|x| x.value.clone());
        if find(&ab) != find(&aa) {
            out.insert(format!("@{}", attribute.name.local()));
        }
    }
    let names: BTreeSet<&str> = b
        .into_iter()
        .chain(a)
        .flat_map(|e| e.child_elements().map(|c| local(c)))
        .collect();
    for name in names {
        let (bc, ac) = (b.and_then(|e| named(e, name)), a.and_then(|e| named(e, name)));
        if name == SLIDE_LIST || name == MASTER_LIST {
            if reordered(&ids(bc), &ids(ac)) {
                out.insert(if name == SLIDE_LIST { ORDER } else { MASTER_ORDER }.to_owned());
            }
        } else if !same(bc, ac) {
            out.insert(name.to_owned());
        }
    }
    out
}

/// The attributes three ways: theirs where they changed one, else here's.
fn attributes(base: Option<&[Attribute]>, here: &[Attribute], theirs: &[Attribute]) -> Vec<Attribute> {
    let in_base = |a: &Attribute| base.and_then(|b| b.iter().find(|x| x.name == a.name));
    let mut out = Vec::new();
    for t in theirs {
        let unchanged = in_base(t).is_some_and(|b| b.value == t.value);
        if unchanged {
            // ours as it is here (gone where ours removed it)
            out.extend(here.iter().find(|h| h.name == t.name).cloned());
        } else {
            out.push(t.clone());
        }
    }
    // ours added (theirs removing one the base had wins)
    out.extend(
        here.iter()
            .filter(|h| in_base(h).is_none() && !theirs.iter().any(|t| t.name == h.name))
            .cloned(),
    );
    out
}

/// The slide list merged by slide ([`by_entry`]), a `sldId` of ours that theirs gives another
/// slide drawn anew.
fn slide_list(
    base: Option<&Arc<Element>>,
    here: Option<&Arc<Element>>,
    theirs: Option<&Arc<Element>>,
    shell: &Element,
    fresh: &mut dyn FnMut(&BTreeSet<u32>) -> Option<u32>,
    renumbered: &mut Vec<(u32, u32)>,
) -> Arc<Element> {
    let entries = |list: Option<&Arc<Element>>, ours: bool| -> Vec<Entry> {
        list.into_iter()
            .flat_map(|l| l.child_elements())
            .map(|e| Entry {
                key: number(e).map(|n| n.to_string()),
                element: Arc::clone(e),
                ours,
            })
            .collect()
    };
    let (b, t) = (entries(base, false), entries(theirs, false));
    let mut out = by_entry(&b, &entries(here, true), &t);
    let base_ids: BTreeSet<Option<u32>> = b.iter().map(|e| number(&e.element)).collect();
    let theirs_ids: BTreeSet<u32> = t.iter().filter_map(|e| number(&e.element)).collect();
    let mut taken: BTreeSet<u32> = out.iter().filter_map(|e| number(&e.element)).collect();
    for entry in out.iter_mut().filter(|e| e.ours) {
        let id = number(&entry.element);
        if base_ids.contains(&id) {
            continue;
        }
        let Some(id) = id.filter(|id| theirs_ids.contains(id)) else {
            continue;
        };
        let Some(new) = fresh(&taken) else { continue };
        taken.insert(new);
        renumbered.push((id, new));
        entry.element = Arc::new(with_id(&entry.element, new));
    }
    let children: Vec<Node> = out.into_iter().map(|e| Node::Element(e.element)).collect();
    Arc::new(shell.with_children(children.into_iter().collect()))
}

/// The master list merged by master ([`by_entry`]), each entry told apart by the master its
/// relationship names.
fn master_list(
    base: Option<&Arc<Element>>,
    here: Option<&Arc<Element>>,
    theirs: &Arc<Element>,
    masters: &Masters<'_>,
) -> Arc<Element> {
    let side = |list: Option<&Arc<Element>>, targets: &Targets, ours: bool| {
        list.map(|l| keyed(l, targets, ours)).unwrap_or_default()
    };
    let entries = by_entry(
        &side(base, masters.base, false),
        &side(here, masters.here, true),
        &side(Some(theirs), masters.theirs, false),
    );
    let children: Vec<Node> = entries.into_iter().map(|e| Node::Element(e.element)).collect();
    Arc::new(theirs.with_children(children.into_iter().collect()))
}

/// Three lists of entries -- the base's, here's (ours) and theirs -- merged by entry (by
/// [`Entry::key`]): an entry of the base either side removed is gone, one both keep is
/// theirs, each side's additions are kept, each after the entry before it on its side
/// (theirs first where both added at one place), in the order of whichever side did not
/// reorder the base's entries (theirs where both did).
pub(crate) fn by_entry(b: &[Entry], h: &[Entry], t: &[Entry]) -> Vec<Entry> {
    let base_keys: BTreeSet<Option<&str>> = b.iter().map(|e| e.key.as_deref()).collect();
    let in_base = |e: &Entry| base_keys.contains(&e.key.as_deref());
    let has = |list: &[Entry], key: &Option<String>| list.iter().any(|e| e.key == *key);
    let keys = |list: &[Entry]| -> Vec<Option<String>> { list.iter().map(|e| e.key.clone()).collect() };
    // the side whose order of the base's entries is kept: ours where only ours reordered
    let ours_order = !reordered(&keys(b), &keys(t)) && reordered(&keys(b), &keys(h));
    let (skeleton, other) = if ours_order { (h, t) } else { (t, h) };
    let mut out: Vec<Entry> = skeleton
        .iter()
        .filter(|e| !in_base(e) || has(other, &e.key))
        .map(|e| {
            // a base entry both keep: theirs
            match t.iter().find(|x| in_base(e) && x.key == e.key) {
                Some(x) => x.clone(),
                None => e.clone(),
            }
        })
        .collect();
    // the other side's additions, each after the entry before it there
    for (i, added) in other.iter().enumerate().filter(|(_, e)| !in_base(e)) {
        let after = other.get(..i).unwrap_or_default().iter().rev().find_map(|p| {
            out.iter()
                .position(|o| o.key == p.key && (in_base(p) || o.ours == p.ours))
        });
        // where both added entries at one place, theirs come first
        let mut at = after.map_or(0, |a| a + 1);
        while added.ours && out.get(at).is_some_and(|o| !o.ours && !in_base(o)) {
            at += 1;
        }
        out.insert(at, added.clone());
    }
    out
}

/// Whether `after` moved the entries both lists have.
fn reordered<T: PartialEq + Clone>(before: &[T], after: &[T]) -> bool {
    let common = |of: &[T], other: &[T]| -> Vec<T> { of.iter().filter(|i| other.contains(i)).cloned().collect() };
    common(before, after) != common(after, before)
}

/// A slide or master list's ids, in order.
fn ids(list: Option<&Arc<Element>>) -> Vec<u32> {
    list.into_iter()
        .flat_map(|l| l.child_elements())
        .filter_map(|e| number(e))
        .collect()
}

/// An entry's id (`@id`).
fn number(e: &Element) -> Option<u32> {
    attr(e, "id").and_then(|v| v.parse().ok())
}

/// The first child named `name`.
fn named<'a>(e: &'a Element, name: &str) -> Option<&'a Arc<Element>> {
    e.child_elements().find(|c| local(c) == name)
}

/// Whether two children are alike.
fn same(a: Option<&Arc<Element>>, b: Option<&Arc<Element>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || **a == **b,
        _ => false,
    }
}

/// `e` with its `@id` (no namespace) `id`.
fn with_id(e: &Element, id: u32) -> Element {
    let mut head = (**e.head()).clone();
    let mut attributes = head.attributes.to_vec();
    if let Some(a) = attributes.iter_mut().find(|a| a.name.is(None, "id")) {
        a.value = Arc::from(id.to_string().as_str());
    }
    head.attributes = attributes.into();
    e.with_head(head)
}

/// `e` with every `sldId` element below it named by a renumbered id given its new one (a
/// section's list).
fn renamed_ids(e: &Element, renumbered: &[(u32, u32)]) -> Element {
    let children: Vec<Node> = e
        .children()
        .iter()
        .map(|node| match node {
            Node::Element(c) => {
                let renamed = renamed_ids(c, renumbered);
                let renamed = match number(&renamed) {
                    Some(id) if local(c) == "sldId" => match renumbered.iter().find(|(was, _)| *was == id) {
                        Some((_, new)) => with_id(&renamed, *new),
                        None => renamed,
                    },
                    _ => renamed,
                };
                Node::Element(Arc::new(renamed))
            }
            other => other.clone(),
        })
        .collect();
    e.with_children(children.into_iter().collect())
}
