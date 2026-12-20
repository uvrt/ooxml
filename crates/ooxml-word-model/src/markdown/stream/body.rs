//! Owns: the main part's body read from a stream, block by block, as Markdown text: the
//! descent through `w:body`, block-level content controls and custom XML; one `w:p` built
//! at a time, at the place (path) a whole reading gives it; paragraphs joined where the
//! final view removes their marks; lists and quotes written as their items come, with only
//! the state their lines need; the places of picture and embedded-object markers in the
//! text (a picture's `![`, or its `<img` in a table written as HTML).
//!
//! A table is read whole where its XML is at most [`table::TABLE_HOLD`], else in row windows
//! ([`table`]). After the body: the headers and footers, each under its label line, the note
//! definitions, and -- asked for -- the comments ([`super::stories`]).
//!
//! Must not: hold more of the body than the block being read (paragraphs whose deleted
//! marks join them are held until they end; a run of code-block paragraphs up to
//! [`CODE_HOLD`]; a table up to [`table::TABLE_HOLD`], or a window of its rows), nor more
//! of its Markdown than one call gives (a table read in windows gives one window's).

mod table;

pub(crate) use table::TABLE_HOLD;

use super::source::StreamSource;
use super::stories::{Anchors, Sections};
use super::Counters;
use crate::ids::W;
use crate::markdown::model::{Block, Inline};
use crate::markdown::read::{
    build, code_text, note_blocks, paragraph_blocks, Kind, ListPlan, ListStep, ParagraphRecord, Placed, Reading, Record,
};
use crate::markdown::render::{closes_fence, code_fence, BlockWriter, ListLines, QuoteLines};
use crate::view::View;
use ooxml_base::supply::{Asks, Described};
use ooxml_markdown::supply::{Frame as Framed, Lines, Pieces, Slot};
use ooxml_xml::{Atom, Head, NamespaceDecl, QName, Scan, Tag, Token, XmlError};
use std::sync::Arc;

/// What is read next once the body has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Body,
    /// The header or footer at this place among the stories' next.
    Headers(usize),
    /// The note definition at this place in the notes' numbers next.
    Notes(usize),
    Comments,
    Done,
}

/// The most text of a run of code-block paragraphs held before its fence is written, in
/// bytes: a run up to this size is written as a whole reading writes it; past it, its fence
/// is the one the text held needs, and its lines are written as they come.
pub(crate) const CODE_HOLD: usize = 1 << 20;

/// What a container of the body's descent is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Frame {
    /// `w:document`.
    Document,
    /// `w:body`, a block-level `w:sdtContent` or `w:customXml`: blocks are read in it.
    Blocks,
    /// A block-level `w:sdt`: its first `w:sdtContent` is read.
    Control { content_seen: bool },
}

/// An open container: what it is, its place, its children counted so far.
#[derive(Debug)]
struct Open {
    frame: Frame,
    path: Vec<u32>,
    children: u32,
}

/// The run of like paragraphs being written.
enum Group {
    None,
    List {
        plan: ListPlan,
        lines: ListLines,
        written: usize,
    },
    Quote {
        lines: QuoteLines,
        written: usize,
    },
    /// A code block's text, held (its fence needs it all) up to [`CODE_HOLD`].
    Code(String),
    /// A code block past [`CODE_HOLD`]: its fence written, its lines written as they come.
    CodeLines {
        fence: String,
        written: usize,
    },
}

