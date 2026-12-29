//! Owns: a deck edit as a tool's handler makes one (phase 4, T2): the edit itself
//! ([`DeckEdit`]: what it writes, worked out on the version it runs on, and again on a newer
//! one where a commit came first), what it is handed to work on ([`Working`]: the deck at
//! that version; each part's tree as the edit has written it so far; the shapes it mutates,
//! stamped with their ids on their first mutation; the new shape and slide ids it draws from
//! the seen-id ledger; and everything it read, which its commit depends on; the
//! relationships its changed parts stopped using released when it finishes, as 0.1's slide
//! settles after a change), and how a handler has one run ([`DeckEditor`]: one step, or one
//! op of a host's batch).
//!
//! Must not: commit or know the store (the session's format runs an edit through the deck's
//! store, `ooxml-session-slides`), or draw an id but from the ledger it is handed.

use crate::checks::{Measuring, Told};
use crate::shapes::bonded::{follow, followed::Followed};
use ooxml_fonts::OfficeTables;
use ooxml_opc::name::{normalize, rels_for};
use ooxml_opc::release::{extension_of, lasting_extensions, references, release, Released};
use ooxml_opc::{Package, PartVersion, CONTENT_TYPES_PART};
use ooxml_slides::provenance::tags::Stored;
use ooxml_slides::reshape::{element_at, node_path, replaced_at};
use ooxml_slides::stamp::{identity_kept, stamped_shape};
use ooxml_slides::{slide_ids_in, Deck, LedgerKey, PartKind, Seen, SeenIds, ShapeIndex};
use ooxml_tools::ToolError;
use ooxml_xml::Tree;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

/// Where a deck edit's internal errors say they came from.
const WHERE: &str = "tools-slides:edit";

/// One edit of a deck: worked out on the version it runs on (and again, from the start,
/// where another commit came first: it reads only what it is handed).
pub trait DeckEdit: Sync {
    /// Make the edit in `working`; what it returns is the handler's.
    ///
    /// # Errors
    /// The edit's refusal: nothing it wrote is kept.
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError>;

    /// Whether what it writes in a slide's, layout's or master's part depends only on the
    /// shapes it names ([`Working::reads_shape`], [`Working::mutating`],
    /// [`Working::change_shape`]) and on the part not being replaced whole: its commit then
    /// conflicts only with another's change of those shapes, so writers of other shapes of
    /// one slide commit beside it without its being prepared again (phase 4 CF-D2). An edit
    /// says so only where nothing else of such a part that it reads -- through
    /// [`Working::tree`], [`Working::deck`] or [`Working::deck_now`] -- decides what it
    /// writes or returns. No by default: each part it reads is read whole.
    fn reads_shapes_only(&self) -> bool {
        false
    }
}

/// How a deck tool's handler runs its edits: each one step of the deck's history, or, in a
/// host's batch, one op of the batch's transaction.
pub trait DeckEditor {
    /// Run `edit` on the deck as it is now (the head, or the version a batch's ops so far
    /// left): committed, its draws kept in the ledger.
    ///
    /// # Errors
    /// The edit's refusal, nothing changed; the store's, as a tool's error.
    fn run(&self, edit: &dyn DeckEdit) -> Result<Edited, ToolError>;

    /// Run `edit` on the deck as it is now and keep none of what it wrote, only the ids it
    /// drew, which the ledger keeps (0.1's preview: an id a preview handed out is not handed
    /// out again); what it returned.
    ///
    /// # Errors
    /// The edit's refusal; the store's, as a tool's error.
    fn preview(&self, edit: &dyn DeckEdit) -> Result<Value, ToolError>;
}

/// What running an edit did.
#[derive(Debug, Clone, PartialEq)]
pub struct Edited {
    /// What the edit returned.
    pub out: Value,
    /// Whether it changed the deck (an edit that writes nothing makes no step).
    pub changed: bool,
}

