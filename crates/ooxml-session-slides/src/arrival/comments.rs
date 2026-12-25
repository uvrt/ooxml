//! Owns: another editor's review comments where their version lands (co-authoring refresh,
//! phase 4 CF-D3): the parts that hold comments and their authors taken in by comment
//! ([`ooxml_slides::comments::merge`]) -- the authors first, the ids of ours they rename
//! ([`Renames`]) followed in every comments part of ours -- then each slide whose comments
//! changed wired again once ([`ooxml_slides::comments::rewired`]: its relationship, its
//! declaration and the one `commentRel` extension naming it, whichever side made them); the
//! `commentRel` extension a comment added or removed writes in its slide's `p:extLst`
//! ([`rel_only`]), which is bookkeeping, not a change of the slide; and what a version changed
//! in each comments part ([`changes`]), by which a step of ours is handed back.
//!
//! Must not: decide what is handed back (the arrival does), or take in a part but a comments
//! or authors part and the slide bookkeeping that follows from it.

use super::{model, tree, Unlanded};
use crate::model::{DeckChange, DeckDoc, Landing, Merge};
use crate::sheet_patch;
use ooxml_opc::merge::{source_of, targeting};
use ooxml_opc::{Package, PartVersion};
use ooxml_session::{PartChange, PartContent};
use ooxml_slides::comments::merge::{authors_merged, Changes, Kind, Renames};
use ooxml_slides::comments::{anchors_following, is_comment_rel, rewired};
use ooxml_store::Txn;
use ooxml_xml::{Element, Node, Patch, Tree};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The kind of comments part `name` is, by its root theirs (else the base) has.
pub(super) fn kind_of(on: &Package, from: &Package, name: &str) -> Option<Kind> {
    tree(from, name)
        .or_else(|| tree(on, name))
        .and_then(|t| Kind::of(t.root()))
}

/// What `after` changed in each part of `parts` against `before` (threads and legacy
/// comments; authors change nothing that meets).
pub(super) fn changes(parts: &BTreeMap<String, Kind>, before: &Package, after: &Package) -> BTreeMap<String, Changes> {
    parts
        .iter()
        .filter(|(_, kind)| !kind.is_authors())
        .map(|(name, kind)| {
            let (b, a) = (tree(before, name), tree(after, name));
            let made = ooxml_slides::comments::merge::changes(
                *kind,
                b.as_ref().map(|t| &**t.root()),
                a.as_ref().map(|t| &**t.root()),
            );
            (name.clone(), made)
        })
        .filter(|(_, made)| !made.is_empty())
        .collect()
}

/// Whether `patch`, made on `tree` (a slide's), changes only the slide's `commentRel`
/// extension: inside one, or adding or removing such extensions (or an extension list of
/// nothing else) and the white space beside them.
pub(super) fn rel_only(tree: &Tree, patch: &Patch) -> bool {
    let mut at: &Element = tree.root();
    for &k in patch.parent().0.iter().skip(1) {
        if is_comment_rel(at) {
            return true;
        }
        let Some(Node::Element(next)) = at.children().get(k) else {
            return false;
        };
        at = next;
    }
    if is_comment_rel(at) {
        return true;
    }
    let bookkeeping = |node: &Node| match node {
        Node::Element(e) if is_comment_rel(e) => true,
        Node::Element(e) if ooxml_xml::view::local(e) == "extLst" => {
            e.child_elements().all(|c| is_comment_rel(c)) && e.child_elements().next().is_some()
        }
        Node::Text(text) => text.trim().is_empty(),
        _ => false,
    };
    let nodes: Vec<&Node> = patch.removed().iter().chain(patch.inserted()).collect();
    !nodes.is_empty() && nodes.into_iter().all(bookkeeping)
}

/// The slides relating to the comments part `name` in `package`.
fn slides_of(package: &Package, name: &str) -> BTreeSet<String> {
    targeting(package, name)
        .unwrap_or_default()
        .iter()
        .filter_map(|rels| source_of(rels))
        .map(|s| ooxml_opc::name::normalize(&s))
        .collect()
}

/// Whether the comments part `name`, which both added since the base, is one slide's on both
/// sides (`here`, theirs `from`): merged by comment, else ours moved out of the way.
pub(super) fn one_slides(here: &Package, from: &Package, name: &str) -> bool {
    slides_of(here, name) == slides_of(from, name)
}

/// The comments and authors parts `parts` taken in on `tx`'s head, given `on` (the base) and
/// `from` (their version): each theirs as it is where the part here is still the base's,
/// else merged by comment; the comments parts of ours not among them renamed where an
/// author of ours took theirs' id; and each slide whose threads changed wired again.
pub(super) fn landed(
    tx: &mut Txn<'_, DeckDoc>,
    on: &Package,
    from: &Package,
    parts: &BTreeMap<String, Kind>,
) -> Result<(), Unlanded> {
    let renames = merged_in(tx, on, from, parts)?;
    renamed_elsewhere(tx, parts, &renames)?;
    let mut slides = BTreeSet::new();
    for (name, _) in parts.iter().filter(|(_, k)| **k == Kind::Threads) {
        for package in [on, from, tx.doc().package()] {
            slides.extend(slides_of(package, name).into_iter().map(|s| (s, name.clone())));
        }
    }
    for (slide, part) in slides {
        let before = tx.doc().package().clone();
        if !before.has_part(&slide) {
            continue;
        }
        let after = rewired(&before, &slide, &part).map_err(refused)?;
        written(tx, &before, &after, &slide)?;
    }
    Ok(())
}

