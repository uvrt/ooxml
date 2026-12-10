//! Owns: another editor's masters and layouts where their version lands (co-authoring
//! refresh, phase 4 CF-D3): a master's layout list (`p:sldLayoutIdLst`) merged by layout
//! ([`list_landed`], each entry told apart by the layout part its relationship names,
//! [`keyed`]) once the rest of the master came in by shape; a patch of theirs that changes only
//! that list ([`listing_only`]) is bookkeeping, never a change of the master that meets ours,
//! and the master's other patches are made without it ([`unlisted`]); and, once everything
//! landed, a master or layout id of ours that another entry holds too (both sides drew the next
//! id of the one space they share) renumbered as PowerPoint renumbers it ([`ids_renumbered`],
//! `ooxml_slides::layout_list::clashing`).
//!
//! Must not: decide what is handed back (the arrival does), or take in any part but the lists
//! and the ids in them.

use super::presentation::{by_entry, Entry};
use super::{tree, Unlanded};
use crate::model::{DeckChange, DeckDoc, DeckKey};
use ooxml_opc::name::normalize;
use ooxml_opc::Package;
use ooxml_session::{PartChange, PartContent};
use ooxml_slides::layout_list::{clashing, Clash};
use ooxml_store::Txn;
use ooxml_xml::view::{attr_ns, local};
use ooxml_xml::{Element, Node, NodePath, Patch, Tree};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A master's layout list.
pub(crate) const LAYOUT_LIST: &str = "sldLayoutIdLst";
/// The relationships namespace.
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The part each relationship of a part names, by relationship id.
pub(crate) type Targets = BTreeMap<String, String>;

/// The part each relationship of `part` in `package` names, by its id.
pub(crate) fn targets(package: &Package, part: &str) -> Targets {
    package
        .relationships(part)
        .map(|related| {
            related
                .iter()
                .filter_map(|r| Some((r.id.clone(), normalize(r.target_part.as_deref()?))))
                .collect()
        })
        .unwrap_or_default()
}

/// The entries of the master or layout list `list`, each keyed by the part its relationship
/// names in `targets` (else by its relationship id), `ours` where they are here's. Ours are
/// elements of their own: one alike to theirs (both drew the same id and relationship id)
/// may be the very element their version holds, which `ooxml_opc::merge::relinked` would
/// take for theirs and leave its relationship id as it is.
pub(crate) fn keyed(list: &Element, targets: &Targets, ours: bool) -> Vec<Entry> {
    list.child_elements()
        .map(|e| Entry {
            key: attr_ns(e, R, "id").map(|id| targets.get(id).cloned().unwrap_or_else(|| format!("#{id}"))),
            element: if ours {
                Arc::new(Element::clone(e))
            } else {
                Arc::clone(e)
            },
            ours,
        })
        .collect()
}

/// Whether `patch`, made on `tree` (a master's), changes only its layout list: inside it, or
/// adding or removing it (and the white space beside it).
pub(super) fn listing_only(tree: &Tree, patch: &Patch) -> bool {
    let root = tree.root();
    match patch.parent().0.as_slice() {
        [_] => {
            let nodes: Vec<&Node> = patch.removed().iter().chain(patch.inserted()).collect();
            let listing = |node: &Node| match node {
                Node::Element(e) => local(e) == LAYOUT_LIST,
                Node::Text(text) => text.trim().is_empty(),
                _ => false,
            };
            nodes.iter().any(|n| matches!(n, Node::Element(_))) && nodes.into_iter().all(listing)
        }
        [_, k, ..] => matches!(root.children().get(*k), Some(Node::Element(e)) if local(e) == LAYOUT_LIST),
        [] => false,
    }
}

/// `theirs` (a master's tree) with the base's layout list (`base`'s) in place of its own, or
/// `None` where their list is the base's: what their change of the master is without the
/// list, which merges by layout instead.
pub(super) fn unlisted(base: &Tree, theirs: &Tree) -> Option<Tree> {
    let (b, t) = (list_at(base.root()), list_at(theirs.root()));
    let root = theirs.root();
    let children = match (b, t) {
        (Some((_, b)), Some((_, t))) if **b == **t => return None,
        (None, None) => return None,
        (Some((_, b)), Some((k, _))) => root.children().splice(k..k + 1, vec![Node::Element(Arc::clone(b))])?,
        (None, Some((k, _))) => root.children().splice(k..k + 1, Vec::new())?,
        (Some((_, b)), None) => {
            let at = list_place(root);
            root.children().splice(at..at, vec![Node::Element(Arc::clone(b))])?
        }
    };
    Some(theirs.with_root(Arc::new(root.with_children(children))))
}

