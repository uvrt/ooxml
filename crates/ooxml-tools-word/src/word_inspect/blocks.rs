//! Owns: the blocks of `word_inspect`'s reply (docx-agent's `state._Writer`): a paragraph
//! with its effective formatting, runs and what it holds, a table with its cells' fill and
//! drawn text colour, a block-level content control with its blocks; and what the blocks
//! reference, gathered for the rest of the reply (notes, comments, revisions, styles).
//!
//! The blocks are written as JSON text straight from the records ([`Out`]), with no JSON
//! value tree between (round 70 B2); what one call meets again (a paragraph's effective
//! formatting for the same resolved properties, a run's character style by name) is worked
//! out once for the call and dropped with it.
//!
//! Must not: read records itself (the Markdown reader makes them), or lay out.

use super::out::Out;
use ooxml_word_layout::paint::white_on;
use ooxml_word_model::docx::cells::{key_at, TableFacts};
use ooxml_word_model::docx::formatting::{Cell, EffectiveParagraph, EffectiveRun};
use ooxml_word_model::docx::Docx;
use ooxml_word_model::ids::{BlockKey, W};
use ooxml_word_model::markdown::read::{
    CellRecord, DrawingRecord, Kind, ParagraphRecord, Placed, Reader, Record, RunRecord, TableRecord,
};
use ooxml_word_model::resolve::ResolvedTable;
use ooxml_word_model::value::{Props, Value as PropValue};
use ooxml_xml::{Children, Element, Node};
use serde::Serialize;
use serde_json::Number;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// The most effective formattings one call keeps written (a document has a few dozen
/// distinct ones; past this, each is written anew).
const EFFECTIVE_KEPT: usize = 4096;

/// What the blocks written reference, for the rest of the reply.
pub(super) struct Writer<'d> {
    pub(super) docx: &'d Docx,
    /// Notes to write, in the order met.
    pub(super) note_labels: Vec<String>,
    /// Every paragraph written, and those it joins.
    pub(super) paragraph_ids: BTreeSet<String>,
    /// The paragraphs referencing each comment, by comment id.
    pub(super) comment_places: BTreeMap<String, Vec<String>>,
    /// Style ids the blocks use.
    pub(super) used_styles: BTreeSet<String>,
    /// Every table written: part, place, id.
    pub(super) tables: Vec<(String, Box<[u32]>, String)>,
    /// With `layout`: each block to place (its id, then the ids it joins), in the order
    /// their places were kept (`None`: blocks are not placed).
    pub(super) placing: Option<Vec<Vec<String>>>,
    /// The JSON written.
    pub(super) out: Out,
    /// Whether blocks are written as their outline (`detail: outline`): what an agent needs
    /// to find and address each, nothing of its formatting.
    pub(super) outline: bool,
    /// A paragraph's `effective` as written, by the resolved properties it shows (its runs'
    /// baseline, its own), each kept with them so that the key stays theirs.
    effective: HashMap<(usize, usize), WrittenEffective>,
    /// The ids of the styles named so, by a run's character style name.
    style_ids: HashMap<String, Vec<String>>,
    /// The paragraphs' default style's id, looked up once.
    default_style: OnceCell<Option<String>>,
}

/// The table style blocks of a cell are read in, and whether the reader read them in it:
/// then a paragraph's cell is the one its record keeps, not looked up again.
#[derive(Clone, Copy)]
pub(super) struct InCell<'s> {
    pub(super) style: &'s str,
    pub(super) as_read: bool,
}

impl InCell<'_> {
    /// Where `record` (whose last element is `last`) stands in its table.
    fn of(self, reader: &Reader<'_>, record: &ParagraphRecord, last: &Placed) -> Option<Cell> {
        match &record.cell {
            Some(kept) if self.as_read => Some(kept.clone()),
            _ => reader.cell_of(&record.part, last, self.style),
        }
    }
}

/// A paragraph's `effective` as written, with the resolved properties it shows (its runs'
/// baseline's, its own), which its key points at.
type WrittenEffective = (Arc<Props>, Arc<Props>, Box<[u8]>);

/// A float as `serde_json` writes `Number::from_f64` (null for NaN).
fn float(value: f64) -> Option<Number> {
    Number::from_f64(value)
}