/// What an edit is handed: the deck at the version it runs on, and what it has written,
/// mutated, drawn and read so far.
pub struct Working {
    deck: Deck,
    seen: SeenIds,
    /// The parts it wrote, as it left them, in the order first written.
    written: Vec<(String, Content)>,
    reads: Reads,
    drawn: Seen,
    /// The relationship ids each part it mutates referred to before (0.1's `_watch`):
    /// those it no longer refers to are released when it finishes.
    watched: BTreeMap<String, BTreeSet<String>>,
    /// Whether a slide's, layout's or master's part is read by shape only
    /// ([`DeckEdit::reads_shapes_only`]).
    shapes_only: bool,
    /// The Office tables the deck's text is measured with (the font bundle's).
    office: Arc<OfficeTables>,
    /// The deck [`Working::deck_now`] read last: the next is read from it, so that what the
    /// edit wrote before it (a slide added: the presentation, its relationships, the content
    /// types) is not read again with every slide's relationships each time.
    last: Mutex<Option<Deck>>,
    /// The shapes of the tree indexed last, by its root: an edit of many shapes of a slide asks
    /// for each of them again and again ([`Working::index`]).
    indexed: Option<(Arc<ooxml_xml::Element>, Arc<ShapeIndex>)>,
    told: Vec<Told>,
    /// The new icons, by part and local id, that their cells put in their places once the edit is done
    /// ([`Working::leaves_to_cell`]).
    left_to_cells: BTreeSet<(String, String)>,
}

/// What an edit read, which its commit depends on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reads {
    /// Parts, by name.
    pub parts: BTreeSet<String>,
    /// The ledger's shape ids, per slide or part.
    pub seen: BTreeSet<LedgerKey>,
    /// The ledger's slide ids.
    pub slide_ids: bool,
    /// Slides', layouts' and masters' parts read only by shape (an edit that reads shapes
    /// only, [`DeckEdit::reads_shapes_only`]): the commit depends on each not being replaced
    /// whole, and on the shapes in [`Reads::shapes`].
    pub sheets: BTreeSet<String>,
    /// The shapes read, by part and local id (a group's member reads the group).
    pub shapes: BTreeSet<(String, String)>,
    /// Slides', layouts' and masters' parts whose members were read by an edit reading by
    /// shape: which shapes the shape tree holds, their ids and order (a new shape's id drawn,
    /// its place at the end), not what is in each.
    pub members: BTreeSet<String>,
    /// The slides an edit of their design looked for icons tied to a table's cell on: which there are,
    /// and nothing else of the slide ([`crate::shapes::bonded`]).
    pub tied: BTreeSet<String>,
    /// Parts the edit relates to and did not make: the commit depends on each not being taken away or
    /// written whole ([`Working::show_image`], and every relationship it added).
    pub there: BTreeSet<String>,
    /// Parts the edit decided nothing (else) relates to (a part reaped, a slide removed):
    /// the commit depends on every relationship to each (the session's
    /// `DeckKey::Referenced`).
    pub referenced: BTreeSet<String>,
    /// The extensions whose `Default` the edit kept or dropped as some part, or none, is
    /// still named with one (a release that removed a part so named): the commit depends on
    /// which parts are so named (the session's `DeckKey::Named`).
    pub named: BTreeSet<String>,
    /// The extensions whose `Default` types a part the edit added, the content types left
    /// as they were: the commit depends on no part so named being taken away beside it,
    /// which may drop that `Default` (the session's `DeckKey::NamedGone`).
    pub defaulted: BTreeSet<String>,
    /// Whether the edit weighed every tags part of the deck (the slide numbers written by
    /// reference, kept current): the commit depends on each (the session's `DeckKey::Tags`).
    pub tags: bool,
}

/// A part as an edit wrote it.
#[derive(Debug, Clone)]
pub enum Content {
    /// A tree.
    Tree(Tree),
    /// Bytes, kept as they are (a part copied byte for byte: a theme a new notes master
    /// takes).
    Bytes(Arc<[u8]>),
    /// Removed (a part nothing uses any more, released).
    Removed,
}

/// What an edit made: the parts it wrote (in the order first written; a new one goes at
/// the end of the archive), the ids it drew and what it read.
#[derive(Debug, Clone)]
pub struct Writes {
    /// The parts, as the edit left them.
    pub parts: Vec<(String, Content)>,
    /// The ids it drew, which the ledger keeps once the edit is published.
    pub drawn: Seen,
    /// What it read.
    pub reads: Reads,
    /// The slide numbers by reference it kept current, as a reply lists them
    /// ([`crate::slide_refs::keep_current`]).
    pub renumbered: Vec<Value>,
    /// What the edit's own reply tells ([`Working::tells`]).
    pub told: Vec<Told>,
    /// What became of the icons tied to the tables it changed ([`crate::shapes::bonded`]).
    pub followed: Vec<Followed>,
}

