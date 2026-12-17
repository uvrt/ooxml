//! Owns: an open deck's redline (round 68) as the session keeps it beside the deck's
//! versions -- document state, never a step, so undo and redo leave it as it is
//! ([`Redline`]): the versions its slides are compared with ([`Redline::bases`]: the whole
//! deck's, and slides' own since a refresh or an `accept` moved theirs, however deep the
//! store's history), what the files it took in held (the copies taken out, the marked slides
//! kept); a save's [`ooxml_slides::saving::Redlined`]; the application's asks
//! ([`Redline::answer`]: `list`, `accept`, `off`); and the per-slide base rule of a refresh
//! ([`Redline::refreshed`]).
//!
//! Must not: write a copy (`ooxml_slides::saving`), or change the deck.

use ooxml_opc::Package;
use ooxml_session::RedlineAsk;
use ooxml_slides::redline::{planned, Based, Cleaned, Entry, Marker};
use ooxml_slides::touched::{touched, Entry as Touched, SheetKind};
use ooxml_slides::{Deck, SlidesError};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One version slides are compared with, and what a copy's mark names it by.
#[derive(Debug, Clone)]
struct Base {
    package: Package,
    name: String,
}

/// An open deck's redline.
#[derive(Debug, Clone)]
pub(crate) struct Redline {
    /// The bases: the first the whole deck's, the others slides' own.
    bases: Vec<Base>,
    /// The base (into `bases`) of each slide that has its own, by `p:sldId`.
    of_slide: BTreeMap<u32, usize>,
    /// The copies taken out of the files taken in: each one's `p:sldId` there and its mark.
    cleaned: Vec<(u32, Marker)>,
    /// The marked slides kept, shown again, by `p:sldId`.
    kept: Vec<u32>,
}

/// The first 16 hex digits of `data`'s SHA-256: a base file as a copy's mark names it.
pub(crate) fn file_name(data: &[u8]) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(data);
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

impl Redline {
    /// The redline of a deck opened as `opened` (its copies taken out), compared with `base`
    /// (`None`: the version opened, named `opened_name`).
    pub(crate) fn opened(opened: &Cleaned, base: Option<(Package, String)>, opened_name: String) -> Redline {
        let (package, name) = base.unwrap_or_else(|| (opened.package.clone(), opened_name));
        Redline {
            bases: vec![Base { package, name }],
            of_slide: BTreeMap::new(),
            cleaned: opened.removed.clone(),
            kept: opened.kept.clone(),
        }
    }

    /// The base of the slide `id`, into [`Self::bases`].
    fn base_of(&self, id: u32) -> usize {
        self.of_slide.get(&id).copied().unwrap_or(0)
    }

