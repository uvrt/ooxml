//! Owns: [`SeenIds`], the ids a deck has seen since it was opened, so that none is handed
//! out twice (main's ruling 2026-12-02, "deck identity"; architecture hack 16 fixed): per
//! slide (by `sldId`) or layout and master (by part), every shape id the part had when the
//! deck was opened and every one seen or handed out since; and every `sldId` the deck had
//! and handed out. The two rules that draw from it:
//! - a new shape's `cNvPr@id` is the lowest from 2 not taken (PowerPoint for Mac's rule,
//!   measured 2026-10-15, feedback-round5 A1);
//! - a new `sldId` is one more than the largest in use, the largest seen and 255; past
//!   2147483647 the lowest from 256 neither in use nor seen (PowerPoint's order near the top,
//!   measured 2026-10-16, round6 R12). A deleted slide's id is not handed out again while
//!   the deck is open, unlike PowerPoint, which reuses a deleted top id.
//!
//! What the ledger is in a session: version state of the deck's model, which grows only.
//! The rule (main's ruling 2026-12-02): **only published draws are kept**.
//! - Undo and redo carry the ledger forward (the store's `carry`): an id once handed out in
//!   a reply stays taken, as replies and agents may still hold it.
//! - An op taken back at a savepoint, or a batch refused as a whole, keeps nothing: no reply
//!   carried its ids, and the transaction's change set (what a commit publishes) no longer
//!   holds them.
//! - This agrees with 0.1 on every frozen pptx-agent stream: its one observable case,
//!   `test_tools::test_an_id_a_rolled_back_call_handed_out_stays_taken`, reuses 256.4 after
//!   an atomic batch refused as a whole (0.1 ran it on a copy), then skips it after an undo;
//!   no frozen batch has an op that drew an id and was then refused.
//! - It is not saved with the document: after a save and reopen only the file's ids count,
//!   as in 0.1 and PowerPoint. But for the addresses given here that name another editor's
//!   now ([`crate::given`]), which the state saved beside the deck holds.
//!
//! The ledger's base is the package as opened, read lazily per slide and part on the first
//! draw, so opening a deck costs nothing here.
//!
//! Must not: change a part (a draw returns the ids and what to add to the ledger; the
//! caller writes them) or know the store (the session's model holds a [`SeenIds`]).

use crate::deck::{Deck, SlidesError};
use crate::given::Given;
use crate::ids::ShapeIndex;
use ooxml_opc::Package;
use ooxml_xml::view::{attr, child, children, elements, local};
use ooxml_xml::Element;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// The lowest `sldId` the schema allows (`ST_SlideId`).
pub const MIN_SLIDE_ID: u32 = 256;
/// The highest `sldId` the schema allows.
pub const MAX_SLIDE_ID: u32 = 2_147_483_647;
/// The lowest `cNvPr@id` a new shape gets (1 is the shape tree's own).
const FIRST_SHAPE_ID: u64 = 2;
/// The `p:ext` URI of PowerPoint's sections (`p14:sectionLst`).
const SECTIONS_URI: &str = "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}";

/// Whose shape ids a set is: a slide's by its `sldId` (it keeps it when its part is
/// renamed), a layout's or master's by its part.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LedgerKey {
    /// A slide.
    Slide(u32),
    /// A layout or a master, by part.
    Part(String),
}

/// What one draw adds to the ledger (a change of the session's model carries it).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    /// Shape ids, per slide or part.
    pub shapes: BTreeMap<LedgerKey, BTreeSet<u64>>,
    /// Slide ids.
    pub slides: BTreeSet<u32>,
    /// Layout and master ids handed out (no draw avoids them: PowerPoint and 0.1 give one more
    /// than the largest there; another editor's under one is told by them).
    pub templates: BTreeSet<u64>,
    /// The addresses given that name another editor's now.
    pub given: Given,
}

impl Seen {
    /// Whether it adds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slides.is_empty()
            && self.templates.is_empty()
            && self.given.is_empty()
            && self.shapes.values().all(BTreeSet::is_empty)
    }

    /// The ledger keys it adds to.
    pub fn keys(&self) -> impl Iterator<Item = &LedgerKey> {
        self.shapes.keys()
    }
}