impl Writes {
    /// The parts written as trees (what a test reads).
    #[must_use]
    pub fn trees(&self) -> Vec<(String, Tree)> {
        self.parts
            .iter()
            .filter_map(|(part, content)| match content {
                Content::Tree(tree) => Some((part.clone(), tree.clone())),
                Content::Bytes(_) | Content::Removed => None,
            })
            .collect()
    }
}

impl Working {
    /// `deck` at the version the edit runs on, whose ledger is `seen`, its text measured with
    /// `office`.
    #[must_use]
    pub fn new(deck: Deck, seen: SeenIds, office: Arc<OfficeTables>) -> Working {
        let mut reads = Reads::default();
        // (the deck's structure: its slides, layouts and masters, read from its presentation)
        reads.parts.insert(normalize(deck.presentation()));
        Working {
            deck,
            seen,
            written: Vec::new(),
            reads,
            drawn: Seen::default(),
            watched: BTreeMap::new(),
            shapes_only: false,
            office,
            last: Mutex::new(None),
            indexed: None,
            told: Vec::new(),
            left_to_cells: BTreeSet::new(),
        }
    }

    /// The edit's own reply tells `told`: the checks of that reply, and of no other, leave them out.
    pub fn tells(&mut self, told: Vec<Told>) {
        self.told = told;
    }

    /// This, reading slides', layouts' and masters' parts by shape only where `on` (the
    /// edit's [`DeckEdit::reads_shapes_only`]).
    #[must_use]
    pub fn shapes_only(mut self, on: bool) -> Working {
        self.shapes_only = on;
        self
    }

    /// The edit read the shape `local` of `part` (and, by shape only, `part`): its commit
    /// depends on it.
    pub fn reads_shape(&mut self, part: &str, local: &str) {
        let part = normalize(part);
        self.read(&part);
        self.reads.shapes.insert((part, local.to_owned()));
    }

    /// The edit measured or placed a shape of the slide, layout or master `part` (its text
    /// laid out, its frame or look resolved, as it inherits from the parts above it): its
    /// commit depends on the layout, the master and the theme (its fonts and colours) it
    /// inherits from, and on the deck's table styles (a table's text is laid out in its
    /// style), each read whole.
    pub fn reads_design(&mut self, part: &str) {
        let part = normalize(part);
        let deck = &self.deck;
        let (layout, master) = match deck.slides().iter().find(|s| s.part == part) {
            Some(slide) => (slide.layout.clone(), slide.master.clone()),
            None if deck.kind_of(&part) == Some(PartKind::Layout) => (None, deck.master_of(&part).map(str::to_owned)),
            None => (None, None),
        };
        let theme = master.as_deref().and_then(|m| deck.theme_of(m)).map(str::to_owned);
        let styles = deck.table_styles_part().ok().flatten();
        for read in [layout, master, theme, styles].into_iter().flatten() {
            self.reads.parts.insert(normalize(&read));
        }
    }

    /// The edit read which shapes the slide, layout or master `part` holds, their ids and
    /// their order (a new shape's id drawn, its place at the end; a shape moved in front of
    /// the others): by shape only, the part's members ([`Reads::members`]); else the part
    /// whole.
    pub fn reads_members(&mut self, part: &str) {
        let part = normalize(part);
        self.read(&part);
        if self.reads.sheets.contains(&part) {
            self.reads.members.insert(part);
        } else {
            self.reads.parts.insert(part);
        }
    }

    /// The edit read `part`: whole, or, reading by shape, only as not replaced whole where
    /// it is a slide's, layout's or master's.
    fn read(&mut self, part: &str) {
        let by_shape = self.shapes_only
            && matches!(
                self.deck.kind_of(part),
                Some(PartKind::Slide | PartKind::Layout | PartKind::Master)
            );
        if by_shape {
            self.reads.sheets.insert(part.to_owned());
        } else {
            self.reads.parts.insert(part.to_owned());
        }
    }

    /// The deck at the version the edit runs on, as it was before the edit (a part's tree as
    /// the edit has written it: [`Working::tree`]).
    #[must_use]
    pub fn deck(&self) -> &Deck {
        &self.deck
    }

    /// The Office tables the deck's text is measured with.
    #[must_use]
    pub fn office(&self) -> &Arc<OfficeTables> {
        &self.office
    }

