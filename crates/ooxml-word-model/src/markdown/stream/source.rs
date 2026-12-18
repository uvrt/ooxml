//! Owns: what a streamed reading looks up ([`StreamSource`]): the side parts read whole
//! ([`Side`]: styles, numbering, settings, theme, the main part's relationships), the other
//! stories read whole ([`Stories`]: headers, footers, notes), the block being read and the
//! part it is in (with that part's relationships); a table's rows and its cells' table-style
//! regions, from the table being read; the notes' numbers, given as they are first
//! referenced; the pictures and embedded objects met, as records.
//!
//! Must not: read the main part's blocks (the body streamer does).

use super::stories::Stories;
use super::{Embedded, Picture, WordStreamError};
use crate::docx::comments::Comment;
use crate::docx::formatting::{Cell, Formatting};
use crate::docx::graphics::Graphic;
use crate::docx::numbering::{membership_in, ListMembers, Lists, Membership};
use crate::docx::tables::{cell_conditions, own_rows, row_cells};
use crate::docx::StyleIndex;
use crate::ids::{TableId, W, WP};
use crate::markdown::read::{Placed, Source};
use ooxml_opc::{Relationships, StreamedPackage};
use ooxml_xml::{Element, Tree};
use ooxml_zip::ReadAt;
use std::cell::RefCell;
use std::collections::HashMap;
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
    pub(crate) rels: Relationships,
}

impl std::fmt::Debug for Side {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Side").field("main", &self.main).finish_non_exhaustive()
    }
}

impl Side {
    /// What formatting resolves against, with its memos.
    #[cfg(test)]
    pub(crate) fn formatting(&self) -> &Formatting {
        &self.formatting
    }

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

/// What a streamed reading looks up: the side parts, the other stories, and the block being
/// read (the paragraphs one in the view, a table or part of one, a story part's root), which
/// its places are resolved in.
///
/// Whole-document lookups have stand-ins (`markdown::stream`'s documentation lists them).
#[derive(Debug)]
pub(crate) struct StreamSource {
    side: Arc<Side>,
    stories: Arc<Stories>,
    /// The part of the block being read.
    part: String,
    /// The block being read.
    current: Vec<Placed>,
    /// The table being read in row windows: its rows' table-style regions are counted from
    /// the whole table's, not the window's.
    window: Option<Window>,
    /// The table-style facts of the tables of the block being read, by place.
    tables: RefCell<HashMap<Box<[u32]>, Arc<TableFacts>>>,
    /// The notes' numbers, by `(fn|en, w:id)`, given in the order of their first reference.
    numbers: RefCell<Numbers>,
    /// The pictures and embedded objects met so far, in reading order.
    found: RefCell<(Vec<Picture>, Vec<Embedded>)>,
}

/// The notes' numbers: by `(fn|en, w:id)`, and the notes in their order.
#[derive(Debug, Default)]
struct Numbers {
    by_note: HashMap<(String, String), usize>,
    order: Vec<(String, String)>,
}

/// The innermost table on the way to an element: the table, the length of its place, and
/// whether a text box's content is between it and the element.
type TableOnWay = (Arc<Element>, usize, bool);

/// Where a window of a table's rows stands in the whole table, for its cells' regions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Window {
    /// The rows of the view before the window.
    pub(crate) before: usize,
    /// The table's rows in the view, where the window is its last (else not yet known).
    pub(crate) rows: Option<usize>,
    /// The table's header rows (counted in its first window).
    pub(crate) headers: usize,
}

/// What a table's cells' paragraphs read of its table style: its style, the regions of its
/// cells in the view by their places, and its look.
#[derive(Debug)]
struct TableFacts {
    style: crate::value::Text,
    /// Per row of the view: each kept cell's place in its row.
    places: Vec<Vec<usize>>,
    /// The row of the view of each source row the view keeps.
    kept: HashMap<usize, usize>,
    conditions: Vec<Vec<Arc<[crate::value::Text]>>>,
    look: crate::model::Look,
    /// Its own rows by their places below it.
    rows: HashMap<Vec<u32>, usize>,
}

impl crate::markdown::read::sealed::Sealed for StreamSource {}

