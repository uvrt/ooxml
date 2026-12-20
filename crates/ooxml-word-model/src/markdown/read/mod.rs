//! Owns: a document read into records in one view of its revisions (docx-agent's
//! `markdown/read.py`, `Reader`): every story's blocks -- paragraphs joined where the view
//! removes their marks (named by the last, as Word keeps it), tables, content controls'
//! starts and ends -- each paragraph with its id, style, Markdown construct, list label and
//! number, and its inline items in the view.
//!
//! Elements are found by their place in their part (paths), as [`crate::ids::PartIds`]
//! keys them; nothing is found by pointer.
//!
//! What a reading looks up beyond the blocks it reads goes through a [`Source`]: a whole
//! [`Docx`] ([`DocxSource`], [`Reader`]) or, later, a document read block by block.
//!
//! Must not: write the document or render text ([`super::render`] does).

mod build;
mod detail;
mod inline;
mod lookups;
mod records;
mod source;
mod table;
mod window;

pub use build::{build, project};
pub(crate) use build::{
    build_after, code_text, has_story_content, note_blocks, note_definitions, paragraph_blocks, referenced,
    table_piece, ListPlan, ListStep, TablePiece,
};
pub use lookups::{note_elements, Shared};
pub use records::{
    CellRecord, Detail, DrawingRecord, Kind, Marker, MemberRecord, ParagraphRecord, Placed, Record, RunRecord,
    TableRecord,
};
pub(crate) use source::sealed;
pub use source::DocxSource;
pub use source::Source;
pub use table::table_style;
pub use window::{Groups, Kept};

use crate::docx::controls::control_kind;
use crate::docx::formatting::Cell;
use crate::docx::numbering::Membership;
use crate::docx::sections::section_id;
use crate::docx::text::paragraph_text;
use crate::docx::{child_val, find_path, style_name, Docx, StoryPart};
use crate::ids::W;
use crate::labels::Counters;
use crate::markdown::model::Inline;
use crate::markdown::stylemap::{Construct, StyleMap};
use crate::view::{join_plan, Joined, Joining, Revision, View};
use ooxml_xml::{Element, Node};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// One item of a container.
enum Item {
    P(Placed),
    Tbl(Placed),
    Begin(Marker),
    End(Marker),
}

/// One reading of a whole document in one view.
pub type Reader<'a> = Reading<DocxSource<'a>>;

/// One reading in one view of what `S` holds (a [`Source`], which only this crate makes):
/// the rules that make records of paragraphs, runs, fields, hyperlinks, content controls,
/// revisions, text boxes and tables, whatever the source.
pub struct Reading<S> {
    /// What the reading looks up beyond its blocks.
    source: S,
    /// The view.
    pub view: View,
    map: StyleMap,
    counters: HashMap<(String, bool), Counters>,
    outline: HashMap<Option<String>, Option<i64>>,
    /// Paragraphs whose marks are deleted just before a table, joined into its first cell.
    into: HashMap<(String, Box<[u32]>), Vec<Placed>>,
    /// While a window's blocks before it are passed: their list items counted, no record
    /// made ([`window`]).
    counting: bool,
    /// Whether the Markdown carries the id comments (docx-agent's `Options.ids`; off:
    /// plain Markdown).
    pub ids: bool,
}

impl<'a> Reading<DocxSource<'a>> {
    /// A reading of `docx` in `view`.
    #[must_use]
    pub fn new(docx: &'a Docx, view: View) -> Reader<'a> {
        Reading::over(DocxSource::new(docx), view)
    }

    /// The document.
    #[must_use]
    pub fn docx(&self) -> &'a Docx {
        self.source.docx
    }

    /// The document-wide lookups this reading starts from.
    #[must_use]
    pub fn shared(&self) -> &Shared {
        &self.source.shared
    }

    /// A story part's records (a notes or comments part: every note's).
    pub fn story(&mut self, part: &StoryPart) -> Vec<Record> {
        let root = part.root();
        let notes = ["footnotes", "endnotes", "comments"]
            .iter()
            .any(|n| root.name().is(Some(W), n));
        if notes {
            let mut out = Vec::new();
            for (k, child) in root.children().iter().enumerate() {
                if let Node::Element(child) = child {
                    let placed = Placed {
                        element: Arc::clone(child),
                        path: vec![index(k)].into_boxed_slice(),
                    };
                    out.extend(self.container(&part.part, &placed));
                }
            }
            return out;
        }
        let container = if root.name().is(Some(W), "document") {
            root.children().iter().enumerate().find_map(|(k, n)| match n {
                Node::Element(e) if e.name().is(Some(W), "body") => Some(Placed {
                    element: Arc::clone(e),
                    path: vec![index(k)].into_boxed_slice(),
                }),
                _ => None,
            })
        } else {
            Some(Placed {
                element: Arc::clone(root),
                path: Box::default(),
            })
        };
        container.map(|c| self.container(&part.part, &c)).unwrap_or_default()
    }
}