/// The ids a deck has seen since it was opened: what every new id avoids.
#[derive(Debug, Clone)]
pub struct SeenIds {
    /// The package as opened, read lazily.
    origin: Arc<Origin>,
    /// What was added since: shape ids per key, and slide ids.
    added: Arc<Seen>,
}

impl PartialEq for SeenIds {
    fn eq(&self, other: &SeenIds) -> bool {
        Arc::ptr_eq(&self.origin, &other.origin) && self.added == other.added
    }
}

impl SeenIds {
    /// The ledger of a deck opened as `package`: nothing seen beyond the file's ids.
    #[must_use]
    pub fn opened(package: Package) -> SeenIds {
        SeenIds {
            origin: Arc::new(Origin {
                package,
                deck: OnceLock::new(),
                shapes: Mutex::new(HashMap::new()),
            }),
            added: Arc::new(Seen::default()),
        }
    }

    /// What was added since the deck was opened.
    #[must_use]
    pub fn added(&self) -> &Seen {
        &self.added
    }

    /// `seen` added.
    pub fn add(&mut self, seen: &Seen) {
        if seen.is_empty() {
            return;
        }
        let added = Arc::make_mut(&mut self.added);
        for (key, ids) in &seen.shapes {
            added.shapes.entry(key.clone()).or_default().extend(ids.iter().copied());
        }
        added.slides.extend(seen.slides.iter().copied());
        added.templates.extend(seen.templates.iter().copied());
        added.given.extend(&seen.given);
    }

    /// Whether the slide id `id` was the deck's or handed out since it was opened.
    ///
    /// # Errors
    /// The package's error for the opened package's presentation part.
    pub fn had_slide(&self, id: u32) -> Result<bool, SlidesError> {
        Ok(self.added.slides.contains(&id) || self.origin.slide_ids()?.contains(&id))
    }

    /// Take in what `other` has seen (an undo's or redo's version takes the head's: nothing
    /// published is ever forgotten).
    pub fn carry(&mut self, other: &SeenIds) {
        if !Arc::ptr_eq(&self.added, &other.added) {
            let more = Arc::clone(&other.added);
            self.add(&more);
        }
    }

    /// Every shape id taken on `key`, whose part's index is `current` now: the file's ids
    /// when opened, those seen since, and those in the part now.
    ///
    /// # Errors
    /// The package's error for a part of the opened package it cannot read.
    pub fn shape_ids_taken(&self, key: &LedgerKey, current: &ShapeIndex) -> Result<BTreeSet<u64>, SlidesError> {
        let mut taken = (*self.origin.shape_ids(key)?).clone();
        if let Some(seen) = self.added.shapes.get(key) {
            taken.extend(seen.iter().copied());
        }
        taken.extend(current.numeric_ids());
        Ok(taken)
    }

    /// `count` new shape ids on `key`, whose part's index is `current` now, and what the
    /// ledger takes in with them (they and the part's ids now).
    ///
    /// # Errors
    /// As [`SeenIds::shape_ids_taken`].
    pub fn next_shape_ids(
        &self,
        key: &LedgerKey,
        current: &ShapeIndex,
        count: usize,
    ) -> Result<(Vec<u64>, Seen), SlidesError> {
        let taken = self.shape_ids_taken(key, current)?;
        let fresh: Vec<u64> = (FIRST_SHAPE_ID..)
            .filter(|id| !taken.contains(id))
            .take(count)
            .collect();
        let mut seen = Seen::default();
        let ids = seen.shapes.entry(key.clone()).or_default();
        ids.extend(current.numeric_ids());
        ids.extend(fresh.iter().copied());
        Ok((fresh, seen))
    }