/// The layout list of the master `name` on `tx`'s head merged by layout ([`by_entry`]) with
/// theirs (`from`'s, made from the base `on`'s), written as one patch of the master's sheet.
///
/// # Errors
/// What the store refused.
pub(super) fn list_landed(tx: &mut Txn<'_, DeckDoc>, name: &str, on: &Package, from: &Package) -> Result<(), Unlanded> {
    let here_package = tx.doc().package().clone();
    let (Some(here), Some(theirs)) = (tree(&here_package, name), tree(from, name)) else {
        return Ok(());
    };
    let base = tree(on, name);
    let entries = |t: Option<&Tree>, targets: Targets, ours: bool| {
        t.and_then(|t| list_at(t.root()))
            .map(|(_, list)| keyed(list, &targets, ours))
            .unwrap_or_default()
    };
    let merged = by_entry(
        &entries(base.as_ref(), targets(on, name), false),
        &entries(Some(&here), targets(&here_package, name), true),
        &entries(Some(&theirs), targets(from, name), false),
    );
    let root = here.root();
    let at = list_at(root);
    let Some(shell) = at.map(|(_, l)| l).or_else(|| list_at(theirs.root()).map(|(_, l)| l)) else {
        return Ok(());
    };
    let children: Vec<Node> = merged.into_iter().map(|e| Node::Element(e.element)).collect();
    let made = Arc::new(shell.with_children(children.into_iter().collect()));
    let patch = match at {
        Some((_, old)) if **old == *made => return Ok(()),
        Some((k, old)) => Patch::splice(
            NodePath::root(),
            k,
            vec![Node::Element(Arc::clone(old))],
            vec![Node::Element(made)],
        ),
        None => Patch::splice(
            NodePath::root(),
            list_place(root),
            Vec::new(),
            vec![Node::Element(made)],
        ),
    };
    tx.write(DeckChange::Patched {
        part: name.to_owned(),
        patch,
        keys: Arc::from([DeckKey::Sheet(name.to_owned())]),
        restores: None,
    })?;
    Ok(())
}

/// Each master and layout id of ours on `tx`'s head (an entry neither the base `on` nor theirs
/// `from` lists) that another entry holds too, renumbered (`ooxml_slides::layout_list::clashing`):
/// the presentation part written, each master's list by a patch of its sheet; the parts
/// whose ids changed.
///
/// # Errors
/// What the store or the package refused.
pub(super) fn ids_renumbered(
    tx: &mut Txn<'_, DeckDoc>,
    presentation: &str,
    on: &Package,
    from: &Package,
) -> Result<Vec<String>, Unlanded> {
    let package = tx.doc().package().clone();
    let mut kept = BTreeSet::new();
    for side in [on, from] {
        kept.extend(listed(side, presentation));
    }
    let clashes = clashing(&package, presentation, &kept).map_err(super::model)?;
    if clashes.is_empty() {
        return Ok(Vec::new());
    }
    // the clashes by the list that holds them
    let mut by_list: BTreeMap<(&str, &str), Vec<&Clash>> = BTreeMap::new();
    for clash in &clashes {
        by_list
            .entry((clash.owner.as_str(), clash.list))
            .or_default()
            .push(clash);
    }
    for ((owner, name), clashes) in by_list {
        let Some(tree) = tree(&package, owner) else { continue };
        let root = tree.root();
        let Some((k, list)) = root
            .children()
            .iter()
            .enumerate()
            .find_map(|(k, n)| n.as_element().filter(|e| local(e) == name).map(|e| (k, e)))
        else {
            continue;
        };
        let renamed = renamed(list, &clashes);
        if owner == presentation {
            let children = root.children().splice(k..k + 1, vec![Node::Element(Arc::new(renamed))]);
            let Some(children) = children else { continue };
            let made = tree.with_root(Arc::new(root.with_children(children)));
            tx.write(DeckChange::Part(PartChange::Put {
                part: owner.to_owned(),
                content: PartContent::Tree(made),
            }))?;
        } else {
            tx.write(DeckChange::Patched {
                part: owner.to_owned(),
                patch: Patch::splice(
                    NodePath::root(),
                    k,
                    vec![Node::Element(Arc::clone(list))],
                    vec![Node::Element(Arc::new(renamed))],
                ),
                keys: Arc::from([DeckKey::Sheet(owner.to_owned())]),
                restores: None,
            })?;
        }
    }
    let mut parts: Vec<String> = clashes.into_iter().map(|c| c.target).collect();
    parts.dedup();
    Ok(parts)
}

/// The master and layout entries of `package` as (the part each names, its id).
fn listed(package: &Package, presentation: &str) -> Vec<(String, u64)> {
    ooxml_slides::layout_list::template_ids(package, presentation)
        .map(|ids| ids.into_iter().map(|e| (e.target, e.id)).collect())
        .unwrap_or_default()
}

/// The list `list` with each clash's entry given its new id.
fn renamed(list: &Element, clashes: &[&Clash]) -> Element {
    let children: Vec<Node> = list
        .children()
        .iter()
        .enumerate()
        .map(|(k, node)| match (node, clashes.iter().find(|c| c.place == k)) {
            (Node::Element(e), Some(clash)) => {
                let mut head = (**e.head()).clone();
                let mut attributes = head.attributes.to_vec();
                if let Some(a) = attributes.iter_mut().find(|a| a.name.is(None, "id")) {
                    a.value = Arc::from(clash.is.to_string().as_str());
                }
                head.attributes = attributes.into();
                Node::Element(Arc::new(e.with_head(head)))
            }
            (other, _) => other.clone(),
        })
        .collect();
    list.with_children(children.into_iter().collect())
}

/// The layout list of a master's root, with its place among the root's children.
fn list_at(root: &Element) -> Option<(usize, &Arc<Element>)> {
    root.children()
        .iter()
        .enumerate()
        .find_map(|(k, n)| n.as_element().filter(|e| local(e) == LAYOUT_LIST).map(|e| (k, e)))
}

/// Where a master without a layout list takes one: after its colour map, else after its
/// common slide data (0.1's `_list_layout`).
fn list_place(root: &Element) -> usize {
    let after = |name: &str| {
        root.children()
            .iter()
            .position(|n| n.as_element().is_some_and(|e| local(e) == name))
    };
    after("clrMap").or_else(|| after("cSld")).map_or(0, |k| k + 1)
}
