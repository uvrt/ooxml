//! Owns: what a streamed reading looks up ([`StreamSource`]): the side parts read whole
//! ([`Side`]: styles, numbering, settings, theme, the main part's relationships) and the
//! block being read; the pictures and embedded objects met, as records.
//!
//! Must not: read the main part's blocks (the body streamer does) or another story.

use super::{Embedded, Picture, WordStreamError};
use crate::docx::comments::Comment;
use crate::docx::formatting::{Cell, Formatting};
use crate::docx::graphics::Graphic;
use crate::docx::numbering::{membership_in, ListMembers, Lists, Membership};
use crate::docx::StyleIndex;
use crate::ids::{TableId, W, WP};
use crate::markdown::read::{Placed, Source};
use ooxml_opc::{Relationships, StreamedPackage};
use ooxml_xml::{Element, Tree};
use ooxml_zip::ReadAt;
use std::cell::RefCell;
use std::sync::Arc;

const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const O: &str = "urn:schemas-microsoft-com:office:office";
/// EMU per pixel at 96 dpi.
const EMU_PER_PX: i64 = 9525;

/// The parts a reading of the main part looks up, read whole once.
pub(crate) struct Side {
    /// The main part's name.
    pub(crate) main: String,
    formatting: Formatting,
    lists: Lists,
    styles: StyleIndex,
    members: ListMembers,
    /// The main part's relationships.
    rels: Relationships,
}

impl std::fmt::Debug for Side {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Side").field("main", &self.main).finish_non_exhaustive()
    }
}

impl Side {
    /// The side parts of `main` in `package`.
    pub(crate) fn read<R: ReadAt>(package: &StreamedPackage<R>, main: &str) -> Result<Side, WordStreamError> {
        let rels = package.relationships(main)?;
        let tree = |kind: &str| -> Result<Option<Tree>, WordStreamError> {
            let wanted = format!("http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}");
            let part = rels
                .iter()
                .find(|r| !r.external && crate::parts::rel_type_is(&r.rel_type, &wanted))
                .and_then(|r| r.target_part.clone());
            match part.filter(|p| package.has_part(p)) {
                Some(part) => Ok(package.tree(&part)?),
                None => Ok(None),
            }
        };
        let styles = tree("styles")?;
        let numbering = tree("numbering")?;
        let index = StyleIndex::of(styles.as_ref().map(|t| &**t.root()));
        let numbering_root = numbering.as_ref().map(|t| &**t.root());
        let members = ListMembers::read(index.styles(), numbering_root);
        let lists = Lists::of_root(numbering_root);
        Ok(Side {
            main: main.to_owned(),
            formatting: Formatting::of_trees(tree("theme")?, tree("settings")?, styles, numbering),
            lists,
            styles: index,
            members,
            rels,
        })
    }
}

/// What a streamed reading looks up: the side parts, and the block being read (the
/// paragraphs one in the view), which its places are resolved in.
///
/// Whole-document lookups have stand-ins (`markdown::stream`'s documentation lists them).
#[derive(Debug)]
pub(crate) struct StreamSource {
    side: Arc<Side>,
    /// The block being read.
    current: Vec<Placed>,
    /// The pictures and embedded objects met so far, in reading order.
    found: RefCell<(Vec<Picture>, Vec<Embedded>)>,
}

impl crate::markdown::read::sealed::Sealed for StreamSource {}

impl StreamSource {
    /// A source over `side`.
    pub(crate) fn new(side: Arc<Side>) -> StreamSource {
        StreamSource {
            side,
            current: Vec::new(),
            found: RefCell::new((Vec::new(), Vec::new())),
        }
    }

    /// The block now read.
    pub(crate) fn set_current(&mut self, current: Vec<Placed>) {
        self.current = current;
    }

    /// The pictures and embedded objects met so far.
    pub(crate) fn found(&self) -> std::cell::Ref<'_, (Vec<Picture>, Vec<Embedded>)> {
        self.found.borrow()
    }

    /// The pictures' and embedded objects' records, to set their places in the Markdown.
    pub(crate) fn found_mut(&mut self) -> &mut (Vec<Picture>, Vec<Embedded>) {
        self.found.get_mut()
    }

    /// The element at `path` of the main part, within the block being read; with whether an
    /// element on the way to it (it left out) is a text box's content.
    fn resolve(&self, part: &str, path: &[u32]) -> Option<(Arc<Element>, bool)> {
        if part != self.side.main {
            return None;
        }
        let top = self.current.iter().find(|p| path.starts_with(&p.path))?;
        let mut node = Arc::clone(&top.element);
        let mut boxed = false;
        for k in path.get(top.path.len()..).unwrap_or_default() {
            boxed |= node.name().is(Some(W), "txbxContent");
            let next = node.children().get(*k as usize)?.as_element()?.clone();
            node = next;
        }
        Some((node, boxed))
    }

    /// The target of `rid` of the main part: the part, or an external URI; whether external.
    fn target(&self, rid: &str) -> Option<(String, bool)> {
        let rel = self.side.rels.get(rid)?;
        if rel.external {
            return Some((rel.target.clone(), true));
        }
        Some((rel.target_part.clone().unwrap_or_else(|| rel.target.clone()), false))
    }
}

