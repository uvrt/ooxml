//! Owns: [`Deck`], a package read as a deck: its parts found by following the relationships
//! from the package's main part (pptx-agent 0.1's `PresentationPackage`: the main part, else
//! `ppt/presentation.xml`; the slides of `p:sldIdLst` in order, a `p:sldId` without an id
//! that is a whole number or without a part skipped).
//!
//! Also owns the way to a part's model: a slide's, layout's, master's, notes slide's or
//! theme's read ([`crate::model`]), through the [`PartModels`] the deck was read with, and
//! the relationships between them (a layout's master, a master's theme).
//!
//! Must not: change the package.

use crate::model::{LayoutPart, MasterPart, NotesPart, PresentationProps, SlidePart};
use crate::models::PartModels;
use ooxml_drawingml::read::theme::Theme;
use ooxml_opc::{OpcError, Package, CONTENT_TYPES_PART};
use ooxml_xml::view::{attr, attr_ns, child, children, local, text};
use ooxml_xml::Element;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// EMU in one point.
pub const EMU_PER_POINT: f64 = 12_700.0;

/// The relationships namespace of transitional Open XML (`r:id`).
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The relationships namespace of strict Open XML.
const STRICT_RELATIONSHIPS: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";

/// The slide size when the presentation gives none (the schema's default, 4:3).
const DEFAULT_SIZE: (i64, i64) = (9_144_000, 6_858_000);

/// The main part's name when the package's relationships name none.
const PRESENTATION: &str = "ppt/presentation.xml";

/// Why a package is not read as a deck.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SlidesError {
    /// The package has no presentation part.
    #[error("not a PowerPoint package: no presentation part")]
    NoPresentation,
    /// A part could not be read.
    #[error(transparent)]
    Package(#[from] OpcError),
    /// A part a deck edit adds cannot be written (no slide master to take a theme from, a
    /// notes page without its notes placeholder).
    #[error("{0}")]
    Unwritable(String),
}

/// What a part of a deck is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PartKind {
    /// The presentation part.
    Presentation,
    /// A slide.
    Slide,
    /// A slide layout.
    Layout,
    /// A slide master.
    Master,
    /// A slide's speaker notes.
    Notes,
    /// The notes master.
    NotesMaster,
    /// A theme.
    Theme,
}

impl PartKind {
    /// The relationship type's last segment that leads to a part of this kind.
    fn relationship(self) -> &'static str {
        match self {
            PartKind::Presentation => "/officeDocument",
            PartKind::Slide => "/slide",
            PartKind::Layout => "/slideLayout",
            PartKind::Master => "/slideMaster",
            PartKind::Notes => "/notesSlide",
            PartKind::NotesMaster => "/notesMaster",
            PartKind::Theme => "/theme",
        }
    }
}

/// One slide, in presentation order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideEntry {
    /// Its durable id (`p:sldId/@id`): it never changes while the slide exists.
    pub id: u32,
    /// Its part.
    pub part: String,
    /// Its layout's part, where its relationships name one.
    pub layout: Option<String>,
    /// Its layout's master's part, where the layout's relationships name one.
    pub master: Option<String>,
    /// Its speaker notes' part, where it has notes.
    pub notes: Option<String>,
}

/// One version of a package, read as a deck.
#[derive(Debug, Clone)]
pub struct Deck {
    package: Package,
    presentation: String,
    slides: Arc<[SlideEntry]>,
    parts: Arc<[(String, PartKind)]>,
    size: (i64, i64),
    title: Option<String>,
    props: Arc<PresentationProps>,
    /// Each layout's master, each master's theme: `(from, to)`.
    links: Arc<[(String, String)]>,
    models: Arc<PartModels>,
}

