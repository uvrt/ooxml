//! Owns: [`DeckDoc`], a deck as the session's store keeps it: its package (by part, as
//! [`PackageDoc`] keeps one) and the ids it has seen since it was opened ([`SeenIds`], main's
//! ruling 2026-12-02), each change a part's ([`DeckChange::Part`]), a patch of a sheet part
//! keyed by shape ([`DeckChange::Patched`], phase 4 CF-D2: two writers of two shapes of one
//! slide commit without preparing again, the later one's patches moved past the earlier's)
//! or an addition to the ledger ([`DeckChange::Seen`]); another editor's version as it lands (co-authoring refresh:
//! [`DeckChange::Arrived`], [`DeckChange::Merged`], [`DeckChange::AppBase`]); and what a
//! store's undo, redo and commits need of it.
//!
//! The ledger is kept (a step taken back never takes back an id it handed out: the store
//! carries it into undo's and redo's versions) and merged (two writers adding to one slide's
//! ids give the serial result in either order). Only published draws are kept: see
//! [`SeenIds`]. It is not saved: after a reopen only the file's ids count, and the addresses
//! given that name another editor's (the deck's state holds them, [`DeckDoc::with_given`]).
//!
//! Must not: draw an id (the deck's commands do, from [`SeenIds`]) or read a part's content
//! (beyond the targets of a relationships part a change writes: [`DeckKey::Referenced`]).

use crate::arrival::templates::Targets;
use crate::undo_scope::SlideScopes;
use ooxml_opc::name::normalize;
use ooxml_opc::OpcError;
use ooxml_opc::Package;
use ooxml_opc::Relationships;
use ooxml_session::{Holds, ModelError, PackageDoc, PartChange, PartContent, UndoScopes};
use ooxml_slides::comments::merge::{authors_merged, merged, Kind, Renames};
use ooxml_slides::given::Given;
use ooxml_slides::{LedgerKey, Seen, SeenIds};
use ooxml_store::{DocModel, First, KeySet, Store};
use ooxml_xml::{Limits as XmlLimits, Patch, PatchError, Tree};
use std::sync::Arc;

/// What a change writes and a transaction reads.
///
/// A part is read whole as its [`DeckKey::Part`] and its [`DeckKey::Content`]; a reader of
/// some shapes of a sheet part only ([`ooxml_tools_slides::DeckEdit::reads_shapes_only`])
/// reads its [`DeckKey::Part`] (the part not replaced whole) and each shape's
/// [`DeckKey::Shape`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeckKey {
    /// A part, by name, as a whole: written where the part is put, removed, restored or
    /// taken in whole.
    Part(String),
    /// A member of a sheet part's shape tree, by its local id: written by a patch inside it,
    /// or one adding, removing or moving it.
    Shape {
        /// The part.
        part: String,
        /// The member's local id.
        local: String,
    },
    /// A sheet part outside its members' own content: which members its shape tree holds
    /// and their order, and everything outside the tree.
    Sheet(String),
    /// Anything in a part: written by every change of it; derived
    /// ([`DocModel::derived`]), so two writers of it neither conflict nor entangle, while a
    /// reader of the whole part conflicts with each.
    Content(String),
    /// The shape ids seen on a slide or part.
    Seen(LedgerKey),
    /// The slide ids seen, the layout and master ids handed out, and the addresses given that
    /// name another editor's now.
    SlideIds,
    /// A part as a relationship's target: written by every write of a relationships part
    /// that relates to it (theirs, an undo's or another editor's included); read by an edit
    /// that decided nothing (else) relates to it, which reads each relationships part that
    /// did too (a release reaping a part, a slide removed). Derived, as
    /// [`DeckKey::Content`] is.
    Referenced(String),
    /// Which shapes of a slide are tied to the cells of its tables (`ooxml_slides::cell_bond`): written
    /// by a patch that ties or unties one; read by an edit of the slide's design, which moves those
    /// there are along with their rows, and reads nothing else of a slide that has none. Derived, so
    /// two that each tie one neither conflict nor entangle.
    Tied(String),
    /// Which parts are named with an extension (lower case): written by every change that
    /// puts, removes, restores or takes in a part so named (theirs, an undo's or another
    /// editor's included); read by an edit that decided whether the extension's `Default` is
    /// still needed (a release that removed a part so named:
    /// `ooxml_opc::release::Released::extensions`). Derived, as [`DeckKey::Content`] is.
    Named(String),
    /// A part named with an extension (lower case) taken away: written by every change that
    /// may remove a part so named (a removal, a restore, another editor's part, a merge);
    /// read by an edit that added a part whose type is the extension's `Default` (another
    /// edit's release may drop that `Default` once no part is so named). Derived.
    NamedGone(String),
    /// The deck's tags parts (under `ppt/tags/`, where PowerPoint and the deck tools keep
    /// them), where the records and the slide numbers written by reference are: written by
    /// every change that puts, removes, restores or takes in one; read by an edit that
    /// weighed every slide number by reference (kept current). Derived.
    Tags,
}

