//! Owns: [`Arrival`], another editor's version of a deck as a commit (co-authoring refresh,
//! phase 4 CF-D1): the parts it changed against the version that editor's save was made from
//! (its base), each taken in as its kind needs where it lands --
//! - a slide both have: by shape (phase 4 CF-D2), the patches from the base's part to theirs
//!   ([`crate::sheet_patch`]) -- where the part here is still the base's, theirs as their file
//!   has it; else their patches moved past what changed here since, and where they cannot
//!   be ([`Unplaced`]), theirs whole ([`Arrival::widen`]). The stamp PowerPoint copies with a
//!   shape it duplicates is dropped on the copy (decision `deck-copied-stamp-dropped-2026-12-09`,
//!   [`ooxml_slides::arrived_ids::copies_unstamped`]), and a shape of ours added since the
//!   base under an id (or a stamp) one of theirs added took is renumbered as PowerPoint
//!   renumbers the later of two (the highest id plus one), its address kept where its stamp
//!   is its own ([`ooxml_slides::arrived_ids::renumbered`]);
//! - a layout or master both have: by shape too (phase 4 CF-D3, [`templates`]), but a
//!   master's layout list, which merges by layout once the rest landed; a master or layout id
//!   of ours that another holds after the merge is renumbered as PowerPoint renumbers it;
//! - any other slide, notes, theme, media or any other part: theirs whole, as their file has
//!   it ([`DeckChange::Arrived`]), or gone;
//! - a part both added since the base under one name: ours moved to a name of its own first
//!   (with its relationships part), theirs whole;
//! - the presentation part, the relationships parts and the content types: merged with what
//!   was made here since the base ([`Merge`]), so slides and masters both added are both kept;
//! - the review comments and their authors: by comment (phase 4 CF-D3, [`comments`]), each
//!   slide whose threads changed wired again once; the `commentRel` extension a comment
//!   writes in its slide is bookkeeping, never a change of the slide that meets ours;
//! - `app.xml`: theirs, describing their slides ([`DeckChange::AppBase`]), unless it is the
//!   one our save of the base writes ([`app_as_saved`]): our own save coming back is no change;
//! - the ids their parts hold: added to the ledger, so no draw here gives them again; and
//!   with them the addresses given here that name theirs now ([`given`]).
//!
//! A step of this session's since the base touches it ([`Arrival::touches`]) where it read or
//! wrote a part theirs takes whole or removes, or changed in the presentation part what theirs
//! changed (an attribute, a child, the order of the slides both have). Of a slide taken by
//! shape, it touches it where it read or wrote a shape the base has and theirs changed,
//! added back, removed or moved, wrote its members or order while theirs changed the slide
//! outside its shape tree, read the slide whole or wrote it whole (a master whose layout list
//! alone theirs changed meets no reader of it). Two shapes added on both
//! sides are both kept: theirs as it is, ours renumbered where they meet. Of a comments part,
//! it touches it where it changed a comment theirs changed too, or one in a thread one side
//! removed ([`ooxml_slides::comments::merge::Changes::meets`]); authors never meet.
//!
//! Must not: decide which steps are handed back (the store does, by [`Arrival::touches`]), or
//! refuse a version because of this session's steps: the other editor's version is the truth.

mod comments;
mod given;
pub(crate) mod presentation;
pub(crate) mod templates;

use crate::model::{placed_past, DeckChange, DeckDoc, DeckKey, Landing, Merge};
use crate::sheet_patch;
use ooxml_opc::name::{normalize, rels_for};
use ooxml_opc::{Package, CONTENT_TYPES_PART};
use ooxml_session::PartChange;
use ooxml_slides::arrived_ids::{copies_unstamped, reglued, renumbered};
use ooxml_slides::comments::merge::{Changes, Kind};
use ooxml_slides::ids::stamp;
use ooxml_slides::stamp::properties_of;
use ooxml_slides::{Deck, LedgerKey, Seen, ShapeIndex};
use ooxml_store::{Error, First, KeySet, Seq, StepInfo, Store, Txn};
use ooxml_xml::view::attr;
use ooxml_xml::{Element, Node, Patch, Tree};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// How one part of theirs is taken in.
#[derive(Debug, Clone, PartialEq, Eq)]
enum How {
    /// Theirs whole.
    Whole,
    /// A slide both have, by shape ([`ByShape`]).
    Shapes,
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
    /// A comments or authors part, by comment.
    Comments,
}