/// The construct's name.
fn construct(kind: Kind) -> &'static str {
    match kind {
        Kind::Paragraph => "paragraph",
        Kind::Heading => "heading",
        Kind::Bullet => "bullet",
        Kind::Ordered => "ordered",
        Kind::Quote => "quote",
        Kind::Code => "code",
        Kind::Rule => "rule",
    }
}

/// A run's field that shows where it differs from the baseline's.
#[derive(Serialize, PartialEq)]
#[serde(untagged)]
enum Field<'a> {
    Bool(bool),
    Text(Option<&'a str>),
    Number(Option<Number>),
}

/// The fields of `effective` that a run shows where they differ from the baseline.
fn run_fields(run: &EffectiveRun) -> [(&'static str, Field<'_>); 12] {
    [
        ("b", Field::Bool(run.bold)),
        ("i", Field::Bool(run.italic)),
        ("u", Field::Text(run.underline.as_deref())),
        ("strike", Field::Bool(run.strike)),
        ("dstrike", Field::Bool(run.double_strike)),
        ("caps", Field::Bool(run.caps)),
        ("small_caps", Field::Bool(run.small_caps)),
        ("sz", Field::Number(float(run.size))),
        ("font", Field::Text(run.font.as_deref())),
        ("color", Field::Text(Some(run.color.as_str()))),
        ("highlight", Field::Text(run.highlight.as_deref())),
        ("valign", Field::Text(run.vertical_align.as_deref())),
    ]
}

