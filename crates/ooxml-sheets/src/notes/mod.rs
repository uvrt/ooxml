//! Owns: a worksheet's notes written and removed (round 61, #9; xlsx-agent 0.1.27's
//! `edit/notes.py`): what Excel now calls a *note*, a *comment* in its object model and in
//! ECMA-376 (Part 1, §18.7) -- a cell's text in the sheet's comments part, shown by a hidden
//! VML shape in the sheet's legacy drawing (§18.3.1.48) -- as opposed to a threaded comment.
//!
//! **What Excel writes, measured** (Excel for Mac 16.106; `excel/observations/notes-excel.json`):
//!
//! * *Parts.* A sheet's first note makes a comments part (`xl/commentsN.xml`, an `Override`)
//!   and a VML drawing (`xl/drawings/vmlDrawingN.vml`, the `vml` extension's `Default`),
//!   both related from the sheet, and a `legacyDrawing` naming the drawing. Removing the
//!   sheet's last note takes all of it away again.
//! * *The comments part* lists its `authors` and its `comment`s in reading order, each with
//!   `ref`, `authorId` and `shapeId="0"`, its text one run in the note's font (bold Tahoma
//!   10, black). Excel's optional `xr:uid` is not written.
//! * *The VML drawing* claims a block of 1,024 shape ids (`o:idmap`: the sheet's place
//!   among the sheets where no other drawing claims it), holds the note shape type
//!   (`_x0000_t202`) and one hidden 104 x 69 pt shape per note, a new one numbered the
//!   highest plus one, naming its cell (`x:Row`, `x:Column`, from 0) and anchored
//!   ([`grid`]: 15 pt right of the cell, 10 pt above it).
//! * *Text* is an ST_Xstring (`_xHHHH_` for what XML cannot carry), as a cell's.
//! * *A comment without a shape* (another program's) Excel dropped on saving: every such
//!   comment of a sheet written is given one (`shaped`).
//!
//! Replacing a note keeps its shape; an author not given keeps the note's (a new note's is
//! empty). A note already so is `unchanged`; removing one that is not there is `absent`. A
//! cell holding a threaded comment is refused, and so is a sheet protected with its objects
//! (Excel's default `objects="1"`; measured by 0.1: Excel added notes under `objects="0"`
//! whatever the cell's lock).
//!
//! Must not: write a cell's value, or decide who may write a cell (the tools' guards do).

mod grid;

use crate::book::{encode_xstring, needs_xstring, on, SheetEntry};
use crate::cells::area_of;
use crate::items::is_main;
use crate::manage::WORKSHEET_ORDER;
use crate::widths::{default_face, digit_width};
use crate::{column_letters, Cell, SheetsError, Workbook, SML_NS};
use grid::{Grid, NOTE_HEIGHT, NOTE_WIDTH};
use ooxml_fonts::OfficeTables;
use ooxml_opc::release::release;
use ooxml_opc::write::{unused_name, with_declared, with_override, with_relationship};
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::{Element, Node, Tree};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const REL_COMMENTS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
const REL_VML: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing";
const REL_THREADED: &str = "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment";
const CT_COMMENTS: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
const CT_VML: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const V: &str = "urn:schemas-microsoft-com:vml";
const O: &str = "urn:schemas-microsoft-com:office:office";
const X: &str = "urn:schemas-microsoft-com:office:excel";
/// The note shape type Excel writes.
const SHAPE_TYPE: &str = "_x0000_t202";
/// Shape ids a drawing's id block holds.
const BLOCK: u64 = 1024;
const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n";
/// The longest note text written (a cell's limit, as Excel's object model takes).
pub const MAX_NOTE_TEXT: usize = 32_767;
/// The longest author name written.
pub const MAX_AUTHOR: usize = 255;

/// One cell's note as a call gives it: `text` (`None` removes it) and its `author` (`None`
/// keeps a note's own).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteWrite {
    /// The cell.
    pub cell: Cell,
    /// Its text; `None`: the note removed.
    pub text: Option<String>,
    /// Its author; `None`: kept (a new note's is empty).
    pub author: Option<String>,
}

/// What became of one cell's note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteOutcome {
    /// A new note.
    Added,
    /// Its text or author changed.
    Replaced,
    /// Already so.
    Unchanged,
    /// Taken away.
    Removed,
    /// Removing it: the cell had none.
    Absent,
}

/// What [`with_notes`] did on one sheet.
#[derive(Debug, Clone)]
pub struct NotesWritten {
    /// The package after; `None`: nothing changed.
    pub package: Option<Package>,
    /// Each write's outcome, in the order given.
    pub outcomes: Vec<(Cell, NoteOutcome)>,
    /// Comments without a shape given one.
    pub shaped: Vec<Cell>,
    /// The parts the outcome rests on.
    pub read: Vec<String>,
}