/// The body read from `scan`, a block at a time.
pub(crate) struct Body<'r> {
    scan: Scan<'r>,
    open: Vec<Open>,
    reading: Reading<StreamSource>,
    part: String,
    /// Paragraphs whose marks the final view removes: they join the next one.
    pending: Vec<Placed>,
    /// The XML bytes of the pending paragraphs.
    pending_bytes: usize,
    group: Group,
    /// The last top-level list written, where it is the last block (numbered, alternate).
    last_list: Option<(bool, bool)>,
    writer: BlockWriter,
    /// Characters written so far.
    written: usize,
    /// Pictures and embedded objects whose markers are not yet placed.
    placed: (usize, usize),
    pub(crate) counters: Counters,
    phase: Phase,
    /// The most XML of a table held whole.
    pub(crate) table_hold: usize,
    /// The sections met, for the headers' and footers' label lines.
    sections: Sections,
    /// The comments' anchors, where the comments are asked for.
    anchors: Option<Anchors>,
    /// The notes in the order of their numbers, once the body and its headers are read.
    notes: Vec<(String, String)>,
    /// A table read in windows, between two of them: the next call reads its rows on.
    table: Option<table::TableRead>,
    /// The records whose descriptions are asked for (none by default).
    pub(crate) asks: Asks,
    /// Where asked: the blocks ended in the piece being written (the byte after each, in
    /// the piece) and how a description after each is framed.
    ends: Vec<(usize, Framed)>,
    /// Where asked: the descriptions the piece being written asks for, in marker order.
    slots: Vec<Slot>,
    /// Where asked: the tables closed in the piece being written (the byte after each, in
    /// the piece).
    closes: Vec<usize>,
    /// Where asked: the markers in the cells of the table being written, not yet closed
    /// (each with its byte in the piece; `None` where it was in an earlier piece).
    in_cells: Vec<(Described, usize, Option<usize>)>,
}