impl<'d> Writer<'d> {
    pub(super) fn new(docx: &'d Docx) -> Writer<'d> {
        Writer {
            docx,
            note_labels: Vec::new(),
            paragraph_ids: BTreeSet::new(),
            comment_places: BTreeMap::new(),
            used_styles: BTreeSet::new(),
            tables: Vec::new(),
            placing: None,
            out: Out::default(),
            outline: false,
            effective: HashMap::new(),
            style_ids: HashMap::new(),
            default_style: OnceCell::new(),
        }
    }

    /// Keep the place of the block's placements (its last key), to be filled once every
    /// block is written and the layout asked at once (`state._Writer._place`).
    fn place(&mut self, id: &str, joins: &[String]) {
        if let Some(asked) = &mut self.placing {
            self.out.pending(asked.len());
            asked.push(std::iter::once(id.to_owned()).chain(joins.iter().cloned()).collect());
        }
    }

    /// The blocks of `records`, an array; `cell` the table style of the cell they are in.
    pub(super) fn blocks(&mut self, reader: &mut Reader<'_>, records: &[Record], cell: Option<InCell<'_>>) {
        self.out.open(b'[');
        self.items(reader, records, cell);
        self.out.close(b']');
    }

    /// The blocks of `records`, as items of the array open.
    pub(super) fn items(&mut self, reader: &mut Reader<'_>, records: &[Record], cell: Option<InCell<'_>>) {
        // the controls open, each written up to its blocks
        let mut open = 0usize;
        for record in records {
            match record {
                Record::Marker(m) if m.begin => {
                    let out = &mut self.out;
                    out.item();
                    out.open(b'{');
                    out.field("type", "content_control");
                    out.field("id", &m.id);
                    out.field("kind", m.kind);
                    if !self.outline {
                        out.field("tag", &m.tag);
                        out.field("alias", &m.alias);
                        if !m.joins.is_empty() {
                            out.field("joins", &m.joins);
                        }
                    }
                    out.key("blocks");
                    out.open(b'[');
                    open += 1;
                }
                Record::Marker(_) => {
                    if open > 0 {
                        self.out.close(b']');
                        self.out.close(b'}');
                        open -= 1;
                    }
                }
                Record::Paragraph(p) if self.outline => {
                    self.out.item();
                    self.paragraph_outline(p);
                }
                Record::Table(t) if self.outline => {
                    self.out.item();
                    self.table_outline(t);
                }
                Record::Paragraph(p) => {
                    self.out.item();
                    self.paragraph(reader, p, cell);
                }
                Record::Table(t) => {
                    self.out.item();
                    self.table(reader, t);
                }
            }
        }
        // A control left open (its end out of the records) is written with what it holds.
        for _ in 0..open {
            self.out.close(b']');
            self.out.close(b'}');
        }
    }

    /// A paragraph's outline: what it is, its id, style, construct and level, and the head
    /// of its text.
    fn paragraph_outline(&mut self, record: &ParagraphRecord) {
        let out = &mut self.out;
        out.open(b'{');
        out.field("type", "paragraph");
        out.field("id", &record.id);
        out.field("style", &record.style_name);
        out.field("markdown", construct(record.kind));
        match record.kind {
            Kind::Heading => out.field("level", &record.level),
            Kind::Bullet | Kind::Ordered => out.field("level", &(record.level + 1)),
            _ => {}
        }
        out.field("t", &text_head(&record.text));
        self.place(&record.id, &record.joins);
        self.out.close(b'}');
    }

    /// A table's outline: its id, style and shape (rows, columns).
    fn table_outline(&mut self, record: &TableRecord) {
        let out = &mut self.out;
        out.open(b'{');
        out.field("type", "table");
        out.field("id", &record.id);
        out.field("style", &record.style_name);
        out.field("shape", &[record.rows.len(), record.columns]);
        self.place(&record.id, &[]);
        self.out.close(b'}');
    }

    fn paragraph(&mut self, reader: &mut Reader<'_>, record: &ParagraphRecord, cell: Option<InCell<'_>>) {
        self.paragraph_ids.insert(record.id.clone());
        self.paragraph_ids.extend(record.joins.iter().cloned());
        let style = match &record.style_id {
            Some(own) => Some(own.as_str()),
            None => self.default_style().as_deref(),
        };
        if let Some(style) = style.filter(|s| !s.is_empty()) {
            if !self.used_styles.contains(style) {
                self.used_styles.insert(style.to_owned());
            }
        }
        head(record, &mut self.out);
        let Some(last) = record.elements.last() else {
            self.out.close(b'}');
            return;
        };
        let cell = cell.and_then(|c| c.of(reader, record, last));
        let formatting = reader.shared().formatting();
        let owner = properties_owner(reader, record, last);
        let base = formatting.run(&owner, None, 'a', cell.as_ref());
        let para = formatting.paragraph(&owner, cell.as_ref());
        self.out.key("effective");
        self.effective(&base, &para);
        self.out.key("runs");
        self.out.open(b'[');
        for run in &record.detail.runs {
            self.out.item();
            self.run(run, &base);
        }
        self.out.close(b']');
        new_text(reader, &owner, &base, cell.as_ref(), &mut self.out);
        self.details(record);
        for comment in &record.detail.comments {
            self.comment_places
                .entry(comment.clone())
                .or_default()
                .push(record.id.clone());
        }
        if !record.text_boxes.is_empty() {
            self.out.key("text_boxes");
            self.out.open(b'[');
            for (id, content) in &record.text_boxes {
                let records = reader.container(&record.part, content);
                self.out.item();
                self.out.open(b'{');
                self.out.field("id", id);
                self.out.key("blocks");
                self.blocks(reader, &records, None);
                self.out.close(b'}');
            }
            self.out.close(b']');
        }
        if let Some((id, kind)) = &record.section {
            self.out.key("section");
            self.out.open(b'{');
            self.out.field("id", id);
            self.out.field("type", kind);
            self.out.close(b'}');
        }
        self.place(&record.id, &record.joins);
        self.out.close(b'}');
    }

    /// The paragraphs' default style's id.
    fn default_style(&self) -> &Option<String> {
        self.default_style.get_or_init(|| {
            self.docx
                .default_style("paragraph")
                .map(|s| ooxml_word_model::docx::style_id(s).to_owned())
        })
    }

    /// A paragraph's formatting and its runs' baseline, as `effective` shows them: written
    /// once for the call for each pair of resolved properties.
    fn effective(&mut self, base: &EffectiveRun, para: &EffectiveParagraph) {
        let key = (
            Arc::as_ptr(&base.resolved) as usize,
            Arc::as_ptr(&para.resolved) as usize,
        );
        if let Some((_, _, written)) = self.effective.get(&key) {
            self.out.raw(written);
            return;
        }
        let mut one = Out::default();
        effective(base, para, &mut one);
        let written = one.into_bytes();
        self.out.raw(&written);
        if self.effective.len() < EFFECTIVE_KEPT {
            self.effective.insert(
                key,
                (
                    Arc::clone(&base.resolved),
                    Arc::clone(&para.resolved),
                    written.into_boxed_slice(),
                ),
            );
        }
    }

    /// Links, bookmarks, notes, comments, revisions, pictures, drawings, controls, fields.
    fn details(&mut self, record: &ParagraphRecord) {
        let d = &record.detail;
        let out = &mut self.out;
        if !d.links.is_empty() {
            out.key("links");
            out.open(b'[');
            for (id, href, t) in &d.links {
                out.item();
                out.open(b'{');
                out.field("id", id);
                out.field("href", href);
                out.field("t", t);
                out.close(b'}');
            }
            out.close(b']');
        }
        if !d.bookmarks.is_empty() {
            out.field("bookmarks", &d.bookmarks);
        }
        if !record.notes.is_empty() {
            out.field("notes", &record.notes);
        }
        if !d.comments.is_empty() {
            out.field("comments", &d.comments);
        }
        if d.revisions.iter().any(Option::is_some) {
            out.key("revisions");
            out.open(b'[');
            for revision in d.revisions.iter().flatten() {
                out.item();
                out.value(revision);
            }
            out.close(b']');
        }
        if d.drawings.iter().any(|x| x.picture) {
            out.key("pictures");
            out.open(b'[');
            for x in d.drawings.iter().filter(|x| x.picture) {
                out.item();
                picture(x, out);
            }
            out.close(b']');
        }
        if d.drawings.iter().any(|x| !x.picture) {
            out.key("drawings");
            out.open(b'[');
            for x in d.drawings.iter().filter(|x| !x.picture) {
                out.item();
                drawing(x, out);
            }
            out.close(b']');
        }
        if !d.controls.is_empty() {
            out.key("controls");
            out.open(b'[');
            for (id, kind) in &d.controls {
                out.item();
                out.open(b'{');
                out.field("id", id);
                out.field("kind", kind);
                out.close(b'}');
            }
            out.close(b']');
        }
        if !d.fields.is_empty() {
            out.key("fields");
            out.open(b'[');
            for (instruction, result) in &d.fields {
                out.item();
                out.open(b'{');
                out.field("instruction", instruction);
                out.field("result", result);
                out.close(b'}');
            }
            out.close(b']');
        }
    }

    fn run(&mut self, run: &RunRecord, base: &EffectiveRun) {
        self.out.open(b'{');
        self.out.field("t", &run.text);
        if let Some(style) = run.style.as_deref().filter(|s| !s.is_empty()) {
            self.out.field("style", style);
            let docx = self.docx;
            let ids = self.style_ids.entry(style.to_owned()).or_insert_with(|| {
                docx.styles()
                    .iter()
                    .filter(|s| ooxml_word_model::docx::style_name(s) == Some(style))
                    .map(|s| ooxml_word_model::docx::style_id(s).to_owned())
                    .collect()
            });
            for id in ids.iter() {
                if !self.used_styles.contains(id) {
                    self.used_styles.insert(id.clone());
                }
            }
        }
        if !run.direct.is_empty() {
            self.out.field("direct", &run.direct);
        }
        for ((key, value), (_, baseline)) in run_fields(&run.effective).into_iter().zip(run_fields(base)) {
            if value != baseline {
                self.out.field(key, &value);
            }
        }
        if let Some(revision) = &run.revision {
            self.out.field("rev", revision);
        }
        self.out.close(b'}');
    }

    fn table(&mut self, reader: &mut Reader<'_>, record: &TableRecord) {
        self.tables
            .push((record.part.clone(), record.path.clone(), record.id.clone()));
        if let Some(style) = ooxml_word_model::docx::find_path(&record.element, &["tblPr", "tblStyle"]) {
            self.used_styles
                .insert(style.attribute(Some(W), "val").unwrap_or("").to_owned());
        }
        let out = &mut self.out;
        out.open(b'{');
        out.field("type", "table");
        out.field("id", &record.id);
        if !record.joins.is_empty() {
            out.field("joins", &record.joins);
        }
        out.field("story", &story_of(self.docx, &record.part));
        out.field("style", &record.style_name);
        out.field("columns", &record.columns);
        out.field("header_rows", &record.header_rows);
        out.key("rows");
        out.open(b'[');
        // resolved at the first cell, once for all
        let resolved = OnceCell::new();
        for line in &record.rows {
            self.out.item();
            self.out.open(b'[');
            for cell in line {
                self.out.item();
                self.out.open(b'{');
                self.out.field("id", &cell.id);
                self.out.field("row", &cell.row);
                self.out.field("column", &cell.column);
                self.out.field("row_span", &cell.row_span);
                self.out.field("column_span", &cell.column_span);
                let props = resolved.get_or_init(|| ResolvedCells::of(reader, record));
                let props = props.as_ref().and_then(|r| r.properties(cell));
                self.cell_colours(reader, record, cell, props);
                self.out.key("blocks");
                let within = InCell {
                    style: &record.table_style,
                    as_read: true,
                };
                self.blocks(reader, &cell.records, Some(within));
                self.out.close(b'}');
            }
            self.out.close(b']');
        }
        self.out.close(b']');
        self.place(&record.id, &[]);
        self.out.close(b'}');
    }

    /// A cell's `fill` as drawn and `text_color` (docx-agent's `cell_colours`).
    fn cell_colours(&mut self, reader: &Reader<'_>, table: &TableRecord, cell: &CellRecord, props: Option<&Props>) {
        let Some(props) = props else {
            return;
        };
        let shd = props.get("shd");
        let fill = shading(shd);
        let formatting = reader.shared().formatting();
        // the topmost shading decides, a highlight never (probe C1)
        let drawn = |resolved: &Props, paragraph: Option<&str>| -> String {
            if let Some(colour) = colour(resolved.get("color")) {
                return colour.to_uppercase();
            }
            let run = shading(resolved.get("shd"));
            let white = match run.as_deref().or(paragraph) {
                Some(fill) => white_on(fill),
                None => fill.as_deref().is_some_and(white_on),
            };
            if white { "FFFFFF" } else { "000000" }.to_owned()
        };
        let mut colours: Vec<String> = Vec::new();
        let mut first: Option<(&ParagraphRecord, Option<Cell>)> = None;
        for record in &cell.records {
            let Record::Paragraph(p) = record else { continue };
            let Some(last) = p.elements.last() else { continue };
            let within = InCell {
                style: &table.table_style,
                as_read: true,
            };
            let here = within.of(reader, p, last);
            if first.is_none() {
                first = Some((p, here.clone()));
            }
            let shaded = shading(formatting.paragraph(&last.element, here.as_ref()).resolved.get("shd"));
            for run in &p.detail.runs {
                if !run.text.is_empty() && !run.effective.hidden {
                    let value = drawn(&run.effective.resolved, shaded.as_deref());
                    if !colours.contains(&value) {
                        colours.push(value);
                    }
                }
            }
        }
        if colours.is_empty() {
            if let Some((p, here)) = first {
                if let Some(last) = p.elements.last() {
                    let shaded = shading(formatting.paragraph(&last.element, here.as_ref()).resolved.get("shd"));
                    let base = formatting.run(&last.element, None, 'a', here.as_ref());
                    colours.push(drawn(&base.resolved, shaded.as_deref()));
                }
            }
        }
        self.out.field("fill", &fill.map(|f| f.to_uppercase()));
        match colours.as_slice() {
            [one] => self.out.field("text_color", one),
            [] => {}
            _ => {
                self.out.field("text_color", "mixed");
                self.out.field("text_colors", &colours);
            }
        }
    }
}

/// The paragraph whose properties a record's formatting reads: its last element, but for a
/// paragraph of a story (not a cell's: Accept All joins those across cell ends) whose mark the
/// final view deletes with nothing after it to join, which has no properties of its own there (the layout model's
/// `following_properties`: the story's next paragraph's, none at its end).
fn properties_owner(reader: &Reader<'_>, record: &ParagraphRecord, last: &Placed) -> Arc<Element> {
    let removed = ooxml_word_model::docx::find_path(&last.element, &["pPr", "rPr"]).is_some_and(|mark| {
        mark.child_elements()
            .any(|c| c.name().is(Some(W), "del") || c.name().is(Some(W), "moveFrom"))
    });
    let at_end = || {
        let Some(part) = reader.docx().part(&record.part) else {
            return false;
        };
        let Some((k, parent)) = last.path.split_last() else {
            return false;
        };
        let Some(container) = ooxml_word_model::docx::at_path(part.root(), parent) else {
            return false;
        };
        !container
            .children()
            .iter()
            .skip(*k as usize + 1)
            .any(|n| matches!(n, Node::Element(e) if ["p", "tbl", "sdt"].iter().any(|t| e.name().is(Some(W), t))))
    };
    // A block of the body (`w:document/w:body/w:p`) or of a header's or footer's root.
    let story_level = last.path.len() <= 2;
    if !(removed && story_level && at_end()) {
        return Arc::clone(&last.element);
    }
    let kept: Vec<Node> = last
        .element
        .children()
        .iter()
        .filter(|n| !matches!(n, Node::Element(e) if e.name().is(Some(W), "pPr")))
        .cloned()
        .collect();
    Arc::new(last.element.with_children(Children::from_vec(kept)))
}

/// A table's cells as the layout model resolves them, the table resolved once for all of them
/// (round 70 B1: resolved per cell, a table cost its cells squared). `None` for a table in a
/// text box, or one the layout model does not read.
struct ResolvedCells {
    facts: Arc<TableFacts>,
    key: BlockKey,
    resolved: ResolvedTable,
}

impl ResolvedCells {
    fn of(reader: &Reader<'_>, table: &TableRecord) -> Option<ResolvedCells> {
        let part = reader.docx().part(&table.part)?;
        // the outermost table holding it (itself at the latest), as a cell's place finds it
        let top = (1..=table.path.len()).find_map(|n| part.ids.table_head_at(table.path.get(..n)?))?;
        if in_text_box(part.root(), &table.path) {
            return None;
        }
        let facts = reader.shared().table_facts_at(reader.docx(), &table.part, &top.path)?;
        let key = key_at(part, &table.path)?;
        let resolved = facts
            .table_keyed(key)?
            .resolved(&reader.shared().formatting().sources());
        #[cfg(test)]
        tests::RESOLVED.with(|n| n.set(n.get() + 1));
        Some(ResolvedCells { facts, key, resolved })
    }