/// Why a sheet's notes are not written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotesError {
    /// These cells hold a threaded comment, which a note written there would break.
    Threaded(Vec<Cell>),
    /// The sheet is protected with its objects (`sheetProtection objects` on).
    Protected,
    /// The sheet's VML drawing cannot be read as XML.
    Drawing(String),
    /// A part that cannot be read.
    Sheets(SheetsError),
}

impl From<SheetsError> for NotesError {
    fn from(error: SheetsError) -> NotesError {
        NotesError::Sheets(error)
    }
}

impl From<ooxml_opc::OpcError> for NotesError {
    fn from(error: ooxml_opc::OpcError) -> NotesError {
        NotesError::Sheets(error.into())
    }
}

/// Each note without a shape given one where the sheet has a drawing: the cells shaped that
/// the call did not write (another program's notes Excel would drop).
fn shape_missing(
    book: &Workbook,
    out: &Package,
    part: &str,
    notes: &mut Notes,
    (writes, outcomes): (&[NoteWrite], &[(Cell, NoteOutcome)]),
    office: &OfficeTables,
) -> Result<Vec<Cell>, NotesError> {
    let mut shaped = Vec::new();
    if notes.vml.is_none() {
        return Ok(shaped);
    }
    let shapes = notes.shapes();
    let mut missing: Vec<Cell> = notes.cells().into_iter().filter(|c| !shapes.contains_key(c)).collect();
    missing.sort_by_key(|c| (c.row, c.column));
    if missing.is_empty() {
        return Ok(shaped);
    }
    let digit = digit_width(office, &default_face(styles_root(book)?.as_deref()));
    let tree = out.tree(part)?.ok_or_else(|| SheetsError::NoSheet(part.to_owned()))?;
    let grid = Grid::of(tree.root(), digit);
    let blocks_elsewhere = claimed_blocks(out, notes.vml_part.as_deref())?;
    for cell in missing {
        notes.add_shape(cell, &grid, &blocks_elsewhere)?;
        let given = writes
            .iter()
            .zip(outcomes)
            .any(|(w, (_, o))| w.cell == cell && matches!(o, NoteOutcome::Added | NoteOutcome::Replaced));
        if !given {
            shaped.push(cell);
        }
    }
    Ok(shaped)
}

/// `writes` done to the notes of `sheet` (a worksheet of `book`) in `package` (the book's
/// or one made from it), as one change.
///
/// # Errors
/// [`NotesError`]: nothing changed.
pub fn with_notes(
    book: &Workbook,
    package: &Package,
    sheet: &SheetEntry,
    writes: &[NoteWrite],
    office: &OfficeTables,
) -> Result<NotesWritten, NotesError> {
    let part = sheet
        .part
        .clone()
        .ok_or_else(|| SheetsError::NoSheet(sheet.name.clone()))?;
    let mut notes = Notes::read(package, &part)?;
    let threaded: Vec<Cell> = writes
        .iter()
        .map(|w| w.cell)
        .filter(|c| notes.threaded.contains(c))
        .collect();
    if !threaded.is_empty() {
        return Err(NotesError::Threaded(threaded));
    }
    let mut outcomes = Vec::with_capacity(writes.len());
    for write in writes {
        let held = notes.entry(write.cell);
        let outcome = match (&write.text, held) {
            (None, None) => NoteOutcome::Absent,
            (None, Some(_)) => NoteOutcome::Removed,
            (Some(_), None) => NoteOutcome::Added,
            (Some(text), Some(node)) if notes.same(&node, text, write.author.as_deref()) => NoteOutcome::Unchanged,
            (Some(_), Some(_)) => NoteOutcome::Replaced,
        };
        outcomes.push((write.cell, outcome));
    }
    let mut read = notes.read_parts();
    let changing = outcomes
        .iter()
        .any(|(_, o)| matches!(o, NoteOutcome::Added | NoteOutcome::Replaced | NoteOutcome::Removed));
    if !changing {
        return Ok(NotesWritten {
            package: None,
            outcomes,
            shaped: Vec::new(),
            read,
        });
    }
    if protected_objects(package, &part)? {
        return Err(NotesError::Protected);
    }
    if let Some(problem) = &notes.drawing_problem {
        return Err(NotesError::Drawing(problem.clone()));
    }
    let position = book
        .sheets()
        .iter()
        .position(|s| s.part.as_deref() == Some(part.as_str()))
        .map_or(1, |p| p + 1);
    let mut out = package.clone();
    let adds = outcomes
        .iter()
        .any(|(_, o)| matches!(o, NoteOutcome::Added | NoteOutcome::Replaced));
    if adds {
        out = notes.ensure_parts(&out, position)?;
    }
    for (write, (_, outcome)) in writes.iter().zip(&outcomes) {
        match outcome {
            NoteOutcome::Removed => notes.remove(write.cell),
            NoteOutcome::Added | NoteOutcome::Replaced => {
                let text = write.text.as_deref().unwrap_or_default();
                notes.put(write.cell, text, write.author.as_deref());
            }
            NoteOutcome::Unchanged | NoteOutcome::Absent => {}
        }
    }
    let shaped = shape_missing(book, &out, &part, &mut notes, (writes, &outcomes), office)?;
    read.extend(notes.read_parts());
    out = notes.write(out, &part)?;
    read.sort();
    read.dedup();
    Ok(NotesWritten {
        package: Some(out),
        outcomes,
        shaped,
        read,
    })
}

