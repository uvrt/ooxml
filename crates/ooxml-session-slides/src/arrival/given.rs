//! Owns: which addresses given here name another editor's shape, slide or layout once their
//! version landed ([`pairs`]), each with what it was given for goes by now: ours that landed
//! under another id ([`Landed`]), and those of ours no longer there (undone, deleted, handed
//! back) whose id theirs brought anew. What was given is what the deck's ledger says was here
//! or handed out; in doubt (a shape of theirs deleted and back) an address counts as another's.
//!
//! Must not: renumber anything (the arrival does), or word a refusal (`ooxml_slides::given`).

use super::tree;
use crate::model::DeckDoc;
use ooxml_opc::name::normalize;
use ooxml_opc::Package;
use ooxml_slides::ids::TEMPLATE_ID_BASE;
use ooxml_slides::layout_list::template_ids;
use ooxml_slides::{Deck, LedgerKey, ShapeIndex};
use ooxml_xml::view::{attr, elements, local};
use std::collections::{BTreeMap, BTreeSet};

/// What of ours landed under another name.
#[derive(Debug, Default)]
pub(super) struct Landed {
    /// Each part of ours moved: its name before, and after.
    pub(super) moved: BTreeMap<String, String>,
    /// Each shape of ours given another address: its part, and its local id before and after.
    pub(super) shapes: Vec<(String, String, String)>,
    /// The parts with a shape of ours renumbered, each with those ids (`cNvPr@id`) before and after.
    pub(super) ids: Vec<(String, BTreeMap<String, u64>)>,
}

impl Landed {
    /// The shapes of ours renumbered in `part` (none: `None`).
    pub(super) fn met(&mut self, part: &str, met: Option<super::Met>) {
        if let Some(super::Met { shapes, ids }) = met {
            let shapes = shapes.into_iter().map(|(was, now)| (part.to_owned(), was, now));
            self.shapes.extend(shapes);
            self.ids.push((part.to_owned(), ids));
        }
    }
}

/// A sheet of a deck.
#[derive(Clone)]
struct At {
    /// Its address (`s:257`, `L12`).
    address: String,
    /// What a shape's address on it starts with (`257`).
    sheet: String,
    /// Its id.
    id: u64,
    key: LedgerKey,
}

/// Each slide, layout and master of `package` with an address, by its part.
fn sheets(package: &Package) -> BTreeMap<String, At> {
    let Ok(deck) = Deck::read(package.clone()) else {
        return BTreeMap::new();
    };
    let mut out: BTreeMap<String, At> = deck
        .slides()
        .iter()
        .map(|slide| {
            let at = At {
                address: format!("s:{}", slide.id),
                sheet: slide.id.to_string(),
                id: slide.id.into(),
                key: LedgerKey::Slide(slide.id),
            };
            (normalize(&slide.part), at)
        })
        .collect();
    for entry in template_ids(package, deck.presentation()).unwrap_or_default() {
        let Some(n) = entry
            .id
            .checked_sub(TEMPLATE_ID_BASE)
            .filter(|_| !entry.target.is_empty())
        else {
            continue;
        };
        let letter = if entry.list == "sldMasterIdLst" { 'M' } else { 'L' };
        let address = format!("{letter}{n}");
        let part = normalize(&entry.target);
        let at = At {
            sheet: address.clone(),
            address,
            id: entry.id,
            key: LedgerKey::Part(part.clone()),
        };
        out.insert(part, at);
    }
    out
}