impl<'r> Body<'r> {
    pub(crate) fn new(scan: Scan<'r>, reading: Reading<StreamSource>, part: String, comments: bool) -> Body<'r> {
        Body {
            scan,
            open: Vec::new(),
            reading,
            part,
            pending: Vec::new(),
            pending_bytes: 0,
            group: Group::None,
            last_list: None,
            writer: BlockWriter::default(),
            written: 0,
            placed: (0, 0),
            counters: Counters::default(),
            phase: Phase::Body,
            table_hold: TABLE_HOLD,
            sections: Sections::default(),
            anchors: comments.then(Anchors::default),
            notes: Vec::new(),
            table: None,
            asks: Asks::default(),
            ends: Vec::new(),
            slots: Vec::new(),
            closes: Vec::new(),
            in_cells: Vec::new(),
        }
    }

    /// The part read.
    pub(crate) fn part(&self) -> &str {
        &self.part
    }

    /// The reading's source (the records met).
    pub(crate) fn source(&self) -> &StreamSource {
        self.reading.source()
    }

    /// The next piece of Markdown (possibly empty); `None` once the body is read.
    pub(crate) fn next_text(&mut self) -> Result<Option<String>, XmlError> {
        self.ends.clear();
        self.closes.clear();
        self.in_cells.iter_mut().for_each(|(_, _, at)| *at = None);
        match self.phase {
            Phase::Body => {}
            Phase::Done => return Ok(None),
            _ => return Ok(Some(self.next_story())),
        }
        let mut out = String::new();
        if let Some(table) = self.table.take() {
            self.table_rows(table, &mut out)?;
            self.counters.window_peak = self.scan.window_peak().unwrap_or(0);
            return Ok(Some(out));
        }
        let token = match self.scan.next()? {
            None => None,
            Some(Token::Start(tag)) => {
                let in_w = tag.name().namespace() == Some(W);
                let local = tag.name().local().to_owned();
                let head = (in_w && local == "tbl").then(|| head_of(&tag));
                Some((in_w, local, head))
            }
            Some(Token::End) => {
                if let Some(closed) = self.open.pop() {
                    match closed.frame {
                        Frame::Control { .. } => self.break_group(&mut out),
                        Frame::Blocks if self.open.last().is_some_and(|o| o.frame == Frame::Document) => {
                            self.end_body(&mut out);
                        }
                        _ => {}
                    }
                }
                self.counters.window_peak = self.scan.window_peak().unwrap_or(0);
                return Ok(Some(out));
            }
            Some(_) => {
                if let Some(top) = self.open.last_mut() {
                    top.children += 1;
                }
                return Ok(Some(out));
            }
        };
        let Some((in_w, local, head)) = token else {
            self.end_body(&mut out);
            return Ok(Some(out));
        };
        let (frame, path) = match self.open.last_mut() {
            None => {
                self.open.push(Open {
                    frame: Frame::Document,
                    path: Vec::new(),
                    children: 0,
                });
                return Ok(Some(out));
            }
            Some(top) => {
                let mut path = top.path.clone();
                path.push(top.children);
                top.children += 1;
                (top.frame, path)
            }
        };
        let name = if in_w { local.as_str() } else { "" };
        self.start(frame, name, path, head, &mut out)?;
        self.counters.window_peak = self.scan.window_peak().unwrap_or(0);
        Ok(Some(out))
    }

    /// The start of the element `name` (a WordprocessingML name; `""` for another) at
    /// `path`, in a container of kind `frame`: entered, read, or passed.
    fn start(
        &mut self,
        frame: Frame,
        name: &str,
        path: Vec<u32>,
        head: Option<Head>,
        out: &mut String,
    ) -> Result<(), XmlError> {
        match (frame, name) {
            (Frame::Document, "body") | (Frame::Blocks, "customXml") => self.enter(Frame::Blocks, path),
            (Frame::Control { content_seen: false }, "sdtContent") => {
                if let Some(Open {
                    frame: Frame::Control { content_seen },
                    ..
                }) = self.open.last_mut()
                {
                    *content_seen = true;
                }
                self.enter(Frame::Blocks, path);
            }
            (Frame::Blocks, "p") => {
                let at = self.scan.offset();
                let element = Arc::new(self.scan.element()?);
                let size = self.scan.offset().saturating_sub(at);
                self.paragraph(
                    Placed {
                        element,
                        path: path.into_boxed_slice(),
                    },
                    size,
                    out,
                );
            }
            (Frame::Blocks, "tbl") => {
                let head = head.unwrap_or_else(|| Head {
                    name: Arc::new(QName::new(Some("w"), "tbl", Some(W))),
                    namespaces: Box::default(),
                    attributes: Box::default(),
                });
                self.table(head, path, out)?;
            }
            (Frame::Blocks, "sectPr") => {
                let properties = self.scan.element()?;
                self.sections.section(&properties);
            }
            (Frame::Blocks, "sdt") => {
                self.break_group(out);
                self.enter(Frame::Control { content_seen: false }, path);
            }
            _ => self.scan.skip()?,
        }
        Ok(())
    }

    fn enter(&mut self, frame: Frame, path: Vec<u32>) {
        self.open.push(Open {
            frame,
            path,
            children: 0,
        });
    }

    /// A paragraph of the body: joined to the next where the view removes its mark.
    fn paragraph(&mut self, placed: Placed, size: usize, out: &mut String) {
        self.counters.paragraphs += 1;
        if let Some(properties) = crate::docx::find_path(&placed.element, &["pPr", "sectPr"]) {
            self.sections.section(properties);
        }
        if let Some(anchors) = self.anchors.as_mut() {
            anchors.block(&placed.element);
        }
        let removed = View::Final.removes_mark(&placed.element);
        self.pending.push(placed);
        self.pending_bytes += size;
        self.counters.largest_block = self.counters.largest_block.max(self.pending_bytes);
        if !removed {
            self.pending_bytes = 0;
            let elements = std::mem::take(&mut self.pending);
            self.record(elements, out);
        }
    }

    /// The body ends: the paragraphs still joining are one.
    fn end_body(&mut self, out: &mut String) {
        if !self.pending.is_empty() {
            self.pending_bytes = 0;
            let elements = std::mem::take(&mut self.pending);
            self.record(elements, out);
        }
        self.break_group(out);
        self.reading.source_mut().end_story();
        self.phase = Phase::Headers(0);
    }

    /// The next piece of the stories after the body: a header or footer under its label
    /// line, a note's definition, the comments; the end.
    fn next_story(&mut self) -> String {
        let mut out = String::new();
        let stories = Arc::clone(self.reading.source().stories());
        match self.phase {
            Phase::Headers(k) => match stories.headers.get(k) {
                Some(story) => {
                    let label = self.sections.label(story, &self.reading.source().side().rels);
                    self.block(&Block::Paragraph(vec![Inline::text(label)]), &mut out);
                    let placed = Placed {
                        element: Arc::clone(&story.root),
                        path: Box::default(),
                    };
                    if let Some(anchors) = self.anchors.as_mut() {
                        anchors.read(&story.root);
                    }
                    let start = out.len();
                    self.reading
                        .source_mut()
                        .set_block(&story.part, vec![placed.clone()], None);
                    let records = self.reading.container(&story.part, &placed);
                    let blocks = build(&mut self.reading, &records, false);
                    for block in &blocks {
                        self.block(block, &mut out);
                    }
                    self.reading.source_mut().end_story();
                    self.place_markers(&out, start);
                    self.phase = Phase::Headers(k + 1);
                }
                None => {
                    // every note is defined: those not referenced numbered after the others
                    for note in &stories.notes {
                        self.reading.source().number(note.prefix, &note.id);
                    }
                    self.notes = self.reading.source().numbered();
                    self.phase = Phase::Notes(0);
                }
            },
            Phase::Notes(k) => {
                let key = self.notes.get(k).cloned();
                let note = key.and_then(|(prefix, id)| stories.notes.iter().find(|n| n.prefix == prefix && n.id == id));
                match note {
                    Some(note) => {
                        if let Some(anchors) = self.anchors.as_mut() {
                            anchors.read(&note.element.element);
                        }
                        let start = out.len();
                        self.reading
                            .source_mut()
                            .set_block(&note.part, vec![note.element.clone()], None);
                        let (blocks, _) = note_blocks(&mut self.reading, &note.part, &note.element);
                        let label = self.reading.source().number(note.prefix, &note.id).to_string();
                        self.block(&Block::Footnote(label, blocks), &mut out);
                        self.reading.source_mut().end_story();
                        self.place_markers(&out, start);
                        self.phase = Phase::Notes(k + 1);
                    }
                    None => self.phase = Phase::Comments,
                }
            }
            Phase::Comments => {
                if let Some(anchors) = &self.anchors {
                    for block in &stories.comment_blocks(anchors) {
                        self.block(block, &mut out);
                    }
                }
                let end = self.writer.finish();
                self.emit(end, &mut out);
                self.reading.source_mut().end_story();
                self.reading.source_mut().set_current(Vec::new());
                self.phase = Phase::Done;
            }
            Phase::Body | Phase::Done => {}
        }
        out
    }

    /// The record of `elements` (one paragraph in the view), written.
    fn record(&mut self, elements: Vec<Placed>, out: &mut String) {
        self.reading.source_mut().set_current(elements.clone());
        let mut record = self.reading.paragraph(&self.part, elements, None);
        let start = out.len();
        match record.kind {
            Kind::Bullet | Kind::Ordered => {
                self.list_item(&mut record, out);
                if let Group::List { lines, .. } = &self.group {
                    let indent = lines.continuation();
                    self.ended(out, Framed::Block(Lines::Indent(indent)));
                }
            }
            Kind::Quote => {
                if !matches!(self.group, Group::Quote { .. }) {
                    self.break_group(out);
                    self.writer.begin_block();
                    self.group = Group::Quote {
                        lines: QuoteLines::default(),
                        written: 0,
                    };
                }
                let mut lines = Vec::new();
                let blocks = paragraph_blocks(&mut self.reading, &mut record, false);
                if let Group::Quote { lines: quote, written } = &mut self.group {
                    for block in &blocks {
                        quote.block(block, &mut lines);
                    }
                    *written += lines.len();
                }
                self.lines(lines, out);
                self.ended(out, Framed::Block(Lines::Quote));
            }
            Kind::Code => {
                let mut text = code_text(&record);
                text.push('\n');
                self.code(text, out);
            }
            _ => {
                self.break_group(out);
                let blocks = build(&mut self.reading, &[Record::Paragraph(Box::new(record))], false);
                for block in &blocks {
                    self.block(block, out);
                }
            }
        }
        self.reading.source_mut().set_current(Vec::new());
        self.place_markers(out, start);
    }

    /// A code-block paragraph's `text` (its lines, each ended): held while the run's text is
    /// at most [`CODE_HOLD`]; past it, the fence the text held needs is written with it, and
    /// later lines are written as they come. A later line that would close that fence closes
    /// the block, and a block with a longer fence goes on from it.
    fn code(&mut self, text: String, out: &mut String) {
        if !matches!(self.group, Group::Code(_) | Group::CodeLines { .. }) {
            self.break_group(out);
            self.group = Group::Code(String::new());
        }
        let (mut fence, mut written, text) = match &mut self.group {
            Group::Code(held) => {
                held.push_str(&text);
                self.counters.code_held = self.counters.code_held.max(held.len());
                if held.len() <= CODE_HOLD {
                    return;
                }
                let held = std::mem::take(held);
                let fence = code_fence(&held);
                self.writer.begin_block();
                self.lines(vec![fence.clone()], out);
                (fence, 1, held)
            }
            Group::CodeLines { fence, written } => (std::mem::take(fence), *written, text),
            _ => return,
        };
        let mut lines = Vec::new();
        for line in text.strip_suffix('\n').unwrap_or(&text).split('\n') {
            if closes_fence(line, &fence) {
                lines.push(fence);
                written += lines.len();
                self.lines(std::mem::take(&mut lines), out);
                self.writer.end_block(written);
                fence = code_fence(line);
                self.writer.begin_block();
                lines.push(fence.clone());
                written = 0;
            }
            lines.push(line.to_owned());
        }
        written += lines.len();
        self.lines(lines, out);
        self.group = Group::CodeLines { fence, written };
    }

    /// A list paragraph: the steps that place it, its item's lines written.
    fn list_item(&mut self, record: &mut ParagraphRecord, out: &mut String) {
        if !matches!(self.group, Group::List { .. }) {
            self.break_group(out);
            let previous = self.last_list.map(|(ordered, alternate)| {
                Block::List(crate::markdown::model::ListBlock {
                    ordered,
                    start: 1,
                    items: Vec::new(),
                    alternate,
                })
            });
            self.group = Group::List {
                plan: ListPlan::after(previous.as_ref()),
                lines: ListLines::default(),
                written: 0,
            };
        }
        let steps = match &mut self.group {
            Group::List { plan, .. } => plan.place(&self.reading, record),
            _ => return,
        };
        let mut blocks: Option<Vec<Block>> = None;
        for step in steps {
            let mut lines = Vec::new();
            let (mut begin, mut ended) = (false, None);
            if let Group::List {
                lines: list, written, ..
            } = &mut self.group
            {
                match step {
                    ListStep::Close => {
                        list.close(&mut lines);
                        if !list.is_open() {
                            ended = Some(std::mem::take(written) + lines.len());
                        }
                    }
                    ListStep::Open {
                        ordered,
                        start,
                        alternate,
                    } => {
                        begin = !list.is_open();
                        list.open(ordered, start, alternate);
                    }
                    ListStep::Item => {
                        list.item(&mut lines);
                        let item = blocks.get_or_insert_with(|| paragraph_blocks(&mut self.reading, record, true));
                        for block in item.iter() {
                            list.block(block, &mut lines);
                        }
                    }
                }
                if ended.is_none() {
                    *written += lines.len();
                }
            }
            if begin {
                self.writer.begin_block();
            }
            self.lines(lines, out);
            if let Some(total) = ended {
                self.writer.end_block(total);
            }
        }
    }

    /// The run of like paragraphs being written ends.
    fn break_group(&mut self, out: &mut String) {
        match std::mem::replace(&mut self.group, Group::None) {
            Group::None => return,
            Group::List {
                plan,
                mut lines,
                mut written,
            } => {
                let mut tail = Vec::new();
                while lines.is_open() {
                    lines.close(&mut tail);
                }
                written += tail.len();
                self.lines(tail, out);
                self.writer.end_block(written);
                self.last_list = plan.last_top();
                return;
            }
            Group::Quote { written, .. } => self.writer.end_block(written),
            Group::Code(text) => {
                self.block(&Block::Code(text), out);
                return;
            }
            Group::CodeLines { fence, written } => {
                self.lines(vec![fence], out);
                self.writer.end_block(written + 1);
            }
        }
        self.last_list = None;
    }

    /// A block written alone.
    fn block(&mut self, block: &Block, out: &mut String) {
        let text = self.writer.push(block);
        self.emit(text, out);
        let frame = frame_of(block);
        if frame.in_cell() {
            self.closed(out);
        }
        self.ended(out, frame);
        match block {
            Block::Comment(_) => {}
            // a list written whole (a text box's, after its anchor): a list after it parts
            // from it as from a list of the body
            Block::List(list) => self.last_list = Some((list.ordered, list.alternate)),
            _ => self.last_list = None,
        }
    }

    fn lines(&mut self, lines: Vec<String>, out: &mut String) {
        for line in lines {
            let text = self.writer.line(line);
            self.emit(text, out);
        }
    }

    fn emit(&mut self, text: String, out: &mut String) {
        self.written += text.chars().count();
        out.push_str(&text);
    }

    /// Where asked, a block ends at the end of `out`: a description after it is framed so.
    pub(super) fn ended(&mut self, out: &str, frame: Framed) {
        if self.asks.any() {
            self.ends.push((out.len(), frame));
        }
    }

    /// Where asked, a table (an outermost one) closes at the end of `out`: the descriptions
    /// of its cells' markers may be written there.
    pub(super) fn closed(&mut self, out: &str) {
        if self.asks.any() {
            self.closes.push(out.len());
        }
    }

    /// The places of the markers of pictures and embedded objects met since the last call,
    /// found in `out` from `start`, the text written for them (whose end is at
    /// `self.written`). A marker the text does not show (a code block's, a hidden one's)
    /// has none. Where asked, each marker shown asks for its description ([`Slot`]).
    fn place_markers(&mut self, out: &str, start: usize) {
        let text = out.get(start..).unwrap_or_default();
        let base = self.written - text.chars().count();
        let (pictures, objects) = self.placed;
        let found = self.reading.source_mut().found_mut();
        // the markers placed, each with where it starts and ends in `out`
        let mut shown: Vec<Shown> = Vec::new();
        let mut from = 0;
        for picture in found.0.iter_mut().skip(pictures) {
            let needle = format!("]({}", crate::markdown::render::destination(&picture.target));
            let markdown = marker(text, from, &needle, "![");
            // in a table written as HTML: its `<img` (the text's own `<` is escaped there)
            let html = format!("<img src=\"{}\"", ooxml_xml::escape::html(&picture.target));
            let tag = text
                .get(from..)
                .and_then(|rest| rest.find(&html))
                .map(|at| (from + at, from + at + html.len()));
            let first = match (markdown, tag) {
                (Some(a), Some(b)) if b.0 < a.0 => Some((b, true)),
                (Some(a), _) => Some((a, false)),
                (None, b) => b.map(|b| (b, true)),
            };
            if let Some(((at, end), tag)) = first {
                picture.offset = Some(base + text.get(..at).unwrap_or_default().chars().count());
                shown.push(Shown {
                    kind: Described::Picture,
                    ordinal: picture.ordinal,
                    at: start + at,
                    end: marker_end(out, start + end, tag),
                });
                from = end;
            }
        }
        let mut from = 0;
        for object in found.1.iter_mut().skip(objects) {
            let needle = format!("]({}", crate::markdown::render::destination(&object.target));
            if let Some((at, end)) = marker(text, from, &needle, "[Embedded object: ") {
                object.offset = Some(base + text.get(..at).unwrap_or_default().chars().count());
                shown.push(Shown {
                    kind: Described::Embedded,
                    ordinal: object.ordinal,
                    at: start + at,
                    end: marker_end(out, start + end, false),
                });
                from = end;
            }
        }
        self.placed = (found.0.len(), found.1.len());
        self.counters.pictures = found.0.len();
        if !self.asks.any() {
            return;
        }
        shown.sort_by_key(|s| s.at);
        for shown in shown.into_iter().filter(|s| self.asks.asks(s.kind)) {
            let block = self.ends.iter().find(|(e, _)| *e > shown.at).cloned();
            let (block_end, frame) = block.unwrap_or((out.len(), Framed::Block(Lines::Top)));
            let at = if frame.in_cell() {
                self.in_cells.push((shown.kind, shown.ordinal, Some(shown.at)));
                shown.end
            } else {
                block_end
            };
            self.slots.push(Slot {
                kind: shown.kind,
                ordinal: shown.ordinal,
                at,
                marker: shown.at,
                frame,
            });
        }
        self.after_tables();
    }

    /// Each table closed in the piece: a slot after it for each marker in its cells (those
    /// of earlier pieces first), in marker order.
    fn after_tables(&mut self) {
        for &close in &self.closes {
            let (before, after): (Vec<_>, Vec<_>) = std::mem::take(&mut self.in_cells)
                .into_iter()
                .partition(|(_, _, at)| at.is_none_or(|at| at < close));
            self.in_cells = after;
            for (kind, ordinal, _) in before {
                self.slots.push(Slot {
                    kind,
                    ordinal,
                    at: close,
                    marker: close,
                    frame: Framed::AfterTable(Lines::Top),
                });
            }
        }
        self.closes.clear();
    }

    /// The descriptions the piece just written asks for, in marker order (each insertion
    /// point a byte of the piece).
    pub(crate) fn take_slots(&mut self) -> Vec<Slot> {
        std::mem::take(&mut self.slots)
    }

    /// `chars` characters were written at character `at` of the Markdown: the markers from
    /// there on are that much further on.
    pub(crate) fn inserted(&mut self, at: usize, chars: usize) {
        self.written += chars;
        let found = self.reading.source_mut().found_mut();
        let later = |offset: &mut Option<usize>| {
            if let Some(o) = offset.as_mut().filter(|o| **o >= at) {
                *o += chars;
            }
        };
        found.0.iter_mut().for_each(|p| later(&mut p.offset));
        found.1.iter_mut().for_each(|e| later(&mut e.offset));
    }

    /// The characters written so far.
    pub(crate) fn written(&self) -> usize {
        self.written
    }
}

impl Pieces for Body<'_> {
    type Error = XmlError;