    /// The resolved properties of `cell`, one of the table's.
    fn properties(&self, cell: &CellRecord) -> Option<&Props> {
        let own = self.facts.table_keyed(self.key)?;
        let (row, place) = (u32::try_from(cell.row).ok()?, u32::try_from(cell.cell).ok()?);
        own.cell_properties(&self.resolved, row, place)
    }
}

fn in_text_box(root: &Arc<Element>, path: &[u32]) -> bool {
    let mut node = Arc::clone(root);
    for k in path {
        let Some(next) = node.children().get(*k as usize).and_then(Node::as_element).cloned() else {
            return false;
        };
        if next.name().is(Some(W), "txbxContent") {
            return true;
        }
        node = next;
    }
    false
}

/// docx2svg's `_color`: a six-digit hex colour, else none.
fn colour(value: Option<&PropValue>) -> Option<String> {
    let text = value.and_then(PropValue::str)?;
    (text != "auto" && text.len() == 6 && text.chars().all(|c| c.is_ascii_hexdigit())).then(|| text.to_owned())
}

/// docx2svg's `_shading`: a shading's fill, none for `nil` or no colour.
fn shading(value: Option<&PropValue>) -> Option<String> {
    let PropValue::Shading(s) = value? else { return None };
    if s.kind.as_deref() == Some("nil") {
        return None;
    }
    let fill = s.fill.as_deref()?;
    (fill != "auto" && fill.len() == 6 && fill.chars().all(|c| c.is_ascii_hexdigit())).then(|| fill.to_owned())
}

fn story_of(docx: &Docx, part: &str) -> String {
    docx.part(part).map(|p| p.story.clone()).unwrap_or_default()
}

/// The characters of a paragraph's text an outline shows.
const HEAD_CHARS: usize = 48;

/// The head of `text`: its first [`HEAD_CHARS`] characters, `…` after them where it is cut.
fn text_head(text: &str) -> std::borrow::Cow<'_, str> {
    match text.char_indices().nth(HEAD_CHARS) {
        Some((at, _)) => format!("{}…", text.get(..at).unwrap_or(text)).into(),
        None => text.into(),
    }
}