impl<S: Source> Reading<S> {
    /// A reading of what `source` holds in `view`.
    pub(crate) fn over(source: S, view: View) -> Reading<S> {
        Reading {
            source,
            view,
            map: StyleMap::default(),
            counters: HashMap::new(),
            outline: HashMap::new(),
            into: HashMap::new(),
            counting: false,
            ids: true,
        }
    }

    /// Every list counter the reading holds now, by part and whether in a text box.
    pub(crate) fn all_counters(&self) -> HashMap<(String, bool), Counters> {
        self.counters.clone()
    }

    /// The reading's list counters set to `counters` (a reading resumed where another
    /// stopped: [`Reading::all_counters`] there).
    pub(crate) fn set_counters(&mut self, counters: HashMap<(String, bool), Counters>) {
        self.counters = counters;
    }

    /// What the reading looks up beyond its blocks.
    pub(crate) fn source(&self) -> &S {
        &self.source
    }

    /// What the reading looks up beyond its blocks, to change (a streamed source's current
    /// block).
    pub(crate) fn source_mut(&mut self) -> &mut S {
        &mut self.source
    }

    /// The paragraphs whose marks the view removes just before the table at `table` of
    /// `part`, joined into its first cell when it is read (a streamed reading's, which meets
    /// them before the table).
    pub(crate) fn join_into(&mut self, part: &str, table: Box<[u32]>, joins: Vec<Placed>) {
        if !joins.is_empty() {
            self.into.insert((part.to_owned(), table), joins);
        }
    }

    /// The name of the paragraph style `style_id`, or of the default where it is none or
    /// unknown.
    fn style_name(&self, style_id: Option<&str>) -> Option<String> {
        let found = style_id.filter(|s| !s.is_empty()).and_then(|s| self.source.style(s));
        let found = found.or_else(|| self.source.default_style("paragraph"));
        found.and_then(|s| style_name(s)).map(str::to_owned)
    }

    /// The `w:outlineLvl` a paragraph style declares through its chain (0-8 as written).
    fn outline_level(&mut self, style_id: Option<&str>) -> Option<i64> {
        let key = style_id.map(str::to_owned);
        if let Some(found) = self.outline.get(&key) {
            return *found;
        }
        let default = self
            .source
            .default_style("paragraph")
            .map(|s| crate::docx::style_id(s).to_owned());
        let mut current = style_id.filter(|s| !s.is_empty()).map(str::to_owned).or(default);
        let mut seen = HashSet::new();
        let mut level = None;
        while let Some(id) = current.take() {
            if !seen.insert(id.clone()) {
                break;
            }
            let Some(node) = self.source.style(&id) else { break };
            if let Some(stated) = find_path(node, &["pPr", "outlineLvl"]) {
                level = stated.attribute(Some(W), "val").and_then(ooxml_base::pystr::py_int);
                break;
            }
            current = child_val(node, "basedOn").map(str::to_owned);
        }
        self.outline.insert(key, level);
        level
    }

    /// A body paragraph's heading level (1-9) as `#` reads it (docx-agent's
    /// `_HeadingLevels`): the outline level it states (none for 9 or a bad value), else its
    /// style's -- by the style map and its name, or the outline level its chain declares.
    pub fn heading_level(&mut self, paragraph: &Element) -> Option<i64> {
        if let Some(direct) = find_path(paragraph, &["pPr", "outlineLvl"]) {
            let value = direct
                .attribute(Some(W), "val")
                .and_then(ooxml_base::pystr::py_int)
                .unwrap_or(9);
            return (0..=8).contains(&value).then_some(value + 1);
        }
        let style_id = find_path(paragraph, &["pPr", "pStyle"])
            .and_then(|s| s.attribute(Some(W), "val"))
            .filter(|s| !s.is_empty());
        let name = style_id.and_then(|id| self.style_name(Some(id)));
        let outline = self.outline_level(style_id);
        self.map.heading_level(name.as_deref(), outline)
    }

