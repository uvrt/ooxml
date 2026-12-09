//! Owns: [`Arrival`], another editor's version of a deck as a commit (co-authoring refresh,
//! phase 4 CF-D1): the parts it changed against the version that editor's save was made from
//! (its base), each taken in as its kind needs where it lands --
//! - a slide, notes, layout, master, theme, media or any other part: theirs whole, as their
//!   file has it ([`DeckChange::Arrived`]), or gone;
//! - a part both added since the base under one name: ours moved to a name of its own first
//!   (with its relationships part), theirs whole;
//! - the presentation part, the relationships parts and the content types: merged with what
//!   was made here since the base ([`Merge`]), so slides both added are both kept;
//! - `app.xml`: theirs, describing their slides ([`DeckChange::AppBase`]);
//! - the ids their parts hold: added to the ledger, so no draw here gives them again.
//!
//! A step of this session's since the base touches it ([`Arrival::touches`]) where it read or
//! wrote a part theirs takes whole or removes, or changed in the presentation part what theirs
//! changed (an attribute, a child, the order of the slides both have). Parts are the blocks
//! here (a key of a shape in a part names the part); shapes within a slide are a later
//! step's (D2).
//!
//! Must not: decide which steps are handed back (the store does, by [`Arrival::touches`]), or
//! refuse a version because of this session's steps: the other editor's version is the truth.

pub(crate) mod presentation;

use crate::model::{DeckChange, DeckDoc, DeckKey, Merge};
use ooxml_opc::name::{normalize, rels_for};
use ooxml_opc::{Package, CONTENT_TYPES_PART};
use ooxml_session::PartChange;
use ooxml_slides::{Deck, LedgerKey, Seen};
use ooxml_store::{Error, KeySet, Seq, StepInfo, Store, Txn};
use ooxml_xml::Tree;
use std::collections::{BTreeMap, BTreeSet};

/// How one part of theirs is taken in.
#[derive(Debug, Clone, PartialEq, Eq)]
enum How {
    /// Theirs whole.
    Whole,
    /// Gone from theirs.
    Removed,
    /// New in theirs: whole, one of ours under its name moved first.
    Added,
    /// The presentation part, merged.
    Presentation,
    /// A relationships part, merged.
    Rels,
    /// The content types, merged.
    Types,
    /// `app.xml`: theirs, describing their slides.
    App,
}

/// Another editor's version of a deck, as the change from its base.
#[derive(Debug, Clone)]
pub(crate) struct Arrival {
    from: Package,
    parts: Vec<(String, How)>,
    /// The parts a step here conflicts with by reading or writing them.
    whole: BTreeSet<String>,
    /// The presentation part's name.
    presentation: String,
    /// What theirs changed in it.
    presentation_changed: BTreeSet<String>,
}

impl Arrival {
    /// The change from `base` (the version the other editor's save was made from) to
    /// `from` (that editor's version, opened from its bytes).
    pub(crate) fn plan(base: &DeckDoc, from: Package) -> Arrival {
        let on = base.package();
        let presentation = Deck::read(on.clone()).map_or_else(
            |_| "ppt/presentation.xml".to_owned(),
            |deck| deck.presentation().to_owned(),
        );
        let app = ooxml_slides::app::app_part(&from).or_else(|| ooxml_slides::app::app_part(on));
        let mut parts = Vec::new();
        for name in from.changed_parts(on) {
            let name = normalize(&name);
            let how = if !from.has_part(&name) {
                How::Removed
            } else if name == CONTENT_TYPES_PART {
                How::Types
            } else if name.ends_with(".rels") {
                How::Rels
            } else if name == presentation {
                How::Presentation
            } else if app.as_deref() == Some(name.as_str()) {
                How::App
            } else if !on.has_part(&name) {
                How::Added
            } else {
                How::Whole
            };
            parts.push((name, how));
        }
        let whole = parts
            .iter()
            .filter(|(_, how)| matches!(how, How::Whole | How::Removed))
            .map(|(name, _)| name.clone())
            .collect();
        let presentation_changed = if parts.iter().any(|(_, how)| *how == How::Presentation) {
            presentation::changed(tree(on, &presentation).as_ref(), tree(&from, &presentation).as_ref())
        } else {
            BTreeSet::new()
        };
        Arrival {
            from,
            parts,
            whole,
            presentation,
            presentation_changed,
        }
    }