/// A paragraph's keys up to its text: what it is, its style, construct, level and list.
fn head(record: &ParagraphRecord, out: &mut Out) {
    out.open(b'{');
    out.field("type", "paragraph");
    out.field("id", &record.id);
    if !record.joins.is_empty() {
        out.field("joins", &record.joins);
    }
    out.field("story", &record.story);
    out.field("style", &record.style_name);
    out.field("markdown", construct(record.kind));
    match record.kind {
        Kind::Heading => out.field("level", &record.level),
        Kind::Bullet | Kind::Ordered => out.field("level", &(record.level + 1)),
        _ => {}
    }
    if let Some(member) = &record.membership {
        out.key("list");
        out.open(b'{');
        out.field("num_id", &member.num_id);
        out.field("level", &member.level);
        out.field("format", &member.format);
        out.field("label", &record.label);
        out.field("number", &record.number);
        out.field("from_style", &member.from_style);
        out.close(b'}');
    }
    out.field("t", &record.text);
}

/// A paragraph's formatting and its runs' baseline, as `effective` shows them.
fn effective(base: &EffectiveRun, para: &EffectiveParagraph, out: &mut Out) {
    out.open(b'{');
    out.field("font", &base.font);
    out.field("sz", &float(base.size));
    out.field("color", &base.color);
    out.field("b", &base.bold);
    out.field("i", &base.italic);
    out.field("alignment", &para.alignment);
    out.key("indent");
    out.open(b'{');
    out.field("left", &float(para.indent_left));
    out.field("right", &float(para.indent_right));
    out.field("first_line", &float(para.first_line));
    out.field("hanging", &float(para.hanging));
    out.close(b'}');
    out.key("spacing");
    out.open(b'{');
    out.field("before", &float(para.space_before));
    out.field("after", &float(para.space_after));
    out.field("line", &para.line_spacing.map(float));
    out.field("rule", &para.line_rule);
    out.close(b'}');
    out.field("keep_with_next", &para.keep_with_next);
    out.field("keep_lines", &para.keep_together);
    out.field("page_break_before", &para.page_break_before);
    out.field("outline_level", &para.outline_level);
    out.close(b'}');
}