/// Whether `bytes` named `name` are a deck: a ZIP package with a PowerPoint extension, or
/// holding `ppt/presentation.xml` (pptx-agent 0.1's `detect`).
#[must_use]
pub fn is_deck(bytes: &[u8], name: &str) -> bool {
    if !bytes.starts_with(b"PK") {
        return false;
    }
    let lower = name.to_lowercase();
    if [".pptx", ".potx", ".pptm", ".potm"].iter().any(|e| lower.ends_with(e)) {
        return true;
    }
    ooxml_zip::Archive::read(Arc::from(bytes), &ooxml_base::ZipLimits::unbounded())
        .is_ok_and(|archive| archive.entries().iter().any(|e| e.meta().name == PRESENTATION))
}

impl Deck {
    /// `package` read as a deck, its parts' models kept for it alone.
    ///
    /// # Errors
    /// As [`Deck::read_with`].
    pub fn read(package: Package) -> Result<Deck, SlidesError> {
        Deck::read_with(package, Arc::new(PartModels::standalone()))
    }

    /// `package` read as a deck, its parts' models kept in `models` (shared by the
    /// versions of one deck).
    ///
    /// # Errors
    /// [`SlidesError::NoPresentation`] for a package with no presentation part; the
    /// package's error for a part it cannot read.
    pub fn read_with(package: Package, models: Arc<PartModels>) -> Result<Deck, SlidesError> {
        let presentation = presentation_part(&package)?;
        let root = package.tree(&presentation)?.ok_or(SlidesError::NoPresentation)?;
        let root = root.root();
        let rels = models.relationships(&package, &presentation)?;
        let mut parts = Noted::default();
        parts.note(&presentation, PartKind::Presentation);
        for kind in [PartKind::Master, PartKind::NotesMaster, PartKind::Theme] {
            for target in related(&rels, kind) {
                parts.note(&target, kind);
            }
        }
        // each id's relationship once (the last of an id, as `Relationships::get` finds it),
        // not a walk of the relationships for each slide
        let by_id: HashMap<&str, &ooxml_opc::Relationship> = rels.iter().map(|r| (r.id.as_str(), r)).collect();
        let mut slides = Vec::new();
        for entry in child(root, "sldIdLst").into_iter().flat_map(|l| children(l, "sldId")) {
            let rid = attr_ns(entry, RELATIONSHIPS, "id").or_else(|| attr_ns(entry, STRICT_RELATIONSHIPS, "id"));
            let part = rid.and_then(|rid| by_id.get(rid)).and_then(|r| r.target_part.clone());
            let (Some(id), Some(part)) = (attr(entry, "id").and_then(int_u32), part) else {
                continue;
            };
            let own = models.relationships(&package, &part)?;
            let layout = related(&own, PartKind::Layout).into_iter().next();
            let notes = related(&own, PartKind::Notes).into_iter().next();
            let master = match &layout {
                Some(layout) => related(models.relationships(&package, layout)?.as_ref(), PartKind::Master)
                    .into_iter()
                    .next(),
                None => None,
            };
            parts.note(&part, PartKind::Slide);
            if let Some(notes) = &notes {
                parts.note(notes, PartKind::Notes);
            }
            slides.push(SlideEntry {
                id,
                part,
                layout,
                master,
                notes,
            });
        }
        let masters = of_kind(&parts.parts, PartKind::Master);
        let links = links((&package, &models), &mut parts, &masters)?;
        let size = child(root, "sldSz").map_or(DEFAULT_SIZE, |node| {
            let read = |name: &str, default: i64| attr(node, name).and_then(int_u32).map_or(default, i64::from);
            (read("cx", DEFAULT_SIZE.0), read("cy", DEFAULT_SIZE.1))
        });
        let title = core_title(&package)?;
        let props = models
            .presentation(&package, &presentation)?
            .ok_or(SlidesError::NoPresentation)?;
        Ok(Deck {
            package,
            presentation,
            slides: slides.into(),
            parts: parts.parts.into(),
            size,
            title,
            props,
            links: links.into(),
            models,
        })
    }

