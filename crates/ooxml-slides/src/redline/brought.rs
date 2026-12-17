//! Owns: the templates a removed slide's copy brought into the deck -- a layout the deck lacked,
//! a master with its theme, a notes master where the deck had none -- marked as the copy's
//! ([`marked`]: the template tag [`super::REDLINE_TAG`]), and released again once the copies
//! are taken out and no slide is left on them ([`without_unused`]): a deck cleaned of its
//! copies holds no template only they used.
//!
//! Must not: release a template the deck had before the copy (one without the tag), or one a
//! slide is still on.

use super::REDLINE_TAG;
use crate::new_parts::{R, REL};
use crate::provenance::tags::{slide_stored, slide_value};
use crate::{Deck, SlidesError};
use ooxml_opc::release::release;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::attr_ns;
use std::collections::BTreeSet;
use std::sync::Arc;

/// Where the templates' parts are, by kind: each folder, the list its owner names them in,
/// and its entries' name. Masters before layouts: a master released takes its layouts.
const KINDS: [(&str, &str, &str); 3] = [
    ("ppt/slideMasters/", "sldMasterIdLst", "sldMasterId"),
    ("ppt/notesMasters/", "notesMasterIdLst", "notesMasterId"),
    ("ppt/slideLayouts/", "sldLayoutIdLst", "sldLayoutId"),
];

/// What a brought template's tag holds.
const BROUGHT: &str = "brought";

/// The template parts of `package`: its layouts, masters and notes masters.
pub(super) fn templates(package: &Package) -> BTreeSet<String> {
    package
        .part_names()
        .into_iter()
        .filter(|name| {
            KINDS.iter().any(|(folder, ..)| name.starts_with(folder))
                && name.ends_with(".xml")
                && !name.contains("/_rels/")
        })
        .collect()
}

/// `package` with each template not in `before` (brought by a copy just made) tagged as the
/// copy's.
///
/// # Errors
/// A template that is not XML.
pub(super) fn marked(package: Package, before: &BTreeSet<String>) -> Result<Package, SlidesError> {
    let mut out = package;
    for part in templates(&out).difference(before) {
        if let Some(tagged) = slide_stored(&out, part, REDLINE_TAG, Some(BROUGHT))?.package {
            out = tagged;
        }
    }
    Ok(out)
}

/// `package` without the templates a copy brought that no slide is on any more.
///
/// # Errors
/// A deck that cannot be read; the package's.
pub(super) fn without_unused(package: Package, presentation: &str) -> Result<Package, SlidesError> {
    let mut out = package;
    for (folder, list, entry) in KINDS {
        let deck = Deck::read(out.clone())?;
        let mut used: BTreeSet<String> = BTreeSet::new();
        for slide in deck.slides() {
            used.extend(slide.layout.clone());
            used.extend(slide.master.clone());
            if let Some(master) = slide.notes.as_deref().and_then(|n| deck.notes_master_of(n)) {
                used.insert(master.to_owned());
            }
        }
        let gone: Vec<String> = templates(&out)
            .into_iter()
            .filter(|part| part.starts_with(folder) && !used.contains(part))
            .filter(|part| slide_value(&out, part, REDLINE_TAG).is_ok_and(|v| v.as_deref() == Some(BROUGHT)))
            .collect();
        for part in gone {
            let owner = match list {
                "sldLayoutIdLst" => owner_master(&out, &part)?,
                _ => Some(presentation.to_owned()),
            };
            if let Some(owner) = owner {
                out = without_entry(&out, &owner, list, entry, &part)?;
            }
        }
    }
    Ok(out)
}

/// The master the layout `part` is on.
fn owner_master(package: &Package, part: &str) -> Result<Option<String>, SlidesError> {
    let rels = package.relationships(part)?;
    let found = rels
        .targets_of_type(&format!("{REL}slideMaster"))
        .find(|p| package.has_part(p))
        .map(str::to_owned);
    Ok(found)
}

/// `package` with `owner`'s list `list` no longer naming `target` (its `entry` taken out),
/// its relationship to it released with whatever only that led to.
pub(super) fn without_entry(
    package: &Package,
    owner: &str,
    list: &str,
    entry: &str,
    target: &str,
) -> Result<Package, SlidesError> {
    let rels = package.relationships(owner)?;
    let Some(rel_id) = rels
        .iter()
        .find(|r| r.target_part.as_deref() == Some(target))
        .map(|r| r.id.clone())
    else {
        return Ok(package.clone());
    };
    let Some(tree) = package.tree(owner)? else {
        return Ok(package.clone());
    };
    let mut root = Owned::open(tree.root());
    if let Some(items) = root.place(list).and_then(|at| root.at(at)) {
        let found = items.places(entry).into_iter().find(|k| {
            items
                .read(*k)
                .is_some_and(|e| attr_ns(&e, R, "id") == Some(rel_id.as_str()))
        });
        if let Some(k) = found {
            items.remove(k);
        }
    }
    let out = package.with_tree(owner, tree.with_root(Arc::new(root.close())))?;
    Ok(release(&out, owner, &[rel_id])?.package)
}