    /// The deck as the edit has left it so far: its parts as written (what an edit
    /// measures its result on).
    ///
    /// # Errors
    /// An internal error where the package or the deck cannot take a written part.
    pub fn deck_now(&self) -> Result<Deck, ToolError> {
        let package = self.package_now()?;
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let before = last.as_ref().unwrap_or(&self.deck);
        let deck = Deck::read_from(package, before).map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
        *last = Some(deck.clone());
        Ok(deck)
    }

    /// The package as the edit has left it so far.
    ///
    /// # Errors
    /// An internal error where the package cannot take a written part.
    pub fn package_now(&self) -> Result<Package, ToolError> {
        let mut package = self.deck.package().clone();
        for (part, content) in &self.written {
            package = match content {
                Content::Tree(tree) if package.has_part(part) => package
                    .with_tree(part, tree.clone())
                    .map_err(|e| ToolError::internal(e.to_string(), WHERE))?,
                Content::Tree(tree) => package.with_new_tree(part, tree.clone()),
                Content::Bytes(bytes) => package.with_bytes(part, Arc::clone(bytes)),
                Content::Removed if package.has_part(part) => package
                    .without(part)
                    .map_err(|e| ToolError::internal(e.to_string(), WHERE))?,
                Content::Removed => package,
            };
        }
        Ok(package)
    }

    /// The parts `after` (the package as the edit has left it, changed further: parts
    /// added, as `ooxml_slides::new_parts` adds them, or removed) changes, written: each as
    /// `after` holds it.
    ///
    /// # Errors
    /// As [`Working::package_now`].
    pub fn adopt(&mut self, after: &Package) -> Result<(), ToolError> {
        let now = self.package_now()?;
        for part in after.changed_parts(&now) {
            let content = match after.part(&part) {
                Some(PartVersion::Bytes(bytes)) => Content::Bytes(Arc::clone(bytes)),
                Some(_) => match after.tree(&part) {
                    Ok(Some(tree)) => Content::Tree(tree),
                    _ => return Err(ToolError::internal(format!("{part} is not XML"), WHERE)),
                },
                None => Content::Removed,
            };
            self.write(&part, content);
        }
        Ok(())
    }

    /// `part`'s tree as the edit has left it so far (read: the commit depends on it).
    ///
    /// # Errors
    /// An internal error where the package cannot read the part; a part it does not have
    /// is one too (an edit names only parts the deck has).
    pub fn tree(&mut self, part: &str) -> Result<Tree, ToolError> {
        #[cfg(test)]
        work::did(|w| w.part_reads += 1);
        let part = normalize(part);
        self.read(&part);
        match self.written.iter().find(|(name, _)| *name == part) {
            Some((_, Content::Tree(tree))) => return Ok(tree.clone()),
            // a part copied as it was stored (a duplicated slide's notes page), read as the
            // package reads it
            Some((_, Content::Bytes(bytes))) => {
                return ooxml_xml::parse(bytes, &self.deck.package().limits().xml)
                    .map_err(|e| ToolError::internal(format!("{part}: {e}"), WHERE))
            }
            Some((_, Content::Removed)) => return Err(ToolError::internal(format!("the edit removed {part}"), WHERE)),
            None => {}
        }
        match self.deck.package().tree(&part) {
            Ok(Some(tree)) => Ok(tree),
            Ok(None) => Err(ToolError::internal(format!("the deck has no part {part}"), WHERE)),
            Err(error) => Err(ToolError::internal(error.to_string(), WHERE)),
        }
    }

    /// `part` holds `tree` from now on.
    pub fn put(&mut self, part: &str, tree: Tree) {
        self.write(part, Content::Tree(tree));
    }

    /// `part` holds `bytes` from now on (an embedded package, kept as it is).
    pub fn put_bytes(&mut self, part: &str, bytes: Arc<[u8]>) {
        self.write(part, Content::Bytes(bytes));
    }

    /// The edit read `part` whole, beside the trees it asked for (an embedded workbook), or
    /// a slide's, layout's or master's beyond the shapes it names, also where it reads by
    /// shape (what it read there cannot be told by shape): its commit depends on all of it.
    pub fn depends_on(&mut self, part: &str) {
        self.reads.parts.insert(normalize(part));
    }