impl StreamSource {
    /// A source over `side` and `stories`.
    pub(crate) fn new(side: Arc<Side>, stories: Arc<Stories>) -> StreamSource {
        StreamSource {
            part: side.main.clone(),
            side,
            stories,
            current: Vec::new(),
            window: None,
            tables: RefCell::new(HashMap::new()),
            numbers: RefCell::new(Numbers::default()),
            found: RefCell::new((Vec::new(), Vec::new())),
        }
    }

    /// The block now read, in the main part.
    pub(crate) fn set_current(&mut self, current: Vec<Placed>) {
        let main = self.side.main.clone();
        self.set_block(&main, current, None);
    }

    /// The block now read, in `part`; `window`: a window of a table's rows.
    pub(crate) fn set_block(&mut self, part: &str, current: Vec<Placed>, window: Option<Window>) {
        part.clone_into(&mut self.part);
        self.current = current;
        self.window = window;
        self.tables.get_mut().clear();
    }

    /// The side parts.
    pub(crate) fn side(&self) -> &Side {
        &self.side
    }

    /// The other stories.
    pub(crate) fn stories(&self) -> &Arc<Stories> {
        &self.stories
    }

    /// The notes numbered so far, in order.
    pub(crate) fn numbered(&self) -> Vec<(String, String)> {
        self.numbers.borrow().order.clone()
    }

    /// The number of the note `(prefix, id)`, given now where it has none.
    pub(crate) fn number(&self, prefix: &str, id: &str) -> usize {
        let mut numbers = self.numbers.borrow_mut();
        let key = (prefix.to_owned(), id.to_owned());
        if let Some(n) = numbers.by_note.get(&key) {
            return *n;
        }
        let n = numbers.order.len() + 1;
        numbers.by_note.insert(key.clone(), n);
        numbers.order.push(key);
        n
    }

