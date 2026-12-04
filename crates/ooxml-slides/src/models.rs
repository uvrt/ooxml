//! Owns: [`PartModels`], the deck's parts read into the model ([`crate::model`]) and their
//! shapes' local ids ([`crate::ShapeIndex`]), kept by each part's content ([`PartIdentity`])
//! within a cache budget: the versions of a deck
//! share it, so a version after an edit reads again only the parts the edit wrote.
//!
//! Must not: keep what a part's relationships say (that changes without its content: the
//! deck's), or read a part another way than [`crate::model`] does.

use crate::ids::ShapeIndex;
use crate::model::{self, LayoutPart, MasterPart, NotesPart, Read, SlidePart};
use ooxml_derive::{CacheBudget, Memo, Weigh};
use ooxml_drawingml::read::table_style;
use ooxml_drawingml::read::theme::{self, Theme};
use ooxml_drawingml::table_styles::TableStyles;
use ooxml_opc::{OpcError, Package, PartIdentity};
use ooxml_xml::Element;
use std::sync::{Arc, Mutex, PoisonError};

/// What a model costs when no session gives a budget: 64 MiB.
const STANDALONE: usize = 64 << 20;

/// A part read, with what it is counted as: the size of the part it was read from (a read
/// part holds about what its XML does).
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
}

/// The parts of a deck read into the model, by content, shared by its versions.
pub struct PartModels(Mutex<Memo<(PartIdentity, Aspect), Kept>>);

impl PartModels {
    /// An empty memo reserving from `budget`.
    #[must_use]
    pub fn new(budget: Arc<dyn CacheBudget>) -> PartModels {
        PartModels(Mutex::new(Memo::new(budget)))
    }

    /// An empty memo of its own budget, for a deck no session holds.
    #[must_use]
    pub fn standalone() -> PartModels {
        PartModels::new(Arc::new(ooxml_derive::Limit::new(STANDALONE)))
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
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner).get(&identity);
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
                .map_or(0, |s| usize::try_from(s).unwrap_or(usize::MAX)),
        };
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(identity, Kept { read: made, weight });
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

    /// How many part reads are kept now.
    #[must_use]
    pub fn kept(&self) -> usize {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).stats().entries
    }
}

impl std::fmt::Debug for PartModels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PartModels").finish_non_exhaustive()
    }
}