/// The workbook's stylesheet root, where it has one.
fn styles_root(book: &Workbook) -> Result<Option<Arc<Element>>, SheetsError> {
    let Some(part) = book.related("styles")? else {
        return Ok(None);
    };
    Ok(book.package().tree(&part)?.map(|t| Arc::clone(t.root())))
}

/// Whether the sheet `part` is protected with its objects, notes among them (a left-out
/// `objects` protects them, ECMA-376 Part 1, 18.3.1.85).
fn protected_objects(package: &Package, part: &str) -> Result<bool, SheetsError> {
    let Some(tree) = package.tree(part)? else {
        return Ok(false);
    };
    let Some(node) = tree.root().child_elements().find(|e| is_main(e, "sheetProtection")) else {
        return Ok(false);
    };
    if !on(node.attribute(None, "sheet")) {
        return Ok(false);
    }
    Ok(!matches!(
        node.attribute(None, "objects")
            .map(|v| v.trim().to_lowercase())
            .as_deref(),
        Some("0" | "false")
    ))
}

/// A sheet's comments part and VML drawing, read once, changed, then written back.
struct Notes {
    sheet_part: String,
    comments_part: Option<String>,
    comments: Option<Owned>,
    comments_tree: Option<Tree>,
    vml_part: Option<String>,
    vml: Option<Owned>,
    vml_tree: Option<Tree>,
    drawing_problem: Option<String>,
    threaded: BTreeSet<Cell>,
    /// The parts read.
    read: Vec<String>,
    /// Whether the comments part was made by this change; whether it changed.
    changed_comments: bool,
    changed_vml: bool,
    /// The VML drawing made by this change (the sheet's `legacyDrawing` added on writing).
    new_vml: bool,
}

impl Notes {
    fn read(package: &Package, part: &str) -> Result<Notes, SheetsError> {
        let rels = package.relationships(part)?;
        let held = |kind: &str| {
            rels.iter()
                .filter(|r| !r.external && r.rel_type == kind)
                .filter_map(|r| r.target_part.clone())
                .find(|p| package.has_part(p))
        };
        let comments_part = held(REL_COMMENTS);
        let mut threaded = BTreeSet::new();
        if let Some(found) = held(REL_THREADED) {
            if let Some(tree) = package.tree(&found)? {
                for node in tree.root().child_elements() {
                    if let Some(area) = node.attribute(None, "ref").and_then(area_of) {
                        threaded.insert(area.first);
                    }
                }
            }
        }
        let sheet = package
            .tree(part)?
            .ok_or_else(|| SheetsError::NoSheet(part.to_owned()))?;
        let vml_part = sheet
            .root()
            .child_elements()
            .find(|e| is_main(e, "legacyDrawing"))
            .and_then(|e| e.attribute(Some(NS_R), "id"))
            .and_then(|id| rels.get(id))
            .filter(|r| !r.external)
            .and_then(|r| r.target_part.clone())
            .filter(|p| package.has_part(p));
        let (mut vml, mut vml_tree, mut drawing_problem) = (None, None, None);
        if let Some(found) = &vml_part {
            match package.tree(found) {
                Ok(Some(tree)) => {
                    vml = Some(Owned::open(tree.root()));
                    vml_tree = Some(tree);
                }
                Ok(None) => {}
                Err(_) => drawing_problem = Some("the sheet's VML drawing cannot be read as XML".to_owned()),
            }
        }
        let comments_tree = match &comments_part {
            Some(found) => package.tree(found)?,
            None => None,
        };
        let mut read = vec![part.to_owned()];
        read.extend(comments_part.iter().cloned());
        read.extend(vml_part.iter().cloned());
        Ok(Notes {
            sheet_part: part.to_owned(),
            comments: comments_tree.as_ref().map(|t| Owned::open(t.root())),
            comments_tree,
            comments_part,
            vml_part,
            vml,
            vml_tree,
            drawing_problem,
            threaded,
            read,
            changed_comments: false,
            changed_vml: false,
            new_vml: false,
        })
    }

