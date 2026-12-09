//! Owns: [`DeckDoc`], a deck as the session's store keeps it: its package (by part, as
//! [`PackageDoc`] keeps one) and the ids it has seen since it was opened ([`SeenIds`], main's
//! ruling 2026-12-02), each change a part's ([`DeckChange::Part`]) or an addition to the
//! ledger ([`DeckChange::Seen`]); another editor's version as it lands (co-authoring refresh:
//! [`DeckChange::Arrived`], [`DeckChange::Merged`], [`DeckChange::AppBase`]); and what a
//! store's undo, redo and commits need of it.
//!
//! The ledger is kept (a step taken back never takes back an id it handed out: the store
//! carries it into undo's and redo's versions) and merged (two writers adding to one slide's
//! ids give the serial result in either order). Only published draws are kept: see
//! [`SeenIds`]. It is not saved: after a reopen only the file's ids count.
//!
//! Must not: draw an id (the deck's commands do, from [`SeenIds`]) or read a part's content.

use crate::undo_scope::SlideScopes;
use ooxml_opc::name::normalize;
use ooxml_opc::Package;
use ooxml_session::{Holds, ModelError, PackageDoc, PartChange, UndoScopes};
use ooxml_slides::{LedgerKey, Seen, SeenIds};
use ooxml_store::{DocModel, KeySet, Store};
use ooxml_xml::Tree;

/// What a change writes and a transaction reads.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeckKey {
    /// A part, by name.
    Part(String),
    /// The shape ids seen on a slide or part.
    Seen(LedgerKey),
    /// The slide ids seen.
    SlideIds,
}

/// One change to a deck.
#[derive(Debug, Clone)]
pub enum DeckChange {
    /// A part's.
    Part(PartChange),
    /// Ids seen (drawn, or in a part as a draw found it).
    Seen(Seen),
    /// A part as another editor's version `from` (opened from its own bytes) has it: its
    /// entry, so it saves byte for byte as that editor wrote it.
    Arrived {
        /// The part's name.
        part: String,
        /// Their version.
        from: Package,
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
            Merge::Presentation { part, .. } => vec![part.clone()],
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
    type Error = ModelError;
    type Setup = ();
    type Delta = ();

    fn delta(_: &Self, _: &Self) {}

    fn apply(&mut self, change: &DeckChange) -> Result<(), ModelError> {
        match change {
            DeckChange::Part(change) => self.package.apply(change),
            DeckChange::Seen(seen) => {
                self.seen.add(seen);
                Ok(())
            }
            DeckChange::Arrived { part, from } => {
                let next = self.package().with_part_as_in(part, from, None)?;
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

    fn inverse(&self, change: &DeckChange) -> Result<DeckChange, ModelError> {
        Ok(match change {
            DeckChange::Part(change) => DeckChange::Part(self.package.inverse(change)?),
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
        // the ledger is kept: it agrees whatever a step did; parts are compared as packages are
        let parts = match keys.keys() {
            Some(keys) => KeySet::of(keys.iter().filter_map(|key| match key {
                DeckKey::Part(part) => Some(part.clone()),
                DeckKey::Seen(_) | DeckKey::SlideIds => None,
            })),
            None => KeySet::Everything,
        };
        self.package.agrees(&other.package, &parts)
    }

    fn written(change: &DeckChange, into: &mut KeySet<DeckKey>) {
        match change {
            DeckChange::Part(change) => into.insert(DeckKey::Part(change.part())),
            DeckChange::Seen(seen) => seen_keys(seen, into),
            DeckChange::Arrived { part, .. } => into.insert(DeckKey::Part(normalize(part))),
            DeckChange::Merged(merge) => {
                for part in merge.parts() {
                    into.insert(DeckKey::Part(normalize(&part)));
                }
            }
            DeckChange::Restore { parts, .. } => {
                for part in parts {
                    into.insert(DeckKey::Part(normalize(part)));
                }
            }
            DeckChange::AppBase(_) => {}
        }
    }

    fn kept(key: &DeckKey) -> bool {
        matches!(key, DeckKey::Seen(_) | DeckKey::SlideIds)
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

impl DeckDoc {
    /// `merge` made on this version.
    fn merge(&mut self, merge: &Merge) -> Result<(), ModelError> {
        let package = self.package();
        let next = match merge {
            Merge::Presentation { part, base, theirs } => {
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
                let made = crate::arrival::presentation::merged(&here, base.as_ref(), theirs, &mut fresh);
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
            Merge::Moved { from, to, .. } => ooxml_opc::merge::moved(package, from, to)?,
        };
        self.package = PackageDoc::new(next);
        Ok(())
    }
}

/// The ledger keys `seen` adds to.
fn seen_keys(seen: &Seen, into: &mut KeySet<DeckKey>) {
    for key in seen.keys() {
        into.insert(DeckKey::Seen(key.clone()));
    }
    if !seen.slides.is_empty() {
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
