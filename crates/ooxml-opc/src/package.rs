//! Owns: [`Package`], an OPC package as a persistent value. Each part is a [`PartVersion`]:
//! raw (its archive entry, never inflated or parsed unless read; parsed at most once, the
//! tree then shared by every version), a tree, bytes, or unwritten (read as a tree made from
//! it, saved as it was: a format that adds to a part in memory, ids say, writes it only
//! when it writes the part anyway). A new version shares every part it did not change.
//! Saving copies untouched entries raw and writes the rest in the write contract's form,
//! compressed as Python's zipfile compresses them.
//!
//! Must not: know any format's parts beyond OPC's own (relationships and content types are
//! in their own modules), or change a part in place.

use crate::map::PartMap;
use crate::name::normalize;
use crate::pieces::{Piece, Pieces, PiecesReader};
use crate::scope::TreeScope;
use crate::OpcError;
use ooxml_base::held::Account;
use ooxml_base::Limits;
use ooxml_xml::{parse, Tree};
use ooxml_zip::{
    Archive, ArchiveEntryReader, Entry, EntryBody, EntryMarks, EntryMeta, MarkedReader, Method, NewEntry, ReadAt,
    Writer,
};
use std::sync::{Arc, OnceLock};

/// What a part is in one version of a package.
#[derive(Debug, Clone)]
pub enum PartVersion {
    /// As stored in an archive: the one the package was opened from, or the one of this part
    /// alone that [`Package::with_written`] made.
    Raw(RawPart),
    /// A tree (touched: written in the write contract's form on save).
    Tree(Tree),
    /// Bytes put in place (touched).
    Bytes(Arc<[u8]>),
    /// Read as a tree made from the part as it was, saved as it was ([`Unwritten`]).
    Unwritten(Unwritten),
    /// Bytes put in place as pieces of shared buffers (touched; [`Pieces`]).
    Pieces(Pieces),
}

/// A part read as one tree and saved as another form of it: the part as it was (an
/// archive entry, a tree or bytes), and the tree made from it that every reader is given.
/// Its content, as a key, is the tree's ([`PartVersion::same`]): writing it
/// ([`Package::written`]) changes what a save writes, never what a reader reads.
#[derive(Debug, Clone)]
pub struct Unwritten {
    /// What a save writes: never itself unwritten.
    saved: Arc<PartVersion>,
    tree: Tree,
}

impl Unwritten {
    /// The part as a save writes it.
    #[must_use]
    pub fn saved(&self) -> &PartVersion {
        &self.saved
    }

    /// The tree it is read as.
    #[must_use]
    pub fn tree(&self) -> &Tree {
        &self.tree
    }
}

impl PartVersion {
    /// Whether `self` and `other` are the same content by identity: the same archive entry
    /// (and its shared tree), the same tree allocation, or the same bytes allocation. What
    /// a store asks to decide that two versions agree on a part without reading it.
    /// An unwritten part is its tree: the same as the tree written in its place.
    pub fn same(&self, other: &PartVersion) -> bool {
        match (self, other) {
            (PartVersion::Raw(a), PartVersion::Raw(b)) => a.source.same(&b.source) && Arc::ptr_eq(&a.tree, &b.tree),
            (PartVersion::Tree(a), PartVersion::Tree(b)) => a.ptr_eq(b),
            (PartVersion::Bytes(a), PartVersion::Bytes(b)) => Arc::ptr_eq(a, b),
            (PartVersion::Pieces(a), PartVersion::Pieces(b)) => a.ptr_eq(b),
            (PartVersion::Unwritten(a), PartVersion::Unwritten(b)) => a.tree.ptr_eq(&b.tree),
            (PartVersion::Unwritten(a), PartVersion::Tree(b)) | (PartVersion::Tree(b), PartVersion::Unwritten(a)) => {
                a.tree.ptr_eq(b)
            }
            _ => false,
        }
    }

    /// The tree it is read as, where that was parsed (nothing is, for this).
    #[must_use]
    pub fn known_tree(&self) -> Option<&Tree> {
        match self {
            PartVersion::Raw(raw) => raw.tree.get()?.as_ref().ok(),
            PartVersion::Tree(tree) | PartVersion::Unwritten(Unwritten { tree, .. }) => Some(tree),
            PartVersion::Pieces(pieces) => pieces.known_tree(),
            PartVersion::Bytes(_) => None,
        }
    }

    /// What a save writes of it: itself, or an unwritten part's form as it was.
    #[must_use]
    pub fn saved(&self) -> &PartVersion {
        match self {
            PartVersion::Unwritten(unwritten) => &unwritten.saved,
            other => other,
        }
    }

    /// Whether `piece` is bytes of this part: a range of its entry or of its bytes, or its
    /// piece of that key.
    pub(crate) fn holds(&self, piece: &Piece) -> bool {
        match self {
            PartVersion::Raw(raw) => piece.marked_range().is_some_and(|(marks, _)| raw.source.is_of(marks)),
            PartVersion::Bytes(bytes) => piece.is_in(bytes),
            PartVersion::Pieces(pieces) => pieces.first_from(piece.key()).is_some_and(|(_, own)| own.same(piece)),
            PartVersion::Tree(_) | PartVersion::Unwritten(_) => false,
        }
    }

    /// Its content as a key ([`PartIdentity`]).
    pub fn identity(&self) -> PartIdentity {
        PartIdentity(self.clone())
    }
}

/// A part's content as a key: two are equal where their contents are the same by identity
/// ([`PartVersion::same`]), hashed by the allocation that identity is. A key holds what it
/// names, so no other content takes its address while the key is kept: what is worked out
/// from a part's content (a metafile drawn, say) is kept under it, across the versions
/// that share the part.
#[derive(Debug, Clone)]
pub struct PartIdentity(PartVersion);

impl PartIdentity {
    /// The content.
    #[must_use]
    pub fn content(&self) -> &PartVersion {
        &self.0
    }
}