impl DeckKey {
    /// The part it is in; `None` for the ledger's.
    #[must_use]
    pub fn part(&self) -> Option<&str> {
        match self {
            DeckKey::Part(part)
            | DeckKey::Sheet(part)
            | DeckKey::Content(part)
            | DeckKey::Tied(part)
            | DeckKey::Shape { part, .. } => Some(part),
            DeckKey::Seen(_)
            | DeckKey::SlideIds
            | DeckKey::Referenced(_)
            | DeckKey::Named(_)
            | DeckKey::NamedGone(_)
            | DeckKey::Tags => None,
        }
    }
}

/// Why a deck's change could not be applied, inverted or moved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeckError {
    /// The package refused it.
    #[error(transparent)]
    Package(#[from] OpcError),
    /// A patch did not apply, or two could not be moved past each other.
    #[error(transparent)]
    Patch(#[from] PatchError),
}

impl From<ModelError> for DeckError {
    fn from(error: ModelError) -> Self {
        match error {
            ModelError::Package(error) => DeckError::Package(error),
        }
    }
}

/// One change to a deck.
#[derive(Debug, Clone)]
pub enum DeckChange {
    /// A part's.
    Part(PartChange),
    /// A splice in a sheet part's tree, with the keys it writes beside the part's
    /// [`DeckKey::Content`] ([`crate::sheet_patch`]).
    Patched {
        /// The part.
        part: String,
        /// The patch.
        patch: Patch,
        /// The keys it writes.
        keys: Arc<[DeckKey]>,
        /// Where it is the inverse of a patch made on this package: the part, where the
        /// patch makes it alike again, is put back exactly as this package has it
        /// ([`Package::restored`]: a part as opened still saves its own bytes after a step on
        /// it and its undo). `None` once it has moved past another patch of the part.
        restores: Option<Package>,
    },
    /// Ids seen (drawn, or in a part as a draw found it).
    Seen(Seen),
    /// A part as another editor's version `from` (opened from its own bytes) has it, as
    /// [`Landing`] says: whole, or by shape (a slide's, CF-D2).
    Arrived {
        /// The part's name.
        part: String,
        /// Their version.
        from: Package,
        /// How it lands.
        landing: Landing,
    },
    /// Another editor's bookkeeping merged where it lands ([`Merge`]).
    Merged(Merge),
    /// The parts as `from` has them (a merge taken back).
    Restore {
        /// The parts' names.
        parts: Vec<String>,
        /// The version to take them from.
        from: Package,
    },
    /// The package whose slides `app.xml` describes now (another editor's version, whose
    /// `app.xml` came with it).
    AppBase(Package),
}

/// How another editor's part lands ([`DeckChange::Arrived`]).
#[derive(Debug, Clone)]
pub enum Landing {
    /// Their part whole, its entry, so it saves byte for byte as that editor wrote it.
    Theirs,
    /// Their part whole as this tree (theirs with the stamps of PowerPoint's copies dropped,
    /// [`ooxml_slides::arrived_ids::copies_unstamped`]).
    Tree(Tree),
    /// Their change of a sheet part by shape: patches in order, each made on what the ones
    /// before it leave ([`crate::sheet_patch`]), writing `keys` beside the part's
    /// [`DeckKey::Content`]. Where they make the part theirs as it is, it is their entry.
    Shapes {
        /// The patches.
        patches: Arc<[Patch]>,
        /// The keys they write.
        keys: Arc<[DeckKey]>,
    },
}

/// Another editor's bookkeeping, merged where it lands with what was made here since the
/// version their save was made from (`base`).
#[derive(Debug, Clone)]
pub enum Merge {
    /// The presentation part, three ways ([`crate::arrival::presentation`]).
    Presentation {
        /// The part's name.
        part: String,
        /// The base's.
        base: Option<Tree>,
        /// Theirs.
        theirs: Tree,
        /// The part each relationship of the base's and of theirs names (the masters'
        /// entries are told apart by it).
        masters: Arc<(Targets, Targets)>,
    },
    /// A relationships part: the union by id ([`ooxml_opc::merge::relinked`]).
    Relinked {
        /// The part's name.
        part: String,
        /// The base's.
        base: Option<Tree>,
        /// Theirs.
        theirs: Tree,
        /// Their version.
        from: Package,
    },
    /// The content types: the union ([`ooxml_opc::merge::typed`]).
    Typed {
        /// The base's.
        base: Option<Tree>,
        /// Theirs.
        theirs: Tree,
    },
    /// A comments or authors part, by comment ([`ooxml_slides::comments::merge`]).
    Comments {
        /// The part's name.
        part: String,
        /// What it holds.
        kind: Kind,
        /// The base's.
        base: Option<Tree>,
        /// Theirs (`None`: removed).
        theirs: Option<Tree>,
        /// The author ids of ours that land under another, renamed in it.
        renames: Arc<Renames>,
    },
    /// A part of ours that one of theirs takes the name of, moved to `to`
    /// ([`ooxml_opc::merge::moved`]).
    Moved {
        /// Its name.
        from: String,
        /// Its new name.
        to: String,
        /// The relationships parts that target it.
        rels: Vec<String>,
    },
}

impl Merge {
    /// The parts it may write.
    fn parts(&self) -> Vec<String> {
        match self {
            Merge::Presentation { part, .. } | Merge::Comments { part, .. } => vec![part.clone()],
            Merge::Relinked { part, .. } => {
                let mut parts = vec![part.clone()];
                parts.extend(ooxml_opc::merge::source_of(part));
                parts
            }
            Merge::Typed { .. } => vec![ooxml_opc::CONTENT_TYPES_PART.to_owned()],
            Merge::Moved { from, to, rels } => {
                let mut parts = vec![from.clone(), to.clone(), ooxml_opc::CONTENT_TYPES_PART.to_owned()];
                parts.extend(rels.iter().cloned());
                parts
            }
        }
    }
}

/// A deck at one version.
#[derive(Debug, Clone)]
pub struct DeckDoc {
    package: PackageDoc,
    seen: SeenIds,
    /// The package whose slides `app.xml` describes: as opened, or another editor's version.
    app: Package,
}

impl DeckDoc {
    /// The deck opened as `package`: nothing seen beyond its own ids.
    #[must_use]
    pub fn opened(package: Package) -> DeckDoc {
        DeckDoc {
            seen: SeenIds::opened(package.clone()),
            app: package.clone(),
            package: PackageDoc::new(package),
        }
    }

    /// The deck opened as `package`, its `app.xml` describing the slides of `app` (the file
    /// as it came in, `package` that file without its redline copies).
    #[must_use]
    pub fn opened_with_app(package: Package, app: Package) -> DeckDoc {
        DeckDoc {
            app,
            ..DeckDoc::opened(package)
        }
    }

    /// The deck with the addresses `given` before it was opened that name another editor's.
    #[must_use]
    pub fn with_given(mut self, given: Given) -> DeckDoc {
        self.seen.add(&Seen {
            given,
            ..Seen::default()
        });
        self
    }

    /// The addresses given here that name another editor's at this version.
    #[must_use]
    pub fn given(&self) -> &Given {
        &self.seen.added().given
    }

    /// The package at this version.
    #[must_use]
    pub fn package(&self) -> &Package {
        self.package.package()
    }

    /// The package whose slides this version's `app.xml` describes, which a save brings it
    /// up to date from (`ooxml_slides::app`): the deck as opened, or as another editor's
    /// version came in.
    #[must_use]
    pub fn app_base(&self) -> &Package {
        &self.app
    }

    /// The ids seen up to this version.
    #[must_use]
    pub fn seen(&self) -> &SeenIds {
        &self.seen
    }
}

impl DocModel for DeckDoc {
    type Key = DeckKey;
    type Change = DeckChange;
    type Error = DeckError;
    type Setup = ();
    type Delta = ();

    fn delta(_: &Self, _: &Self) {}

    fn apply(&mut self, change: &DeckChange) -> Result<(), DeckError> {
        match change {
            DeckChange::Part(change) => Ok(self.package.apply(change)?),
            DeckChange::Patched {
                part, patch, restores, ..
            } => {
                let tree = self
                    .package()
                    .tree(part)?
                    .ok_or_else(|| OpcError::NoPart(part.clone()))?;
                let made = patch.apply(&tree)?;
                let next = match restores {
                    Some(was) if was.tree(part)?.is_some_and(|before| before == made) => {
                        self.package().restored(part, was)?
                    }
                    _ => self.package().with_new_tree(part, made),
                };
                self.package = PackageDoc::new(next);
                Ok(())
            }
            DeckChange::Seen(seen) => {
                self.seen.add(seen);
                Ok(())
            }
            DeckChange::Arrived { part, from, landing } => {
                // their tree itself, as their version holds it: a relationships part merged
                // after it renames none of their references in it (`ooxml_opc::merge::relinked`
                // tells theirs from ours by the elements their version shares), so the part
                // and its relationships come in as a pair
                let theirs = from.tree(part).ok().flatten();
                let next = match landing {
                    Landing::Theirs => self.package().with_part_as_in(part, from, theirs)?,
                    Landing::Tree(tree) => self.package().with_new_tree(part, tree.clone()),
                    Landing::Shapes { patches, .. } => {
                        let tree = self
                            .package()
                            .tree(part)?
                            .ok_or_else(|| OpcError::NoPart(part.clone()))?;
                        let made = patches.iter().try_fold(tree, |tree, patch| patch.apply(&tree))?;
                        match theirs {
                            Some(theirs) if theirs == made => {
                                self.package().with_part_as_in(part, from, Some(theirs))?
                            }
                            _ => self.package().with_new_tree(part, made),
                        }
                    }
                };
                self.package = PackageDoc::new(next);
                Ok(())
            }
            DeckChange::Merged(merge) => self.merge(merge),
            DeckChange::Restore { parts, from } => {
                let mut next = self.package().clone();
                for part in parts {
                    next = next.restored(part, from)?;
                }
                self.package = PackageDoc::new(next);
                Ok(())
            }
            DeckChange::AppBase(package) => {
                self.app = package.clone();
                Ok(())
            }
        }
    }

    fn inverse(&self, change: &DeckChange) -> Result<DeckChange, DeckError> {
        Ok(match change {
            DeckChange::Part(change) => DeckChange::Part(self.package.inverse(change)?),
            DeckChange::Patched { part, patch, keys, .. } => DeckChange::Patched {
                part: part.clone(),
                patch: patch.inverse(),
                keys: Arc::clone(keys),
                restores: Some(self.package().clone()),
            },
            // nothing seen is taken back
            DeckChange::Seen(_) => DeckChange::Seen(Seen::default()),
            DeckChange::Arrived { part, .. } => DeckChange::Part(PartChange::Restore {
                part: part.clone(),
                from: self.package().clone(),
            }),
            DeckChange::Merged(merge) => DeckChange::Restore {
                parts: merge.parts(),
                from: self.package().clone(),
            },
            DeckChange::Restore { parts, .. } => DeckChange::Restore {
                parts: parts.clone(),
                from: self.package().clone(),
            },
            DeckChange::AppBase(_) => DeckChange::AppBase(self.app.clone()),
        })
    }

    fn agrees(&self, other: &Self, keys: &KeySet<DeckKey>) -> bool {
        // the ledger is kept: it agrees whatever a step did; a shape is compared as its
        // member, anything else of a part as the part (more than the key: never wrongly)
        let Some(keys) = keys.keys() else {
            return self.package.agrees(&other.package, &KeySet::Everything);
        };
        let mut parts = Vec::new();
        for key in keys {
            match key {
                DeckKey::Shape { part, local } => {
                    if !same_member(self.package(), other.package(), part, local) {
                        return false;
                    }
                }
                DeckKey::Part(part) | DeckKey::Sheet(part) | DeckKey::Content(part) => parts.push(part.clone()),
                DeckKey::Tied(part) => {
                    if ties(self.package(), part) != ties(other.package(), part) {
                        return false;
                    }
                }
                DeckKey::Referenced(part) => {
                    let sources = |package: &Package| ooxml_opc::release::relationship_sources(package, part);
                    if sources(self.package()) != sources(other.package()) {
                        return false;
                    }
                }
                DeckKey::Named(extension) | DeckKey::NamedGone(extension) => {
                    if named(self.package(), extension) != named(other.package(), extension) {
                        return false;
                    }
                }
                DeckKey::Tags => {
                    let tags = |package: &Package| -> Vec<String> {
                        package.part_names().into_iter().filter(|p| is_tags(p)).collect()
                    };
                    let (mine, theirs) = (tags(self.package()), tags(other.package()));
                    if mine != theirs {
                        return false;
                    }
                    parts.extend(mine);
                }
                DeckKey::Seen(_) | DeckKey::SlideIds => {}
            }
        }
        self.package.agrees(&other.package, &KeySet::of(parts))
    }

    fn written(change: &DeckChange, into: &mut KeySet<DeckKey>) {
        let whole = |part: String, into: &mut KeySet<DeckKey>| {
            into.insert(DeckKey::Content(part.clone()));
            into.insert(DeckKey::Part(part));
        };
        referenced(change, into);
        names(change, into);
        match change {
            DeckChange::Part(change) => whole(change.part(), into),
            DeckChange::Patched { part, keys, .. } => {
                into.insert(DeckKey::Content(normalize(part)));
                for key in keys.iter() {
                    into.insert(key.clone());
                }
            }
            DeckChange::Seen(seen) => seen_keys(seen, into),
            DeckChange::Arrived {
                part,
                landing: Landing::Shapes { keys, .. },
                ..
            } => {
                into.insert(DeckKey::Content(normalize(part)));
                for key in keys.iter() {
                    into.insert(key.clone());
                }
            }
            DeckChange::Arrived { part, .. } => whole(normalize(part), into),
            DeckChange::Merged(merge) => {
                for part in merge.parts() {
                    whole(normalize(&part), into);
                }
            }
            DeckChange::Restore { parts, .. } => {
                for part in parts {
                    whole(normalize(part), into);
                }
            }
            DeckChange::AppBase(_) => {}
        }
    }

    fn kept(key: &DeckKey) -> bool {
        matches!(key, DeckKey::Seen(_) | DeckKey::SlideIds)
    }

    fn derived(key: &DeckKey) -> bool {
        matches!(
            key,
            DeckKey::Content(_)
                | DeckKey::Referenced(_)
                | DeckKey::Tied(_)
                | DeckKey::Named(_)
                | DeckKey::NamedGone(_)
                | DeckKey::Tags
        )
    }

    fn rebase(change: &DeckChange, past: &DeckChange, first: First) -> Result<DeckChange, DeckError> {
        match (patches_of(change), patches_of(past)) {
            (Some((part, patches)), Some((other, earlier))) if normalize(part) == normalize(other) => {
                // at one insertion point, the change published first keeps its place first
                let placed = placed_past(patches, earlier, first)?;
                return Ok(with_patches(change, placed));
            }
            _ => {}
        }
        // a part changed by patches (a writer's, or another editor's landing by shape) never
        // moves past the same part changed whole, nor that past it: the whole one holds the
        // part without the patches
        let meets = |patched: &DeckChange, other: &DeckChange| {
            patches_of(patched).is_some_and(|(part, _)| whole_parts(other).contains(&normalize(part)))
        };
        if meets(change, past) || meets(past, change) {
            return Err(DeckError::Patch(PatchError::Conflict(Vec::new())));
        }
        Ok(change.clone())
    }

    fn merged(change: &DeckChange, into: &mut KeySet<DeckKey>) {
        match change {
            DeckChange::Seen(seen) => seen_keys(seen, into),
            // another editor's bookkeeping, merged where it lands
            DeckChange::Merged(_) => Self::written(change, into),
            _ => {}
        }
    }

    fn carry(&mut self, head: &Self) {
        self.seen.carry(&head.seen);
    }
}

/// The parts of `package` named with `extension` ([`DeckKey::Named`]).
fn named(package: &Package, extension: &str) -> Vec<String> {
    package
        .part_names()
        .into_iter()
        .filter(|p| ooxml_opc::release::extension_of(p).as_deref() == Some(extension))
        .collect()
}

/// The cells `part`'s shapes are tied to, by table, row and column ([`DeckKey::Tied`]).
fn ties(package: &Package, part: &str) -> Vec<(u64, u64, u64)> {
    let tree = package.tree(part).ok().flatten();
    let bonds = tree.map(|tree| ooxml_slides::cell_bond::bonds_on(tree.root()));
    let cell = |bond: ooxml_slides::cell_bond::CellBond| (bond.table, bond.row, bond.column);
    bonds.into_iter().flatten().map(cell).collect()
}

/// Whether `part` is a tags part ([`DeckKey::Tags`]), or a tags part's relationships.
fn is_tags(part: &str) -> bool {
    normalize(part).starts_with("ppt/tags/")
}

/// The [`DeckKey::Named`], [`DeckKey::NamedGone`] and [`DeckKey::Tags`] keys `change` writes: by the name of
/// each part it puts (named), or may take away (named and gone). A sheet part patched, the
/// ledger and the app's base name no part anew.
fn names(change: &DeckChange, into: &mut KeySet<DeckKey>) {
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
fn referenced(change: &DeckChange, into: &mut KeySet<DeckKey>) {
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
                if let Ok(tree) = ooxml_xml::parse(bytes, &XmlLimits::default()) {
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

impl DeckDoc {
    /// `merge` made on this version.
    fn merge(&mut self, merge: &Merge) -> Result<(), DeckError> {
        let package = self.package();
        let next = match merge {
            Merge::Presentation {
                part,
                base,
                theirs,
                masters,
            } => {
                let Some(here) = package.tree(part)? else {
                    return Ok(());
                };
                let seen = &self.seen;
                let mut drawn = Seen::default();
                let mut fresh = |taken: &std::collections::BTreeSet<u32>| {
                    let in_use: Vec<u32> = taken.iter().copied().chain(drawn.slides.iter().copied()).collect();
                    let (id, seen) = seen.next_slide_id(&in_use).ok()??;
                    drawn.slides.extend(seen.slides);
                    Some(id)
                };
                let here_targets = crate::arrival::templates::targets(package, part);
                let masters = crate::arrival::presentation::Masters {
                    base: &masters.0,
                    here: &here_targets,
                    theirs: &masters.1,
                };
                let made = crate::arrival::presentation::merged(&here, base.as_ref(), theirs, &masters, &mut fresh);
                let next = package.with_tree(part, made.tree)?;
                // a slide of ours given another sldId keeps the shape ids seen on it
                for (was, is) in &made.renumbered {
                    if let Some(ids) = self.seen.added().shapes.get(&LedgerKey::Slide(*was)) {
                        drawn.shapes.insert(LedgerKey::Slide(*is), ids.clone());
                    }
                }
                self.seen.add(&drawn);
                next
            }
            Merge::Relinked {
                part,
                base,
                theirs,
                from,
            } => ooxml_opc::merge::relinked(
                package,
                part,
                base.as_ref(),
                theirs,
                from,
                ooxml_opc::merge::every_element,
            )?,
            Merge::Typed { base, theirs } => ooxml_opc::merge::typed(package, base.as_ref(), theirs)?,
            Merge::Comments {
                part,
                kind,
                base,
                theirs,
                renames,
            } => {
                let here = package.tree(part)?;
                let made = match &here {
                    Some(here) if kind.is_authors() => Some(authors_merged(*kind, here, theirs.as_ref()).0),
                    _ if kind.is_authors() => theirs.clone(),
                    _ => merged(*kind, base.as_ref(), here.as_ref(), theirs.as_ref(), renames),
                };
                match made {
                    Some(tree) if here.is_some() => package.with_tree(part, tree)?,
                    Some(tree) => package.with_new_tree(part, tree),
                    None => package.clone(),
                }
            }
            Merge::Moved { from, to, .. } => ooxml_opc::merge::moved(package, from, to)?,
        };
        self.package = PackageDoc::new(next);
        Ok(())
    }
}

/// The patches of a sheet part `change` makes, with the part: a writer's patch, or another
/// editor's part landing by shape.
fn patches_of(change: &DeckChange) -> Option<(&str, &[Patch])> {
    match change {
        DeckChange::Patched { part, patch, .. } => Some((part, std::slice::from_ref(patch))),
        DeckChange::Arrived {
            part,
            landing: Landing::Shapes { patches, .. },
            ..
        } => Some((part, patches)),
        _ => None,
    }
}

/// `change` (one [`patches_of`] gives) with its patches `placed`.
fn with_patches(change: &DeckChange, placed: Vec<Patch>) -> DeckChange {
    match change {
        DeckChange::Patched { part, keys, patch, .. } => DeckChange::Patched {
            part: part.clone(),
            patch: placed.into_iter().next().unwrap_or_else(|| patch.clone()),
            keys: Arc::clone(keys),
            // (made on another tree now: its result is no longer this package's)
            restores: None,
        },
        DeckChange::Arrived {
            part,
            from,
            landing: Landing::Shapes { keys, .. },
        } => DeckChange::Arrived {
            part: part.clone(),
            from: from.clone(),
            landing: Landing::Shapes {
                patches: placed.into(),
                keys: Arc::clone(keys),
            },
        },
        other => other.clone(),
    }
}

/// `patches` (in order, each on what the ones before leave), made on the tree `past` (in
/// order too) was applied to, moved to apply after it: `first` says which side was
/// published first, whose nodes come first at one insertion point.
///
/// # Errors
/// [`PatchError::Conflict`] where two touch the same nodes.
pub(crate) fn placed_past(patches: &[Patch], past: &[Patch], first: First) -> Result<Vec<Patch>, PatchError> {
    let mut placed = patches.to_vec();
    let last = placed.len().saturating_sub(1);
    for earlier in past {
        let mut earlier = earlier.clone();
        for (i, patch) in placed.iter_mut().enumerate() {
            let moved = match first {
                First::Past => patch.rebase(&earlier)?,
                First::Change => patch.rebase_first(&earlier)?,
            };
            if i < last {
                earlier = match first {
                    First::Past => earlier.rebase_first(patch)?,
                    First::Change => earlier.rebase(patch)?,
                };
            }
            *patch = moved;
        }
    }
    Ok(placed)
}

/// The parts `change` changes whole (a patch's part is not one).
fn whole_parts(change: &DeckChange) -> Vec<String> {
    match change {
        DeckChange::Part(change) => vec![change.part()],
        DeckChange::Arrived {
            landing: Landing::Shapes { .. },
            ..
        } => Vec::new(),
        DeckChange::Arrived { part, .. } => vec![normalize(part)],
        DeckChange::Merged(merge) => merge.parts().iter().map(|p| normalize(p)).collect(),
        DeckChange::Restore { parts, .. } => parts.iter().map(|p| normalize(p)).collect(),
        DeckChange::Patched { .. } | DeckChange::Seen(_) | DeckChange::AppBase(_) => Vec::new(),
    }
}

/// Whether `a` and `b` hold the same member `local` in `part`'s shape tree (or neither has it).
fn same_member(a: &Package, b: &Package, part: &str, local: &str) -> bool {
    let member = |package: &Package| {
        let tree = package.tree(part).ok().flatten()?;
        crate::sheet_patch::member(tree.root(), local)
    };
    match (member(a), member(b)) {
        (None, None) => true,
        (Some(x), Some(y)) => Arc::ptr_eq(&x, &y) || x == y,
        _ => false,
    }
}

/// The ledger keys `seen` adds to.
fn seen_keys(seen: &Seen, into: &mut KeySet<DeckKey>) {
    for key in seen.keys() {
        into.insert(DeckKey::Seen(key.clone()));
    }
    if !seen.slides.is_empty() || !seen.templates.is_empty() || !seen.given.is_empty() {
        into.insert(DeckKey::SlideIds);
    }
}

impl Holds<DeckDoc> for Store<DeckDoc> {
    fn store(&self) -> &Store<DeckDoc> {
        self
    }

    fn package(doc: &DeckDoc) -> &Package {
        doc.package()
    }

    fn undo_scopes(&self) -> Option<&dyn UndoScopes<DeckDoc>> {
        Some(&SlideScopes)
    }
}

#[cfg(test)]
mod tests;
