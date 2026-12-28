//! Owns: [`PartModels`], the deck's parts read into the model ([`crate::model`]), their
//! shapes' local ids ([`crate::ShapeIndex`]) and their relationships, kept by each part's
//! content ([`PartIdentity`]; relationships by their relationships part's) within a cache
//! budget: the versions of a deck share it, so a version after an edit reads again only the
//! parts the edit wrote; and of the contents a part had before, only the latest few stay
//! ([`newest`], the one policy for it).
//!
//! Must not: keep what a part's relationships say under the part's own content (they change
//! without it), or read a part another way than [`crate::model`] does.

use crate::ids::ShapeIndex;
use crate::model::{self, LayoutPart, MasterPart, NotesPart, PresentationProps, Read, SlidePart};
use ooxml_derive::{CacheBudget, Memo, Weigh};
use ooxml_drawingml::read::table_style;
use ooxml_drawingml::read::theme::{self, Theme};
use ooxml_drawingml::table_styles::TableStyles;
use ooxml_opc::name::{normalize, rels_for};
use ooxml_opc::{OpcError, Package, PartIdentity, Relationships};
use ooxml_xml::{Element, Node};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

mod newest;
#[cfg(test)]
mod tests;

use newest::Newest;

/// What a model costs when no session gives a budget: 64 MiB.
const STANDALONE: usize = 64 << 20;

/// A part read, with what it is counted as: the size of the XML it was read from, about where
/// an edit wrote it. A slide's model holds more: 27 times its XML measured for a slide of a
/// 10 x 4 table, 39 times for one of 200 x 8.
#[derive(Debug, Clone)]
struct Kept {
    read: Read,
    weight: usize,
}

impl Weigh for Kept {
    fn weight(&self) -> usize {
        self.weight
    }
}

/// What is kept of a part's content: its model, or its shapes' local ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Aspect {
    Model,
    Ids,
    Rels,
}

impl Aspect {
    const ALL: [Aspect; 3] = [Aspect::Model, Aspect::Ids, Aspect::Rels];
}

/// The parts of a deck read into the model, by content, shared by its versions.
pub struct PartModels(Mutex<Reads>);

/// The reads kept, and which of them are worth keeping.
struct Reads {
    memo: Memo<(PartIdentity, Aspect), Kept>,
    newest: Newest,
}

/// Reads let go, which the caller drops once it has let the lock go: freeing a large slide's
/// model takes a while.
type Gone = Vec<Kept>;

impl Reads {
    /// The read kept under `key`, a content of the part `name`, and the reads its asking lets go.
    fn get(&mut self, name: &str, key: &(PartIdentity, Aspect)) -> (Option<Kept>, Gone) {
        let found = self.memo.get(key);
        let gone = if found.is_some() {
            self.asked(name, &key.0)
        } else {
            Gone::new()
        };
        (found, gone)
    }

    /// Keep `kept` under `key`, a content of the part `name`: the reads that lets go.
    fn insert(&mut self, name: &str, key: (PartIdentity, Aspect), kept: Kept) -> Gone {
        let evicted = self.memo.stats().evictions;
        let content = key.0.clone();
        let inserted = self.memo.insert(key, kept);
        if self.memo.stats().evictions != evicted {
            let memo = &self.memo;
            self.newest.retain(|content| weight_of(memo, content).is_some());
        }
        if inserted {
            self.asked(name, &content)
        } else {
            Gone::new()
        }
    }

    fn asked(&mut self, name: &str, content: &PartIdentity) -> Gone {
        let memo = &self.memo;
        let gone = self
            .newest
            .asked(name, content, |content| weight_of(memo, content).unwrap_or(0));
        gone.iter().flat_map(|content| self.remove(content)).collect()
    }

    fn remove(&mut self, content: &PartIdentity) -> Gone {
        let of = |aspect| self.memo.remove(&(content.clone(), aspect));
        Aspect::ALL.into_iter().filter_map(of).collect()
    }
}

/// What the reads kept of `content` count together; `None` where none is.
fn weight_of(memo: &Memo<(PartIdentity, Aspect), Kept>, content: &PartIdentity) -> Option<usize> {
    let of = |aspect| memo.peek(&(content.clone(), aspect)).map(|kept| kept.weight);
    Aspect::ALL.into_iter().filter_map(of).reduce(usize::saturating_add)
}