    fn read_parts(&self) -> Vec<String> {
        self.read.clone()
    }

    /// The place of the `commentList` in the comments root.
    fn list_place(&self) -> Option<usize> {
        let root = self.comments.as_ref()?;
        (0..root.len()).find(|i| root.name_at(*i).is_some_and(|n| n.is(Some(SML_NS), "commentList")))
    }

    /// The comment elements of the list, with their places and cells (the first of each cell).
    fn entries(&self) -> Vec<(usize, Cell, Arc<Element>)> {
        let mut out: Vec<(usize, Cell, Arc<Element>)> = Vec::new();
        let (Some(root), Some(place)) = (self.comments.as_ref(), self.list_place()) else {
            return out;
        };
        let Some(list) = root.read(place) else { return out };
        for (at, node) in list.children().iter().enumerate() {
            let Some(element) = node.as_element().filter(|e| is_main(e, "comment")) else {
                continue;
            };
            let Some(area) = element.attribute(None, "ref").and_then(area_of) else {
                continue;
            };
            if !out.iter().any(|(_, c, _)| *c == area.first) {
                out.push((at, area.first, Arc::clone(element)));
            }
        }
        out
    }

    fn entry(&self, cell: Cell) -> Option<Arc<Element>> {
        self.entries()
            .into_iter()
            .find(|(_, c, _)| *c == cell)
            .map(|(_, _, e)| e)
    }

    fn cells(&self) -> Vec<Cell> {
        self.entries().into_iter().map(|(_, c, _)| c).collect()
    }

    fn authors(&self) -> Vec<String> {
        let Some(root) = self.comments.as_ref() else {
            return Vec::new();
        };
        root.read_child("authors").map_or_else(Vec::new, |holder| {
            holder
                .child_elements()
                .filter(|n| is_main(n, "author"))
                .map(|n| n.text_content())
                .collect()
        })
    }