    /// The label and running number of the next item of `listed` in `part` (a text box's
    /// paragraphs count apart).
    fn number(&mut self, part: &str, in_text_box: bool, listed: &Membership) -> (Option<String>, Option<i64>) {
        let numbering = self.source.formatting().numbering();
        let counters = self.counters.entry((part.to_owned(), in_text_box)).or_default();
        counters.item_number(numbering, listed.num_id, listed.level)
    }

    /// A container's blocks in the view.
    pub fn container(&mut self, part: &str, container: &Placed) -> Vec<Record> {
        let items = self.items(part, container);
        let groups = self.groups(part, items);
        self.records(part, groups)
    }

    fn items(&self, part: &str, container: &Placed) -> Vec<Item> {
        let mut out = Vec::new();
        for (k, node) in container.element.children().iter().enumerate() {
            let Node::Element(child) = node else { continue };
            let mut path = container.path.to_vec();
            path.push(index(k));
            let placed = Placed {
                element: Arc::clone(child),
                path: path.into_boxed_slice(),
            };
            let name = child.name();
            if name.is(Some(W), "p") {
                out.push(Item::P(placed));
            } else if name.is(Some(W), "tbl") {
                out.push(Item::Tbl(placed));
            } else if name.is(Some(W), "sdt") {
                let marker = Marker {
                    id: self.source.control_id(part, &placed.path).unwrap_or_default(),
                    kind: control_kind(child),
                    begin: true,
                    tag: child
                        .find(Some(W), "sdtPr")
                        .and_then(|p| child_val(p, "tag"))
                        .map(str::to_owned),
                    alias: child
                        .find(Some(W), "sdtPr")
                        .and_then(|p| child_val(p, "alias"))
                        .map(str::to_owned),
                    joins: Vec::new(),
                };
                out.push(Item::Begin(marker.clone()));
                if let Some((j, content)) = child_at(child, "sdtContent") {
                    let mut inner = placed.path.to_vec();
                    inner.push(j);
                    out.extend(self.items(
                        part,
                        &Placed {
                            element: content,
                            path: inner.into_boxed_slice(),
                        },
                    ));
                }
                out.push(Item::End(Marker { begin: false, ..marker }));
            } else if name.is(Some(W), "customXml") {
                out.extend(self.items(part, &placed));
            }
        }
        out
    }

    fn shows_text(&self, p: &Placed) -> bool {
        !paragraph_text(&p.element, self.view).is_empty() || find_path(&p.element, &["pPr", "sectPr"]).is_some()
    }

    /// The ids of `paragraphs` of `part` (those the part's ids know).
    fn ids_of(&self, part: &str, paragraphs: &[Placed]) -> Vec<String> {
        paragraphs
            .iter()
            .filter_map(|p| self.source.paragraph_id(part, &p.path))
            .collect()
    }

    /// Paragraphs that are one in the view grouped, as the view joins them
    /// ([`crate::view::join_plan`]): a table records the paragraphs joined into its first
    /// cell ([`TableRecord::joins`]), a content control's start those joining its first
    /// paragraph ([`Marker::joins`]).
    fn groups(&mut self, part: &str, items: Vec<Item>) -> Vec<Item2> {
        let blocks: Vec<Joining> = items
            .iter()
            .map(|item| match item {
                Item::P(p) => Joining::Paragraph {
                    removed: self.view.removes_mark(&p.element),
                    section: find_path(&p.element, &["pPr", "sectPr"]).is_some(),
                    shown: self.view == View::Original && self.shows_text(p),
                },
                Item::Tbl(_) => Joining::Table,
                Item::Begin(_) => Joining::Open,
                Item::End(_) => Joining::Close,
            })
            .collect();
        let mut items: Vec<Option<Item>> = items.into_iter().map(Some).collect();
        let paragraphs = |items: &mut Vec<Option<Item>>, ks: &[usize]| -> Vec<Placed> {
            ks.iter()
                .filter_map(|k| match items.get_mut(*k).and_then(Option::take) {
                    Some(Item::P(p)) => Some(p),
                    _ => None,
                })
                .collect()
        };
        let mut groups = Vec::new();
        for joined in join_plan(self.view, &blocks) {
            match joined {
                Joined::Paragraph(ks) => groups.push(Item2::P(paragraphs(&mut items, &ks))),
                Joined::Table { at, joins } => {
                    let joins = paragraphs(&mut items, &joins);
                    if let Some(Some(Item::Tbl(t))) = items.get_mut(at).map(Option::take) {
                        if !joins.is_empty() {
                            self.into.insert((part.to_owned(), t.path.clone()), joins);
                        }
                        groups.push(Item2::Tbl(t));
                    }
                }
                Joined::Open { at, joins } => {
                    // the paragraphs joining it are still to come: their group follows
                    let pending: Vec<Placed> = joins
                        .iter()
                        .filter_map(|k| match items.get(*k) {
                            Some(Some(Item::P(p))) => Some(p.clone()),
                            _ => None,
                        })
                        .collect();
                    let ids = self.ids_of(part, &pending);
                    if let Some(Some(Item::Begin(mut m))) = items.get_mut(at).map(Option::take) {
                        m.joins = ids;
                        groups.push(Item2::Marker(m));
                    }
                }
                Joined::Close(at) => {
                    if let Some(Some(Item::End(m))) = items.get_mut(at).map(Option::take) {
                        groups.push(Item2::Marker(m));
                    }
                }
            }
        }
        groups
    }