    fn next_text(&mut self) -> Result<Option<String>, XmlError> {
        Body::next_text(self)
    }

    fn take_slots(&mut self) -> Vec<Slot> {
        Body::take_slots(self)
    }

    fn written(&self) -> usize {
        Body::written(self)
    }

    fn inserted(&mut self, at: usize, chars: usize) {
        Body::inserted(self, at, chars);
    }

    /// A picture is settled once its caption is known: the paragraph after its own is read
    /// (or its container, or story, has ended).
    fn settled(&self, kind: Described, ordinal: usize) -> bool {
        kind == Described::Embedded || !self.source().caption_pending(ordinal.saturating_sub(1))
    }
}

/// How a description after `block` is framed.
fn frame_of(block: &Block) -> Framed {
    match block {
        Block::Table(_) => Framed::GfmCell,
        Block::Html(text) if text.starts_with("<table") => Framed::HtmlCell,
        Block::Quote(_) => Framed::Block(Lines::Quote),
        Block::Footnote(..) => Framed::Block(Lines::Indent(4)),
        _ => Framed::Block(Lines::Top),
    }
}

/// A marker the text shows: what it is, and where it starts and ends in the piece.
struct Shown {
    kind: Described,
    ordinal: usize,
    at: usize,
    end: usize,
}