impl PartialEq for PartIdentity {
    fn eq(&self, other: &PartIdentity) -> bool {
        self.0.same(&other.0)
    }
}

impl Eq for PartIdentity {}

impl std::hash::Hash for PartIdentity {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match &self.0 {
            PartVersion::Raw(raw) => (0u8, raw.source.index, Arc::as_ptr(&raw.tree) as usize).hash(state),
            // an unwritten part is keyed as its tree ([`PartVersion::same`])
            PartVersion::Tree(tree) | PartVersion::Unwritten(Unwritten { tree, .. }) => {
                (1u8, 0usize, Arc::as_ptr(tree.root()) as usize).hash(state);
            }
            PartVersion::Bytes(bytes) => (2u8, 0usize, bytes.as_ptr() as usize).hash(state),
            PartVersion::Pieces(pieces) => (3u8, 0usize, pieces.as_ptr()).hash(state),
        }
    }
}

/// An untouched part: its entry, and its tree once something read it.
#[derive(Debug, Clone)]
pub struct RawPart {
    source: Source,
    tree: Arc<OnceLock<Result<Tree, OpcError>>>,
}

impl RawPart {
    /// The address of its tree's cache cell: one per part as opened, shared by the
    /// versions that have it untouched.
    pub(crate) fn cell_address(&self) -> usize {
        Arc::as_ptr(&self.tree) as usize
    }

    /// Its tree's cache cell, held (so that its address names no other cell meanwhile).
    pub(crate) fn cell(&self) -> Arc<dyn Send + Sync> {
        Arc::clone(&self.tree) as Arc<dyn Send + Sync>
    }
}

/// An archive entry a part came from: the package's own archive, or the archive of another
/// writer's version of it a part was taken from as that writer wrote it
/// ([`Package::with_part_as_in`], a co-authoring refresh), so that it saves byte for byte.
#[derive(Debug, Clone)]
struct Source {
    archive: Arc<Archive>,
    index: usize,
}

impl Source {
    fn same(&self, other: &Source) -> bool {
        self.index == other.index && Arc::ptr_eq(&self.archive, &other.archive)
    }

    fn entry(&self) -> Result<&Entry, OpcError> {
        self.archive
            .entries()
            .get(self.index)
            .ok_or_else(|| OpcError::NoPart(format!("entry {}", self.index)))
    }

    fn inflate(&self) -> Result<Vec<u8>, OpcError> {
        Ok(self.archive.read_entry(self.entry()?)?)
    }

    fn stream(&self) -> Result<ArchiveEntryReader, OpcError> {
        Ok(self.archive.owned_reader(self.entry()?)?)
    }

    /// Whether `marks` are of this entry.
    fn is_of(&self, marks: &EntryMarks) -> bool {
        self.entry().is_ok_and(|entry| marks.is_of(&self.archive, entry))
    }

    fn marked(&self, account: &'static Account) -> Result<(MarkedReader, Arc<EntryMarks>), OpcError> {
        Ok(self.archive.marked_reader(self.entry()?, account)?)
    }
}

/// A part's current bytes read as they come ([`Package::reader`]): a stored part's inflated
/// from the package's bytes (in memory, or in its source) as they are read, never held whole; any other part's from the
/// bytes it holds.
#[derive(Debug)]
pub struct PartReader(PartSource);

#[derive(Debug)]
enum PartSource {
    Stored(ArchiveEntryReader),
    Marked(MarkedReader),
    Held(std::io::Cursor<Arc<[u8]>>),
    Written(std::io::Cursor<Vec<u8>>),
    Pieces(PiecesReader),
}

impl std::io::Read for PartReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match &mut self.0 {
            PartSource::Stored(r) => r.read(buf),
            PartSource::Marked(r) => r.read(buf),
            PartSource::Held(r) => r.read(buf),
            PartSource::Written(r) => r.read(buf),
            PartSource::Pieces(r) => r.read(buf),
        }
    }
}

/// A part's new bytes taken in blocks as they are made and compressed at once
/// ([`Package::part_writer`]): of no package until [`Package::with_written`] is given the whole
/// of it, so one left halfway changes nothing.
#[derive(Debug)]
pub struct PartWriter {
    entry: NewEntry,
    body: EntryBody,
}

impl PartWriter {
    /// `bytes`, after what came before.
    ///
    /// # Errors
    /// The compressor's.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), OpcError> {
        Ok(self.body.write(bytes)?)
    }
}

/// Whether the entries `a` and `b` inflate to the same bytes, neither held whole.
fn same_inflated(a: &Source, b: &Source) -> Result<bool, OpcError> {
    use std::io::Read;
    let (mut a, mut b) = (a.stream()?, b.stream()?);
    let (mut mine, mut theirs) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    loop {
        let Ok(read) = a.read(&mut mine) else { return Ok(false) };
        let (Some(mine), Some(theirs)) = (mine.get(..read), theirs.get_mut(..read)) else {
            return Ok(false);
        };
        if read == 0 {
            // both of one size: the caller compared them
            return Ok(true);
        }
        if b.read_exact(theirs).is_err() || mine != theirs {
            return Ok(false);
        }
    }
}

/// The bytes a save writes of `content`.
fn saved_bytes(content: &PartVersion) -> Result<Arc<[u8]>, OpcError> {
    Ok(match content.saved() {
        PartVersion::Raw(raw) => raw.source.inflate()?.into(),
        PartVersion::Tree(tree) => tree.write().into(),
        PartVersion::Bytes(bytes) => Arc::clone(bytes),
        PartVersion::Unwritten(unwritten) => unwritten.tree.write().into(),
        PartVersion::Pieces(pieces) => pieces.to_vec()?.into(),
    })
}

/// The parts of other versions weighed against one package's, by name: each version's part
/// (kept by identity) and whether it held the same content.
#[derive(Default)]
struct Weighed(std::collections::HashMap<String, Vec<(PartVersion, bool)>>);

