//! Owns: which of a deck's keys a change writes beside the parts and shapes it names, and what two
//! versions hold under them: the parts named with an extension, the tags parts, the parts
//! relationships lead to, and the cells a slide's icons are tied to.
//!
//! Must not: apply a change.

use super::{DeckChange, DeckKey, Landing, Merge};
use ooxml_opc::name::normalize;
use ooxml_opc::{Package, Relationships};
use ooxml_session::{PartChange, PartContent};
use ooxml_slides::cell_bond::{bonds_on, CellBond};
use ooxml_store::KeySet;
use ooxml_xml::{Limits, Tree};

/// The parts of `package` named with `extension` ([`DeckKey::Named`]).
pub(super) fn named(package: &Package, extension: &str) -> Vec<String> {
    package
        .part_names()
        .into_iter()
        .filter(|p| ooxml_opc::release::extension_of(p).as_deref() == Some(extension))
        .collect()
}

/// The cells `part`'s shapes are tied to, by table, row and column ([`DeckKey::Tied`]).
pub(super) fn ties(package: &Package, part: &str) -> Vec<(u64, u64, u64)> {
    let tree = package.tree(part).ok().flatten();
    let bonds = tree.map(|tree| bonds_on(tree.root()));
    let cell = |bond: CellBond| (bond.table, bond.row, bond.column);
    bonds.into_iter().flatten().map(cell).collect()
}

/// Whether `part` is a tags part ([`DeckKey::Tags`]), or a tags part's relationships.
pub(super) fn is_tags(part: &str) -> bool {
    normalize(part).starts_with("ppt/tags/")
}

/// The [`DeckKey::Named`], [`DeckKey::NamedGone`] and [`DeckKey::Tags`] keys `change` writes: by the name of
/// each part it puts (named), or may take away (named and gone). A sheet part patched, the
/// ledger and the app's base name no part anew.
pub(super) fn names(change: &DeckChange, into: &mut KeySet<DeckKey>) {
    let mut name = |part: &str, gone: bool| {
        if is_tags(part) {
            into.insert(DeckKey::Tags);
        }
        if let Some(extension) = ooxml_opc::release::extension_of(part) {
            if gone {
                into.insert(DeckKey::NamedGone(extension.clone()));
            }
            into.insert(DeckKey::Named(extension));
        }
    };
    match change {
        DeckChange::Part(PartChange::Put { part, .. }) => name(part, false),
        DeckChange::Part(change) => name(&change.part(), true),
        DeckChange::Arrived {
            landing: Landing::Shapes { .. },
            ..
        }
        | DeckChange::Patched { .. }
        | DeckChange::Seen(_)
        | DeckChange::AppBase(_) => {}
        DeckChange::Arrived { part, .. } => name(part, true),
        DeckChange::Merged(merge) => {
            for part in merge.parts() {
                name(&part, true);
            }
        }
        DeckChange::Restore { parts, .. } => {
            for part in parts {
                name(part, true);
            }
        }
    }
}

/// The [`DeckKey::Referenced`] keys `change` writes: each part a relationships part it
/// writes whole relates to, as the change puts it (a part put, restored, or taken in from
/// another editor's version). A relationships part only: no other part's content is read.
pub(super) fn referenced(change: &DeckChange, into: &mut KeySet<DeckKey>) {
    let mut relates = |rels: &str, held: Option<&Package>, tree: Option<&Tree>| {
        let Some(source) = ooxml_opc::name::rels_owner(&normalize(rels)) else {
            return;
        };
        let relationships = match (tree, held) {
            (Some(tree), _) => Relationships::of(&source, tree.root()),
            (None, Some(package)) => package.relationships(&source).unwrap_or_default(),
            (None, None) => return,
        };
        for target in relationships.iter().filter_map(|r| r.target_part.clone()) {
            into.insert(DeckKey::Referenced(target));
        }
    };
    match change {
        DeckChange::Part(PartChange::Put { part, content }) => match content {
            PartContent::Tree(tree) => relates(part, None, Some(tree)),
            PartContent::Bytes(bytes) => {
                if let Ok(tree) = ooxml_xml::parse(bytes, &Limits::default()) {
                    relates(part, None, Some(&tree));
                }
            }
        },
        DeckChange::Part(PartChange::Restore { part, from }) => relates(part, Some(from), None),
        DeckChange::Part(PartChange::Remove { .. }) | DeckChange::Patched { .. } | DeckChange::Seen(_) => {}
        DeckChange::Arrived { part, from, landing } => match landing {
            Landing::Tree(tree) => relates(part, None, Some(tree)),
            _ => relates(part, Some(from), None),
        },
        DeckChange::Merged(Merge::Relinked { part, theirs, .. }) => relates(part, None, Some(theirs)),
        DeckChange::Merged(Merge::Moved { from, to, .. }) => {
            into.insert(DeckKey::Referenced(normalize(from)));
            into.insert(DeckKey::Referenced(normalize(to)));
        }
        DeckChange::Merged(_) | DeckChange::AppBase(_) => {}
        DeckChange::Restore { parts, from } => {
            for part in parts {
                relates(part, Some(from), None);
            }
        }
    }
}