    /// The bases as a save hands them on.
    pub(crate) fn bases(&self) -> Vec<Based<'_>> {
        self.bases
            .iter()
            .map(|b| Based {
                package: &b.package,
                name: &b.name,
            })
            .collect()
    }

    /// The slide-to-base lookup a save hands on.
    pub(crate) fn lookup(&self) -> impl Fn(u32) -> usize + '_ {
        move |id| self.base_of(id)
    }

    /// What a save says of its redline, `copies` written.
    pub(crate) fn saved(&self, copies: usize) -> ooxml_session::RedlineSaved {
        ooxml_session::RedlineSaved {
            copies,
            removed: self.cleaned.len(),
            kept_from_file: self.kept.len(),
        }
    }

    /// A refresh's file taken in: the copies it held, taken out.
    pub(crate) fn took_in(&mut self, cleaned: &Cleaned) {
        self.cleaned.extend(cleaned.removed.iter().cloned());
        for id in &cleaned.kept {
            if !self.kept.contains(id) {
                self.kept.push(*id);
            }
        }
    }

    /// A refresh took another editor's version in, from `before` (the head with our steps
    /// it handed back gone) to `after`, changing the slides `theirs`: each slide only they
    /// changed (none of our steps since its base did) is compared with `after` from now on;
    /// one both changed keeps its base, so both show (user ruling, round 68).
    ///
    /// # Errors
    /// A version that is not a deck.
    pub(crate) fn refreshed(
        &mut self,
        before: &Package,
        after: &Package,
        theirs: &BTreeSet<u32>,
        name: String,
    ) -> Result<(), SlidesError> {
        if theirs.is_empty() {
            return Ok(());
        }
        let before_deck = Deck::read(before.clone())?;
        let mut ours: BTreeMap<usize, BTreeSet<u32>> = BTreeMap::new();
        let mut moved = Vec::new();
        for &id in theirs {
            let k = self.base_of(id);
            if let std::collections::btree_map::Entry::Vacant(slot) = ours.entry(k) {
                let Some(base) = self.bases.get(k) else { continue };
                let base = Deck::read(base.package.clone())?;
                slot.insert(slides_touched(&base, &before_deck));
            }
            if !ours.get(&k).is_some_and(|o| o.contains(&id)) {
                moved.push(id);
            }
        }
        if moved.is_empty() {
            return Ok(());
        }
        let at = self.push_base(after.clone(), name);
        for id in moved {
            self.of_slide.insert(id, at);
        }
        self.prune();
        Ok(())
    }

    /// `package` kept as a base; its index.
    fn push_base(&mut self, package: Package, name: String) -> usize {
        self.bases.push(Base { package, name });
        self.bases.len() - 1
    }

    /// Without the bases no slide is compared with (the whole deck's always kept).
    fn prune(&mut self) {
        let used: BTreeSet<usize> = self.of_slide.values().copied().collect();
        let mut renumbered = BTreeMap::new();
        let mut kept = Vec::new();
        for (k, base) in std::mem::take(&mut self.bases).into_iter().enumerate() {
            if k == 0 || used.contains(&k) {
                renumbered.insert(k, kept.len());
                kept.push(base);
            }
        }
        self.bases = kept;
        for k in self.of_slide.values_mut() {
            *k = renumbered.get(k).copied().unwrap_or(0);
        }
        self.of_slide.retain(|_, k| *k != 0);
    }

    /// The answer to `ask` of the deck at `head` (named `name`); for `off`, `None` after:
    /// the caller drops the redline.
    ///
    /// # Errors
    /// `not_found` for an `of` naming a slide the deck does not have, listing those it
    /// has; a version that is not a deck, as an internal error.
    pub(crate) fn answer(&mut self, ask: &RedlineAsk, head: &Package, name: &str) -> Result<Value, ToolError> {
        let internal = |e: SlidesError| ToolError::internal(e.to_string(), "session-slides:redline");
        match ask {
            RedlineAsk::List => self.listed(head).map_err(internal),
            RedlineAsk::Accept { of: None } => {
                self.bases = vec![Base {
                    package: head.clone(),
                    name: name.to_owned(),
                }];
                self.of_slide.clear();
                Ok(json!({"accepted": "all"}))
            }
            RedlineAsk::Accept { of: Some(of) } => {
                let deck = Deck::read(head.clone()).map_err(internal)?;
                let ids = slide_ids_named(&deck, of)?;
                let at = self.push_base(head.clone(), name.to_owned());
                for id in &ids {
                    self.of_slide.insert(*id, at);
                }
                self.prune();
                let accepted: Vec<String> = ids.iter().map(|id| format!("s:{id}")).collect();
                Ok(json!({ "accepted": accepted }))
            }
            RedlineAsk::Off => Ok(json!({"redline": "off", "cleaned_dropped": self.cleaned.len()})),
        }
    }

    /// `list`: the copies a save of `head` would write, and what the files taken in held.
    fn listed(&self, head: &Package) -> Result<Value, SlidesError> {
        let packages: Vec<&Package> = self.bases.iter().map(|b| &b.package).collect();
        let lookup = self.lookup();
        let entries = planned(head, &packages, &lookup)?;
        let deck = Deck::read(head.clone())?;
        let number = |id: u32| deck.slides().iter().position(|s| s.id == id).map(|n| n + 1);
        let copies: Vec<Value> = entries
            .iter()
            .map(|(entry, k)| {
                let (kind, id) = entry.marked();
                let mut out = Map::new();
                out.insert("kind".into(), Value::from(kind.name()));
                out.insert("slide".into(), Value::from(format!("s:{id}")));
                if !matches!(entry, Entry::Removed { .. }) {
                    out.insert("number".into(), Value::from(number(id)));
                }
                out.insert("base".into(), Value::from(if *k == 0 { "whole" } else { "slide" }));
                Value::Object(out)
            })
            .collect();
        let cleaned: Vec<Value> = self
            .cleaned
            .iter()
            .map(|(_, mark)| json!({"kind": mark.kind.name(), "of": format!("s:{}", mark.of), "save": mark.save}))
            .collect();
        let kept: Vec<String> = self.kept.iter().map(|id| format!("s:{id}")).collect();
        Ok(json!({
            "redline": ooxml_session::HIDDEN_SLIDES,
            "copies": copies,
            "cleaned": cleaned,
            "kept_from_file": kept,
        }))
    }
}

/// The `p:sldId`s the addresses `of` name in `deck` (`s:<sldId>`, the form the tools and the
/// touched list use).
///
/// # Errors
/// `not_found` for one that names no slide of it, listing those there are.
fn slide_ids_named(deck: &Deck, of: &[String]) -> Result<Vec<u32>, ToolError> {
    let mut out = Vec::new();
    for address in of {
        let id = address
            .strip_prefix("s:")
            .and_then(|id| id.parse::<u32>().ok())
            .filter(|id| deck.slide(*id).is_some());
        match id {
            Some(id) if !out.contains(&id) => out.push(id),
            Some(_) => {}
            None => {
                let there: Vec<String> = deck.slides().iter().map(|s| format!("s:{}", s.id)).collect();
                let way_out = WayOut::names(there.clone()).unwrap_or_else(|| WayOut::one(Value::from("accept")));
                return Err(ToolError::refusal(
                    Refusal::NotFound,
                    format!(
                        "of names {address:?}, which is no slide of this deck; name slides as s:<id>: {}",
                        there.join(", ")
                    ),
                    way_out,
                )
                .at("of"));
            }
        }
    }
    Ok(out)
}

/// The slides (`p:sldId`) both `base` and `now` have whose parts, or those they draw from,
/// differ.
fn slides_touched(base: &Deck, now: &Deck) -> BTreeSet<u32> {
    let slide = |address: &str| address.strip_prefix("s:").and_then(|id| id.parse::<u32>().ok());
    let mut out = BTreeSet::new();
    for entry in touched(base, now) {
        match entry {
            Touched::Sheet {
                kind: SheetKind::Slide,
                address,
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

/// The slides (`p:sldId`) a refresh's blocks name: `s:<id>` and `<id>.<local>`.
pub(crate) fn slides_of_blocks(blocks: &[String]) -> BTreeSet<u32> {
    blocks
        .iter()
        .filter_map(|b| {
            let id = b.strip_prefix("s:").unwrap_or(b);
            id.split('.').next()?.parse::<u32>().ok()
        })
        .collect()
}