impl Weighed {
    /// What `theirs`, the part `name`, was found to be, where it was weighed.
    fn found(&self, name: &str, theirs: &PartVersion) -> Option<bool> {
        self.0
            .get(name)?
            .iter()
            .find(|(part, _)| part.same(theirs))
            .map(|(_, same)| *same)
    }

    /// `theirs`, the part `name`, was found the same (`same`) or not.
    fn keep(&mut self, name: &str, theirs: &PartVersion, same: bool) {
        self.0.entry(name.to_owned()).or_default().push((theirs.clone(), same));
    }
}

/// Whether the part `name` is XML by its name (read as a tree where two forms are weighed).
fn is_xml(name: &str) -> bool {
    name.ends_with(".xml") || name.ends_with(".rels")
}

/// What a part's form holds, for weighing the cheapest first: an entry's size, else 0.
fn stored_size(content: &PartVersion) -> u64 {
    match content {
        PartVersion::Raw(raw) => raw.source.entry().map_or(0, |entry| entry.meta().size),
        _ => 0,
    }
}

/// A part's slot: where it goes in the archive, the entry it came from, its content.
#[derive(Debug, Clone)]
struct Slot {
    order: u64,
    /// The source entry, for its name as stored and its metadata on save.
    entry: Option<Source>,
    content: PartVersion,
}

/// An OPC package (one version of it). Cloning is cheap; versions share parts.
#[derive(Debug, Clone)]
pub struct Package {
    archive: Arc<Archive>,
    slots: PartMap<Slot>,
    next_order: u64,
    /// Shared, not copied: a package is cloned into every version and every change restoring one.
    limits: Arc<Limits>,
    /// Where this version keeps the trees it parses of raw parts ([`Package::scoped`]);
    /// `None`: in the parts, shared by every version.
    scope: Option<Arc<TreeScope>>,
}

impl Package {
    /// The limits the package reads its parts within (what [`Package::tree`] parses with).
    #[must_use]
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Open a package from its bytes within `limits`. No part is inflated or parsed.
    pub fn open(bytes: Arc<[u8]>, limits: &Limits) -> Result<Package, OpcError> {
        Package::open_archive(Arc::new(Archive::read(bytes, &limits.zip)?), limits)
    }

    /// Open the package in `source` (a file, bytes in memory: any [`ReadAt`]) where it lies,
    /// within `limits`: the package [`Package::open`] opens from the same bytes, with the
    /// same refusals and errors, but nothing beyond the archive's structure is read until a
    /// part is, and then from the source, by position (no part or file is held whole by the
    /// package; a part's tree, once parsed, is kept as [`Package::tree`] keeps it).
    ///
    /// # Errors
    /// As [`Package::open`], and the source's ([`ooxml_zip::ZipError::Io`]).
    pub fn open_source(source: impl ReadAt + 'static, limits: &Limits) -> Result<Package, OpcError> {
        Package::open_archive(Arc::new(Archive::open_source(source, &limits.zip)?), limits)
    }

    /// Open the package `archive` holds (read within `limits.zip`) within `limits`: each
    /// entry a part, untouched. No part is inflated or parsed.
    ///
    /// # Errors
    /// [`OpcError::DuplicatePart`] where two entries name one part.
    pub fn open_archive(archive: Arc<Archive>, limits: &Limits) -> Result<Package, OpcError> {
        let mut named = Vec::with_capacity(archive.entries().len());
        for (index, entry) in archive.entries().iter().enumerate() {
            let source = Source {
                archive: Arc::clone(&archive),
                index,
            };
            let raw = PartVersion::Raw(RawPart {
                source: source.clone(),
                tree: Arc::new(OnceLock::new()),
            });
            let slot = Slot {
                order: index as u64,
                entry: Some(source),
                content: raw,
            };
            named.push((slot_name(entry), slot));
        }
        let slots = PartMap::from_entries(named).map_err(OpcError::DuplicatePart)?;
        let next_order = archive.entries().len() as u64;
        Ok(Package {
            archive,
            slots,
            next_order,
            limits: Arc::new(*limits),
            scope: None,
        })
    }

    /// The part names, in archive order (directory entries left out).
    pub fn part_names(&self) -> Vec<String> {
        let mut named: Vec<(u64, &str)> = self
            .slots
            .iter()
            .filter(|(n, _)| !n.ends_with('/'))
            .map(|(n, s)| (s.order, n))
            .collect();
        named.sort_unstable();
        named.into_iter().map(|(_, n)| n.to_owned()).collect()
    }

    /// Whether `other` has the same parts as this package, each the same content by
    /// identity ([`PartVersion::same`]): one version as far as any reader can tell, known
    /// without reading a part.
    pub fn same_parts(&self, other: &Package) -> bool {
        self.slots
            .differing(&other.slots)
            .iter()
            .all(|(_, mine, theirs)| matches!((mine, theirs), (Some(m), Some(t)) if m.content.same(&t.content)))
    }

    /// The parts of this package that `other` does not hold by identity ([`PartVersion::same`]),
    /// no part read: more than [`Package::changed_parts`] tells, never fewer.
    pub fn changed_from(&self, other: &Package) -> Vec<String> {
        let differing = self.slots.differing(&other.slots).into_iter();
        let mine = differing.filter_map(|(name, mine, theirs)| Some((name, mine?, theirs)));
        mine.filter(|(_, mine, theirs)| !theirs.is_some_and(|theirs| mine.content.same(&theirs.content)))
            .map(|(name, ..)| name.to_owned())
            .collect()
    }

    /// Whether `other` holds the parts this package holds, each with the same content, the
    /// parts `skip` names set aside (stamps a save rewrites, `docProps/*`): another file of
    /// one version. Cheap first, and the first part apart ends it: the parts the two share
    /// are skipped by identity; a part one lacks, or two archive entries of another CRC-32 or
    /// size (XML aside: written apart, it may read as one tree), answer at once; only then
    /// are parts read, the smallest first -- two entries by their bytes, a tree and another
    /// form by structure (each parsed once), so that a tree written again and the entry it
    /// was read from agree.
    pub fn same_content_except(&self, other: &Package, skip: impl Fn(&str) -> bool) -> bool {
        self.same_content_memo(other, &skip, &mut Weighed::default())
    }