/// The first descendant `{namespace}local` of `node`.
fn descendant<'e>(node: &'e Element, namespace: &str, local: &str) -> Option<&'e Element> {
    for child in node.child_elements() {
        if child.name().is(Some(namespace), local) {
            return Some(child);
        }
        if let Some(found) = descendant(child, namespace, local) {
            return Some(found);
        }
    }
    None
}

fn emu(value: Option<&str>) -> Option<i64> {
    value.and_then(|v| v.trim().parse().ok())
}

impl Source for StreamSource {
    fn formatting(&self) -> &Formatting {
        &self.side.formatting
    }

    fn lists(&self) -> &Lists {
        &self.side.lists
    }

    fn membership(&self, paragraph: &Element) -> Option<Membership> {
        membership_in(&self.side.styles, &self.side.members, &self.side.lists, paragraph)
    }

    fn style(&self, id: &str) -> Option<&Arc<Element>> {
        self.side.styles.style(id)
    }

    fn default_style(&self, kind: &str) -> Option<&Arc<Element>> {
        self.side.styles.default_style(kind)
    }

    fn relationship_target(&self, part: &str, rid: &str) -> Option<String> {
        if part != self.side.main {
            return None;
        }
        self.side.rels.get(rid).map(|r| r.target.clone())
    }

    fn story(&self, part: &str) -> String {
        if part == self.side.main {
            "body".to_owned()
        } else {
            String::new()
        }
    }

    fn paragraph_id(&self, _part: &str, _path: &[u32]) -> Option<String> {
        None
    }

    fn table(&self, _part: &str, _path: &[u32]) -> Option<TableId> {
        None
    }

    fn cell(&self, _part: &str, _path: &[u32]) -> Option<Option<Cell>> {
        None
    }

    fn in_text_box(&self, part: &str, path: &[u32]) -> bool {
        let Some(parent) = path.len().checked_sub(1).and_then(|n| path.get(..n)) else {
            return false;
        };
        self.resolve(part, parent)
            .is_some_and(|(node, boxed)| boxed || node.name().is(Some(W), "txbxContent"))
    }

    fn control_id(&self, _part: &str, _path: &[u32]) -> Option<String> {
        None
    }

    fn revision_id(&self, _part: &str, _path: &[u32]) -> Option<String> {
        None
    }

    /// The picture's marker target (its media part, or its external URI), its record kept.
    fn picture_id(&self, part: &str, path: &[u32]) -> Option<String> {
        let (frame, _) = self.resolve(part, path)?;
        descendant(&frame, PIC, "pic")?;
        let doc_pr = frame.find(Some(WP), "docPr")?;
        doc_pr.attribute(None, "id")?;
        let blip = descendant(&frame, A, "blip");
        let rel_id = blip
            .and_then(|b| b.attribute(Some(R), "embed").or_else(|| b.attribute(Some(R), "link")))
            .filter(|r| !r.is_empty())
            .map(str::to_owned);
        let found = rel_id.as_deref().and_then(|r| self.target(r));
        let extent = frame.find(Some(WP), "extent");
        let size = extent.and_then(|e| Some((emu(e.attribute(None, "cx"))?, emu(e.attribute(None, "cy"))?)));
        let target = found.as_ref().map(|f| f.0.clone()).unwrap_or_default();
        let mut found_all = self.found.borrow_mut();
        let ordinal = found_all.0.len() + 1;
        found_all.0.push(Picture {
            ordinal,
            offset: None,
            target: target.clone(),
            rel_id,
            source_part: part.to_owned(),
            alt: doc_pr.attribute(None, "descr").unwrap_or("").to_owned(),
            title: doc_pr.attribute(None, "name").map(str::to_owned),
            size_emu: size,
            size_px: size.map(|(cx, cy)| ((cx + EMU_PER_PX / 2) / EMU_PER_PX, (cy + EMU_PER_PX / 2) / EMU_PER_PX)),
            external: found.is_some_and(|f| f.1),
        });
        Some(target)
    }

    fn drawing_id(&self, _part: &str, _path: &[u32]) -> Option<String> {
        None
    }

    fn note_label(&self, _kind: &str, _id: &str) -> Option<String> {
        None
    }

    fn comment(&self, _id: &str) -> Option<&Comment> {
        None
    }

    fn is_anchor(&self, _name: &str) -> bool {
        false
    }

    fn graphic(&self, _part: &str, _frame: &Element, _kind: &str) -> Option<Graphic> {
        None
    }

    fn embedded_object(&self, part: &str, object: &Element) -> Option<(String, String)> {
        if part != self.side.main {
            return None;
        }
        let ole = descendant(object, O, "OLEObject")?;
        let prog_id = ole.attribute(None, "ProgID").unwrap_or("").to_owned();
        let rel_id = ole
            .attribute(Some(R), "id")
            .filter(|r| !r.is_empty())
            .map(str::to_owned);
        let found = rel_id.as_deref().and_then(|r| self.target(r));
        let target = found.as_ref().map(|f| f.0.clone()).unwrap_or_default();
        let mut found_all = self.found.borrow_mut();
        let ordinal = found_all.1.len() + 1;
        found_all.1.push(Embedded {
            ordinal,
            offset: None,
            prog_id: prog_id.clone(),
            target: target.clone(),
            rel_id,
            source_part: part.to_owned(),
            external: found.is_some_and(|f| f.1),
        });
        Some((prog_id, target))
    }
}
