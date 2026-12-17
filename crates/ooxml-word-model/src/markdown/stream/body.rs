//! Owns: the main part's body read from a stream, block by block, as Markdown text: the
//! descent through `w:body`, block-level content controls and custom XML; one `w:p` built
//! at a time, at the place (path) a whole reading gives it; paragraphs joined where the
//! final view removes their marks; lists and quotes written as their items come, with only
//! the state their lines need; the places of picture and embedded-object markers in the
//! text.
//!
//! Must not: hold more of the body than the block being read (paragraphs whose deleted
//! marks join them are held until they end; a run of code-block paragraphs up to
//! [`CODE_HOLD`]), or read another story.

use super::source::StreamSource;
use super::Counters;
use crate::ids::W;
use crate::markdown::model::Block;
use crate::markdown::read::{
    build, code_text, paragraph_blocks, Kind, ListPlan, ListStep, ParagraphRecord, Placed, Reading, Record,
};
use crate::markdown::render::{closes_fence, code_fence, BlockWriter, ListLines, QuoteLines};
use crate::view::View;
use ooxml_xml::{Scan, Token, XmlError};
use std::sync::Arc;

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
    done: bool,
}

impl<'r> Body<'r> {
    pub(crate) fn new(scan: Scan<'r>, reading: Reading<StreamSource>, part: String) -> Body<'r> {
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
            done: false,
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
        if self.done {
            return Ok(None);
        }
        let mut out = String::new();
        let token = match self.scan.next()? {
            None => None,
            Some(Token::Start(tag)) => Some((tag.name().namespace() == Some(W), tag.name().local().to_owned())),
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
        let Some((in_w, local)) = token else {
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
        self.start(frame, name, path, &mut out)?;
        self.counters.window_peak = self.scan.window_peak().unwrap_or(0);
        Ok(Some(out))
    }

    /// The start of the element `name` (a WordprocessingML name; `""` for another) at
    /// `path`, in a container of kind `frame`: entered, read, or passed.
    fn start(&mut self, frame: Frame, name: &str, path: Vec<u32>, out: &mut String) -> Result<(), XmlError> {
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
                self.scan.skip()?;
                self.table(out);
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

    /// A table: tables are read from the next step on (P5b); a placeholder stands for it.
    /// Paragraphs joining it are written before it.
    fn table(&mut self, out: &mut String) {
        if !self.pending.is_empty() {
            self.pending_bytes = 0;
            let elements = std::mem::take(&mut self.pending);
            self.record(elements, out);
        }
        self.break_group(out);
        self.block(&Block::Html("<!-- table: not read yet -->".to_owned()), out);
    }

    /// The body ends: the paragraphs still joining are one.
    fn end_body(&mut self, out: &mut String) {
        if !self.pending.is_empty() {
            self.pending_bytes = 0;
            let elements = std::mem::take(&mut self.pending);
            self.record(elements, out);
        }
        self.break_group(out);
        let end = self.writer.finish();
        self.emit(end, out);
        self.done = true;
    }

    /// The record of `elements` (one paragraph in the view), written.
    fn record(&mut self, elements: Vec<Placed>, out: &mut String) {
        self.reading.source_mut().set_current(elements.clone());
        let mut record = self.reading.paragraph(&self.part, elements, None);
        let start = out.len();
        match record.kind {
            Kind::Bullet | Kind::Ordered => self.list_item(&mut record, out),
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
        self.place_markers(out.get(start..).unwrap_or_default());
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
        if !matches!(block, Block::Comment(_)) {
            self.last_list = None;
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

    /// The places of the markers of pictures and embedded objects met since the last call,
    /// found in `text`, the text written for them (whose end is at `self.written`). A marker
    /// the text does not show (a code block's, a hidden one's) has none.
    fn place_markers(&mut self, text: &str) {
        let base = self.written - text.chars().count();
        let (pictures, objects) = self.placed;
        let found = self.reading.source_mut().found_mut();
        let mut from = 0;
        for picture in found.0.iter_mut().skip(pictures) {
            let needle = format!("]({}", crate::markdown::render::destination(&picture.target));
            if let Some((at, end)) = marker(text, from, &needle, "![") {
                picture.offset = Some(base + text.get(..at).unwrap_or_default().chars().count());
                from = end;
            }
        }
        let mut from = 0;
        for object in found.1.iter_mut().skip(objects) {
            let needle = format!("]({}", crate::markdown::render::destination(&object.target));
            if let Some((at, end)) = marker(text, from, &needle, "[Embedded object: ") {
                object.offset = Some(base + text.get(..at).unwrap_or_default().chars().count());
                from = end;
            }
        }
        self.placed = (found.0.len(), found.1.len());
        self.counters.pictures = found.0.len();
    }
}

/// Where the marker starting with `opening` and holding `needle` starts in `text` (searched
/// from `from`), and where it ends.
fn marker(text: &str, from: usize, needle: &str, opening: &str) -> Option<(usize, usize)> {
    let rest = text.get(from..)?;
    let at = rest.find(needle)? + from;
    let start = text.get(from..at)?.rfind(opening)? + from;
    Some((start, at + needle.len()))
}
