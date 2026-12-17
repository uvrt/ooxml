//! Owns: which copies a save writes ([`plan`]): the slides of the saved version and its base
//! told apart by `p:sldId` (one id with two `p14:creationId`s is a slide removed and another
//! made), a slide changed where [`crate::touched::touched`] finds its parts changed (stamps
//! ignored) and the redline diff shows something ([`super::diff::SlideDiff::is_empty`]).
//!
//! A change undone, or slides only put in another order, give no copy; a slide moved and
//! changed says "Moved from N" (the diff's). The entries follow the saved version's order,
//! a removed slide's after the entry of the slide before it in the base (first where none
//! is left).
//!
//! Must not: write a copy ([`super::with_copies`]).

use super::diff::{moved, Diff};
use super::{Entry, Slide};
use crate::slide_list::creation_id_of;
use crate::touched::{touched, Entry as Touched, SheetKind};
use crate::{Deck, SlidesError};
use ooxml_opc::Package;
use std::collections::BTreeSet;

/// The copies a save of `now` against `base` writes, in order. A caller hands them to
/// [`super::with_copies`] as a [`super::Plan`] with its save and base:
/// `Plan { save, base, entries: &plan(now, base)? }`.
///
/// # Errors
/// A deck that cannot be read.
pub fn plan(now: &Package, base: &Package) -> Result<Vec<Entry>, SlidesError> {
    let (now_deck, base_deck) = (Deck::read(now.clone())?, Deck::read(base.clone())?);
    let changed = candidates(&base_deck, &now_deck);
    let diff = Diff::from_moved(moved(&now_deck, &base_deck));
    let base_ids: Vec<u32> = base_deck.slides().iter().map(|s| s.id).collect();
    let mut out = Vec::new();
    let mut placed: BTreeSet<u32> = BTreeSet::new();
    let left_out = |placed: &BTreeSet<u32>, until: Option<usize>| -> Vec<u32> {
        base_ids
            .iter()
            .take(until.unwrap_or(base_ids.len()))
            .filter(|id| !placed.contains(id) && now_deck.slide(**id).is_none())
            .copied()
            .collect()
    };
    for (k, slide) in now_deck.slides().iter().enumerate() {
        let Some((b, base_slide)) = base_deck.slides().iter().enumerate().find(|(_, s)| s.id == slide.id) else {
            out.push(Entry::New { now: slide.id });
            continue;
        };
        for id in left_out(&placed, Some(b)) {
            out.push(Entry::Removed { base: id });
            placed.insert(id);
        }
        if !same_slide(base, &base_slide.part, now, &slide.part)? {
            out.push(Entry::Removed { base: slide.id });
            out.push(Entry::New { now: slide.id });
            continue;
        }
        if !changed.contains(&slide.id) {
            continue;
        }
        let at = |package, part, number| Slide {
            package,
            part,
            id: slide.id,
            number,
        };
        let shown = diff.slide(at(base, &base_slide.part, b + 1), at(now, &slide.part, k + 1))?;
        if !shown.is_empty() {
            out.push(Entry::Changed {
                now: slide.id,
                base: slide.id,
            });
        }
    }
    out.extend(
        left_out(&placed, None)
            .into_iter()
            .map(|id| Entry::Removed { base: id }),
    );
    Ok(out)
}

/// The copies a save of `now` writes where its slides have bases of their own: `bases`, and
/// `base_of` the base (an index into it) of each slide by `p:sldId` (of the saved version,
/// or of a base for a slide removed). Each entry is [`plan`]'s against the slide's base,
/// with that base's index; in the saved version's order, a removed slide's after the slide
/// before it in its base that is still there (first where none is).
///
/// # Errors
/// A deck that cannot be read.
pub fn planned(
    now: &Package,
    bases: &[&Package],
    base_of: &dyn Fn(u32) -> usize,
) -> Result<Vec<(Entry, usize)>, SlidesError> {
    if let [only] = bases {
        return Ok(plan(now, only)?.into_iter().map(|e| (e, 0)).collect());
    }
    let now_deck = Deck::read(now.clone())?;
    let at_now = |id: u32| now_deck.slides().iter().position(|s| s.id == id);
    let mut keyed = Vec::new();
    for (k, base) in bases.iter().enumerate() {
        let base_deck = Deck::read((*base).clone())?;
        for entry in plan(now, base)? {
            let (id, key) = match entry {
                Entry::Changed { now, .. } | Entry::New { now } => (now, at_now(now).map_or(0, |n| 2 * n + 1)),
                Entry::Removed { base: id } => {
                    let before = base_deck
                        .slides()
                        .iter()
                        .take_while(|s| s.id != id)
                        .filter_map(|s| at_now(s.id))
                        .last();
                    (id, before.map_or(0, |n| 2 * n + 2))
                }
            };
            if base_of(id) == k {
                keyed.push((key, entry, k));
            }
        }
    }
    keyed.sort_by_key(|(key, _, _)| *key);
    Ok(keyed.into_iter().map(|(_, e, k)| (e, k)).collect())
}

/// Whether the slide `base_part` and `now_part` are one slide: not both with a
/// `p14:creationId`, or with the same.
fn same_slide(base: &Package, base_part: &str, now: &Package, now_part: &str) -> Result<bool, SlidesError> {
    let id = |package: &Package, part: &str| -> Result<Option<String>, SlidesError> {
        Ok(package.tree(part)?.and_then(|t| creation_id_of(t.root())))
    };
    Ok(match (id(base, base_part)?, id(now, now_part)?) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    })
}

/// The slides both versions have whose parts (or those they draw from: notes, charts,
/// layout, master, theme) changed.
fn candidates(base: &Deck, now: &Deck) -> BTreeSet<u32> {
    let slide = |address: &str| address.strip_prefix("s:").and_then(|id| id.parse::<u32>().ok());
    let mut out = BTreeSet::new();
    for entry in touched(base, now) {
        match entry {
            Touched::Sheet {
                kind: SheetKind::Slide,
                address,
                made: None,
                ..
            } => out.extend(slide(&address)),
            Touched::Sheet {
                affects: Some(affects), ..
            }
            | Touched::Theme { affects, .. } => out.extend(affects.iter().filter_map(|a| slide(a))),
            _ => {}
        }
    }
    out
}