    fn records(&mut self, part: &str, groups: Vec<Item2>) -> Vec<Record> {
        let mut out = Vec::new();
        for group in groups {
            match group {
                Item2::P(elements) => out.push(Record::Paragraph(Box::new(self.paragraph(part, elements, None)))),
                Item2::Tbl(t) => out.extend(self.table_with(part, &t, None)),
                Item2::Marker(m) => out.push(Record::Marker(m)),
            }
        }
        out
    }

    /// A paragraph's record: `elements` are one in the view, named by the last.
    pub(crate) fn paragraph(
        &mut self,
        part: &str,
        elements: Vec<Placed>,
        table_style: Option<&str>,
    ) -> ParagraphRecord {
        if self.counting {
            self.count(part, &elements);
            return ParagraphRecord::counted(part);
        }
        let story = self.source.story(part);
        let last = elements.last().map(|p| self.as_viewed(&p.element));
        let named = elements.last().and_then(|p| self.source.paragraph_id(part, &p.path));
        let style_id = last
            .as_ref()
            .and_then(|l| find_path(l, &["pPr", "pStyle"]))
            .and_then(|s| s.attribute(Some(W), "val"))
            .map(str::to_owned);
        let mut record = ParagraphRecord {
            id: named.unwrap_or_default(),
            part: part.to_owned(),
            story,
            elements: Vec::new(),
            style_name: self.style_name(style_id.as_deref()),
            style_id,
            kind: Kind::Paragraph,
            level: 0,
            unknown_style: false,
            membership: None,
            label: None,
            number: None,
            inline: Vec::new(),
            text: String::new(),
            joins: self.ids_of(
                part,
                elements.get(..elements.len().saturating_sub(1)).unwrap_or_default(),
            ),
            notes: Vec::new(),
            text_boxes: Vec::new(),
            section: None,
            hoisted: Vec::new(),
            changes: Vec::new(),
            detail: records::Detail::default(),
            cell: None,
        };
        for element in &elements {
            let cell = table_style.and_then(|style| self.cell_of(part, element, style));
            record.cell.clone_from(&cell);
            inline::Walk::new(self, &mut record, element, cell).walk();
            self.mark_revision(&mut record, element);
        }
        record.inline = tidy(std::mem::take(&mut record.inline));
        record.text = view_text(&record.inline);
        if let (Some(last), Some(viewed)) = (elements.last(), last.as_ref()) {
            let shown = Placed {
                element: Arc::clone(viewed),
                path: last.path.clone(),
            };
            self.classify(&mut record, &shown);
            if let Some(section) = find_path(viewed, &["pPr", "sectPr"]) {
                if record.story == "body" {
                    let kind = section
                        .find(Some(W), "type")
                        .map_or(Some("nextPage"), |t| t.attribute(Some(W), "val"))
                        .unwrap_or("None");
                    record.section = Some((section_id(&record.id), kind.to_owned()));
                }
            }
        }
        record.elements = elements;
        self.source.paragraph_read(&record);
        record
    }

    /// Where the paragraph `element` of `part` stands in its table, as the layout model
    /// reads its outermost table (`style`, its innermost table's, where the model has none).
    pub fn cell_of(&self, part: &str, element: &Placed, style: &str) -> Option<Cell> {
        let found = self.source.cell(part, &element.path)?;
        Some(found.unwrap_or_else(|| Cell {
            style: crate::value::text(style),
            conditions: Arc::from(Vec::new()),
        }))
    }

