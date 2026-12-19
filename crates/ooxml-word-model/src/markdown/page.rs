//! Owns: a page of the Markdown [`super::to_markdown`] writes, read only as far as the page
//! needs (design section 7: a read of a span reads only what it returns): the story's groups
//! read a chunk at a time from the range's first ([`super::select::window`]), built and
//! written in order until the page's characters are there, the text before the page counted
//! and dropped. Text for text what the whole read writes.
//!
//! What the whole read takes from the blocks before a page, and where each comes from:
//! - list labels and numbers (headings' too): the reading's counters, carried along; a range
//!   starting later counts the groups before it from the version's window marks;
//! - which list marker a list after another takes: the last list built, carried along;
//! - the blank lines between blocks: the writer's state, carried along;
//! - footnote definitions: the notes referenced, gathered as the blocks are built and written
//!   only by the page reaching the end;
//! - fields, text boxes, controls, revisions and table cells: read in place, through the
//!   version's document-wide lookups (`read::Shared`, read once).
//!
//! A chunk ends only between blocks that build alone: a run of list, quote or code
//! paragraphs at its end waits for the next chunk. Where a page read stops, between chunks,
//! it keeps a [`Point`] with the version, so the next page goes on from the last point
//! before it; a cursor past the points kept reads on from the last of them.
//!
//! The whole read stays for what has no window: every story (`stories=all`), a range
//! [`super::select::window`] does not take (a story other than the body, a section, a cell
//! or row, a bookmark or text range, a control, a refusal), and a span whose records its
//! ends do not cut as the whole read does.
//!
//! Must not: change what a read writes, or keep anything a version's content does not
//! determine.

use super::read::{build_after, note_definitions, referenced, Kind, Reader, Record};
use super::render::BlockWriter;
use super::select::{self, Window};
use super::{to_markdown, RangeError, Stories};
use crate::address::Address;
use crate::docx::{Docx, MarkdownKey};
use crate::labels::Counters;
use crate::view::View;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Groups read at a time.
pub const CHUNK: usize = 64;

/// Characters of a read's Markdown from a place in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// The characters from the place: as many as were asked for at least, unless the
    /// Markdown ends first.
    pub text: String,
    /// Whether `text` runs to the end of the Markdown.
    pub ends: bool,
}

/// Where a page read may go on from: before a group, with what the reading carries there.
#[derive(Debug, Clone)]
struct Point {
    group: usize,
    /// The characters written before it.
    offset: usize,
    writer: BlockWriter,
    counters: HashMap<(String, bool), Counters>,
    last_top: Option<(bool, bool)>,
    /// How many of [`Points::labels`] the blocks before it reference.
    labels: usize,
}

/// The points page reads of one read (range, view) found, in order, kept with the version.
#[derive(Debug, Default)]
pub struct Points {
    points: Vec<Point>,
    /// The notes the blocks reference, in order, once each, as far as a read went.
    labels: Vec<String>,
    /// The Markdown's length in characters, once a read reached its end.
    total: Option<usize>,
}