/// Another editor's version of a deck, as the change from its base.
#[derive(Debug, Clone)]
pub(crate) struct Arrival {
    from: Package,
    /// Their version as its file holds it, redline copies and all: what its `app.xml`
    /// describes.
    raw: Package,
    parts: Vec<(String, How)>,
    /// The parts a step here conflicts with by reading or writing them.
    whole: BTreeSet<String>,
    /// The presentation part's name.
    presentation: String,
    /// What theirs changed in it.
    presentation_changed: BTreeSet<String>,
    /// Each slide taken by shape.
    shaped: BTreeMap<String, ByShape>,
    /// Each part taken whole as a tree of its own (theirs, the stamps of copies dropped).
    unstamped: BTreeMap<String, Tree>,
    /// Each comments or authors part theirs changed, added or removed, by kind.
    comments: BTreeMap<String, Kind>,
    /// What theirs changed in each, by comment.
    comments_changed: BTreeMap<String, Changes>,
    /// The base's layouts and masters.
    templates: BTreeSet<String>,
    /// The other editor, as a refusal names who brought what an address names now.
    pub(crate) editor: String,
    /// The addresses given here that no longer name what they were given for, each with that
    /// one's address now ([`given::pairs`], as the version last landed).
    pub(crate) renumbered: Vec<(String, Option<String>)>,
}

/// What this session's steps since a version changed in the parts another editor's version
/// merges ([`Arrival::steps_since`]), each step by its own "before" and "after".
#[derive(Debug, Default)]
pub(crate) struct Since {
    /// What each step that wrote the presentation part changed there.
    presentation: BTreeMap<Seq, BTreeSet<String>>,
    /// What each step that wrote a comments part changed there, by part.
    comments: BTreeMap<Seq, BTreeMap<String, Changes>>,
}

/// A slide of theirs taken by shape.
#[derive(Debug, Clone)]
struct ByShape {
    /// The base's part.
    base: Tree,
    /// The patches from it to theirs, in order.
    patches: Vec<Patch>,
    /// The keys they write.
    keys: Vec<DeckKey>,
    /// Those a step here touches by reading or writing (not a shape only theirs has).
    touched: BTreeSet<DeckKey>,
    /// The base's members' local ids.
    base_locals: BTreeSet<String>,
    /// The members theirs added: local id and `cNvPr@id`.
    added: Vec<(String, Option<String>)>,
    /// A master's whose layout list theirs changed: the patches from the base's part to
    /// theirs with the base's list ([`templates::unlisted`]), placed where the part here
    /// changed since, the list then merged by layout.
    unlisted: Option<Vec<Patch>>,
    /// Whether theirs changed only the layout list: a step that read the part whole does not
    /// meet it.
    quiet: bool,
}

/// A slide whose patches could not be moved past what changed in it here since the base:
/// take it whole ([`Arrival::widen`]) and receive again.
#[derive(Debug)]
pub(crate) enum Unlanded {
    /// The slide.
    Unplaced(String),
    /// What the store or the package refused.
    Store(Error<DeckDoc>),
}

impl From<Error<DeckDoc>> for Unlanded {
    fn from(error: Error<DeckDoc>) -> Self {
        Unlanded::Store(error)
    }
}

impl Arrival {
    /// [`Arrival::plan_from`] of a file that held no redline copies.
    #[cfg(test)]
    pub(crate) fn plan(base: &DeckDoc, from: Package) -> Arrival {
        Self::plan_from(base, from.clone(), from)
    }