fn picture(d: &DrawingRecord, out: &mut Out) {
    out.open(b'{');
    out.field("id", &d.id);
    out.field("name", &d.name);
    out.field("alt", &d.alt);
    out.field("floating", &d.floating);
    out.field("size", &d.size.map(|(w, h)| [float(w), float(h)]));
    out.close(b'}');
}

fn drawing(d: &DrawingRecord, out: &mut Out) {
    out.open(b'{');
    out.field("id", &d.id);
    out.field("kind", d.kind);
    out.field("name", &d.name);
    out.field("alt", &d.alt);
    out.field("floating", &d.floating);
    if let Some(graphic) = &d.graphic {
        out.field(graphic.names().0, &graphic.json());
    }
    if let Some(members) = &d.members {
        out.key("members");
        out.open(b'[');
        for m in members {
            out.item();
            out.open(b'{');
            out.field("id", &m.id);
            out.field("kind", m.kind);
            out.field("name", &m.name);
            if let Some(graphic) = &m.graphic {
                out.field(graphic.names().0, &graphic.json());
            }
            out.close(b'}');
        }
        out.close(b']');
    }
    out.close(b'}');
}

/// What new text written over the paragraph gets where it differs from `base` (its first
/// run of text's formatting, else its mark's), docx-agent's `new_text`: written as the
/// paragraph's `new_text` where anything differs.
fn new_text(reader: &Reader<'_>, paragraph: &Element, base: &EffectiveRun, cell: Option<&Cell>, out: &mut Out) {
    let formatting = reader.shared().formatting();
    let got = match first_text_run(paragraph) {
        Some(run) => formatting.run(paragraph, Some(&run), 'a', cell),
        None => {
            let Some(mark) = ooxml_word_model::docx::find_path(paragraph, &["pPr", "rPr"]) else {
                return;
            };
            let kept: Vec<Node> = mark
                .children()
                .iter()
                .filter(|n| match n {
                    Node::Element(e) => !["ins", "del", "moveFrom", "moveTo", "rPrChange"]
                        .iter()
                        .any(|t| e.name().is(Some(W), t)),
                    _ => false,
                })
                .cloned()
                .collect();
            if kept.is_empty() {
                return;
            }
            let properties = mark.with_children(Children::from_vec(kept));
            formatting.run_properties(paragraph, Some(&properties), 'a', cell)
        }
    };
    let pairs = [
        (
            "font",
            Field::Text(got.font.as_deref()),
            Field::Text(base.font.as_deref()),
        ),
        ("sz", Field::Number(float(got.size)), Field::Number(float(base.size))),
        ("color", Field::Text(Some(&got.color)), Field::Text(Some(&base.color))),
        ("b", Field::Bool(got.bold), Field::Bool(base.bold)),
        ("i", Field::Bool(got.italic), Field::Bool(base.italic)),
    ];
    let mut open = false;
    for (key, value, baseline) in pairs {
        if value != baseline {
            if !open {
                out.key("new_text");
                out.open(b'{');
                open = true;
            }
            out.field(key, &value);
        }
    }
    if open {
        out.close(b'}');
    }
}