    /// Whether `node` holds `text` (and `author`, when given).
    fn same(&self, node: &Element, text: &str, author: Option<&str>) -> bool {
        let held = node
            .child_elements()
            .find(|t| is_main(t, "text"))
            .map(|t| crate::book::comments_item_text(t));
        if held.as_deref() != Some(text) {
            return false;
        }
        let Some(author) = author else { return true };
        let authors = self.authors();
        node.attribute(None, "authorId")
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| authors.get(i))
            .is_some_and(|a| a == author)
    }

    /// The comments part and the VML drawing the sheet lacks, made.
    fn ensure_parts(&mut self, package: &Package, position: usize) -> Result<Package, NotesError> {
        let mut out = package.clone();
        if self.comments.is_none() {
            let part = unused_name(&out, "xl/comments{n}.xml");
            let xml = format!(r#"{DECLARATION}<comments xmlns="{SML_NS}"><authors/><commentList/></comments>"#);
            out = out.with_bytes(&part, Arc::from(xml.into_bytes()));
            out = with_override(&out, &part, CT_COMMENTS)?;
            out = with_relationship(&out, &self.sheet_part, REL_COMMENTS, &part)?.0;
            let tree = out.tree(&part)?.ok_or_else(|| SheetsError::NoSheet(part.clone()))?;
            self.comments = Some(Owned::open(tree.root()));
            self.comments_tree = Some(tree);
            self.comments_part = Some(part);
            self.changed_comments = true;
        }
        if self.vml.is_none() {
            let block = free_block(&claimed_blocks(&out, None)?, u64::try_from(position).unwrap_or(1));
            let part = unused_name(&out, "xl/drawings/vmlDrawing{n}.vml");
            let xml = format!(
                r#"<xml xmlns:v="{V}" xmlns:o="{O}" xmlns:x="{X}"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="{block}"/></o:shapelayout>{}</xml>"#,
                shape_type_xml()
            );
            out = out.with_bytes(&part, Arc::from(xml.into_bytes()));
            out = with_declared(&out, &part, CT_VML)?;
            let tree = out.tree(&part)?.ok_or_else(|| SheetsError::NoSheet(part.clone()))?;
            self.vml = Some(Owned::open(tree.root()));
            self.vml_tree = Some(tree);
            self.vml_part = Some(part);
            self.new_vml = true;
            self.changed_vml = true;
        } else if let Some(vml) = self.vml.as_mut() {
            let has_type = vml
                .elements()
                .iter()
                .filter_map(|(at, _)| vml.read(*at))
                .any(|e| e.name().is(Some(V), "shapetype") && e.attribute(None, "id") == Some(SHAPE_TYPE));
            if !has_type {
                let node = vml_element(&shape_type_xml())?;
                let at = (0..vml.len())
                    .find(|i| vml.name_at(*i).is_some_and(|n| n.is(Some(O), "shapelayout")))
                    .map_or(0, |i| i + 1);
                vml.insert(at, Owned::open(&node));
                self.changed_vml = true;
            }
        }
        Ok(out)
    }

    /// The author's index among the authors, added when new.
    fn author_id(&mut self, author: &str) -> usize {
        let names = self.authors();
        if let Some(at) = names.iter().position(|n| n == author) {
            return at;
        }
        let Some(root) = self.comments.as_mut() else { return 0 };
        let like = root.name().clone();
        let holder = root.child_or_insert("authors", None, || Owned::like(&like, "authors"));
        let mut made = Owned::like(&like, "author");
        if !author.is_empty() {
            made.set_text(author);
        }
        holder.push(made);
        names.len()
    }

    /// The note of `cell` written: a new comment in reading order, or the text (and author,
    /// given) of the one there.
    fn put(&mut self, cell: Cell, text: &str, author: Option<&str>) {
        let found = self.entries().into_iter().find(|(_, c, _)| *c == cell);
        let author_id = match (&found, author) {
            (None, given) => Some(self.author_id(given.unwrap_or_default())),
            (Some(_), Some(given)) => Some(self.author_id(given)),
            (Some(_), None) => None,
        };
        let entries = self.entries();
        let Some(place) = self.list_place() else { return };
        let Some(root) = self.comments.as_mut() else { return };
        let like = root.name().clone();
        let Some(list) = root.at(place) else { return };
        let body = text_body(&like, text);
        match found {
            Some((at, _, _)) => {
                let Some(node) = list.at(at) else { return };
                if let Some(id) = author_id {
                    node.set_attr("authorId", &id.to_string());
                }
                match (0..node.len()).find(|i| node.name_at(*i).is_some_and(|n| n.is(Some(SML_NS), "text"))) {
                    Some(old) => {
                        node.remove(old);
                        node.insert(old, body);
                    }
                    None => node.push(body),
                }
            }
            None => {
                let reference = format!("{}{}", column_letters(cell.column).unwrap_or_default(), cell.row);
                let node = Owned::like(&like, "comment")
                    .with_attr("ref", &reference)
                    .with_attr("authorId", &author_id.unwrap_or(0).to_string())
                    .with_attr("shapeId", "0")
                    .with(body);
                let after = entries
                    .iter()
                    .find(|(_, c, _)| (c.row, c.column) > (cell.row, cell.column))
                    .map(|(at, _, _)| *at);
                match after {
                    Some(at) => list.insert(at, node),
                    None => list.push(node),
                }
            }
        }
        self.changed_comments = true;
    }

    /// The note of `cell` taken away, with its shape.
    fn remove(&mut self, cell: Cell) {
        if let Some((at, _, _)) = self.entries().into_iter().find(|(_, c, _)| *c == cell) {
            if let (Some(place), Some(root)) = (self.list_place(), self.comments.as_mut()) {
                if let Some(list) = root.at(place) {
                    list.remove_with_tail(at);
                    self.changed_comments = true;
                }
            }
        }
        if let Some(at) = self.shapes().get(&cell).copied() {
            if let Some(vml) = self.vml.as_mut() {
                vml.remove_with_tail(at);
                self.changed_vml = true;
            }
        }
    }

    /// The drawing's note shapes (its root's children) by the cell they name.
    fn shapes(&self) -> HashMap<Cell, usize> {
        let mut out = HashMap::new();
        let Some(vml) = self.vml.as_ref() else { return out };
        for at in 0..vml.len() {
            if let Some(cell) = vml.read(at).and_then(|e| note_cell(&e)) {
                out.entry(cell).or_insert(at);
            }
        }
        out
    }

    /// A shape for the note of `cell`, numbered and placed as Excel does.
    fn add_shape(&mut self, cell: Cell, grid: &Grid, elsewhere: &BTreeSet<u64>) -> Result<(), NotesError> {
        let Some(vml) = self.vml.as_mut() else { return Ok(()) };
        let (mut numbers, mut z) = (Vec::new(), 0u64);
        let mut blocks: Vec<u64> = Vec::new();
        for at in 0..vml.len() {
            let Some(element) = vml.read(at) else { continue };
            if element.name().is(Some(V), "shape") {
                if let Some(n) = element
                    .attribute(None, "id")
                    .and_then(|id| id.strip_prefix("_x0000_s"))
                    .and_then(|n| n.parse::<u64>().ok())
                {
                    numbers.push(n);
                }
                z = z.max(z_index(element.attribute(None, "style").unwrap_or_default()));
            } else if element.name().is(Some(O), "shapelayout") {
                blocks = element
                    .child_elements()
                    .find(|e| e.name().is(Some(O), "idmap"))
                    .and_then(|m| m.attribute(None, "data"))
                    .map(numbers_in)
                    .unwrap_or_default();
            }
        }
        if blocks.is_empty() {
            blocks.push(free_block(elsewhere, 1));
        }
        let mut number = numbers
            .iter()
            .copied()
            .chain([blocks.first().copied().unwrap_or(1) * BLOCK])
            .max()
            .unwrap_or(0)
            + 1;
        let top_block = |blocks: &[u64]| blocks.iter().copied().max().unwrap_or(0);
        while number > top_block(&blocks) * BLOCK + BLOCK - 1 {
            let mut taken = elsewhere.clone();
            taken.extend(blocks.iter().copied());
            let next = free_block(&taken, top_block(&blocks) + 1);
            blocks.push(next);
            number = number.max(next * BLOCK + 1);
        }
        set_blocks(vml, &blocks);
        let (left, top) = grid.place(cell.row, cell.column);
        let anchor = grid.anchor(left, top);
        let shape = vml_element(&shape_xml(number, z + 1, (left, top), &anchor, cell))?;
        vml.push(Owned::open(&shape));
        self.changed_vml = true;
        Ok(())
    }

    /// The parts written back into `package`; authors no note names dropped; the parts, their
    /// relationships and the `legacyDrawing` removed when no note is left (a drawing holding
    /// other shapes stays).
    fn write(mut self, package: Package, part: &str) -> Result<Package, NotesError> {
        self.tidy_authors();
        let mut out = package;
        let empty = self.entries().is_empty();
        if self.new_vml && !empty {
            out = self.with_legacy_drawing(&out, part)?;
        }
        if let (true, Some(found), Some(root), Some(tree)) = (
            self.changed_comments,
            &self.comments_part,
            self.comments.take(),
            &self.comments_tree,
        ) {
            out = out.with_tree(found, tree.with_root(Arc::new(root.close())))?;
        }
        let only_notes = self.vml.as_ref().is_none_or(|vml| {
            (0..vml.len())
                .filter_map(|at| vml.read(at))
                .all(|e| !e.name().is(Some(V), "shape") || note_cell(&e).is_some())
        });
        if let (true, Some(found), Some(root), Some(tree)) =
            (self.changed_vml, &self.vml_part, self.vml.take(), &self.vml_tree)
        {
            out = out.with_tree(found, tree.with_root(Arc::new(root.close())))?;
        }
        if !empty {
            return Ok(out);
        }
        let rels = out.relationships(part)?;
        let mut ids: Vec<String> = rels
            .iter()
            .filter(|r| r.rel_type == REL_COMMENTS && r.target_part == self.comments_part)
            .map(|r| r.id.clone())
            .collect();
        if only_notes && self.vml_part.is_some() {
            let tree = out.tree(part)?.ok_or_else(|| SheetsError::NoSheet(part.to_owned()))?;
            let mut root = Owned::open(tree.root());
            if let Some(at) =
                (0..root.len()).find(|i| root.name_at(*i).is_some_and(|n| n.is(Some(SML_NS), "legacyDrawing")))
            {
                if let Some(id) = root
                    .read(at)
                    .and_then(|e| e.attribute(Some(NS_R), "id").map(str::to_owned))
                {
                    ids.push(id);
                }
                root.remove_with_tail(at);
                out = out.with_tree(part, tree.with_root(Arc::new(root.close())))?;
            }
        }
        Ok(release(&out, part, &ids)?.package)
    }

    /// Authors no comment names dropped, the rest renumbered.
    fn tidy_authors(&mut self) {
        let entries = self.entries();
        let names = self.authors();
        let ids = |e: &Element| e.attribute(None, "authorId").and_then(|i| i.parse::<usize>().ok());
        let used: BTreeSet<usize> = entries.iter().filter_map(|(_, _, e)| ids(e)).collect();
        if used.iter().copied().eq(0..names.len()) {
            return;
        }
        let keep: Vec<usize> = used.into_iter().filter(|i| *i < names.len()).collect();
        let renumber: HashMap<usize, usize> = keep.iter().enumerate().map(|(new, old)| (*old, new)).collect();
        let Some(place) = self.list_place() else { return };
        let Some(root) = self.comments.as_mut() else { return };
        if let Some(at) = (0..root.len()).find(|i| root.name_at(*i).is_some_and(|n| n.is(Some(SML_NS), "authors"))) {
            if let Some(holder) = root.at(at) {
                let authors: Vec<usize> = (0..holder.len())
                    .filter(|i| holder.name_at(*i).is_some_and(|n| n.is(Some(SML_NS), "author")))
                    .collect();
                for (index, at) in authors.iter().enumerate().rev() {
                    if !renumber.contains_key(&index) {
                        holder.remove_with_tail(*at);
                    }
                }
            }
        }
        if let Some(list) = root.at(place) {
            for (at, _, element) in &entries {
                let new = ids(element).and_then(|old| renumber.get(&old)).copied().unwrap_or(0);
                if let Some(node) = list.at(*at) {
                    node.set_attr("authorId", &new.to_string());
                }
            }
        }
        self.changed_comments = true;
    }

    /// `package` with the new drawing related from the sheet and named by its `legacyDrawing`.
    fn with_legacy_drawing(&self, package: &Package, part: &str) -> Result<Package, NotesError> {
        let Some(vml_part) = &self.vml_part else {
            return Ok(package.clone());
        };
        let (out, id) = with_relationship(package, part, REL_VML, vml_part)?;
        let tree = out.tree(part)?.ok_or_else(|| SheetsError::NoSheet(part.to_owned()))?;
        let prefix = tree
            .root()
            .namespaces()
            .iter()
            .find(|d| &*d.uri == NS_R)
            .and_then(|d| d.prefix.as_deref().map(str::to_owned));
        let mut root = Owned::open(tree.root());
        let made = Owned::like(root.name(), "legacyDrawing");
        let made = match &prefix {
            Some(prefix) => made.with_ns_attr((prefix, NS_R), "id", &id),
            None => made.declaring("r", NS_R).with_ns_attr(("r", NS_R), "id", &id),
        };
        let rank = |name: &str| WORKSHEET_ORDER.iter().position(|n| *n == name);
        let own = rank("legacyDrawing").unwrap_or(usize::MAX);
        let at = (0..root.len())
            .find(|i| root.name_at(*i).and_then(|n| rank(n.local())).is_some_and(|r| r > own))
            .unwrap_or(root.len());
        root.insert(at, made);
        Ok(out.with_tree(part, tree.with_root(Arc::new(root.close())))?)
    }
}