    /// A new `sldId` for a deck whose presentation part names `in_use` now
    /// ([`slide_ids_in`]), and what the ledger takes in with it; `None` where every id from
    /// 256 to 2147483647 is taken.
    ///
    /// # Errors
    /// The package's error for the opened package's presentation part.
    pub fn next_slide_id(&self, in_use: &[u32]) -> Result<Option<(u32, Seen)>, SlidesError> {
        let opened = self.origin.slide_ids()?;
        let high = opened
            .iter()
            .chain(self.added.slides.iter())
            .copied()
            .max()
            .unwrap_or(0);
        let largest = in_use
            .iter()
            .copied()
            .chain([MIN_SLIDE_ID - 1, high])
            .max()
            .unwrap_or(0);
        let id = match largest.checked_add(1).filter(|c| *c <= MAX_SLIDE_ID) {
            Some(candidate) => Some(candidate),
            None => (MIN_SLIDE_ID..=MAX_SLIDE_ID)
                .find(|c| !in_use.contains(c) && !opened.contains(c) && !self.added.slides.contains(c)),
        };
        Ok(id.map(|id| {
            let mut seen = Seen::default();
            seen.slides.insert(id);
            (id, seen)
        }))
    }
}

/// Every `sldId` a presentation part names: its slide list and its sections (0.1's
/// `slide_ids_in`), each a whole number.
#[must_use]
pub fn slide_ids_in(root: &Element) -> Vec<u32> {
    let number = |node: &Element| {
        attr(node, "id")
            .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|t| t.parse::<u32>().ok())
    };
    let mut out: Vec<u32> = child(root, "sldIdLst")
        .into_iter()
        .flat_map(|l| children(l, "sldId"))
        .filter_map(number)
        .collect();
    let extensions = child(root, "extLst").into_iter().flat_map(|l| children(l, "ext"));
    for ext in extensions.filter(|e| attr(e, "uri") == Some(SECTIONS_URI)) {
        let mut sections = Vec::new();
        descendants(ext, "section", &mut sections);
        for section in sections {
            out.extend(
                child(section, "sldIdLst")
                    .into_iter()
                    .flat_map(|l| children(l, "sldId"))
                    .filter_map(number),
            );
        }
    }
    out
}

/// The descendants of `element` named `name`, in document order.
fn descendants<'a>(element: &'a Element, name: &str, out: &mut Vec<&'a Element>) {
    for member in elements(element) {
        if local(member) == name {
            out.push(member);
        }
        descendants(member, name, out);
    }
}

/// The opened package read as a deck, with every `sldId` its presentation part named.
type Opened = Result<(Deck, Arc<BTreeSet<u32>>), SlidesError>;

/// The package as opened, and what the ledger has read of it.
#[derive(Debug)]
struct Origin {
    package: Package,
    /// The opened package read as a deck, and its slide ids.
    deck: OnceLock<Opened>,
    /// The shape ids each slide or part had.
    shapes: Mutex<HashMap<LedgerKey, Arc<BTreeSet<u64>>>>,
}

impl Origin {
    fn deck(&self) -> Result<&(Deck, Arc<BTreeSet<u32>>), SlidesError> {
        self.deck
            .get_or_init(|| {
                let deck = Deck::read(self.package.clone())?;
                let tree = self.package.tree(deck.presentation())?;
                let ids = tree.map(|t| slide_ids_in(t.root())).unwrap_or_default();
                Ok((deck, Arc::new(ids.into_iter().collect())))
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Every `sldId` the opened presentation part named.
    fn slide_ids(&self) -> Result<Arc<BTreeSet<u32>>, SlidesError> {
        Ok(Arc::clone(&self.deck()?.1))
    }

    /// The shape ids `key`'s part had when opened (none for a slide or part it did not
    /// have).
    fn shape_ids(&self, key: &LedgerKey) -> Result<Arc<BTreeSet<u64>>, SlidesError> {
        if let Some(found) = self.shapes.lock().unwrap_or_else(PoisonError::into_inner).get(key) {
            return Ok(Arc::clone(found));
        }
        let part = match key {
            LedgerKey::Slide(id) => self.deck()?.0.slide(*id).map(|s| s.part.clone()),
            LedgerKey::Part(part) => Some(part.clone()),
        };
        let tree = match part {
            Some(part) => self.package.tree(&part)?,
            None => None,
        };
        let ids = Arc::new(
            tree.map(|t| ShapeIndex::of_part(t.root()).numeric_ids())
                .unwrap_or_default(),
        );
        self.shapes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.clone(), Arc::clone(&ids));
        Ok(ids)
    }
}

#[cfg(test)]
mod tests;