/// The addresses given before their version `from` (made from `on`) landed on `before` as
/// `after`, its parts `changed`, that no longer name what they were given for: each with that
/// one's address now, `None` where it has none.
pub(super) fn pairs(
    (before, after): (&DeckDoc, &DeckDoc),
    (on, from): (&Package, &Package),
    changed: &BTreeSet<&str>,
    landed: &Landed,
) -> BTreeMap<String, Option<String>> {
    let mut out = BTreeMap::new();
    let (was, now) = (sheets(before.package()), sheets(after.package()));
    let (base, theirs) = (sheets(on), sheets(from));
    for (part, at) in &was {
        let there = now.get(landed.moved.get(part).unwrap_or(part));
        if let Some(there) = there.filter(|there| there.address != at.address) {
            out.insert(at.address.clone(), Some(there.address.clone()));
        }
    }
    for (part, before, after) in &landed.shapes {
        if let Some(at) = was.get(part).filter(|_| before != after) {
            let sheet = now.get(part).unwrap_or(at);
            out.insert(
                format!("{}.{before}", at.sheet),
                Some(format!("{}.{after}", sheet.sheet)),
            );
        }
    }
    let had: BTreeMap<&str, &String> = base.iter().map(|(part, at)| (at.address.as_str(), part)).collect();
    let here: BTreeSet<&str> = was.values().map(|at| at.address.as_str()).collect();
    for (part, at) in &theirs {
        let known = had.get(at.address.as_str());
        let new = match (known, &at.key) {
            (None, _) => true,
            // an id PowerPoint gave again (it reuses a deleted slide's, the highest)
            (Some(old), LedgerKey::Slide(_)) => {
                let made = |package, part| creation(package, part);
                matches!((made(on, old), made(from, part)), (Some(old), Some(new)) if old != new)
            }
            (Some(_), LedgerKey::Part(_)) => false,
        };
        let given = || {
            here.contains(at.address.as_str())
                || match &at.key {
                    LedgerKey::Slide(id) => before.seen().had_slide(*id).unwrap_or(true),
                    LedgerKey::Part(_) => before.seen().added().templates.contains(&at.id),
                }
        };
        if new && given() {
            out.entry(at.address.clone()).or_insert(None);
        } else if let Some(old) = known.filter(|_| !new && changed.contains(part.as_str())) {
            for local in brought(before, (on, old), (from, part), &at.key) {
                out.entry(format!("{}.{local}", at.sheet)).or_insert(None);
            }
        }
    }
    out
}

/// The local ids of the shapes theirs (`from`'s part) has and its base (`on`'s) had not, that
/// were given on the sheet `key` of `before` for another.
fn brought(
    before: &DeckDoc,
    (on, old): (&Package, &str),
    (from, part): (&Package, &str),
    key: &LedgerKey,
) -> Vec<String> {
    let index = |package: &Package, part: &str| {
        tree(package, part).map_or_else(ShapeIndex::default, |tree| ShapeIndex::of_part(tree.root()))
    };
    let (base, theirs, here) = (index(on, old), index(from, part), index(before.package(), old));
    let Ok(taken) = before.seen().shape_ids_taken(key, &here) else {
        return Vec::new();
    };
    theirs
        .shapes()
        .iter()
        .map(|shape| shape.local.as_str())
        .filter(|local| base.find(local).is_none())
        .filter(|local| local.parse().is_ok_and(|id: u64| taken.contains(&id)))
        .filter(|local| {
            // (a number taken only as the `cNvPr@id` of a shape with an address of its own
            // was never given)
            let id_only = |index: &ShapeIndex| {
                let mut shapes = index.shapes().iter();
                shapes.any(|s| s.cnv_id.as_deref() == Some(local) && s.local != *local)
            };
            here.find(local).is_some() || !(id_only(&here) || id_only(&base))
        })
        .map(str::to_owned)
        .collect()
}

/// The id PowerPoint made the slide `part` with (`p14:creationId`), which it keeps.
fn creation(package: &Package, part: &str) -> Option<String> {
    fn find(element: &ooxml_xml::Element) -> Option<String> {
        if local(element) == "creationId" {
            return attr(element, "val").map(str::to_owned);
        }
        elements(element).find_map(find)
    }
    let tree = tree(package, part)?;
    let slide = elements(tree.root()).find(|e| local(e) == "cSld")?;
    let extensions = elements(slide).find(|e| local(e) == "extLst")?;
    find(extensions)
}