    /// The edit decided, reading `read`, that nothing (else) relates to each of
    /// `unreferenced` (what a release or a slide's removal says it decided on,
    /// [`ooxml_opc::release::Released`]): its commit depends on those parts and on every
    /// relationship to each.
    pub fn depends_on_references<'p>(
        &mut self,
        read: impl IntoIterator<Item = &'p String>,
        unreferenced: impl IntoIterator<Item = &'p String>,
    ) {
        for part in read {
            self.depends_on(part);
        }
        self.reads
            .referenced
            .extend(unreferenced.into_iter().map(|p| normalize(p)));
    }

    /// `released` taken in: its package adopted, what it decided on depended on
    /// ([`Working::depends_on_references`]).
    ///
    /// # Errors
    /// As [`Working::adopt`].
    pub fn adopt_released(&mut self, released: &Released) -> Result<(), ToolError> {
        self.depends_on_references(&released.read, &released.unreferenced);
        self.depends_on_names(&released.extensions);
        self.adopt(&released.package)
    }

    /// `stored` taken in (a shape's tag written or dropped,
    /// [`ooxml_slides::provenance::tags::stored`]): its package adopted where it changed
    /// anything, what it decided on depended on either way
    /// ([`Working::depends_on_references`]).
    ///
    /// # Errors
    /// As [`Working::adopt`].
    pub fn adopt_stored(&mut self, stored: &Stored) -> Result<(), ToolError> {
        self.depends_on_references(&stored.read, &stored.unreferenced);
        match &stored.package {
            Some(package) => self.adopt(package),
            None => Ok(()),
        }
    }

    /// The edit weighed every tags part of the deck (each slide number written by reference,
    /// [`crate::slide_refs::keep_current`]): its commit depends on every tags part there is.
    pub fn depends_on_tags(&mut self) {
        self.reads.tags = true;
    }

    /// The edit kept or dropped the `Default` of each of `extensions` as some part, or
    /// none, is still named with one (what a release says it decided on,
    /// [`ooxml_opc::release::Released::extensions`]): its commit depends on which parts are
    /// so named.
    pub fn depends_on_names<'e>(&mut self, extensions: impl IntoIterator<Item = &'e String>) {
        self.reads.named.extend(extensions.into_iter().cloned());
    }

    /// `part` holds `content` from now on.
    fn write(&mut self, part: &str, content: Content) {
        let part = normalize(part);
        self.read(&part);
        match self.written.iter_mut().find(|(name, _)| *name == part) {
            Some((_, held)) => *held = content,
            None => self.written.push((part, content)),
        }
    }

    /// The shape `local` of `part` is about to change: its id frozen into it where this is
    /// its first mutation (0.1's `_before_change`; main's ruling 2026-12-02: stamped on the
    /// first mutation, never on open). Call it before changing the shape, so the stamp holds
    /// the id it had.
    ///
    /// # Errors
    /// As [`Working::tree`].
    pub fn mutating(&mut self, part: &str, local: &str) -> Result<(), ToolError> {
        self.mutating_each(part, [local])
    }

    /// [`Working::mutating`] for each shape of `locals`, its part watched once.
    ///
    /// # Errors
    /// As [`Working::tree`].
    pub fn mutating_each<'l>(
        &mut self,
        part: &str,
        locals: impl IntoIterator<Item = &'l str>,
    ) -> Result<(), ToolError> {
        let tree = self.tree(part)?;
        self.watch(part, &tree);
        let mut root = Arc::clone(tree.root());
        for local in locals {
            self.reads_shape(part, local);
            if let Some(stamped) = ooxml_slides::stamp::stamped(&root, local) {
                root = Arc::new(stamped);
            }
        }
        if !Arc::ptr_eq(&root, tree.root()) {
            self.put(part, tree.with_root(root));
        }
        Ok(())
    }

    /// The shape `local` of `part` changed by `change`, run once, on the shape as it would be
    /// written: stamped with its id where this is its first mutation (as [`Working::mutating`]
    /// stamps it). `change` gives the shape as it makes it and its answer, or `None`. The
    /// part is written -- the stamp and the change together -- only where `change` gives a
    /// shape that differs from the one it was handed; else nothing is written, not even the
    /// stamp. Its answer; `None` where the part has no such shape or `change` gave none.
    ///
    /// # Errors
    /// As [`Working::tree`].
    pub fn change_shape<R>(
        &mut self,
        part: &str,
        local: &str,
        change: impl FnOnce(&ooxml_xml::Element) -> Option<(ooxml_xml::Element, R)>,
    ) -> Result<Option<R>, ToolError> {
        self.reads_shape(part, local);
        let tree = self.tree(part)?;
        let index = self.index(&tree);
        let root = tree.root();
        let Some(nodes) = index.find(local).and_then(|found| node_path(root, &found.path)) else {
            return Ok(None);
        };
        let Some(shape) = element_at(root, &nodes) else {
            return Ok(None);
        };
        let stamped = stamped_shape(root, shape, local);
        let base = stamped.as_ref().unwrap_or(shape);
        let Some((new, out)) = change(base) else {
            return Ok(None);
        };
        if new != *base {
            self.watched
                .entry(normalize(part))
                .or_default()
                .extend(references(shape));
            let kept = identity_kept(base, &new);
            if let Some(root) = replaced_at(root, &nodes, new) {
                let after = tree.with_root(Arc::new(root));
                if kept {
                    debug_assert_eq!(*index, ShapeIndex::of_part(after.root()), "{part} {local}");
                    self.indexed = Some((Arc::clone(after.root()), index));
                }
                self.put(part, after);
            }
        }
        Ok(Some(out))
    }

    /// The shapes of `tree`, a slide's, layout's or master's as the edit has it: kept for the
    /// next one that asks, and across [`Working::change_shape`], which leaves the others and
    /// their ids as they were.
    pub(crate) fn index(&mut self, tree: &Tree) -> Arc<ShapeIndex> {
        if let Some((root, index)) = &self.indexed {
            if Arc::ptr_eq(root, tree.root()) {
                return Arc::clone(index);
            }
        }
        let index = Arc::new(ShapeIndex::of_part(tree.root()));
        self.indexed = Some((Arc::clone(tree.root()), Arc::clone(&index)));
        index
    }

    /// The relationships `part` refers to as `tree` (before a change), kept for the edit's
    /// end, where those it no longer refers to are released.
    pub(crate) fn watch(&mut self, part: &str, tree: &Tree) {
        #[cfg(test)]
        work::did(|w| w.reference_walks += 1);
        self.watched
            .entry(normalize(part))
            .or_default()
            .extend(references(tree.root()));
    }

    /// `count` new shape ids for `part` (whose ledger is `key`'s): the lowest from 2 that
    /// neither the part as the edit left it nor the ledger has seen, the edit's earlier draws
    /// included.
    ///
    /// # Errors
    /// As [`Working::tree`]; the ledger's, as an internal error.
    pub fn new_shape_ids(&mut self, key: &LedgerKey, part: &str, count: usize) -> Result<Vec<u64>, ToolError> {
        let tree = self.tree(part)?;
        // (the ids in use are every shape's)
        self.reads_members(part);
        let index = self.index(&tree);
        self.reads.seen.insert(key.clone());
        let (ids, seen) = self
            .seen
            .next_shape_ids(key, &index, count)
            .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
        self.drew(&seen);
        Ok(ids)
    }

    /// A new `sldId`: above every one the presentation names now and the ledger has seen;
    /// `None` where none is left.
    ///
    /// # Errors
    /// As [`Working::tree`]; the ledger's, as an internal error.
    pub fn new_slide_id(&mut self) -> Result<Option<u32>, ToolError> {
        let presentation = self.deck.presentation().to_owned();
        let tree = self.tree(&presentation)?;
        let in_use = slide_ids_in(tree.root());
        self.reads.slide_ids = true;
        let drawn = self
            .seen
            .next_slide_id(&in_use)
            .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
        Ok(drawn.map(|(id, seen)| {
            self.drew(&seen);
            id
        }))
    }

    /// What the edit made, its parts settled: the slide numbers written by reference kept
    /// current where it changed the slide order ([`crate::slide_refs::keep_current`]); the icons
    /// tied to the cells of a table it changed, laid out as `measuring` measures, kept with them
    /// ([`crate::shapes::bonded`]); the relationships a part it mutated referred to before and no
    /// longer does released, and the parts only they led to removed (0.1's `_settle`,
    /// `OpcPackage.release`).
    ///
    /// # Errors
    /// An internal error where a part is not XML.
    pub fn finish(mut self, measuring: Measuring<'_>) -> Result<Writes, ToolError> {
        // slide numbers written by reference, kept current where the slide order or the first
        // number changed: only an edit that wrote the presentation can have changed either
        let presentation = normalize(self.deck.presentation());
        let renumbered = if self.written.iter().any(|(part, _)| *part == presentation) {
            crate::slide_refs::keep_current(&mut self, false)?
        } else {
            Vec::new()
        };
        let followed = follow(&mut self, measuring)?;
        self.settle()?;
        self.rely_on_related()?;
        let base = self.deck.package().clone();
        self.written
            .retain(|(part, content)| !matches!(content, Content::Removed) || base.has_part(part));
        self.reads.defaulted = self.defaulted()?;
        Ok(Writes {
            parts: self.written,
            drawn: self.drawn,
            reads: self.reads,
            renumbered,
            told: self.told,
            followed,
        })
    }

    /// The extensions whose `Default` types a part the edit added (the base has no part of
    /// that name), where the edit left the content types as they were (one it wrote meets
    /// any other writer of them); none of [`lasting_extensions`].
    ///
    /// # Errors
    /// As [`Working::package_now`]; the content types not XML, as an internal error.
    fn defaulted(&self) -> Result<BTreeSet<String>, ToolError> {
        let types = normalize(CONTENT_TYPES_PART);
        if self.written.iter().any(|(part, _)| *part == types) {
            return Ok(BTreeSet::new());
        }
        let base = self.deck.package();
        let added: Vec<&String> = self
            .written
            .iter()
            .filter(|(part, content)| !matches!(content, Content::Removed) && !base.has_part(part))
            .map(|(part, _)| part)
            .collect();
        if added.is_empty() {
            return Ok(BTreeSet::new());
        }
        let declared = base
            .content_types()
            .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
        let lasting = lasting_extensions(base);
        Ok(added
            .into_iter()
            .filter(|part| !declared.overrides.iter().any(|(name, _)| name == *part))
            .filter_map(|part| extension_of(part))
            .filter(|extension| {
                !lasting.contains(extension) && declared.defaults.iter().any(|(e, _)| e.to_lowercase() == *extension)
            })
            .collect())
    }

    /// The parts it mutated settled now, as 0.1's slide settles after each change: the
    /// relationships each referred to before and no longer does released, and the parts only
    /// they led to removed (so a part made next may take a released part's name, as 0.1's
    /// does).
    ///
    /// # Errors
    /// An internal error where a part is not XML.
    pub fn settle(&mut self) -> Result<(), ToolError> {
        for (part, before) in std::mem::take(&mut self.watched) {
            let tree = self.tree(&part)?;
            let now = references(tree.root());
            let dropped: Vec<String> = before.difference(&now).cloned().collect();
            if dropped.is_empty() {
                continue;
            }
            // (that nothing in the part refers to them any more is a read of the whole part,
            // also where the edit read it by shape: another writer's shape may refer to them)
            self.reads.parts.insert(part.clone());
            self.reads.parts.insert(rels_for(&part));
            let package = self.package_now()?;
            let released = release(&package, &part, &dropped).map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
            self.adopt_released(&released)?;
        }
        Ok(())
    }

    /// What it drew, where it is refused: no step keeps its writes, but an id it drew stays
    /// drawn (0.1: an id a rolled back call handed out stays taken).
    #[must_use]
    pub fn into_drawn(self) -> Seen {
        self.drawn
    }

    /// `seen` drawn: kept for the edit's later draws and its commit.
    fn drew(&mut self, seen: &Seen) {
        self.seen.add(seen);
        let drawn = &mut self.drawn;
        for (key, ids) in &seen.shapes {
            drawn.shapes.entry(key.clone()).or_default().extend(ids.iter().copied());
        }
        drawn.slides.extend(seen.slides.iter().copied());
    }
}

mod related;
mod touched;

/// What edits did, counted for the tests that hold a call's work to its table's size.
#[cfg(test)]
pub(crate) mod work {
    use std::cell::Cell;

    /// The parts' trees asked for, the whole parts walked for their references, the tables'
    /// labels read (each reads the merged regions once).
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub(crate) struct Work {
        pub part_reads: usize,
        pub reference_walks: usize,
        pub label_readings: usize,
    }

    thread_local! {
        static WORK: Cell<Work> = const { Cell::new(Work { part_reads: 0, reference_walks: 0, label_readings: 0 }) };
    }

    /// One more of what `count` counts.
    pub(crate) fn did(count: impl FnOnce(&mut Work)) {
        WORK.with(|held| {
            let mut work = held.get();
            count(&mut work);
            held.set(work);
        });
    }

    /// What was done since the last time this was asked, on this thread.
    pub(crate) fn taken() -> Work {
        WORK.take()
    }
}

#[cfg(test)]
mod tests;