#[cfg(test)]
thread_local! {
    /// Groups read into records by page reads (tests: a first page reads no further).
    pub(crate) static PROJECTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Page reads that took the whole read.
    pub(crate) static WHOLE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The characters from `start` of the Markdown [`to_markdown`] writes for `range`, `view`
/// and `stories` -- at least `want` of them where there are -- or `None` where `start` is
/// past its end.
///
/// # Errors
/// [`to_markdown`]'s.
pub fn from(
    docx: &Docx,
    range: Option<&Address>,
    view: View,
    stories: Stories,
    start: usize,
    want: usize,
) -> Result<Option<Piece>, RangeError> {
    if stories == Stories::Body {
        let mut reader = Reader::new(docx, view);
        if let Some(window) = select::window(&mut reader, range) {
            let key = (range.map(|r| r.as_str().to_owned()), view, stories);
            if let Some(piece) = Paging::new(docx, reader, &window, key).read(start, want) {
                return Ok(piece);
            }
        }
    }
    whole(docx, range, view, stories, start, want)
}

/// [`from`] of the whole read.
fn whole(
    docx: &Docx,
    range: Option<&Address>,
    view: View,
    stories: Stories,
    start: usize,
    want: usize,
) -> Result<Option<Piece>, RangeError> {
    #[cfg(test)]
    WHOLE.with(|c| c.set(c.get() + 1));
    let markdown = to_markdown(docx, range, view, stories)?;
    let mut chars = markdown.char_indices().skip(start);
    let Some((from, _)) = chars.next() else {
        return Ok((start == markdown.chars().count()).then(|| Piece {
            text: String::new(),
            ends: true,
        }));
    };
    let to = chars.nth(want.saturating_sub(1)).map_or(markdown.len(), |(k, _)| k);
    Ok(Some(Piece {
        text: markdown.get(from..to).unwrap_or_default().to_owned(),
        ends: to == markdown.len(),
    }))
}

/// One page read over a window: the reading, the writer and what they carry.
struct Paging<'a, 'w> {
    docx: &'a Docx,
    reader: Reader<'a>,
    window: &'w Window,
    key: MarkdownKey,
    kept: Option<Arc<Points>>,
}

/// What a page read carries from chunk to chunk.
struct Carried {
    /// The next group to read.
    group: usize,
    writer: BlockWriter,
    last_top: Option<(bool, bool)>,
    /// The notes referenced so far, in order, once each.
    labels: Vec<String>,
    seen: HashSet<String>,
    /// Records that wait for the next chunk (a run at the end of the last).
    pending: Vec<Record>,
    /// Whether the next chunk is the window's first (the range's first block cuts it).
    first: bool,
}

impl Carried {
    fn at(group: usize, writer: BlockWriter, last_top: Option<(bool, bool)>, labels: Vec<String>, first: bool) -> Self {
        Carried {
            group,
            writer,
            last_top,
            seen: labels.iter().cloned().collect(),
            labels,
            pending: Vec::new(),
            first,
        }
    }
}

/// What a page read has written: the characters from the page's start, and how many there
/// were before.
struct Written {
    start: usize,
    offset: usize,
    text: String,
    taken: usize,
}

impl Written {
    fn add(&mut self, piece: &str) {
        let n = piece.chars().count();
        if self.offset + n > self.start {
            let skip = self.start.saturating_sub(self.offset);
            self.text.extend(piece.chars().skip(skip));
            self.taken += n - skip;
        }
        self.offset += n;
    }
}

impl<'a, 'w> Paging<'a, 'w> {
    fn new(docx: &'a Docx, reader: Reader<'a>, window: &'w Window, key: MarkdownKey) -> Self {
        let kept = docx.memo().pages(&key);
        Paging {
            docx,
            reader,
            window,
            key,
            kept,
        }
    }

    /// The page's characters ([`from`]'s answer), or `None` where the window's records are
    /// not cut as the whole read cuts them (the whole read answers).
    fn read(mut self, start: usize, want: usize) -> Option<Option<Piece>> {
        if let Some(total) = self.kept.as_ref().and_then(|k| k.total) {
            if start > total {
                return Some(None);
            }
        }
        let (mut carried, offset) = self.resume(start);
        let mut written = Written {
            start,
            offset,
            text: String::new(),
            taken: 0,
        };
        let mut found = Vec::new();
        let ends = loop {
            if self.chunk(&mut carried, &mut written)? {
                break true;
            }
            if carried.pending.is_empty() {
                found.push(Point {
                    group: carried.group,
                    offset: written.offset,
                    writer: carried.writer.clone(),
                    counters: self.reader.all_counters(),
                    last_top: carried.last_top,
                    labels: carried.labels.len(),
                });
            }
            if written.taken >= want {
                break false;
            }
        };
        let total = ends.then_some(written.offset);
        self.keep(found, carried.labels, total);
        if ends && start > written.offset {
            return Some(None);
        }
        Some(Some(Piece {
            text: written.text,
            ends,
        }))
    }

    /// Where the read starts: the last point kept at or before `start`, else the window's
    /// first group (the groups before it counted as the whole read counts them); and the
    /// characters written before it.
    fn resume(&mut self, start: usize) -> (Carried, usize) {
        let kept = self.kept.clone();
        let resume = kept
            .as_ref()
            .and_then(|k| k.points.iter().rev().find(|p| p.offset <= start).cloned());
        let Some(point) = resume else {
            if self.window.first > 0 {
                // what the whole read counts before the range (harmless where it numbers no
                // list item: nothing reads the counters then)
                let groups = Arc::clone(&self.window.groups);
                self.reader.count_to(&groups, self.window.first);
            }
            return (
                Carried::at(self.window.first, BlockWriter::default(), None, Vec::new(), true),
                0,
            );
        };
        self.reader.set_counters(point.counters);
        let labels = kept
            .as_ref()
            .and_then(|k| k.labels.get(..point.labels))
            .unwrap_or_default()
            .to_vec();
        (
            Carried::at(point.group, point.writer, point.last_top, labels, false),
            point.offset,
        )
    }

    /// Read, build and write the next chunk of groups: whether it reached the window's end,
    /// or `None` where the range's ends do not cut its records as the whole read does.
    fn chunk(&mut self, carried: &mut Carried, written: &mut Written) -> Option<bool> {
        let window = self.window;
        let named = &window.named;
        let group = carried.group;
        let mut end = (group + CHUNK - 1).min(window.last);
        let holds_last = named.1.is_some() && (group..=end).contains(&window.last_block);
        if holds_last {
            end = window.last;
        }
        let at_end = end == window.last;
        #[cfg(test)]
        PROJECTED.with(|c| c.set(c.get() + end + 1 - group));
        let mut records = std::mem::take(&mut carried.pending);
        records.extend(self.reader.read_groups(&window.groups, group..=end));
        let a = match named.0.as_deref().filter(|_| carried.first) {
            Some(id) => select::position(&self.reader, &records, id).ok()?,
            None => 0,
        };
        if holds_last {
            let id = named.1.as_deref().unwrap_or_default();
            let b = select::through(&records, select::position(&self.reader, &records, id).ok()?);
            if b < a {
                return None;
            }
            records.truncate(b + 1);
        }
        records.drain(..a);
        carried.first = false;
        if !at_end {
            carried.pending = records.split_off(records.len() - tail_run(&records));
        }
        for label in referenced(&records) {
            if carried.seen.insert(label.clone()) {
                carried.labels.push(label);
            }
        }
        let mut blocks = build_after(&mut self.reader, &records, false, &mut carried.last_top);
        if at_end {
            blocks.extend(note_definitions(&mut self.reader, carried.labels.clone()));
        }
        for block in &blocks {
            written.add(&carried.writer.push(block));
        }
        if at_end {
            written.add(&carried.writer.finish());
        }
        carried.group = end + 1;
        Some(at_end)
    }

    /// Keep the points found past those kept, the notes referenced as far as the read went,
    /// and the length where it reached the end.
    fn keep(&self, found: Vec<Point>, labels: Vec<String>, total: Option<usize>) {
        let before = self.kept.as_deref();
        let known = before.and_then(|k| k.points.last()).map(|p| p.group);
        let more: Vec<Point> = found
            .into_iter()
            .filter(|p| known.is_none_or(|k| p.group > k))
            .collect();
        let longer = before.is_none_or(|k| labels.len() > k.labels.len());
        let total = total.or_else(|| before.and_then(|k| k.total));
        if more.is_empty() && !longer && total == before.and_then(|k| k.total) {
            return;
        }
        let mut points = before.map(|k| k.points.clone()).unwrap_or_default();
        points.extend(more);
        let labels = if longer {
            labels
        } else {
            before.map(|k| k.labels.clone()).unwrap_or_default()
        };
        self.docx
            .memo()
            .keep_pages(self.key.clone(), Arc::new(Points { points, labels, total }));
    }
}

/// How many records at the end of `records` a run of list, quote or code paragraphs takes:
/// the blocks after them may go on with it, so they wait to be built with those.
fn tail_run(records: &[Record]) -> usize {
    let class = |r: &Record| match r {
        Record::Paragraph(p) => match p.kind {
            Kind::Bullet | Kind::Ordered => Some(0),
            Kind::Quote => Some(1),
            Kind::Code => Some(2),
            _ => None,
        },
        _ => None,
    };
    let Some(last) = records.last().and_then(class) else {
        return 0;
    };
    records.iter().rev().take_while(|r| class(r) == Some(last)).count()
}

#[cfg(test)]
mod tests;