    /// `package` read as a deck by what `before`, another version of the same deck, read:
    /// where the parts a deck's structure is read from are the same in both (its
    /// presentation part, every relationships part, the content types and the core
    /// properties), the slides, templates and their links are `before`'s and only the
    /// package is `package`; else it is read whole ([`Deck::read_with`], with `before`'s
    /// models). The same deck either way, but an edit of slides' content costs the parts it
    /// wrote, not a walk of every slide's relationships.
    ///
    /// # Errors
    /// As [`Deck::read_with`].
    pub fn read_from(package: Package, before: &Deck) -> Result<Deck, SlidesError> {
        let core = core_part(&before.package)?;
        let structural = |part: &String| {
            *part == before.presentation || part.ends_with(".rels") || part == CONTENT_TYPES_PART || *part == core
        };
        if package.changed_parts(&before.package).iter().any(structural) {
            return Deck::read_with(package, Arc::clone(&before.models));
        }
        Ok(Deck {
            package,
            ..before.clone()
        })
    }

    /// The package at this version.
    #[must_use]
    pub fn package(&self) -> &Package {
        &self.package
    }

    /// The relationships of part `source` (`""`: the package's own), as
    /// [`Package::relationships`] reads them, kept for the deck's versions by the
    /// relationships part's content.
    ///
    /// # Errors
    /// The package's, for a relationships part it cannot read.
    pub fn relationships(&self, source: &str) -> Result<Arc<ooxml_opc::Relationships>, ooxml_opc::OpcError> {
        self.models.relationships(&self.package, source)
    }

    /// About the bytes this read holds of its own: its slide list, parts, links and title
    /// (its package and its parts' models are shared, and counted where they are kept).
    #[must_use]
    pub fn weight(&self) -> usize {
        /// What an entry costs beside its strings.
        const ENTRY: usize = 64;
        let slides: usize = self
            .slides
            .iter()
            .map(|s| {
                let linked = [&s.layout, &s.master, &s.notes];
                ENTRY + s.part.len() + linked.iter().map(|l| l.as_ref().map_or(0, String::len)).sum::<usize>()
            })
            .sum();
        let parts: usize = self.parts.iter().map(|(p, _)| ENTRY + p.len()).sum();
        let links: usize = self.links.iter().map(|(a, b)| ENTRY + a.len() + b.len()).sum();
        let title = self.title.as_ref().map_or(0, String::len);
        std::mem::size_of::<Deck>() + self.presentation.len() + slides + parts + links + title
    }

    /// The presentation part's name.
    #[must_use]
    pub fn presentation(&self) -> &str {
        &self.presentation
    }

    /// The slides in presentation order.
    #[must_use]
    pub fn slides(&self) -> &[SlideEntry] {
        &self.slides
    }

    /// The slide whose durable id is `id`.
    #[must_use]
    pub fn slide(&self, id: u32) -> Option<&SlideEntry> {
        self.slides.iter().find(|s| s.id == id)
    }

    /// The parts of kind `kind`, in the order they were found (masters before the layouts
    /// they hold, slides in presentation order).
    pub fn parts(&self, kind: PartKind) -> impl Iterator<Item = &str> {
        self.parts
            .iter()
            .filter(move |(_, k)| *k == kind)
            .map(|(p, _)| p.as_str())
    }

    /// The kind of the part `part`, where it is one of the deck's.
    #[must_use]
    pub fn kind_of(&self, part: &str) -> Option<PartKind> {
        self.parts.iter().find(|(p, _)| p == part).map(|(_, k)| *k)
    }

    /// The slide size, EMU: `(width, height)`.
    #[must_use]
    pub fn size(&self) -> (i64, i64) {
        self.size
    }

    /// The title property (`dc:title` in `docProps/core.xml`): its text (empty where the
    /// element is), `None` where there is none.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// What the presentation part says beyond its slides: the notes size, the default text
    /// style, the first slide's number.
    #[must_use]
    pub fn properties(&self) -> &PresentationProps {
        &self.props
    }

    /// The master layout `layout` follows (its first `slideMaster` relationship), where it is
    /// a layout of one of the deck's masters.
    #[must_use]
    pub fn master_of(&self, layout: &str) -> Option<&str> {
        self.link(layout, PartKind::Layout)
    }

