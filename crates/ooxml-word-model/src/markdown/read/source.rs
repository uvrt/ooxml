//! Owns: what a reading asks of the document besides the blocks it reads ([`Source`]):
//! formatting, lists, styles, relationships, the ids of paragraphs, tables, controls,
//! revision records, pictures and drawings by their place, note labels, comments, the
//! bookmarks internal links point at, and the charts and diagrams a drawing holds; and
//! the source of a whole document read into a [`Docx`] ([`DocxSource`]).
//!
//! The rules for runs, fields, hyperlinks, content controls, revisions and text boxes live
//! in the reading ([`super::Reading`]), once, whatever the source.
//!
//! Must not: read a story's blocks.

use super::Shared;
use crate::docx::comments::Comment;
use crate::docx::formatting::{Cell, Formatting};
use crate::docx::graphics::Graphic;
use crate::docx::numbering::{membership, Lists, Membership};
use crate::docx::Docx;
use crate::ids::TableId;
use ooxml_xml::Element;
use std::sync::Arc;

/// What a reading looks up beyond the blocks it reads. Elements are named by their part
/// and their place there (paths, as [`crate::ids::PartIds`] keys them).
///
/// Every method answers from the side parts (styles, numbering, relationships, comments,
/// notes) and the block being read, unless its documentation says it needs the whole
/// document.
pub trait Source: sealed::Sealed {
    /// What formatting resolves against.
    fn formatting(&self) -> &Formatting;

    /// The lists.
    fn lists(&self) -> &Lists;

    /// The list `paragraph` is an item of, as its properties or its style make it.
    fn membership(&self, paragraph: &Element) -> Option<Membership>;

    /// The style `id`.
    fn style(&self, id: &str) -> Option<&Arc<Element>>;

    /// The default style of `kind` (`paragraph`, `character`, `table`).
    fn default_style(&self, kind: &str) -> Option<&Arc<Element>>;

    /// The target of the relationship `rid` of `part`.
    fn relationship_target(&self, part: &str, rid: &str) -> Option<String>;

    /// The story `part` holds (`body`, `header1`, ...; `""` where unknown).
    fn story(&self, part: &str) -> String;

    /// The id of the paragraph at `path` of `part`.
    fn paragraph_id(&self, part: &str, path: &[u32]) -> Option<String>;

    /// The table at `path` of `part`: its id and its own rows' places and ids.
    fn table(&self, part: &str, path: &[u32]) -> Option<TableId>;

    /// Where the paragraph at `path` of `part` stands in its outermost table, as the layout
    /// model reads it: `None` where it is in no table, `Some(None)` where the model has no
    /// facts for it (needs the whole outermost table).
    fn cell(&self, part: &str, path: &[u32]) -> Option<Option<Cell>>;

    /// Whether the element at `path` of `part` is inside a `w:txbxContent`.
    fn in_text_box(&self, part: &str, path: &[u32]) -> bool;

    /// The id of the content control at `path` of `part`.
    /// Made from the element's own id, with a count where the document repeats it (or its
    /// place): repeats are counted over every story in document order.
    fn control_id(&self, part: &str, path: &[u32]) -> Option<String>;

    /// The id of the revision record at `path` of `part`.
    /// Made from the element's own id, with a count where the document repeats it (or its
    /// place): repeats are counted over every story in document order.
    fn revision_id(&self, part: &str, path: &[u32]) -> Option<String>;

    /// The id of the picture whose frame is at `path` of `part`.
    /// Made from the element's own id, with a count where the document repeats it (or its
    /// place): repeats are counted over every story in document order.
    fn picture_id(&self, part: &str, path: &[u32]) -> Option<String>;

    /// The id of the drawing whose frame is at `path` of `part`.
    /// Made from the element's own id, with a count where the document repeats it (or its
    /// place): repeats are counted over every story in document order.
    fn drawing_id(&self, part: &str, path: &[u32]) -> Option<String>;

    /// The label (`fn:1`, `en:2`) of the note a `kind` (`fn` or `en`) reference with
    /// `w:id` `id` points at, where that note exists (needs the notes parts whole).
    fn note_label(&self, kind: &str, id: &str) -> Option<String>;

    /// The comment with `w:id` `id` (needs the comments parts whole).
    fn comment(&self, id: &str) -> Option<&Comment>;

    /// Whether an internal hyperlink of any story points at the bookmark `name` (needs the
    /// whole document: every story's links).
    fn is_anchor(&self, name: &str) -> bool;

    /// The chart or diagram the drawing `frame` of `kind` in `part` holds.
    fn graphic(&self, part: &str, frame: &Element, kind: &str) -> Option<Graphic>;

    /// The embedded object `object` (a `w:object` of `part`) shown as a link: its ProgID and
    /// the part it embeds. `None`: shown as other drawings are (docx-agent's reading shows
    /// no link).
    fn embedded_object(&self, part: &str, object: &Element) -> Option<(String, String)>;