    /// The pictures and embedded objects met so far.
    pub(crate) fn found(&self) -> std::cell::Ref<'_, (Vec<Picture>, Vec<Embedded>)> {
        self.found.borrow()
    }

    /// The pictures' and embedded objects' records, to set their places in the Markdown.
    pub(crate) fn found_mut(&mut self) -> &mut (Vec<Picture>, Vec<Embedded>) {
        self.found.get_mut()
    }

    /// The element at `path` of the part being read, within the block being read; with
    /// whether an element on the way to it (it left out) is a text box's content.
    fn resolve(&self, part: &str, path: &[u32]) -> Option<(Arc<Element>, bool)> {
        self.walk(part, path).map(|(node, boxed, _)| (node, boxed))
    }

    /// [`StreamSource::resolve`], with the innermost table on the way (it left out) and the
    /// length of its place, and whether a text box's content is below that table.
    fn walk(&self, part: &str, path: &[u32]) -> Option<(Arc<Element>, bool, Option<TableOnWay>)> {
        if part != self.part {
            return None;
        }
        let top = self.current.iter().find(|p| path.starts_with(&p.path))?;
        let mut node = Arc::clone(&top.element);
        let mut boxed = false;
        let mut table: Option<TableOnWay> = None;
        let rest = path.get(top.path.len()..).unwrap_or_default();
        for (n, k) in rest.iter().enumerate() {
            if node.name().is(Some(W), "tbl") {
                table = Some((Arc::clone(&node), top.path.len() + n, false));
            }
            if node.name().is(Some(W), "txbxContent") {
                boxed = true;
                if let Some(t) = table.as_mut() {
                    t.2 = true;
                }
            }
            let next = node.children().get(*k as usize)?.as_element()?.clone();
            node = next;
        }
        Some((node, boxed, table))
    }

    /// The relationships of the part being read.
    fn rels(&self) -> &Relationships {
        if self.part == self.side.main {
            return &self.side.rels;
        }
        self.stories.rels(&self.part).unwrap_or(&self.side.rels)
    }

    /// The target of `rid` of the part being read: the part, or an external URI; whether
    /// external.
    fn target(&self, rid: &str) -> Option<(String, bool)> {
        let rel = self.rels().get(rid)?;
        if rel.external {
            return Some((rel.target.clone(), true));
        }
        Some((rel.target_part.clone().unwrap_or_else(|| rel.target.clone()), false))
    }

    /// The table-style facts of `table` (at a place `depth` long), read once per block.
    fn facts(&self, table: &Arc<Element>, place: &[u32]) -> Option<Arc<TableFacts>> {
        if let Some(found) = self.tables.borrow().get(place) {
            return Some(Arc::clone(found));
        }
        let colours = &self.side.formatting.context().colours;
        let shape = crate::projection::reader::table_shape(crate::view::View::Final, colours, table)?;
        let facts = Arc::new(TableFacts {
            style: crate::value::text(&crate::markdown::read::table_style(table)),
            places: shape
                .cell_places
                .iter()
                .map(|row| row.iter().map(|c| c.1 as usize).collect())
                .collect(),
            kept: shape
                .cell_places
                .iter()
                .enumerate()
                .filter_map(|(k, row)| Some((row.first()?.0 as usize, k)))
                .collect(),
            conditions: shape.conditions.iter().map(|row| row.to_vec()).collect(),
            look: shape.look,
            rows: own_rows(table)
                .into_iter()
                .enumerate()
                .map(|(r, (_, place))| (place, r))
                .collect(),
        });
        self.tables.borrow_mut().insert(place.into(), Arc::clone(&facts));
        Some(facts)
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
        if part != self.part {
            return None;
        }
        self.rels().get(rid).map(|r| r.target.clone())
    }

    fn story(&self, part: &str) -> String {
        if part == self.side.main {
            "body".to_owned()
        } else {
            part.to_owned()
        }
    }

    fn paragraph_id(&self, _part: &str, _path: &[u32]) -> Option<String> {
        None
    }

    /// The table at `path` in the block being read: its own rows (ids are not looked up).
    fn table(&self, part: &str, path: &[u32]) -> Option<TableId> {
        let (element, _) = self.resolve(part, path)?;
        if !element.name().is(Some(W), "tbl") {
            return None;
        }
        let rows = own_rows(&element)
            .into_iter()
            .map(|(_, place)| ([path, &place[..]].concat().into_boxed_slice(), String::new()))
            .collect();
        Some(TableId {
            element,
            path: path.into(),
            id: String::new(),
            rows,
        })
    }

    /// Where the paragraph at `path` stands in its innermost table, as the layout model reads
    /// it: the table's style and the cell's regions (a window's rows counted in the whole
    /// table).
    fn cell(&self, part: &str, path: &[u32]) -> Option<Option<Cell>> {
        let (_, _, table) = self.walk(part, path)?;
        let (table, depth, boxed) = table?;
        if boxed {
            return Some(None);
        }
        let place = path.get(..depth)?;
        let Some(facts) = self.facts(&table, place) else {
            return Some(None);
        };
        let below = path.get(depth..).unwrap_or_default();
        let found = (1..=below.len()).find_map(|l| {
            let row = below.get(..l)?;
            let r = *facts.rows.get(row)?;
            let rest = below.get(l..)?;
            let element = crate::docx::at_path(&table, row)?;
            let j = row_cells(element).iter().position(|(_, at)| rest.starts_with(at))?;
            let k = *facts.kept.get(&r)?;
            let n = facts.places.get(k)?.iter().position(|c| *c == j)?;
            Some((k, n))
        });
        let Some((k, n)) = found else {
            return Some(None);
        };
        let window = self
            .window
            .filter(|_| self.current.first().is_some_and(|c| *c.path == *place));
        let conditions = match window {
            Some(w) => {
                let columns = facts.places.get(k).map_or(0, Vec::len);
                let rows = w.rows.unwrap_or(usize::MAX);
                Arc::from(cell_conditions(facts.look, w.before + k, n, rows, columns, w.headers))
            }
            None => Arc::clone(facts.conditions.get(k)?.get(n)?),
        };
        Some(Some(Cell {
            style: facts.style.clone(),
            conditions,
        }))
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

    /// The note's number (`1`, `2`, ...), given at its first reference.
    fn note_label(&self, kind: &str, id: &str) -> Option<String> {
        if !self.stories.has_note(kind, id) {
            return None;
        }
        Some(self.number(kind, id).to_string())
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
        if part != self.part {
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