    /// The first of `versions` holding what this package holds, as
    /// [`Package::same_content_except`] weighs one: its index. A part of a version weighed
    /// against this package's once is not weighed again for a later version holding it by
    /// identity ([`PartVersion::same`]): versions of one document, which share most of their
    /// parts, cost what they do not share.
    pub fn same_content_in<'a>(
        &self,
        versions: impl IntoIterator<Item = &'a Package>,
        skip: impl Fn(&str) -> bool,
    ) -> Option<usize> {
        let mut weighed = Weighed::default();
        versions
            .into_iter()
            .position(|version| self.same_content_memo(version, &skip, &mut weighed))
    }

    /// [`Package::same_content_except`], the parts of `other` weighed before kept in `weighed`.
    fn same_content_memo(&self, other: &Package, skip: &dyn Fn(&str) -> bool, weighed: &mut Weighed) -> bool {
        let differing = self.slots.differing(&other.slots);
        let mut deep = Vec::new();
        for &(name, mine, theirs) in &differing {
            if name.ends_with('/') || skip(name) {
                continue;
            }
            let (Some(mine), Some(theirs)) = (mine, theirs) else {
                return false;
            };
            let (mine, theirs) = (mine.content.saved(), theirs.content.saved());
            if mine.same(theirs) {
                continue;
            }
            match weighed.found(name, theirs) {
                Some(true) => continue,
                Some(false) => return false,
                None => {}
            }
            if let (PartVersion::Raw(a), PartVersion::Raw(b)) = (mine, theirs) {
                if let (Ok(x), Ok(y)) = (a.source.entry(), b.source.entry()) {
                    let apart = x.meta().crc32 != y.meta().crc32 || x.meta().size != y.meta().size;
                    if apart && !is_xml(name) {
                        weighed.keep(name, theirs, false);
                        return false;
                    }
                }
            }
            deep.push((name, mine, theirs));
        }
        // the smallest first: the first part apart ends it
        deep.sort_by_key(|(_, mine, _)| stored_size(mine));
        for (name, mine, theirs) in deep {
            let same = self.same_as_read(other, name, (mine, theirs));
            weighed.keep(name, theirs, same);
            if !same {
                return false;
            }
        }
        true
    }

    /// Whether the part `name`, `mine` here and `theirs` in `other`, holds the same content:
    /// the same bytes, or the same tree as each is read.
    fn same_as_read(&self, other: &Package, name: &str, (mine, theirs): (&PartVersion, &PartVersion)) -> bool {
        if let (PartVersion::Raw(a), PartVersion::Raw(b)) = (mine, theirs) {
            if let (Ok(x), Ok(y)) = (a.source.entry(), b.source.entry()) {
                if x.meta().method == y.meta().method && a.source.archive.same_stored(x, &b.source.archive, y) {
                    return true;
                }
            }
        }
        if matches!((saved_bytes(mine), saved_bytes(theirs)), (Ok(x), Ok(y)) if x == y) {
            return true;
        }
        let tree = |v: &PartVersion| matches!(v, PartVersion::Tree(_) | PartVersion::Unwritten(_));
        if !tree(mine) && !tree(theirs) && !is_xml(name) {
            return false;
        }
        matches!(
            (self.saved_tree(name), other.saved_tree(name)),
            (Ok(Some(a)), Ok(Some(b))) if a == b
        )
    }

    /// The parts that differ from `before`: each part added or whose content is not the
    /// same, in archive order, then each part removed, in `before`'s. A part is the same by
    /// identity ([`PartVersion::same`]); two trees by structure (equal trees write equal
    /// bytes, and the comparison stops at the nodes both share, so an edit costs its path,
    /// not the part's size), and a stored part whose tree was read and a tree the same way
    /// (an edit's tree shares what it did not change with the stored part's); else by its
    /// bytes -- two archive entries by their stored
    /// bytes, without inflating them; else as each reads -- so that two packages opened
    /// from bytes apart agree on the parts they share.
    ///
    /// Two trees of another structure that would write the same bytes (a text split in two
    /// nodes, say) count as changed: a reader may be told of a part that did not change,
    /// never not told of one that did.
    ///
    /// Only the parts the two versions do not share are compared (the chunks of parts they share are skipped):
    /// two versions of one package cost what the edits between them wrote, not the
    /// package's size.
    pub fn changed_parts(&self, before: &Package) -> Vec<String> {
        let (mut changed, mut removed) = (Vec::new(), Vec::new());
        for (name, mine, theirs) in self.slots.differing(&before.slots) {
            if name.ends_with('/') {
                continue;
            }
            match (mine, theirs) {
                (Some(mine), Some(theirs)) if !Package::same_content(mine, theirs) => changed.push((mine.order, name)),
                (Some(mine), None) => changed.push((mine.order, name)),
                (None, Some(theirs)) => removed.push((theirs.order, name)),
                _ => {}
            }
        }
        changed.sort_unstable();
        removed.sort_unstable();
        changed
            .into_iter()
            .chain(removed)
            .map(|(_, name)| name.to_owned())
            .collect()
    }

    /// Whether the part in slot `mine` (here) saves the same content as the one in slot
    /// `theirs` (another version's).
    fn same_content(mine: &Slot, theirs: &Slot) -> bool {
        let unwritten = [mine, theirs].map(|slot| matches!(slot.content, PartVersion::Unwritten(_)));
        let (mine, theirs) = (mine.content.saved(), theirs.content.saved());
        if mine.same(theirs) {
            return true;
        }
        match (mine, theirs) {
            // pieces another way than by identity are told as changed: reading them end to end
            // costs the part's size, and a reader may be told of a part that did not change
            (PartVersion::Pieces(_), _) | (_, PartVersion::Pieces(_)) => return false,
            (PartVersion::Tree(a), PartVersion::Tree(b)) => return a == b,
            (PartVersion::Raw(raw), PartVersion::Tree(tree)) | (PartVersion::Tree(tree), PartVersion::Raw(raw)) => {
                if let Some(Ok(parsed)) = raw.tree.get() {
                    return parsed == tree;
                }
                // read as another tree than it is saved as, and now written: told as changed
                if unwritten.contains(&true) {
                    return false;
                }
            }
            (PartVersion::Raw(a), PartVersion::Raw(b)) => {
                if let (Ok(x), Ok(y)) = (a.source.entry(), b.source.entry()) {
                    let (m, n) = (x.meta(), y.meta());
                    return m.crc32 == n.crc32
                        && m.size == n.size
                        && m.method == n.method
                        && a.source.archive.same_stored(x, &b.source.archive, y);
                }
            }
            _ => {}
        }
        matches!((saved_bytes(mine), saved_bytes(theirs)), (Ok(x), Ok(y)) if x == y)
    }

    /// Whether the package has the part `name` (any spelling of it).
    pub fn has_part(&self, name: &str) -> bool {
        self.slots.contains_key(&normalize(name))
    }

    /// The archive entry an untouched part is stored as (its sizes, compressed and not, and
    /// its CRC-32); `None` for a part put in place, or no such part.
    #[must_use]
    pub fn stored_entry(&self, name: &str) -> Option<&EntryMeta> {
        match self.part(name)? {
            PartVersion::Raw(raw) => raw.source.entry().ok().map(Entry::meta),
            _ => None,
        }
    }

    /// The part's version, if the package has it.
    pub fn part(&self, name: &str) -> Option<&PartVersion> {
        self.slots.get(&normalize(name)).map(|s| &s.content)
    }

    /// The part's current bytes: as stored (inflated), as its tree writes (an unwritten
    /// part's tree too: what it is read as), or as put.
    pub fn read(&self, name: &str) -> Result<Option<Arc<[u8]>>, OpcError> {
        Ok(match self.part(name) {
            None => None,
            Some(PartVersion::Raw(raw)) => Some(raw.source.inflate()?.into()),
            Some(PartVersion::Tree(tree) | PartVersion::Unwritten(Unwritten { tree, .. })) => Some(tree.write().into()),
            Some(PartVersion::Bytes(bytes)) => Some(Arc::clone(bytes)),
            Some(PartVersion::Pieces(pieces)) => Some(pieces.to_vec()?.into()),
        })
    }

    /// [`Package::read`], the bytes owned: a stored part's inflated bytes handed over as
    /// they are inflated, with no copy, for a reader that keeps them.
    ///
    /// # Errors
    /// As [`Package::read`].
    pub fn read_owned(&self, name: &str) -> Result<Option<Vec<u8>>, OpcError> {
        Ok(match self.part(name) {
            None => None,
            Some(PartVersion::Raw(raw)) => Some(raw.source.inflate()?),
            Some(PartVersion::Tree(tree) | PartVersion::Unwritten(Unwritten { tree, .. })) => Some(tree.write()),
            Some(PartVersion::Bytes(bytes)) => Some(bytes.to_vec()),
            Some(PartVersion::Pieces(pieces)) => Some(pieces.to_vec()?),
        })
    }

    /// [`Package::read`] as a reader: a stored part's bytes inflated as they are read, so a
    /// reader that scans them never holds them whole. A stored entry's corruption (data that
    /// does not inflate to its size, a bad CRC-32) is its read error
    /// ([`std::io::ErrorKind::InvalidData`]) where the reading reaches it.
    ///
    /// # Errors
    /// An entry this crate cannot read (encrypted, another compression method).
    pub fn reader(&self, name: &str) -> Result<Option<PartReader>, OpcError> {
        Ok(match self.part(name) {
            None => None,
            Some(PartVersion::Raw(raw)) => Some(PartReader(PartSource::Stored(raw.source.stream()?))),
            Some(PartVersion::Tree(tree) | PartVersion::Unwritten(Unwritten { tree, .. })) => {
                Some(PartReader(PartSource::Written(std::io::Cursor::new(tree.write()))))
            }
            Some(PartVersion::Bytes(bytes)) => {
                Some(PartReader(PartSource::Held(std::io::Cursor::new(Arc::clone(bytes)))))
            }
            Some(PartVersion::Pieces(pieces)) => Some(PartReader(PartSource::Pieces(pieces.reader()))),
        })
    }

    /// [`Package::reader`] of a part as stored, marking its entry as it reads
    /// (`ooxml_zip::Archive::marked_reader`): with the marks, which read ranges of the part
    /// again once the reader has read it to its end, charged to `account`. `None` for a
    /// part not as stored, or no such part.
    ///
    /// # Errors
    /// As [`Package::reader`].
    pub fn marked_reader(
        &self,
        name: &str,
        account: &'static Account,
    ) -> Result<Option<(PartReader, Arc<EntryMarks>)>, OpcError> {
        Ok(match self.part(name) {
            Some(PartVersion::Raw(raw)) => {
                let (reader, marks) = raw.source.marked(account)?;
                Some((PartReader(PartSource::Marked(reader)), marks))
            }
            _ => None,
        })
    }

    /// The part's bytes as a save writes them: an unwritten part's as it was, any other
    /// part's as [`Package::read`] reads them.
    ///
    /// # Errors
    /// As [`Package::read`].
    pub fn read_saved(&self, name: &str) -> Result<Option<Arc<[u8]>>, OpcError> {
        match self.part(name) {
            None => Ok(None),
            Some(content) => saved_bytes(content).map(Some),
        }
    }

    /// The size of the part's bytes where it is known without reading them: as stored (the
    /// entry's uncompressed size) or as put; `None` for a tree, or no such part.
    pub fn size(&self, name: &str) -> Option<u64> {
        match self.part(name)? {
            PartVersion::Raw(raw) => raw.source.entry().ok().map(|e| e.meta().size),
            PartVersion::Bytes(bytes) => u64::try_from(bytes.len()).ok(),
            PartVersion::Pieces(pieces) => u64::try_from(pieces.len()).ok(),
            PartVersion::Tree(_) | PartVersion::Unwritten(_) => None,
        }
    }

    /// The part's tree: parsed once for a raw part (and shared by every version that has
    /// the part untouched), parsed from bytes put in place, or the tree put in place (an
    /// unwritten part's tree).
    pub fn tree(&self, name: &str) -> Result<Option<Tree>, OpcError> {
        let name = normalize(name);
        let Some(slot) = self.slots.get(&name) else {
            return Ok(None);
        };
        self.tree_of(&name, &slot.content).map(Some)
    }

    /// The part's tree, as [`Package::tree`] gives it, not kept by a raw part whose tree no
    /// reader asked for yet: for a reader that may put another tree in its place
    /// ([`Package::with_unwritten`]), or else gives this one back ([`Package::keep_tree`]).
    ///
    /// # Errors
    /// As [`Package::tree`].
    pub fn tree_once(&self, name: &str) -> Result<Option<Tree>, OpcError> {
        let name = normalize(name);
        match self.slots.get(&name).map(|slot| &slot.content) {
            Some(PartVersion::Raw(raw)) if self.scope.is_none() && raw.tree.get().is_none() => {
                self.parsed(&name, raw).map(Some)
            }
            Some(content) => self.tree_of(&name, content).map(Some),
            None => Ok(None),
        }
    }

    /// `tree`, as [`Package::tree_once`] gave it, kept by the raw part `name` as its tree.
    pub fn keep_tree(&self, name: &str, tree: &Tree) {
        if let (Some(PartVersion::Raw(raw)), None) = (self.part(name), &self.scope) {
            // a tree another reader kept meanwhile stays
            let _ = raw.tree.set(Ok(tree.clone()));
        }
    }

    /// The tree of the raw part `name`, parsed.
    fn parsed(&self, name: &str, raw: &RawPart) -> Result<Tree, OpcError> {
        let bytes = raw.source.inflate()?;
        parse(&bytes, &self.limits.xml).map_err(|error| OpcError::Xml {
            part: name.to_owned(),
            error,
        })
    }

    /// The tree a save writes of the part `name`: an unwritten part's as it was (parsed
    /// once, as [`Package::tree`] parses it), any other part's as [`Package::tree`] reads it.
    ///
    /// # Errors
    /// As [`Package::tree`].
    pub fn saved_tree(&self, name: &str) -> Result<Option<Tree>, OpcError> {
        let name = normalize(name);
        let Some(slot) = self.slots.get(&name) else {
            return Ok(None);
        };
        self.tree_of(&name, slot.content.saved()).map(Some)
    }

    /// `content`'s tree, `name` its part's.
    fn tree_of(&self, name: &str, content: &PartVersion) -> Result<Tree, OpcError> {
        let xml = |e| OpcError::Xml {
            part: name.to_owned(),
            error: e,
        };
        match content {
            PartVersion::Tree(tree) | PartVersion::Unwritten(Unwritten { tree, .. }) => Ok(tree.clone()),
            PartVersion::Bytes(bytes) => parse(bytes, &self.limits.xml).map_err(xml),
            PartVersion::Pieces(pieces) => pieces.tree(|bytes| parse(bytes, &self.limits.xml).map_err(xml)),
            PartVersion::Raw(raw) => {
                let parsed = || self.parsed(name, raw);
                match (&self.scope, raw.tree.get()) {
                    (_, Some(kept)) => kept.clone(),
                    (Some(scope), None) if scope.takes(name) => scope.tree(raw, parsed),
                    _ => raw.tree.get_or_init(parsed).clone(),
                }
            }
        }
    }

    /// This version with the trees it parses of the raw parts `scope` takes kept in
    /// `scope` ([`TreeScope`]), not in the parts: dropped with the last version (or clone,
    /// or version made from it) holding the scope, where an unscoped package keeps a raw
    /// part's tree as long as any version has the part. A tree a part holds already is read
    /// from the part. The same parts, read the same; nothing else changes.
    #[must_use]
    pub fn scoped(&self, scope: Arc<TreeScope>) -> Package {
        Package {
            scope: Some(scope),
            ..self.clone()
        }
    }

    /// A version whose part `name` (which must exist) is read as `tree` and saved as it is
    /// now ([`Unwritten`]); a part unwritten already keeps its saved form.
    ///
    /// # Errors
    /// [`OpcError::NoPart`] when the package has no part `name`.
    pub fn with_unwritten(&self, name: &str, tree: Tree) -> Result<Package, OpcError> {
        let key = normalize(name);
        let slot = self.slots.get(&key).ok_or_else(|| OpcError::NoPart(key.clone()))?;
        let saved = match &slot.content {
            PartVersion::Unwritten(unwritten) => Arc::clone(&unwritten.saved),
            other => Arc::new(other.clone()),
        };
        self.replaced(&key, PartVersion::Unwritten(Unwritten { saved, tree }))
    }

    /// The names of the unwritten parts, in archive order.
    pub fn unwritten(&self) -> Vec<String> {
        let mut named: Vec<(u64, &str)> = self
            .slots
            .iter()
            .filter(|(_, s)| matches!(s.content, PartVersion::Unwritten(_)))
            .map(|(n, s)| (s.order, n))
            .collect();
        named.sort_unstable();
        named.into_iter().map(|(_, n)| n.to_owned()).collect()
    }

    /// This version as its bytes are: every unwritten part its saved form, the tree it is
    /// read as left aside.
    #[must_use]
    pub fn as_saved(&self) -> Package {
        let mut next = self.clone();
        for (name, slot) in self.slots.iter() {
            if let PartVersion::Unwritten(unwritten) = &slot.content {
                let slot = Slot {
                    content: (*unwritten.saved).clone(),
                    ..slot.clone()
                };
                next.slots = next.slots.insert(name, slot).0;
            }
        }
        next
    }

    /// A version with every unwritten part written: each one its tree, the content every
    /// reader read already (the same by identity), saved as that tree writes.
    #[must_use]
    pub fn written(&self) -> Package {
        let mut next = self.clone();
        for (name, slot) in self.slots.iter() {
            if let PartVersion::Unwritten(unwritten) = &slot.content {
                let slot = Slot {
                    content: PartVersion::Tree(unwritten.tree.clone()),
                    ..slot.clone()
                };
                next.slots = next.slots.insert(name, slot).0;
            }
        }
        next
    }

    /// A version with the part `name` (which must exist) as `tree`.
    pub fn with_tree(&self, name: &str, tree: Tree) -> Result<Package, OpcError> {
        self.replaced(name, PartVersion::Tree(tree))
    }

    /// A version with the part `name` as `pieces` ([`Pieces`]); a new part goes at the end
    /// of the archive.
    pub fn with_pieces(&self, name: &str, pieces: Pieces) -> Package {
        self.put(name, PartVersion::Pieces(pieces))
    }

    /// Whether this version holds the part `name` as a tree, parsed or put: what reading it
    /// as a tree cost in memory, kept. `false` for a part read only as bytes (a part put as
    /// bytes is parsed afresh by each tree read, and none is kept).
    pub fn holds_tree(&self, name: &str) -> bool {
        match self.part(name) {
            Some(PartVersion::Raw(raw)) => raw.tree.get().is_some(),
            Some(PartVersion::Tree(_) | PartVersion::Unwritten(_)) => true,
            Some(PartVersion::Pieces(pieces)) => pieces.holds_tree(),
            Some(PartVersion::Bytes(_)) | None => false,
        }
    }

    /// A version with the part `name` as `bytes`; a new part goes at the end of the
    /// archive.
    pub fn with_bytes(&self, name: &str, bytes: Arc<[u8]>) -> Package {
        self.put(name, PartVersion::Bytes(bytes))
    }

    /// What takes the new bytes of the part `name`, for [`Package::with_written`]: compressed as
    /// a save writes the part, under the header a save gives it.
    ///
    /// # Errors
    /// The part's entry is written with a method this does not write.
    pub fn part_writer(&self, name: &str) -> Result<PartWriter, OpcError> {
        let key = normalize(name);
        let source = self.slots.get(&key).and_then(|slot| slot.entry.as_ref());
        let entry = self.new_entry(&key, source)?;
        let body = EntryBody::new(entry.method)?;
        Ok(PartWriter { entry, body })
    }

    /// A version with the part `name` as `written`, all of it given to [`Package::part_writer`]'s:
    /// held compressed, as the entry a save copies; the entry it was read with where the bytes
    /// are that one's (as [`Package::save`] writes such a part). A new part goes at the end of
    /// the archive.
    ///
    /// # Errors
    /// The compressor's, or an entry past the package's limits.
    pub fn with_written(&self, name: &str, written: PartWriter) -> Result<Package, OpcError> {
        let mut made = Writer::new();
        made.add_body(&written.entry, written.body)?;
        self.with_made(name, made)
    }

    /// [`Package::with_written`] of `bytes`, all of the part: compressed to the very bytes a save
    /// of [`Package::with_bytes`] compresses them to.
    ///
    /// # Errors
    /// As [`Package::with_written`].
    pub fn with_compressed(&self, name: &str, bytes: &[u8]) -> Result<Package, OpcError> {
        let mut made = Writer::new();
        made.add(&self.part_writer(name)?.entry, bytes)?;
        self.with_made(name, made)
    }

    /// The part `name` as the one entry of `made`.
    fn with_made(&self, name: &str, made: Writer) -> Result<Package, OpcError> {
        let archive = Archive::read(made.finish(&[])?.into(), &self.limits.zip)?;
        let was = self.slots.get(&normalize(name)).and_then(|slot| slot.entry.as_ref());
        let mut source = Source {
            archive: Arc::new(archive),
            index: 0,
        };
        if let Some(was) = was {
            let (read, new) = (was.entry()?.meta(), source.entry()?.meta());
            let alike = (read.size, read.crc32) == (new.size, new.crc32) && was.archive.header_copyable(was.entry()?);
            if alike && same_inflated(was, &source)? {
                source = was.clone();
            }
        }
        let tree = Arc::new(OnceLock::new());
        Ok(self.put(name, PartVersion::Raw(RawPart { source, tree })))
    }

    /// A version with the part `name` as the tree `tree`; a new part goes at the end of
    /// the archive.
    pub fn with_new_tree(&self, name: &str, tree: Tree) -> Package {
        self.put(name, PartVersion::Tree(tree))
    }

    /// `content` in the slot of `name`: an existing part keeps its place and entry, a new
    /// one goes at the end.
    fn put(&self, name: &str, content: PartVersion) -> Package {
        let key = normalize(name);
        let mut next = self.clone();
        let slot = match self.slots.get(&key) {
            Some(s) => Slot { content, ..s.clone() },
            None => {
                next.next_order += 1;
                Slot {
                    order: self.next_order,
                    entry: None,
                    content,
                }
            }
        };
        next.slots = next.slots.insert(&key, slot).0;
        next
    }

    /// A version whose part `name` is the raw entry `from` holds it as: `from` is another
    /// writer's version of this document, opened from its own bytes (a co-authoring
    /// refresh), so the part saves byte for byte as that writer wrote it. It is read as
    /// `tree` where given: the entry's content, shared with this version's tree where the
    /// two agree ([`ooxml_xml::shared_with`]); else parsed from the entry when first read.
    /// The part keeps its place here, or goes at the end when it is new.
    ///
    /// # Errors
    /// [`OpcError::NoPart`] when `from` has no part `name`, or has it other than as an
    /// untouched entry.
    pub fn with_part_as_in(&self, name: &str, from: &Package, tree: Option<Tree>) -> Result<Package, OpcError> {
        let key = normalize(name);
        let (source, entry) = match from.slots.get(&key) {
            Some(Slot {
                content: PartVersion::Raw(raw),
                entry,
                ..
            }) => (raw.source.clone(), entry.clone()),
            _ => return Err(OpcError::NoPart(key)),
        };
        let content = PartVersion::Raw(RawPart {
            source,
            tree: Arc::new(tree.map_or_else(OnceLock::new, |t| OnceLock::from(Ok(t)))),
        });
        let mut next = self.put(&key, content);
        if let Some(slot) = next.slots.get(&key) {
            let slot = Slot { entry, ..slot.clone() };
            next.slots = next.slots.insert(&key, slot).0;
        }
        Ok(next)
    }

    /// A version whose part `name` is as it is in `from`, an earlier or later version of
    /// this package (opened from the same archive): its content, its place and its entry,
    /// or no part where `from` has none. What undo puts back, exactly.
    pub fn restored(&self, name: &str, from: &Package) -> Result<Package, OpcError> {
        if !Arc::ptr_eq(&self.archive, &from.archive) {
            return Err(OpcError::OtherPackage(normalize(name)));
        }
        let key = normalize(name);
        let mut next = self.clone();
        next.next_order = self.next_order.max(from.next_order);
        next.slots = match from.slots.get(&key) {
            Some(slot) => next.slots.insert(&key, slot.clone()).0,
            None => match next.slots.remove(&key) {
                Some((slots, _)) => slots,
                None => return Ok(next),
            },
        };
        Ok(next)
    }

    /// A version without the part `name`.
    pub fn without(&self, name: &str) -> Result<Package, OpcError> {
        let key = normalize(name);
        let mut next = self.clone();
        next.slots = next.slots.remove(&key).ok_or(OpcError::NoPart(key))?.0;
        Ok(next)
    }

    fn replaced(&self, name: &str, content: PartVersion) -> Result<Package, OpcError> {
        let key = normalize(name);
        let slot = self.slots.get(&key).ok_or_else(|| OpcError::NoPart(key.clone()))?;
        let mut next = self.clone();
        next.slots = next
            .slots
            .insert(
                &key,
                Slot {
                    content,
                    ..slot.clone()
                },
            )
            .0;
        Ok(next)
    }

    /// The package's bytes. Untouched entries are copied raw (an unchanged package saves
    /// byte for byte as it was read when its entries lie end to end from the start, as
    /// writers lay them out: bytes between or before entries are not kept), and so is a
    /// touched part whose bytes are the ones read ([`Package::write_part`]); other touched
    /// parts are written as Python's `to_bytes()` writes them: the entry's name, time,
    /// attributes and method kept, a new part's as `ooxml_edit` makes one.
    pub fn save(&self) -> Result<Vec<u8>, OpcError> {
        let mut slots: Vec<(&str, &Slot)> = self.slots.iter().collect();
        slots.sort_unstable_by_key(|(_, s)| s.order);
        let mut w = Writer::new();
        for (name, slot) in slots {
            match (slot.content.saved(), slot.entry.as_ref()) {
                (PartVersion::Raw(raw), _) => w.copy(&raw.source.archive, raw.source.entry()?)?,
                (PartVersion::Tree(tree) | PartVersion::Unwritten(Unwritten { tree, .. }), entry) => {
                    self.write_part(&mut w, name, entry, &tree.write())?;
                }
                (PartVersion::Bytes(bytes), entry) => self.write_part(&mut w, name, entry, bytes)?,
                (PartVersion::Pieces(pieces), entry) => self.write_part(&mut w, name, entry, &pieces.to_vec()?)?,
            }
        }
        Ok(w.finish(self.archive.comment())?)
    }

    /// A touched part's entry: the one it was read with, copied as it is, where `data` is
    /// the bytes read and that entry's header may be copied (co-authoring request 1: an
    /// entry keeps its MS-FSSHTTPD chunk unless its content changed; ooxml-edit's
    /// `OpcPackage.write`, the same rule); else written anew.
    fn write_part(&self, w: &mut Writer, name: &str, entry: Option<&Source>, data: &[u8]) -> Result<(), OpcError> {
        if let Some(source) = entry {
            let read = source.entry()?;
            let same_size = usize::try_from(read.meta().size).is_ok_and(|size| size == data.len());
            if same_size && source.archive.header_copyable(read) && source.inflate()? == data {
                w.copy(&source.archive, read)?;
                return Ok(());
            }
        }
        w.add(&self.new_entry(name, entry)?, data)?;
        Ok(())
    }

    /// The header a touched part is written with: its source entry's, or a new part's.
    fn new_entry(&self, name: &str, entry: Option<&Source>) -> Result<NewEntry, OpcError> {
        Ok(match entry {
            Some(source) => {
                let meta = source.entry()?.meta();
                NewEntry {
                    name: meta.name.clone(),
                    method: meta.method,
                    dos_time: meta.dos_time,
                    dos_date: meta.dos_date,
                    external_attr: meta.external_attr,
                    create_system: meta.version_made_by.to_be_bytes()[0],
                }
            }
            // ooxml_edit's _new_entry: 1980-01-01, Unix, XML deflated and the rest stored
            None => NewEntry {
                name: name.to_owned(),
                method: if name.ends_with(".xml") || name.ends_with(".rels") {
                    Method::Deflated
                } else {
                    Method::Stored
                },
                dos_time: 0,
                dos_date: 1 << 5 | 1,
                external_attr: 0,
                create_system: 3,
            },
        })
    }
}

/// The key of an entry's slot: its part name, or a directory's name as stored.
fn slot_name(entry: &Entry) -> String {
    let meta = entry.meta();
    if meta.is_dir() {
        meta.name.clone()
    } else {
        normalize(&meta.name)
    }
}