/// The paragraph's first run that shows text: a `w:t`, not in a deletion, a move's source,
/// a nested paragraph or a text box.
fn first_text_run(paragraph: &Element) -> Option<Arc<Element>> {
    fn walk(node: &Element) -> Option<Arc<Element>> {
        for child in node.child_elements() {
            if child.name().is(Some(W), "r") {
                if child.find(Some(W), "t").is_some() {
                    return Some(Arc::clone(child));
                }
                // A run's own descendants hold no shown run of this paragraph.
                continue;
            }
            if ["moveFrom", "del", "p", "txbxContent"]
                .iter()
                .any(|t| child.name().is(Some(W), t))
            {
                continue;
            }
            if let Some(found) = walk(child) {
                return Some(found);
            }
        }
        None
    }
    walk(paragraph)
}

#[cfg(test)]
mod tests {
    use crate::{word_inspect, Version, WordInspect};
    use ooxml_base::{Cancel, Limits};
    use ooxml_opc::Package;
    use ooxml_zip::{Method, NewEntry, Writer};
    use std::cell::Cell;
    use std::sync::Arc;

    thread_local! {
        /// Tables resolved for their cells on this thread.
        pub(super) static RESOLVED: Cell<usize> = const { Cell::new(0) };
    }

    struct Never;