/// The size of the XML of `element`, about (markup escaped as it is read).
fn xml_size(element: &Element) -> usize {
    let mut size = 0;
    let mut open = vec![element];
    while let Some(element) = open.pop() {
        // <name></name> or <name/>, each attribute ` name="value"`
        size += element.name().local().len() * 2 + 9;
        for a in element.attributes() {
            size += a.name.local().len() + a.value.len() + 4;
        }
        for child in element.children().iter() {
            match child {
                Node::Element(child) => open.push(child),
                other => size += other.as_text().map_or(0, str::len),
            }
        }
    }
    size
}

impl PartModels {
    /// An empty memo reserving from `budget`.
    #[must_use]
    pub fn new(budget: Arc<dyn CacheBudget>) -> PartModels {
        PartModels(Mutex::new(Reads {
            memo: Memo::new(budget),
            newest: Newest::default(),
        }))
    }

    /// An empty memo of its own budget, for a deck no session holds.
    #[must_use]
    pub fn standalone() -> PartModels {
        PartModels::within(STANDALONE)
    }

    /// An empty memo of its own budget of `bytes`, for a deck no session holds.
    #[must_use]
    pub fn within(bytes: usize) -> PartModels {
        PartModels::new(Arc::new(ooxml_derive::Limit::new(bytes)))
    }

    fn reads(&self) -> MutexGuard<'_, Reads> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Part `name` of `package` read by `read` and matched by `unwrap`, kept by its content;
    /// `None` where the package has no such part.
    fn get<T>(
        &self,
        package: &Package,
        name: &str,
        read: impl FnOnce(&Element) -> Read,
        unwrap: impl Fn(&Read) -> Option<Arc<T>>,
    ) -> Result<Option<Arc<T>>, OpcError> {
        self.get_as(package, name, Aspect::Model, read, unwrap)
    }

    /// Part `name` read by `read` as `aspect`, kept by its content and the aspect.
    fn get_as<T>(
        &self,
        package: &Package,
        name: &str,
        aspect: Aspect,
        read: impl FnOnce(&Element) -> Read,
        unwrap: impl Fn(&Read) -> Option<Arc<T>>,
    ) -> Result<Option<Arc<T>>, OpcError> {
        let Some(version) = package.part(name) else {
            return Ok(None);
        };
        let identity = (version.identity(), aspect);
        let of = normalize(name);
        let (held, _gone) = self.reads().get(&of, &identity);
        if let Some(found) = held.as_ref().and_then(|k| unwrap(&k.read)) {
            return Ok(Some(found));
        }
        let Some(tree) = package.tree(name)? else {
            return Ok(None);
        };
        let made = read(tree.root());
        let found = unwrap(&made);
        let weight = match &made {
            Read::Ids(index) => index.weight(),
            _ => package
                .size(name)
                .map_or_else(|| xml_size(tree.root()), |s| usize::try_from(s).unwrap_or(usize::MAX)),
        };
        let _gone = self.reads().insert(&of, identity, Kept { read: made, weight });
        Ok(found)
    }

    /// Slide master `name`.
    pub(crate) fn master(&self, package: &Package, name: &str) -> Result<Option<Arc<MasterPart>>, OpcError> {
        self.get(
            package,
            name,
            |root| Read::Master(Arc::new(model::master(root))),
            |r| match r {
                Read::Master(m) => Some(Arc::clone(m)),
                _ => None,
            },
        )
    }

    /// Notes master `name`, read as a master.
    pub(crate) fn notes_master(&self, package: &Package, name: &str) -> Result<Option<Arc<MasterPart>>, OpcError> {
        self.get(
            package,
            name,
            |root| Read::Master(Arc::new(model::notes_master(root))),
            |r| match r {
                Read::Master(m) => Some(Arc::clone(m)),
                _ => None,
            },
        )
    }

    /// Layout `name`.
    pub(crate) fn layout(&self, package: &Package, name: &str) -> Result<Option<Arc<LayoutPart>>, OpcError> {
        self.get(
            package,
            name,
            |root| Read::Layout(Arc::new(model::layout(root))),
            |r| match r {
                Read::Layout(l) => Some(Arc::clone(l)),
                _ => None,
            },
        )
    }

    /// Slide `name`.
    pub(crate) fn slide(&self, package: &Package, name: &str) -> Result<Option<Arc<SlidePart>>, OpcError> {
        self.get(
            package,
            name,
            |root| Read::Slide(Arc::new(model::slide(root))),
            |r| match r {
                Read::Slide(s) => Some(Arc::clone(s)),
                _ => None,
            },
        )
    }