    /// What reading a paragraph (`elements`, one in the view) does to the blocks after it:
    /// its list item counted, as [`Reader::classify`] counts it.
    fn count(&mut self, part: &str, elements: &[Placed]) {
        let Some(last) = elements.last() else { return };
        let viewed = self.as_viewed(&last.element);
        let listed = self
            .source
            .membership(&viewed)
            .filter(|l| l.format.as_deref().is_some_and(|f| f != "none"));
        if let Some(listed) = listed {
            let in_box = self.source.in_text_box(part, &last.path);
            let _ = self.number(part, in_box, &listed);
        }
    }

    /// The paragraph whose properties the view shows ([`View::paragraph_properties`]): one
    /// with the properties a change recorded, its mark and section break kept; otherwise
    /// the paragraph itself.
    fn as_viewed(&self, paragraph: &Arc<Element>) -> Arc<Element> {
        let Some(current) = paragraph.find(Some(W), "pPr") else {
            return Arc::clone(paragraph);
        };
        let (old, changed) = self.view.paragraph_properties(current);
        if !changed {
            return Arc::clone(paragraph);
        }
        let mut children = old.children().to_vec();
        for keep in ["rPr", "sectPr"] {
            if let Some(node) = current.find(Some(W), keep) {
                children.push(Node::Element(Arc::clone(node)));
            }
        }
        let properties = old.with_children(ooxml_xml::Children::from_vec(children));
        let shadow = Element::new(
            paragraph.name().clone(),
            paragraph.namespaces().to_vec(),
            paragraph.attributes().to_vec(),
            vec![Node::Element(Arc::new(properties))],
        );
        Arc::new(shadow)
    }

    /// The id of the revision record at `path` of `part`. A read without the id comments
    /// names no record (nothing it writes shows one), so it looks none up: a plain read of a
    /// few blocks never numbers the document's records.
    pub(super) fn revision_id(&self, part: &str, path: &[u32]) -> Option<String> {
        if !self.ids {
            return None;
        }
        self.source.revision_id(part, path)
    }

    /// A paragraph mark's own insertion or deletion; a paragraph-properties change.
    fn mark_revision(&self, record: &mut ParagraphRecord, element: &Placed) {
        let Some((k, ppr)) = child_at(&element.element, "pPr") else {
            return;
        };
        // The records `word_inspect` lists: the first properties change, then the mark's own.
        let base = [&element.path[..], &[k]].concat();
        if let Some((j, _)) = child_at(&ppr, "pPrChange") {
            let id = self.revision_id(&record.part, &[&base[..], &[j]].concat());
            record.detail.revisions.push(id);
        }
        if let Some((j, mark)) = child_at(&ppr, "rPr") {
            for (m, node) in mark.children().iter().enumerate() {
                let Node::Element(child) = node else { continue };
                if Revision::of(child).is_some() {
                    let id = self.revision_id(&record.part, &[&base[..], &[j, index(m)]].concat());
                    record.detail.revisions.push(id);
                }
            }
        }
        for (j, node) in ppr.children().iter().enumerate() {
            let Node::Element(child) = node else { continue };
            let path = [&element.path[..], &[k, index(j)]].concat();
            if child.name().is(Some(W), "pPrChange") && self.view == View::Markup {
                let id = self.revision_id(&record.part, &path).unwrap_or_default();
                let author = child.attribute(Some(W), "author").unwrap_or("");
                record
                    .changes
                    .push(format!("{id} paragraph-properties {author}").trim().to_owned());
            }
            if child.name().is(Some(W), "rPr") && self.view == View::Markup {
                for (m, mark) in child.children().iter().enumerate() {
                    let Node::Element(mark) = mark else { continue };
                    let Some(revision) = Revision::of(mark) else {
                        continue;
                    };
                    let inserted = revision.adds();
                    let id = self
                        .revision_id(&record.part, &[&path[..], &[index(m)]].concat())
                        .unwrap_or_default();
                    let sign = if inserted { "++" } else { "--" };
                    record.inline.push(Inline::Critic(format!("{{{sign}\u{b6}{sign}}}")));
                    let author = mark.attribute(Some(W), "author").unwrap_or("");
                    record
                        .inline
                        .push(Inline::Html(comment(format!("{id} {author}").trim())));
                }
            }
        }
    }