    impl Cancel for Never {
        fn is_cancelled(&self) -> bool {
            false
        }
    }

    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";

    /// A made-up document of one table of `rows` × `columns` cells, each shaded.
    fn package(rows: usize, columns: usize) -> Package {
        let grid = "<w:gridCol w:w=\"1000\"/>".repeat(columns);
        let cell = r#"<w:tc><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="1F3864"/></w:tcPr><w:p><w:r><w:t>x</w:t></w:r></w:p></w:tc>"#;
        let table: String = (0..rows)
            .map(|_| format!("<w:tr>{}</w:tr>", cell.repeat(columns)))
            .collect();
        let body = format!(
            r#"<w:document xmlns:w="{W}"><w:body><w:p><w:r><w:t>Before</w:t></w:r></w:p><w:tbl><w:tblGrid>{grid}</w:tblGrid>{table}</w:tbl><w:p/></w:body></w:document>"#
        );
        let parts = [
            ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_owned()),
            ("_rels/.rels", format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}" Target="word/document.xml"/></Relationships>"#)),
            ("word/document.xml", body),
        ];
        let mut zip = Writer::new();
        for (name, data) in parts {
            let entry = NewEntry {
                name: name.to_owned(),
                method: Method::Deflated,
                dos_time: 0,
                dos_date: 33,
                external_attr: 0,
                create_system: 3,
            };
            zip.add(&entry, data.as_bytes()).unwrap();
        }
        Package::open(Arc::from(zip.finish(b"").unwrap()), &Limits::default()).unwrap()
    }

    #[test]
    fn a_table_is_resolved_once_for_all_its_cells() {
        let (rows, columns) = (7, 5);
        let doc =
            ooxml_word_edit::WordDoc::open(package(rows, columns), Arc::new(ooxml_derive::Limit::new(usize::MAX)))
                .unwrap();
        let version = Version::new("a.docx", doc.package(), 1).with_word(Some(&doc));
        let args = WordInspect {
            doc: "d1".into(),
            target: "body".into(),
            layout: None,
            detail: None,
            cursor: None,
        };
        RESOLVED.with(|n| n.set(0));
        let data = word_inspect(&args, &version, &Never).unwrap().data.unwrap();
        // the reply is written straight from the records, never built as a JSON tree
        assert!(matches!(data, ooxml_tools::Data::Written(_)));
        let reply = data.into_value();
        assert_eq!(RESOLVED.with(Cell::get), 1, "one table, resolved once");
        // and every cell still has its resolved fill
        let text = reply.to_string();
        assert_eq!(text.matches(r#""fill":"1F3864""#).count(), rows * columns, "{text}");
    }
}