    /// Whether their version changes nothing.
    pub(crate) fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// The parts it changes.
    pub(crate) fn parts(&self) -> Vec<String> {
        self.parts.iter().map(|(name, _)| name.clone()).collect()
    }

    /// What each step of `store`'s since `base` that wrote the presentation part changed in
    /// it (a step whose versions are no longer kept is missing: it touches theirs).
    pub(crate) fn presentation_steps(&self, store: &Store<DeckDoc>, base: Seq) -> BTreeMap<Seq, BTreeSet<String>> {
        let mut out = BTreeMap::new();
        if self.presentation_changed.is_empty() {
            return out;
        }
        let key = DeckKey::Part(self.presentation.clone());
        for step in store.steps().into_iter().filter(|s| s.step > base) {
            if !step.writes.keys().is_none_or(|keys| keys.contains(&key)) {
                continue;
            }
            let (Some(before), Some(after)) = (store.kept(step.from), store.kept(step.step)) else {
                continue;
            };
            let changed = presentation::changed(
                tree(before.doc().package(), &self.presentation).as_ref(),
                tree(after.doc().package(), &self.presentation).as_ref(),
            );
            out.insert(step.step, changed);
        }
        out
    }

    /// Whether `step` touched what their version changes: it read or wrote a part theirs
    /// takes whole or removes, or changed in the presentation part what theirs changed
    /// (`presentation`: what each step changed there, [`Arrival::presentation_steps`]). A
    /// step that read by a condition touches it.
    pub(crate) fn touches(
        &self,
        step: &StepInfo<DeckKey>,
        conditioned: bool,
        presentation: &BTreeMap<Seq, BTreeSet<String>>,
    ) -> bool {
        if conditioned {
            return true;
        }
        let named = |keys: &KeySet<DeckKey>| {
            keys.keys().is_none_or(|keys| {
                keys.iter()
                    .any(|key| key.part().is_some_and(|part| self.whole.contains(part)))
            })
        };
        if named(&step.reads) || named(&step.writes) {
            return true;
        }
        let wrote_presentation = step
            .writes
            .keys()
            .is_some_and(|keys| keys.contains(&DeckKey::Part(self.presentation.clone())));
        if wrote_presentation && !self.presentation_changed.is_empty() {
            return presentation
                .get(&step.step)
                .is_none_or(|changed| !changed.is_disjoint(&self.presentation_changed));
        }
        false
    }

    /// Make the change on the transaction's head, given `base`, the version their save was
    /// made from.
    ///
    /// # Errors
    /// What the store or the package refused.
    pub(crate) fn prepare(&self, tx: &mut Txn<'_, DeckDoc>, base: &DeckDoc) -> Result<(), Error<DeckDoc>> {
        let on = base.package();
        // ours moved out of the way first, the bookkeeping last, merged over the parts as they land
        for (name, how) in &self.parts {
            if *how == How::Added {
                self.moved_ours(tx, name)?;
            }
        }
        let order = [
            How::Removed,
            How::Whole,
            How::Added,
            How::App,
            How::Presentation,
            How::Rels,
            How::Types,
        ];
        for kind in order {
            for (name, _) in self.parts.iter().filter(|(_, how)| *how == kind) {
                let here = tx.doc().package().part(name);
                let unchanged = matches!((on.part(name), here), (Some(on), Some(here)) if on.same(here));
                let merge = match kind {
                    How::Removed => {
                        if here.is_some() {
                            tx.write(DeckChange::Part(PartChange::Remove { part: name.clone() }))?;
                        }
                        continue;
                    }
                    How::Added if here.is_some() => continue,
                    How::Whole | How::Added => None,
                    How::App => {
                        tx.write(DeckChange::AppBase(self.from.clone()))?;
                        None
                    }
                    How::Presentation | How::Rels | How::Types if unchanged || here.is_none() => None,
                    How::Presentation => Some(Merge::Presentation {
                        part: name.clone(),
                        base: tree(on, name),
                        theirs: theirs(&self.from, name)?,
                    }),
                    How::Rels => Some(Merge::Relinked {
                        part: name.clone(),
                        base: tree(on, name),
                        theirs: theirs(&self.from, name)?,
                        from: self.from.clone(),
                    }),
                    How::Types => Some(Merge::Typed {
                        base: tree(on, name),
                        theirs: theirs(&self.from, name)?,
                    }),
                };
                let change = match merge {
                    Some(merge) => DeckChange::Merged(merge),
                    None => DeckChange::Arrived {
                        part: name.clone(),
                        from: self.from.clone(),
                    },
                };
                tx.write(change)?;
            }
        }
        let seen = self.ids();
        if !seen.is_empty() {
            tx.write(DeckChange::Seen(seen))?;
        }
        Ok(())
    }