    fn classify(&mut self, record: &mut ParagraphRecord, element: &Placed) {
        let name = record.style_name.clone();
        let outline = self.outline_level(record.style_id.as_deref());
        let heading = self.map.heading_level(name.as_deref(), outline);
        let listed = self
            .source
            .membership(&element.element)
            .filter(|l| l.format.as_deref().is_some_and(|f| f != "none"));
        let rule = self.map.paragraph_rule(name.as_deref());
        let in_box = self.source.in_text_box(&record.part, &element.path);
        if let Some(level) = heading {
            record.kind = Kind::Heading;
            record.level = level;
            record.unknown_style = !matches!(rule, Some(Construct::Heading(_)) if level <= 6);
            if let Some(listed) = listed {
                (record.label, record.number) = self.number(&record.part, in_box, &listed);
                record.membership = Some(listed);
            }
            return;
        }
        if let Some(listed) = listed {
            record.kind = if listed.format.as_deref() == Some("bullet") {
                Kind::Bullet
            } else {
                Kind::Ordered
            };
            record.level = listed.level;
            (record.label, record.number) = self.number(&record.part, in_box, &listed);
            record.membership = Some(listed);
            record.unknown_style = rule.is_none();
            return;
        }
        match rule {
            Some(Construct::Bullet(level) | Construct::Ordered(level)) => {
                record.kind = if matches!(rule, Some(Construct::Bullet(_))) {
                    Kind::Bullet
                } else {
                    Kind::Ordered
                };
                record.level = level - 1;
                return;
            }
            Some(Construct::Quote) => {
                record.kind = Kind::Quote;
                return;
            }
            Some(Construct::CodeBlock) => {
                record.kind = Kind::Code;
                return;
            }
            _ => {}
        }
        record.unknown_style = matches!(rule, None | Some(Construct::Caption));
        let border = find_path(&element.element, &["pPr", "pBdr", "bottom"]);
        let drawn = border.is_some_and(|b| !matches!(b.attribute(Some(W), "val"), None | Some("nil" | "none")));
        if record.text.trim().is_empty() && drawn && record.inline.is_empty() {
            record.kind = Kind::Rule;
        }
    }
}

/// A container's groups: paragraphs one in the view, tables, markers.
#[derive(Debug, Clone)]
enum Item2 {
    P(Vec<Placed>),
    Tbl(Placed),
    Marker(Marker),
}

/// A child index as a path step.
pub(crate) fn index(k: usize) -> u32 {
    u32::try_from(k).unwrap_or(u32::MAX)
}

/// The first child `w:{local}` of `element`, with its index.
pub(crate) fn child_at(element: &Element, local: &str) -> Option<(u32, Arc<Element>)> {
    element.children().iter().enumerate().find_map(|(k, n)| match n {
        Node::Element(e) if e.name().is(Some(W), local) => Some((index(k), Arc::clone(e))),
        _ => None,
    })
}

/// An HTML comment holding `text`, which cannot end it early.
#[must_use]
pub fn comment(text: &str) -> String {
    format!("<!-- {} -->", comment_text(text))
}

/// `text` as it may stand in an HTML comment.
#[must_use]
pub fn comment_text(text: &str) -> String {
    text.replace("--", "- -").replace('>', "&gt;")
}

/// The view's text: no comments, no CriticMarkup delimiters, no comment's words.
fn view_text(inline: &[Inline]) -> String {
    let mut out = String::new();
    let mut commenting = false;
    for item in inline {
        match item {
            Inline::Critic(t) => commenting = t == "{>>" || (commenting && t != "<<}"),
            Inline::Text { text, .. } if !commenting => out.push_str(text),
            Inline::Break => out.push('\u{b}'),
            _ => {}
        }
    }
    out
}

/// Adjacent alike texts merged; a comment after a hard break moved before it.
fn tidy(inline: Vec<Inline>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    for item in inline {
        if let Inline::Text { text, marks, href } = &item {
            if text.is_empty() {
                continue;
            }
            if let Some(Inline::Text {
                text: last,
                marks: m,
                href: h,
            }) = out.last_mut()
            {
                if m == marks && h == href {
                    last.push_str(text);
                    continue;
                }
            }
        }
        out.push(item);
    }
    for k in 1..out.len() {
        if matches!(out.get(k), Some(Inline::Html(_))) && matches!(out.get(k - 1), Some(Inline::Break)) {
            let mut j = k;
            while j > 0 && matches!(out.get(j - 1), Some(Inline::Break)) {
                out.swap(j - 1, j);
                j -= 1;
            }
        }
    }
    out
}