/// The comments of ours on a shape renumbered (`ids`: by slide, the ids before and after) still
/// on it on `tx`'s head: those `from`, their version, has not.
pub(super) fn following(
    tx: &mut Txn<'_, DeckDoc>,
    from: &Package,
    ids: &[(String, BTreeMap<String, u64>)],
) -> Result<(), Unlanded> {
    for (slide, ids) in ids {
        let followed = anchors_following(tx.doc().package(), from, slide, ids).map_err(refused)?;
        if let Some((part, tree)) = followed {
            let content = PartContent::Tree(tree);
            tx.write(DeckChange::Part(PartChange::Put { part, content }))?;
        }
    }
    Ok(())
}

/// A deck's error as the store's.
fn refused(error: ooxml_slides::SlidesError) -> ooxml_store::Error<DeckDoc> {
    match error {
        ooxml_slides::SlidesError::Package(error) => model(error),
        other => model(ooxml_opc::OpcError::Refused(other.to_string())),
    }
}

/// `parts` taken in on `tx`'s head, the authors first: theirs as it is where the part here
/// is still the base's (`on`'s), else merged by comment; the author ids of ours renamed, by
/// whether legacy.
fn merged_in(
    tx: &mut Txn<'_, DeckDoc>,
    on: &Package,
    from: &Package,
    parts: &BTreeMap<String, Kind>,
) -> Result<BTreeMap<bool, Renames>, Unlanded> {
    let mut renames: BTreeMap<bool, Renames> = BTreeMap::new();
    let ordered = parts
        .iter()
        .filter(|(_, k)| k.is_authors())
        .chain(parts.iter().filter(|(_, k)| !k.is_authors()));
    for (name, kind) in ordered {
        let here = tx.doc().package().part(name);
        let unchanged = match (on.part(name), here) {
            (Some(on), Some(here)) => on.same(here),
            (None, None) => true,
            _ => false,
        };
        let renaming = renames.get(&legacy(*kind)).filter(|r| !r.is_empty()).cloned();
        let theirs = tree(from, name);
        if unchanged && renaming.is_none() {
            let change = match theirs {
                Some(_) => DeckChange::Arrived {
                    part: name.clone(),
                    from: from.clone(),
                    landing: Landing::Theirs,
                },
                None if here.is_some() => DeckChange::Part(PartChange::Remove { part: name.clone() }),
                None => continue,
            };
            tx.write(change)?;
            continue;
        }
        if kind.is_authors() {
            if let Some(here) = tree(tx.doc().package(), name) {
                let (_, made) = authors_merged(*kind, &here, theirs.as_ref());
                renames.entry(legacy(*kind)).or_default().extend(made);
            }
        }
        tx.write(DeckChange::Merged(Merge::Comments {
            part: name.clone(),
            kind: *kind,
            base: tree(on, name),
            theirs,
            renames: Arc::new(renaming.unwrap_or_default()),
        }))?;
    }
    Ok(renames)
}

/// The comments of ours outside `parts` that name an author `renames` renames, renamed on
/// `tx`'s head.
fn renamed_elsewhere(
    tx: &mut Txn<'_, DeckDoc>,
    parts: &BTreeMap<String, Kind>,
    renames: &BTreeMap<bool, Renames>,
) -> Result<(), Unlanded> {
    for (legacy_kind, renaming) in renames.iter().filter(|(_, r)| !r.is_empty()) {
        let package = tx.doc().package().clone();
        for name in package.part_names() {
            if parts.contains_key(&name) || !name.ends_with(".xml") {
                continue;
            }
            let Some(here) = tree(&package, &name) else { continue };
            let Some(kind) = Kind::of(here.root()).filter(|k| !k.is_authors() && legacy(*k) == *legacy_kind) else {
                continue;
            };
            if !names_any(here.root(), renaming) {
                continue;
            }
            tx.write(DeckChange::Merged(Merge::Comments {
                part: name.clone(),
                kind,
                base: Some(here.clone()),
                theirs: Some(here),
                renames: Arc::new(renaming.clone()),
            }))?;
        }
    }
    Ok(())
}

/// Whether a modern (`false`) or legacy (`true`) part.
fn legacy(kind: Kind) -> bool {
    matches!(kind, Kind::Legacy | Kind::LegacyAuthors)
}

/// Whether an `authorId` in `root` is one `renames` names.
fn names_any(root: &Element, renames: &Renames) -> bool {
    ooxml_xml::view::attr(root, "authorId").is_some_and(|id| renames.contains_key(id))
        || root.child_elements().any(|e| names_any(e, renames))
}

/// What `after` changed against `before` (`tx`'s head) written on `tx`: the slide `slide` by
/// shape where it can be told so (its extensions are outside its shape tree), any other
/// part whole.
fn written(tx: &mut Txn<'_, DeckDoc>, before: &Package, after: &Package, slide: &str) -> Result<(), Unlanded> {
    for part in after.changed_parts(before) {
        if part == slide {
            if let (Some(old), Some(new)) = (tree(before, &part), tree(after, &part)) {
                if let Some(patches) = sheet_patch::patched(&part, &old, &new) {
                    for (patch, keys) in patches {
                        tx.write(DeckChange::Patched {
                            part: part.clone(),
                            patch,
                            keys: keys.into(),
                            restores: None,
                        })?;
                    }
                    continue;
                }
            }
        }
        let change = match after.part(&part) {
            Some(PartVersion::Bytes(bytes)) => PartChange::Put {
                part,
                content: PartContent::Bytes(Arc::clone(bytes)),
            },
            Some(_) => match tree(after, &part) {
                Some(tree) => PartChange::Put {
                    part,
                    content: PartContent::Tree(tree),
                },
                None => continue,
            },
            None => PartChange::Remove { part },
        };
        tx.write(DeckChange::Part(change))?;
    }
    Ok(())
}