    /// The theme master (or notes master) `master` is coloured from (its first `theme`
    /// relationship).
    #[must_use]
    pub fn theme_of(&self, master: &str) -> Option<&str> {
        self.link(master, PartKind::Master)
            .or_else(|| self.link(master, PartKind::NotesMaster))
    }

    /// The notes master a notes page `notes` follows (its first `notesMaster` relationship).
    #[must_use]
    pub fn notes_master_of(&self, notes: &str) -> Option<&str> {
        self.link(notes, PartKind::Notes)
    }

    fn link(&self, from: &str, kind: PartKind) -> Option<&str> {
        (self.kind_of(from) == Some(kind))
            .then(|| self.links.iter().find(|(f, _)| f == from).map(|(_, to)| to.as_str()))
            .flatten()
    }

    /// The model of the deck's master `part`, `None` where it is none of the deck's masters.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn master(&self, part: &str) -> Result<Option<Arc<MasterPart>>, SlidesError> {
        self.of_kind(part, PartKind::Master, |p| self.models.master(&self.package, p))
    }

    /// The model of the deck's notes master `part`: its shapes, colour map and notes style.
    ///
    /// # Errors
    /// As [`Deck::master`].
    pub fn notes_master(&self, part: &str) -> Result<Option<Arc<MasterPart>>, SlidesError> {
        self.of_kind(part, PartKind::NotesMaster, |p| {
            self.models.notes_master(&self.package, p)
        })
    }

    /// The model of the deck's layout `part`.
    ///
    /// # Errors
    /// As [`Deck::master`].
    pub fn layout(&self, part: &str) -> Result<Option<Arc<LayoutPart>>, SlidesError> {
        self.of_kind(part, PartKind::Layout, |p| self.models.layout(&self.package, p))
    }

    /// The model of the deck's slide `part`.
    ///
    /// # Errors
    /// As [`Deck::master`].
    pub fn slide_part(&self, part: &str) -> Result<Option<Arc<SlidePart>>, SlidesError> {
        self.of_kind(part, PartKind::Slide, |p| self.models.slide(&self.package, p))
    }

    /// The model of the deck's notes slide `part`.
    ///
    /// # Errors
    /// As [`Deck::master`].
    pub fn notes(&self, part: &str) -> Result<Option<Arc<NotesPart>>, SlidesError> {
        self.of_kind(part, PartKind::Notes, |p| self.models.notes(&self.package, p))
    }

    /// The deck's theme `part`.
    ///
    /// # Errors
    /// As [`Deck::master`].
    pub fn theme(&self, part: &str) -> Result<Option<Arc<Theme>>, SlidesError> {
        self.of_kind(part, PartKind::Theme, |p| self.models.theme(&self.package, p))
    }

    /// The local ids of the shapes of slide, layout or master `part` (an empty index for a
    /// part that is none of those).
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn shape_index(&self, part: &str) -> Result<Arc<crate::ids::ShapeIndex>, SlidesError> {
        let shaped = matches!(
            self.kind_of(part),
            Some(PartKind::Slide | PartKind::Layout | PartKind::Master)
        );
        let found = if shaped {
            self.models.shape_index(&self.package, part)?
        } else {
            None
        };
        Ok(found.unwrap_or_default())
    }

    /// The models kept for this deck.
    #[must_use]
    pub fn models(&self) -> &Arc<PartModels> {
        &self.models
    }

    fn of_kind<T>(
        &self,
        part: &str,
        kind: PartKind,
        read: impl FnOnce(&str) -> Result<Option<T>, OpcError>,
    ) -> Result<Option<T>, SlidesError> {
        if self.kind_of(part) != Some(kind) {
            return Ok(None);
        }
        Ok(read(part)?)
    }
}

/// The parts of `kind` among `parts`, in order.
fn of_kind(parts: &[(String, PartKind)], kind: PartKind) -> Vec<String> {
    parts
        .iter()
        .filter(|(_, k)| *k == kind)
        .map(|(p, _)| p.clone())
        .collect()
}