    /// A part of ours made since the base under the name of one theirs added (other bytes),
    /// with its relationships part, moved to a name of its own.
    fn moved_ours(&self, tx: &mut Txn<'_, DeckDoc>, name: &str) -> Result<(), Error<DeckDoc>> {
        let package = tx.doc().package();
        let same = match (package.read(name), self.from.read(name)) {
            (Ok(Some(ours)), Ok(Some(theirs))) => ours == theirs,
            (Ok(None), _) => true,
            _ => false,
        };
        if same {
            return Ok(());
        }
        let to = ooxml_opc::merge::fresh_name(package, &self.from, name);
        let rels = ooxml_opc::merge::targeting(package, name).map_err(model)?;
        let own_rels = rels_for(name);
        let own = package.has_part(&own_rels).then(|| rels_for(&to));
        tx.write(DeckChange::Merged(Merge::Moved {
            from: name.to_owned(),
            to,
            rels,
        }))?;
        if let Some(to) = own {
            tx.write(DeckChange::Merged(Merge::Moved {
                from: own_rels,
                to,
                rels: Vec::new(),
            }))?;
        }
        Ok(())
    }

    /// The ids their parts hold: every `sldId` of theirs, and the shape ids of each slide,
    /// layout and master theirs changed or added.
    fn ids(&self) -> Seen {
        let mut seen = Seen::default();
        let Ok(deck) = Deck::read(self.from.clone()) else {
            return seen;
        };
        seen.slides.extend(deck.slides().iter().map(|s| s.id));
        let changed: BTreeSet<&str> = self
            .parts
            .iter()
            .filter(|(_, how)| matches!(how, How::Whole | How::Added))
            .map(|(name, _)| name.as_str())
            .collect();
        let slides = deck.slides().iter().map(|s| (LedgerKey::Slide(s.id), s.part.as_str()));
        let templates = deck
            .parts(ooxml_slides::PartKind::Layout)
            .chain(deck.parts(ooxml_slides::PartKind::Master))
            .map(|part| (LedgerKey::Part(part.to_owned()), part));
        for (key, part) in slides.chain(templates).filter(|(_, part)| changed.contains(part)) {
            if let Ok(index) = deck.shape_index(part) {
                let ids = index.numeric_ids();
                if !ids.is_empty() {
                    seen.shapes.insert(key, ids);
                }
            }
        }
        seen
    }
}

/// `name`'s tree in `package`, where it is XML.
fn tree(package: &Package, name: &str) -> Option<Tree> {
    package.tree(name).ok().flatten()
}

/// Their part `name`'s tree.
fn theirs(from: &Package, name: &str) -> Result<Tree, Error<DeckDoc>> {
    from.tree(name)
        .map_err(model)?
        .ok_or_else(|| model(ooxml_opc::OpcError::NoPart(name.to_owned())))
}

/// A package error as the store's.
fn model(error: ooxml_opc::OpcError) -> Error<DeckDoc> {
    ooxml_store::StoreError::Model(crate::model::DeckError::Package(error))
}