/// A comment's `text`: one run in the note's font, as Excel writes it.
fn text_body(like: &ooxml_xml::Name, text: &str) -> Owned {
    let stored = if needs_xstring(text) {
        encode_xstring(text)
    } else {
        text.to_owned()
    };
    let font = Owned::like(like, "rPr")
        .with(Owned::like(like, "b"))
        .with(Owned::like(like, "sz").with_attr("val", "10"))
        .with(Owned::like(like, "color").with_attr("rgb", "FF000000"))
        .with(Owned::like(like, "rFont").with_attr("val", "Tahoma"))
        .with(Owned::like(like, "family").with_attr("val", "2"));
    let mut t = Owned::like(like, "t");
    if !stored.is_empty() {
        t.set_text(&stored);
    }
    if stored != stored.trim_matches([' ', '\t', '\n']) {
        t = t.with_ns_attr(("xml", "http://www.w3.org/XML/1998/namespace"), "space", "preserve");
    }
    Owned::like(like, "text").with(Owned::like(like, "r").with(font).with(t))
}

/// The cell a note shape names (`x:ClientData ObjectType="Note"`, `x:Row`, `x:Column`).
fn note_cell(shape: &Element) -> Option<Cell> {
    if !shape.name().is(Some(V), "shape") {
        return None;
    }
    let data = shape
        .child_elements()
        .find(|e| e.name().is(Some(X), "ClientData") && e.attribute(None, "ObjectType") == Some("Note"))?;
    let number = |local: &str| {
        data.child_elements()
            .find(|e| e.name().is(Some(X), local))
            .and_then(|e| e.text_content().trim().parse::<u32>().ok())
    };
    Some(Cell {
        row: number("Row")? + 1,
        column: number("Column")? + 1,
    })
}