    /// The change from `base` (the version the other editor's save was made from) to
    /// `from` (that editor's version, opened from its bytes, its redline copies taken out),
    /// `raw` that version as its file holds it (what its `app.xml` describes).
    pub(crate) fn plan_from(base: &DeckDoc, from: Package, raw: Package) -> Arrival {
        let on = base.package();
        let presentation = Deck::read(on.clone()).map_or_else(
            |_| "ppt/presentation.xml".to_owned(),
            |deck| deck.presentation().to_owned(),
        );
        let app = ooxml_slides::app::app_part(&from).or_else(|| ooxml_slides::app::app_part(on));
        let slide_ids = slide_ids(on, &from);
        let templates = template_parts(on);
        let mut parts = Vec::new();
        let mut shaped = BTreeMap::new();
        let mut unstamped = BTreeMap::new();
        let mut comment_parts = BTreeMap::new();
        for name in from.changed_parts(on) {
            let name = normalize(&name);
            let kind = (name != CONTENT_TYPES_PART && !name.ends_with(".rels"))
                .then(|| comments::kind_of(on, &from, &name))
                .flatten();
            let how = if let Some(kind) = kind {
                comment_parts.insert(name.clone(), kind);
                How::Comments
            } else if !from.has_part(&name) {
                How::Removed
            } else if name == CONTENT_TYPES_PART {
                How::Types
            } else if name.ends_with(".rels") {
                How::Rels
            } else if name == presentation {
                How::Presentation
            } else if app.as_deref() == Some(name.as_str()) {
                if app_as_saved(base, &from, &name) {
                    continue;
                }
                How::App
            } else if !on.has_part(&name) {
                How::Added
            } else if slide_ids.contains_key(&name) || templates.contains(&name) {
                match by_shape(&name, tree(on, &name), tree(&from, &name)) {
                    Taken::Shapes(by) => {
                        shaped.insert(name.clone(), by);
                        How::Shapes
                    }
                    Taken::Unstamped(tree) => {
                        unstamped.insert(name.clone(), tree);
                        How::Whole
                    }
                    Taken::Whole => How::Whole,
                }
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
        let comments_changed = comments::changes(&comment_parts, on, &from);
        Arrival {
            from,
            raw,
            parts,
            whole,
            presentation,
            presentation_changed,
            shaped,
            unstamped,
            comments: comment_parts,
            comments_changed,
            templates,
            editor: String::new(),
            renumbered: Vec::new(),
        }
    }

    /// Take the slide `part` whole: its patches could not be placed ([`Unlanded::Unplaced`]).
    pub(crate) fn widen(&mut self, part: &str) {
        if self.shaped.remove(part).is_some() {
            for (name, how) in &mut self.parts {
                if name == part {
                    *how = How::Whole;
                }
            }
            self.whole.insert(part.to_owned());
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

    /// What each step of `store`'s since `base` changed in the parts theirs merges: the
    /// presentation part, where theirs changed it, and each comments part theirs changed
    /// ([`Since`]), from the versions the step was made on and made, as the history holds
    /// them. Asked with the store's receive gate closed (in its `touches`), so the steps
    /// listed are every step the receive weighs: one committed after this was asked would
    /// be missing, and count as meeting theirs.
    pub(crate) fn steps_since(&self, store: &Store<DeckDoc>, base: Seq) -> Since {
        let mut out = Since::default();
        let key = DeckKey::Part(self.presentation.clone());
        let comment_keys: Vec<DeckKey> = self.comments_changed.keys().map(|p| DeckKey::Part(p.clone())).collect();
        for step in store.steps().into_iter().filter(|s| s.step > base) {
            let wrote = |key: &DeckKey| step.writes.keys().is_none_or(|keys| keys.contains(key));
            let presentation = !self.presentation_changed.is_empty() && wrote(&key);
            let comments = comment_keys.iter().any(wrote);
            if !presentation && !comments {
                continue;
            }
            let Some((before, after)) = store.step_versions(step.step) else {
                continue;
            };
            let (before, after) = (before.doc().package(), after.doc().package());
            if presentation {
                let changed = presentation::changed(
                    tree(before, &self.presentation).as_ref(),
                    tree(after, &self.presentation).as_ref(),
                );
                out.presentation.insert(step.step, changed);
            }
            if comments {
                out.comments
                    .insert(step.step, comments::changes(&self.comments, before, after));
            }
        }
        out
    }

    /// Whether `step` touched what their version changes: it read or wrote a part theirs
    /// takes whole or removes, or changed in the presentation part or a comments part what
    /// theirs changed (`since`: what each step changed there, [`Arrival::steps_since`]). A
    /// step that read by a condition touches it.
    pub(crate) fn touches(&self, step: &StepInfo<DeckKey>, conditioned: bool, since: &Since) -> bool {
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
        let (Some(reads), Some(writes)) = (step.reads.keys(), step.writes.keys()) else {
            return true;
        };
        // a slide taken by shape: a shape (or what is outside its shape tree) both changed,
        // or the slide read or written whole
        for (name, by) in &self.shaped {
            let read =
                |key: &DeckKey| by.touched.contains(key) || (!by.quiet && *key == DeckKey::Content(name.clone()));
            let wrote = |key: &DeckKey| by.touched.contains(key) || *key == DeckKey::Part(name.clone());
            if reads.iter().any(read) || writes.iter().any(wrote) {
                return true;
            }
        }
        // a comment both changed, or one in a thread one side removed
        for (part, theirs) in &self.comments_changed {
            if writes.contains(&DeckKey::Part(part.clone()))
                && since
                    .comments
                    .get(&step.step)
                    .is_none_or(|ours| ours.get(part).is_some_and(|ours| ours.meets(theirs)))
            {
                return true;
            }
        }
        let wrote_presentation = writes.contains(&DeckKey::Part(self.presentation.clone()));
        if wrote_presentation && !self.presentation_changed.is_empty() {
            return since
                .presentation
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
    pub(crate) fn prepare(&mut self, tx: &mut Txn<'_, DeckDoc>, base: &DeckDoc) -> Result<(), Unlanded> {
        let on = base.package();
        let before = tx.doc().clone();
        let mut landed = given::Landed::default();
        // ours moved out of the way first, the bookkeeping last, merged over the parts as they land
        for (name, how) in &self.parts {
            if *how == How::Added {
                if let Some(to) = self.moved_ours(tx, name)? {
                    landed.moved.insert(name.clone(), to);
                }
            }
        }
        self.comments_apart(tx, on)?;
        let order = [
            How::Removed,
            How::Whole,
            How::Shapes,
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
                    How::Shapes => {
                        let shapes = self.shapes_landed(tx, on, name, unchanged)?;
                        let shapes = shapes.into_iter().map(|(was, now)| (name.clone(), was, now));
                        landed.shapes.extend(shapes);
                        continue;
                    }
                    How::Comments => continue,
                    How::Whole | How::Added => None,
                    How::App => {
                        tx.write(DeckChange::AppBase(self.raw.clone()))?;
                        None
                    }
                    How::Presentation | How::Rels | How::Types if unchanged || here.is_none() => None,
                    How::Presentation => Some(Merge::Presentation {
                        part: name.clone(),
                        base: tree(on, name),
                        theirs: theirs(&self.from, name)?,
                        masters: Arc::new((templates::targets(on, name), templates::targets(&self.from, name))),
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
                        landing: self
                            .unstamped
                            .get(name)
                            .map_or(Landing::Theirs, |tree| Landing::Tree(tree.clone())),
                    },
                };
                tx.write(change)?;
            }
        }
        self.bookkeeping_landed(tx, on)?;
        self.given_landed(tx, &before, on, &landed)
    }

    /// What follows once every part landed on `tx`'s head (`on`: the base's package): the
    /// master and layout ids of ours that clash renumbered, where theirs changed a layout, a
    /// master or the presentation; each slide whose comments changed wired again; the ids their
    /// parts hold seen.
    fn bookkeeping_landed(&mut self, tx: &mut Txn<'_, DeckDoc>, on: &Package) -> Result<(), Unlanded> {
        if self
            .parts
            .iter()
            .any(|(name, _)| self.templates.contains(name) || *name == self.presentation)
        {
            templates::ids_renumbered(tx, &self.presentation, on, &self.from)?;
        }
        comments::landed(tx, on, &self.from, &self.comments)?;
        let seen = self.ids();
        if !seen.is_empty() {
            tx.write(DeckChange::Seen(seen))?;
        }
        Ok(())
    }

    /// The addresses given on `before` that name theirs, or nothing, now they landed on `tx`'s
    /// head, kept in the ledger.
    fn given_landed(
        &mut self,
        tx: &mut Txn<'_, DeckDoc>,
        before: &DeckDoc,
        on: &Package,
        landed: &given::Landed,
    ) -> Result<(), Unlanded> {
        let changed: BTreeSet<&str> = self.parts.iter().map(|(name, _)| name.as_str()).collect();
        let pairs = given::pairs((before, tx.doc()), (on, &self.from), &changed, landed);
        if !pairs.is_empty() {
            tx.write(DeckChange::Seen(Seen {
                given: before.given().after(&pairs, &self.editor),
                ..Seen::default()
            }))?;
        }
        self.renumbered = pairs.into_iter().collect();
        Ok(())
    }

    /// Each comments part both added since the base (`on`) for two slides: ours moved out of
    /// the way, theirs taken whole, not merged by comment.
    fn comments_apart(&mut self, tx: &mut Txn<'_, DeckDoc>, on: &Package) -> Result<(), Unlanded> {
        let apart: Vec<String> = self
            .comments
            .iter()
            .filter(|(name, kind)| {
                **kind == Kind::Threads
                    && !on.has_part(name)
                    && tx.doc().package().has_part(name)
                    && self.from.has_part(name)
                    && !comments::one_slides(tx.doc().package(), &self.from, name)
            })
            .map(|(name, _)| name.clone())
            .collect();
        for name in apart {
            self.moved_ours(tx, &name)?;
            self.comments.remove(&name);
            self.comments_changed.remove(&name);
            for (part, how) in &mut self.parts {
                if *part == name {
                    *how = How::Added;
                }
            }
        }
        Ok(())
    }

    /// The slide `name` taken by shape on `tx`'s head (`unchanged`: the part there is still
    /// the base's): their patches as they are, else moved past what changed here since, and
    /// the shapes of ours that meet theirs renumbered (each by its local id before and after).
    fn shapes_landed(
        &self,
        tx: &mut Txn<'_, DeckDoc>,
        on: &Package,
        name: &str,
        unchanged: bool,
    ) -> Result<Vec<(String, String)>, Unlanded> {
        let (Some(by), Some(here)) = (self.shaped.get(name), tree(tx.doc().package(), name)) else {
            return Ok(Vec::new());
        };
        // (a master's layout list, both sides', merges by layout after the rest)
        let listing = !unchanged && by.unlisted.is_some();
        let placed = match by.unlisted.as_ref().filter(|_| listing) {
            None if unchanged => by.patches.clone(),
            unlisted => {
                let ours = ooxml_xml::diff(&by.base, &here);
                placed_past(unlisted.unwrap_or(&by.patches), &ours, First::Past)
                    .map_err(|_| Unlanded::Unplaced(name.to_owned()))?
            }
        };
        tx.write(DeckChange::Arrived {
            part: name.to_owned(),
            from: self.from.clone(),
            landing: Landing::Shapes {
                patches: placed.into(),
                keys: by.keys.clone().into(),
            },
        })?;
        if listing {
            templates::list_landed(tx, name, on, &self.from)?;
        }
        if unchanged {
            return Ok(Vec::new());
        }
        ours_renumbered(tx, name, by, &here)
    }

    /// A part of ours made since the base under the name of one theirs added (other bytes),
    /// with its relationships part, moved to a name of its own: that name.
    fn moved_ours(&self, tx: &mut Txn<'_, DeckDoc>, name: &str) -> Result<Option<String>, Unlanded> {
        let package = tx.doc().package();
        let same = match (package.read(name), self.from.read(name)) {
            (Ok(Some(ours)), Ok(Some(theirs))) => ours == theirs,
            (Ok(None), _) => true,
            _ => false,
        };
        if same {
            return Ok(None);
        }
        let to = ooxml_opc::merge::fresh_name(package, &self.from, name);
        let rels = ooxml_opc::merge::targeting(package, name).map_err(model)?;
        let own_rels = rels_for(name);
        let own = package.has_part(&own_rels).then(|| rels_for(&to));
        tx.write(DeckChange::Merged(Merge::Moved {
            from: name.to_owned(),
            to: to.clone(),
            rels,
        }))?;
        if let Some(to) = own {
            tx.write(DeckChange::Merged(Merge::Moved {
                from: own_rels,
                to,
                rels: Vec::new(),
            }))?;
        }
        Ok(Some(to))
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
            .filter(|(_, how)| matches!(how, How::Whole | How::Added | How::Shapes))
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

/// Each slide part's `sldId`, in the base `on` or theirs `from`.
fn slide_ids(on: &Package, from: &Package) -> BTreeMap<String, u32> {
    [on, from]
        .into_iter()
        .filter_map(|package| Deck::read(package.clone()).ok())
        .flat_map(|deck| {
            deck.slides()
                .iter()
                .map(|s| (normalize(&s.part), s.id))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Whether `from`'s `app.xml` (the part `app`) is the one our save of `base` writes. Our save
/// brings `app.xml` up to date with the slides changed since the deck was opened
/// ([`ooxml_slides::app::saved_with_app`]), while a version keeps the part as it was opened:
/// the edits never touch it, so undo and redo stay exact. Our own save of a version coming
/// back unedited so differs from that version in `app.xml`, and there only: no change of
/// theirs. (A save in PowerPoint rewrites the part its own way, and that is theirs.)
fn app_as_saved(base: &DeckDoc, from: &Package, app: &str) -> bool {
    let (Ok(deck), Ok(opened)) = (Deck::read(base.package().clone()), Deck::read(base.app_base().clone())) else {
        return false;
    };
    let Ok(saved) = ooxml_slides::app::saved_with_app(&deck, &opened) else {
        return false;
    };
    matches!((saved.tree(app), from.tree(app)), (Ok(Some(ours)), Ok(Some(theirs))) if ours == theirs)
}

/// The layouts and masters of the deck `on`.
fn template_parts(on: &Package) -> BTreeSet<String> {
    Deck::read(on.clone()).map_or_else(
        |_| BTreeSet::new(),
        |deck| {
            deck.parts(ooxml_slides::PartKind::Layout)
                .chain(deck.parts(ooxml_slides::PartKind::Master))
                .map(normalize)
                .collect()
        },
    )
}

/// How a slide both have is taken.
enum Taken {
    /// By shape.
    Shapes(ByShape),
    /// Whole, as theirs with the stamps of copies dropped.
    Unstamped(Tree),
    /// Whole, as their file has it.
    Whole,
}

/// The slide, layout or master `name` of theirs (`theirs`), made from the base's (`base`),
/// taken by shape where its change is one of members ([`sheet_patch::patched`]), the stamps
/// PowerPoint copied with a shape dropped first; a master's layout list changed apart
/// ([`templates::unlisted`]).
fn by_shape(name: &str, base: Option<Tree>, theirs: Option<Tree>) -> Taken {
    let (Some(base), Some(theirs)) = (base, theirs) else {
        return Taken::Whole;
    };
    let dropped = copies_unstamped(Some(base.root()), theirs.root()).map(|root| theirs.with_root(Arc::new(root)));
    let theirs = dropped.clone().unwrap_or(theirs);
    let whole = || dropped.clone().map_or(Taken::Whole, Taken::Unstamped);
    let Some(keyed) = sheet_patch::patched(name, &base, &theirs) else {
        return whole();
    };
    let unlisted = match templates::unlisted(&base, &theirs) {
        Some(unlisted) => match sheet_patch::patched(name, &base, &unlisted) {
            Some(patches) => Some(patches.into_iter().map(|(patch, _)| patch).collect()),
            None => return whole(),
        },
        None => None,
    };
    let locals = |tree: &Tree| sheet_patch::shape_tree(tree.root()).map(|(_, members)| members);
    let base_locals: BTreeSet<String> = locals(&base)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, _, local)| local)
        .collect();
    let added: Vec<(String, Option<String>)> = locals(&theirs)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, element, local)| {
            let local = local.filter(|l| !base_locals.contains(l))?;
            Some((
                local,
                properties_of(&element).and_then(|p| attr(p, "id")).map(str::to_owned),
            ))
        })
        .collect();
    let sheet = DeckKey::Sheet(name.to_owned());
    let mut keys = Vec::new();
    let mut touched = BTreeSet::new();
    let mut on = base.clone();
    let mut quiet = true;
    for (patch, written) in &keyed {
        // a change outside the shape tree writes the sheet alone; members added, removed or
        // moved write it with their own keys, and meet only where a shape is both sides'; a
        // comment's `commentRel` extension and a master's layout list are bookkeeping, and
        // meet nothing
        let listing = templates::listing_only(&on, patch);
        quiet &= listing;
        let bookkeeping = listing || comments::rel_only(&on, patch);
        on = patch.apply(&on).unwrap_or(on);
        let outside = !bookkeeping && written.iter().all(|key| *key == sheet);
        for key in written {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
            let meets = match key {
                DeckKey::Shape { local, .. } => base_locals.contains(local),
                _ => outside,
            };
            if meets {
                touched.insert(key.clone());
            }
        }
    }
    Taken::Shapes(ByShape {
        base,
        patches: keyed.into_iter().map(|(patch, _)| patch).collect(),
        keys,
        touched,
        base_locals,
        added,
        unlisted,
        quiet,
    })
}

/// The shapes of ours on the slide `name` (added here since the base: `here` is the part
/// before theirs landed) that meet one theirs added -- the same `cNvPr@id`, or the same local
/// id -- renumbered on `tx`'s head as PowerPoint renumbers the later of two: the highest id
/// the slide holds or the ledger has seen plus one, each in turn. Each keeps its own stamp
/// (its address) unless theirs has that local id too, when it is stamped with its new id;
/// the connectors of ours glued to it follow. Each renumbered, by its local id before and after.
fn ours_renumbered(
    tx: &mut Txn<'_, DeckDoc>,
    name: &str,
    by: &ByShape,
    here: &Tree,
) -> Result<Vec<(String, String)>, Unlanded> {
    if by.added.is_empty() {
        return Ok(Vec::new());
    }
    let Some(merged) = tree(tx.doc().package(), name) else {
        return Ok(Vec::new());
    };
    let Some((path, members)) = sheet_patch::shape_tree(merged.root()) else {
        return Ok(Vec::new());
    };
    let ours: Vec<Arc<Element>> = sheet_patch::shape_tree(here.root())
        .map(|(_, members)| members)
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, _, local)| local.as_ref().is_some_and(|l| !by.base_locals.contains(l)))
        .map(|(_, element, _)| element)
        .collect();
    let theirs_ids: BTreeSet<&str> = by.added.iter().filter_map(|(_, id)| id.as_deref()).collect();
    let theirs_locals: BTreeSet<&str> = by.added.iter().map(|(local, _)| local.as_str()).collect();
    let Ok(deck) = Deck::read(tx.doc().package().clone()) else {
        return Ok(Vec::new());
    };
    let Some(slide) = deck.slides().iter().find(|s| normalize(&s.part) == name).map(|s| s.id) else {
        return Ok(Vec::new());
    };
    let key = LedgerKey::Slide(slide);
    let index = ShapeIndex::of_part(merged.root());
    let mut taken = tx
        .doc()
        .seen()
        .shape_ids_taken(&key, &index)
        .unwrap_or_else(|_| index.numeric_ids());
    let mut changed: Vec<Renumbered> = Vec::new();
    let mut renames: Vec<(String, u64)> = Vec::new();
    for (place, element, _) in &members {
        if !ours.iter().any(|o| Arc::ptr_eq(o, element)) {
            continue;
        }
        let Some(properties) = properties_of(element) else {
            continue;
        };
        let Some(id) = attr(properties, "id") else { continue };
        let own = stamp(properties).unwrap_or(id).to_owned();
        let same_local = theirs_locals.contains(own.as_str());
        if !same_local && !theirs_ids.contains(id) {
            continue;
        }
        let new = taken.iter().max().copied().unwrap_or(0) + 1;
        taken.insert(new);
        let value = if same_local { new.to_string() } else { own.clone() };
        let Some(made) = renumbered(merged.root(), element, new, &value) else {
            continue;
        };
        renames.push((id.to_owned(), new));
        changed.push(Renumbered {
            place: *place,
            was: Arc::clone(element),
            now: made,
            before: own,
            after: value,
        });
    }
    if changed.is_empty() {
        return Ok(Vec::new());
    }
    glued_follow(&members, &ours, &renames, &mut changed);
    let mut seen = Seen::default();
    seen.shapes.insert(key, renames.iter().map(|(_, new)| *new).collect());
    let locals = changed.iter().map(|c| (c.before.clone(), c.after.clone())).collect();
    written_out(tx, name, &path, changed, seen)?;
    Ok(locals)
}

/// The members of ours `changed` written in the slide `name` (whose shape tree is at
/// `path`), each keyed by its local id before and after, and the ids drawn (`seen`).
fn written_out(
    tx: &mut Txn<'_, DeckDoc>,
    name: &str,
    path: &ooxml_xml::NodePath,
    changed: Vec<Renumbered>,
    seen: Seen,
) -> Result<(), Unlanded> {
    let shape = |local: &str| DeckKey::Shape {
        part: name.to_owned(),
        local: local.to_owned(),
    };
    for made in changed {
        let patch = Patch::splice(
            path.clone(),
            made.place,
            vec![Node::Element(made.was)],
            vec![Node::Element(Arc::new(made.now))],
        );
        tx.write(DeckChange::Patched {
            part: name.to_owned(),
            patch,
            keys: Arc::from([shape(&made.before), shape(&made.after)]),
            restores: None,
        })?;
    }
    tx.write(DeckChange::Seen(seen))?;
    Ok(())
}

/// A member of ours renumbered (or a connector of ours glued to one).
struct Renumbered {
    /// Its place among the shape tree's children.
    place: usize,
    /// It as it was.
    was: Arc<Element>,
    /// It as it is.
    now: Element,
    /// Its local id before and after.
    before: String,
    after: String,
}

/// The connectors among `ours` (of the shape tree's `members`) glued to a shape renumbered
/// (`renames`: its id before, and after) glued to its new id, in `changed`.
fn glued_follow(
    members: &[sheet_patch::Member],
    ours: &[Arc<Element>],
    renames: &[(String, u64)],
    changed: &mut Vec<Renumbered>,
) {
    for (place, element, _) in members {
        if !ours.iter().any(|o| Arc::ptr_eq(o, element)) {
            continue;
        }
        let at = changed.iter().position(|c| c.place == *place);
        let mut now = at
            .and_then(|k| changed.get(k))
            .map_or_else(|| Element::clone(element), |c| c.now.clone());
        let mut glued = false;
        for (old, new) in renames {
            if let Some(next) = reglued(&now, old, *new) {
                now = next;
                glued = true;
            }
        }
        if !glued {
            continue;
        }
        match at.and_then(|k| changed.get_mut(k)) {
            Some(slot) => slot.now = now,
            None => {
                let local = properties_of(element)
                    .and_then(|p| stamp(p).or_else(|| attr(p, "id")))
                    .unwrap_or_default()
                    .to_owned();
                changed.push(Renumbered {
                    place: *place,
                    was: Arc::clone(element),
                    now,
                    before: local.clone(),
                    after: local,
                });
            }
        }
    }
}

/// `name`'s tree in `package`, where it is XML.
fn tree(package: &Package, name: &str) -> Option<Tree> {
    package.tree(name).ok().flatten()
}

/// Their part `name`'s tree.
fn theirs(from: &Package, name: &str) -> Result<Tree, Unlanded> {
    Ok(from
        .tree(name)
        .map_err(model)?
        .ok_or_else(|| model(ooxml_opc::OpcError::NoPart(name.to_owned())))?)
}

/// A package error as the store's.
fn model(error: ooxml_opc::OpcError) -> Error<DeckDoc> {
    ooxml_store::StoreError::Model(crate::model::DeckError::Package(error))
}

#[cfg(test)]
mod tests;