/// Each of `masters`' layouts and theme noted in `parts`, and the links between them: each
/// master's theme and each layout's master (the first relationship of the kind), `(from,
/// to)`.
fn links(
    (package, models): (&Package, &PartModels),
    parts: &mut Noted,
    masters: &[String],
) -> Result<Vec<(String, String)>, SlidesError> {
    let mut links = Vec::new();
    let notes_masters = of_kind(&parts.parts, PartKind::NotesMaster);
    for master in masters.iter().chain(&notes_masters) {
        let own = models.relationships(package, master)?;
        for kind in [PartKind::Layout, PartKind::Theme] {
            for target in related(&own, kind) {
                parts.note(&target, kind);
            }
        }
        if let Some(theme) = related(&own, PartKind::Theme).into_iter().next() {
            links.push((master.clone(), theme));
        }
    }
    for layout in of_kind(&parts.parts, PartKind::Layout) {
        if let Some(master) = related(models.relationships(package, &layout)?.as_ref(), PartKind::Master)
            .into_iter()
            .next()
        {
            links.push((layout, master));
        }
    }
    for notes in of_kind(&parts.parts, PartKind::Notes) {
        if let Some(master) = related(models.relationships(package, &notes)?.as_ref(), PartKind::NotesMaster)
            .into_iter()
            .next()
        {
            links.push((notes, master));
        }
    }
    Ok(links)
}

/// The parts a read found, in the order found, each once (the first kind it was found as).
#[derive(Default)]
struct Noted {
    parts: Vec<(String, PartKind)>,
    seen: HashSet<String>,
}

impl Noted {
    /// `part` noted as of `kind`, unless it is already.
    fn note(&mut self, part: &str, kind: PartKind) {
        if !self.seen.contains(part) {
            self.seen.insert(part.to_owned());
            self.parts.push((part.to_owned(), kind));
        }
    }
}

/// The internal targets of `rels`' relationships to parts of `kind`, in document order.
fn related(rels: &ooxml_opc::Relationships, kind: PartKind) -> Vec<String> {
    let suffix = kind.relationship();
    rels.iter()
        .filter(|r| !r.external && r.rel_type.ends_with(suffix))
        .filter_map(|r| r.target_part.clone())
        .collect()
}

/// The package's main part: the package relationships' `officeDocument`, else
/// `ppt/presentation.xml`.
fn presentation_part(package: &Package) -> Result<String, SlidesError> {
    let rels = package.relationships("")?;
    if let Some(main) = related(&rels, PartKind::Presentation).into_iter().next() {
        if package.has_part(&main) {
            return Ok(main);
        }
    }
    if package.has_part(PRESENTATION) {
        return Ok(PRESENTATION.to_owned());
    }
    Err(SlidesError::NoPresentation)
}

/// The core properties part the package relationships name (`docProps/core.xml` where they
/// name none).
fn core_part(package: &Package) -> Result<String, SlidesError> {
    let rels = package.relationships("")?;
    let named = rels
        .iter()
        .filter(|r| !r.external && r.rel_type.ends_with("/core-properties"))
        .find_map(|r| r.target_part.clone());
    Ok(named.unwrap_or_else(|| "docProps/core.xml".to_owned()))
}

/// `dc:title` in the core properties part the package relationships name.
fn core_title(package: &Package) -> Result<Option<String>, SlidesError> {
    let Some(tree) = package.tree(&core_part(package)?)? else {
        return Ok(None);
    };
    let found = ooxml_xml::view::elements(tree.root()).find(|e: &&Element| local(e) == "title");
    Ok(found.map(text))
}

/// A whole number as Python's `int()` reads an attribute (surrounding space allowed), within
/// a slide id's range.
fn int_u32(text: &str) -> Option<u32> {
    ooxml_base::pystr::py_int(text).and_then(|v| u32::try_from(v).ok())
}

#[cfg(test)]
mod tests;