/// The id blocks the package's VML drawings claim, `but` left out.
fn claimed_blocks(package: &Package, but: Option<&str>) -> Result<BTreeSet<u64>, SheetsError> {
    let mut claimed = BTreeSet::new();
    for name in package.part_names() {
        if !name.to_lowercase().ends_with(".vml") || Some(name.as_str()) == but {
            continue;
        }
        let Some(data) = package.read(&name)? else { continue };
        let text = String::from_utf8_lossy(&data);
        let mut rest = text.as_ref();
        while let Some(at) = rest.find("idmap") {
            rest = &rest[at..];
            let end = rest.find('>').unwrap_or(rest.len());
            let tag = &rest[..end];
            if let Some(data) = tag.find("data=\"").map(|s| &tag[s + 6..]) {
                let value = data.split('"').next().unwrap_or_default();
                claimed.extend(numbers_in(value));
            }
            rest = &rest[end..];
        }
    }
    Ok(claimed)
}

/// `wanted` when unclaimed, else the lowest block from 1 that is.
fn free_block(claimed: &BTreeSet<u64>, wanted: u64) -> u64 {
    if wanted >= 1 && !claimed.contains(&wanted) {
        return wanted;
    }
    (1..).find(|n| !claimed.contains(n)).unwrap_or(1)
}