    /// Notes slide `name`.
    pub(crate) fn notes(&self, package: &Package, name: &str) -> Result<Option<Arc<NotesPart>>, OpcError> {
        self.get(
            package,
            name,
            |root| Read::Notes(Arc::new(model::notes(root))),
            |r| match r {
                Read::Notes(n) => Some(Arc::clone(n)),
                _ => None,
            },
        )
    }

    /// What presentation part `name` says beyond its slides.
    pub(crate) fn presentation(
        &self,
        package: &Package,
        name: &str,
    ) -> Result<Option<Arc<PresentationProps>>, OpcError> {
        self.get(
            package,
            name,
            |root| Read::Presentation(Arc::new(model::presentation(root))),
            |r| match r {
                Read::Presentation(p) => Some(Arc::clone(p)),
                _ => None,
            },
        )
    }

    /// Theme `name`.
    pub(crate) fn theme(&self, package: &Package, name: &str) -> Result<Option<Arc<Theme>>, OpcError> {
        self.get(
            package,
            name,
            |root| Read::Theme(Arc::new(theme::theme(root))),
            |r| match r {
                Read::Theme(t) => Some(Arc::clone(t)),
                _ => None,
            },
        )
    }

    /// Table styles part `name` (`a:tblStyleLst`).
    pub(crate) fn table_styles(&self, package: &Package, name: &str) -> Result<Option<Arc<TableStyles>>, OpcError> {
        self.get(
            package,
            name,
            |root| Read::TableStyles(Arc::new(table_style::style_list(root))),
            |r| match r {
                Read::TableStyles(t) => Some(Arc::clone(t)),
                _ => None,
            },
        )
    }

    /// The local ids of the shapes in slide, layout or master `name`.
    pub(crate) fn shape_index(&self, package: &Package, name: &str) -> Result<Option<Arc<ShapeIndex>>, OpcError> {
        self.get_as(
            package,
            name,
            Aspect::Ids,
            |root| Read::Ids(Arc::new(ShapeIndex::of_part(root))),
            |r| match r {
                Read::Ids(i) => Some(Arc::clone(i)),
                _ => None,
            },
        )
    }

    /// Drop what is kept of part `name` of `package`: its model, its shapes' ids and its
    /// relationships. What a reader that reads a part once calls when it is done with it
    /// (the deck stream, after each slide), so that nothing of it stays.
    pub fn forget(&self, package: &Package, name: &str) {
        let mut gone = Gone::new();
        let mut reads = self.reads();
        for name in [normalize(name), rels_for(&normalize(name))] {
            if let Some(version) = package.part(&name) {
                let content = version.identity();
                reads.newest.forget(&name, &content);
                gone.extend(reads.remove(&content));
            }
        }
        drop(reads);
    }

    /// The entries kept.
    #[must_use]
    pub fn held(&self) -> usize {
        self.reads().memo.stats().entries
    }

    /// The relationships of part `source` (`""`: the package's own), as
    /// [`Package::relationships`] reads them, kept by the relationships part's content.
    pub(crate) fn relationships(&self, package: &Package, source: &str) -> Result<Arc<Relationships>, OpcError> {
        let source = if source.is_empty() {
            String::new()
        } else {
            normalize(source)
        };
        let rels = rels_for(&source);
        let Some(version) = package.part(&rels) else {
            return Ok(Arc::default());
        };
        let identity = (version.identity(), Aspect::Rels);
        let (held, _gone) = self.reads().get(&rels, &identity);
        if let Some(Kept {
            read: Read::Rels(found),
            ..
        }) = held
        {
            return Ok(found);
        }
        let found = Arc::new(package.relationships(&source)?);
        let weight = package
            .size(&rels)
            .map_or(0, |s| usize::try_from(s).unwrap_or(usize::MAX));
        let kept = Kept {
            read: Read::Rels(Arc::clone(&found)),
            weight,
        };
        let _gone = self.reads().insert(&rels, identity, kept);
        Ok(found)
    }

    /// How many part reads are kept now.
    #[must_use]
    pub fn kept(&self) -> usize {
        self.reads().memo.stats().entries
    }
}

impl std::fmt::Debug for PartModels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PartModels").finish_non_exhaustive()
    }
}