    /// The record of a paragraph just read (its inline items walked, its construct
    /// classified), in reading order: a streamed reading places its pictures' captions and
    /// headings by it. Nothing by default.
    fn paragraph_read(&self, _record: &super::ParagraphRecord) {}
}

/// Only this crate makes sources (sealed): what a reading looks up is its own to change.
pub(crate) mod sealed {
    /// What a [`super::Source`] is besides its methods.
    pub trait Sealed {}
}

impl sealed::Sealed for DocxSource<'_> {}

/// A whole document read into a [`Docx`], with the lookups every reading of its version
/// starts from.
pub struct DocxSource<'a> {
    /// The document.
    pub docx: &'a Docx,
    /// The document-wide lookups (read once per version).
    pub(super) shared: Arc<Shared>,
}

impl<'a> DocxSource<'a> {
    /// The source of `docx`.
    #[must_use]
    pub fn new(docx: &'a Docx) -> DocxSource<'a> {
        DocxSource {
            docx,
            shared: Shared::of(docx),
        }
    }
}

/// An element's key: its part and its place there.
fn key(part: &str, path: &[u32]) -> (String, Box<[u32]>) {
    (part.to_owned(), Box::from(path))
}

impl Source for DocxSource<'_> {
    fn formatting(&self) -> &Formatting {
        &self.shared.formatting
    }

    fn lists(&self) -> &Lists {
        &self.shared.lists
    }

    fn membership(&self, paragraph: &Element) -> Option<Membership> {
        membership(self.docx, &self.shared.lists, paragraph)
    }

    fn style(&self, id: &str) -> Option<&Arc<Element>> {
        self.docx.style(id)
    }

    fn default_style(&self, kind: &str) -> Option<&Arc<Element>> {
        self.docx.default_style(kind)
    }

    fn relationship_target(&self, part: &str, rid: &str) -> Option<String> {
        let rels = self.docx.relationships(part).ok()?;
        rels.get(rid).map(|r| r.target.clone())
    }

    fn story(&self, part: &str) -> String {
        self.docx.part(part).map(|p| p.story.clone()).unwrap_or_default()
    }

    fn paragraph_id(&self, part: &str, path: &[u32]) -> Option<String> {
        self.docx.part(part)?.ids.paragraph_at(path).map(|e| e.id)
    }

    fn table(&self, part: &str, path: &[u32]) -> Option<TableId> {
        self.docx.part(part)?.ids.table_at(path)
    }

    fn cell(&self, part: &str, path: &[u32]) -> Option<Option<Cell>> {
        let story = self.docx.part(part)?;
        // (the table's place only: naming its rows is not needed here)
        let table = (1..path.len()).find_map(|n| story.ids.table_head_at(path.get(..n)?))?;
        Some(
            self.shared
                .table_facts_at(self.docx, part, &table.path)
                .and_then(|facts| facts.cell_at(story, path)),
        )
    }

    fn in_text_box(&self, part: &str, path: &[u32]) -> bool {
        let Some(mut node) = self.docx.part(part).map(|p| Arc::clone(p.root())) else {
            return false;
        };
        for k in path.iter().take(path.len().saturating_sub(1)) {
            let Some(next) = node.children().get(*k as usize).and_then(|n| n.as_element().cloned()) else {
                return false;
            };
            if next.name().is(Some(crate::ids::W), "txbxContent") {
                return true;
            }
            node = next;
        }
        false
    }

    fn control_id(&self, part: &str, path: &[u32]) -> Option<String> {
        self.shared.controls(self.docx).get(&key(part, path)).cloned()
    }

    fn revision_id(&self, part: &str, path: &[u32]) -> Option<String> {
        self.shared.revisions(self.docx).get(&key(part, path)).cloned()
    }

    fn picture_id(&self, part: &str, path: &[u32]) -> Option<String> {
        self.shared.pictures(self.docx).get(&key(part, path)).cloned()
    }

    fn drawing_id(&self, part: &str, path: &[u32]) -> Option<String> {
        self.shared.drawings(self.docx).get(&key(part, path)).cloned()
    }

    fn note_label(&self, kind: &str, id: &str) -> Option<String> {
        self.shared
            .notes(self.docx)
            .get(&(kind.to_owned(), id.to_owned()))
            .cloned()
    }

    fn comment(&self, id: &str) -> Option<&Comment> {
        self.shared.comments(self.docx).get(id)
    }

    fn is_anchor(&self, name: &str) -> bool {
        self.shared.anchors(self.docx).contains(name)
    }

    fn graphic(&self, part: &str, frame: &Element, kind: &str) -> Option<Graphic> {
        Graphic::of(self.docx, part, frame, kind)
    }

    fn embedded_object(&self, _part: &str, _object: &Element) -> Option<(String, String)> {
        None
    }
}