/// Where a marker whose link target ends at `end` of `text` ends: past an `<img>`'s `>`
/// (`tag`; its attribute values are escaped, so its first `>` ends it), else past a Markdown
/// marker's title (its `\` and `"` escaped) and `)`.
fn marker_end(text: &str, end: usize, tag: bool) -> usize {
    let rest = text.get(end..).unwrap_or_default();
    if tag {
        return rest.find('>').map_or(text.len(), |k| end + k + 1);
    }
    let mut chars = rest.char_indices();
    let mut quoted = false;
    while let Some((k, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '"' => quoted = !quoted,
            ')' if !quoted => return end + k + 1,
            _ => {}
        }
    }
    text.len()
}

/// Where the marker starting with `opening` and holding `needle` starts in `text` (searched
/// from `from`), and where it ends.
fn marker(text: &str, from: usize, needle: &str, opening: &str) -> Option<(usize, usize)> {
    let rest = text.get(from..)?;
    let at = rest.find(needle)? + from;
    let start = text.get(from..at)?.rfind(opening)? + from;
    Some((start, at + needle.len()))
}

/// A start tag as a head, built by value.
fn head_of(tag: &Tag<'_>) -> Head {
    let name =
        |prefix: Option<&str>, local: &str, namespace: Option<&str>| Arc::new(QName::new(prefix, local, namespace));
    let tag_name = tag.name();
    Head {
        name: name(tag_name.prefix(), tag_name.local(), tag_name.namespace()),
        namespaces: tag
            .namespaces()
            .map(|(prefix, uri)| NamespaceDecl {
                prefix: prefix.map(Atom::from),
                uri: Atom::from(uri),
            })
            .collect(),
        attributes: tag
            .attributes()
            .map(|(n, value)| ooxml_xml::Attribute {
                name: name(n.prefix(), n.local(), n.namespace()),
                value: Atom::from(value),
            })
            .collect(),
    }
}