fn numbers_in(text: &str) -> Vec<u64> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect()
}

fn z_index(style: &str) -> u64 {
    style
        .split(';')
        .filter_map(|p| p.split_once(':'))
        .find(|(k, _)| k.trim() == "z-index")
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0)
}

/// The drawing's `o:idmap` set to `blocks`.
fn set_blocks(vml: &mut Owned, blocks: &[u64]) {
    let data = blocks.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let layout = match (0..vml.len()).find(|i| vml.name_at(*i).is_some_and(|n| n.is(Some(O), "shapelayout"))) {
        Some(at) => at,
        None => {
            let made = Owned::named(Some("o"), "shapelayout", Some(O)).with_ns_attr(("v", V), "ext", "edit");
            vml.insert(0, made);
            0
        }
    };
    let Some(layout) = vml.at(layout) else { return };
    let idmap = match (0..layout.len()).find(|i| layout.name_at(*i).is_some_and(|n| n.is(Some(O), "idmap"))) {
        Some(at) => at,
        None => {
            layout.push(Owned::named(Some("o"), "idmap", Some(O)).with_ns_attr(("v", V), "ext", "edit"));
            layout.len() - 1
        }
    };
    if let Some(idmap) = layout.at(idmap) {
        if idmap.attr("data") != Some(data.as_str()) {
            idmap.set_attr("data", &data);
        }
    }
}

fn shape_type_xml() -> String {
    format!(
        r#"<v:shapetype id="{SHAPE_TYPE}" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/></v:shapetype>"#
    )
}

/// A note's shape, as Excel writes one.
fn shape_xml(number: u64, z: u64, (left, top): (i64, i64), anchor: &[i64; 8], cell: Cell) -> String {
    let anchor = anchor.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
    format!(
        concat!(
            r##"<v:shape id="_x0000_s{number}" type="#{SHAPE_TYPE}" style="position:absolute;margin-left:{left}pt;"##,
            r##"margin-top:{top}pt;width:{w}pt;height:{h}pt;z-index:{z};visibility:hidden" fillcolor="#ffffe1 [80]" "##,
            r##"strokecolor="none [81]" o:insetmode="auto"><v:fill color2="#ffffe1 [80]"/>"##,
            r##"<v:shadow color="none [81]" obscured="t"/><v:path o:connecttype="none"/>"##,
            r##"<v:textbox style="mso-direction-alt:auto"><div style="text-align:left"/></v:textbox>"##,
            r##"<x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{anchor}</x:Anchor>"##,
            r##"<x:AutoFill>False</x:AutoFill><x:Row>{row}</x:Row><x:Column>{column}</x:Column></x:ClientData></v:shape>"##
        ),
        number = number,
        SHAPE_TYPE = SHAPE_TYPE,
        left = left,
        top = top,
        w = NOTE_WIDTH,
        h = NOTE_HEIGHT,
        z = z,
        anchor = anchor,
        row = cell.row - 1,
        column = cell.column - 1,
    )
}

/// One VML element from its text, its prefixes `v`, `o` and `x`.
fn vml_element(xml: &str) -> Result<Arc<Element>, SheetsError> {
    let wrapped = format!(r#"<xml xmlns:v="{V}" xmlns:o="{O}" xmlns:x="{X}">{xml}</xml>"#);
    let tree = ooxml_xml::parse(wrapped.as_bytes(), &ooxml_xml::Limits::default())
        .map_err(|e| SheetsError::Unsupported(e.to_string()))?;
    tree.root()
        .children()
        .iter()
        .find_map(Node::as_element)
        .cloned()
        .ok_or_else(|| SheetsError::Unsupported("an empty VML element".to_owned()))
}

#[cfg(test)]
mod tests;
