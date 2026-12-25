//! Owns: reading a sheet part on, as far as a reader needs ([`extend`]): one streamed scan
//! of the part (inflated as it is read), kept between reads and taken up where the last read
//! stopped, each `row` of `sheetData` indexed ([`RowEntry`]: its number as 0.1 reads it,
//! ooxml-edit's, hidden, strict) and decoded into blocks as it is read, and the root's other
//! children kept as elements, each with how many rows come before it. The part is read once,
//! in the order of the file, and never further than asked: an error is met where a full read
//! meets it, and only by a read that gets there (or to the window of text read ahead with it).
//!
//! Must not: read a row twice, or past what was asked for (beyond the block it is in).

use super::block::{CellRead, RowBlock};
use super::{xml_error, RowView, MAX_BLOCK_ROWS, MIN_BLOCK_ROWS};
use crate::address::MAX_ROW;
use crate::book::on;
use crate::items::is_tag;
use crate::read::sheet::{Place, Walk};
use crate::SheetsError;
use crate::SML_NS;
use ooxml_base::pystr::py_int;
use ooxml_xml::{scan_stream, Element, Limits, Scan, Token, XmlError};
use std::cell::RefCell;
use std::sync::Arc;

/// How ooxml-edit numbers a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditNumber {
    /// No `r` (or an empty one): the one after the one before.
    Next,
    /// Its `r`.
    Given(i64),
    /// An `r` that is not a number: reading the sheet's cells fails.
    Bad,
}

/// A row of `sheetData`, as indexed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RowEntry {
    /// Its number as 0.1 reads it: its `r` when on the grid, else the one after the one
    /// before.
    number: u32,
    flags: u8,
    /// Its `r` as ooxml-edit reads it, when [`EditNumber::Given`].
    given: i64,
}

const HIDDEN: u8 = 1;
const STRICT: u8 = 2;
const NEXT: u8 = 4;
const BAD: u8 = 8;

impl RowEntry {
    /// Its number as 0.1 reads it.
    pub(crate) fn number(&self) -> u32 {
        self.number
    }

    /// Whether it is hidden (`hidden`).
    pub(crate) fn hidden(&self) -> bool {
        self.flags & HIDDEN != 0
    }

    /// Whether it is not a transitional `row` (a strict one): ooxml-edit does not see it.
    pub(crate) fn strict(&self) -> bool {
        self.flags & STRICT != 0
    }

    /// How ooxml-edit numbers it.
    pub(crate) fn edit_number(&self) -> EditNumber {
        if self.flags & BAD != 0 {
            EditNumber::Bad
        } else if self.flags & NEXT != 0 {
            EditNumber::Next
        } else {
            EditNumber::Given(self.given)
        }
    }
}

/// A block of rows where it is in its part: the same block is in several versions of a sheet,
/// after more rows or fewer.
#[derive(Debug, Clone)]
pub(crate) struct Placed {
    /// The place of its first row among the part's rows.
    pub(super) first: usize,
    pub(super) block: Arc<RowBlock>,
}

impl std::ops::Deref for Placed {
    type Target = RowBlock;

    fn deref(&self) -> &RowBlock {
        &self.block
    }
}

impl Placed {
    /// The block's `k`th row, if it has one.
    pub(crate) fn row(&self, k: usize) -> Option<RowView<'_>> {
        self.block.row(self.first, k)
    }

    /// What tells its block from others while a version holds it: the same rows and cells.
    pub(crate) fn identity(&self) -> *const RowBlock {
        Arc::as_ptr(&self.block)
    }
}

/// What has been read of the part so far: shared with every reader.
#[derive(Debug, Default)]
pub(super) struct Read {
    /// The rows' blocks, in order.
    pub(super) blocks: Vec<Placed>,
    /// How many rows the blocks hold.
    pub(super) rows: usize,
    /// The root's children other than `sheetData` read so far, each with how many rows come
    /// before it.
    pub(super) others: Vec<(usize, Arc<Element>)>,
    /// How many of `others` come before `sheetData`, once it is met.
    pub(super) data: Option<usize>,
    /// The start tags of the root and of `sheetData` as read: what the names in the rows' bytes
    /// mean rests on them.
    pub(super) scope: String,
    /// The part's nodes as the limit counts them, once it is read to its end (at most, where
    /// rows were taken from the version before).
    pub(super) nodes: usize,
    /// The `r` of each row ooxml-edit cannot number, by the row's place.
    pub(super) bad_numbers: Vec<(usize, Box<str>)>,
    /// How reading ended: `None` while there is more to read.
    pub(super) end: Option<Result<(), SheetsError>>,
}

impl Read {
    /// The `r` of the row at `index`, when ooxml-edit cannot number it.
    pub(super) fn bad_number(&self, index: usize) -> &str {
        self.bad_numbers
            .binary_search_by_key(&index, |(at, _)| *at)
            .ok()
            .and_then(|at| self.bad_numbers.get(at))
            .map_or("", |(_, text)| text)
    }

    /// The block holding the row at `index`.
    pub(super) fn block_of(&self, index: usize) -> Option<&Placed> {
        let at = self.blocks.partition_point(|b| b.first <= index).checked_sub(1)?;
        self.blocks.get(at).filter(|b| index < b.first + b.rows())
    }
}

/// The part's bytes as a store reads them: inflated as they are read, never held whole.
pub(super) type Source = Box<dyn std::io::Read + Send>;

/// Where the one scan of the part stopped: the scan itself, kept between reads, and how far
/// it got.
pub(super) struct Cursor {
    scan: Scanning,
    /// The rows read so far.
    rows: usize,
    /// The number 0.1 gave the row read last.
    before: u32,
    /// The start tags of [`Read::scope`], until `sheetData` is met.
    scope: String,
}

enum Scanning {
    /// Before the first read: the part's bytes, not read yet.
    Unread(Source),
    /// Reading: the scan, standing just past a row, and where its walk of the part is.
    Reading(Box<Scan<'static>>, Walk),
    /// Read to its end, or to an error: nothing is held.
    Done,
}

impl Cursor {
    /// Before the first read of the part's bytes from `source`.
    pub(super) fn new(source: Source) -> Cursor {
        Cursor {
            scan: Scanning::Unread(source),
            rows: 0,
            before: 0,
            scope: String::new(),
        }
    }

    /// The most text of the part held at once so far, in bytes, while it is read; 0 before
    /// and after.
    pub(super) fn text_len(&self) -> usize {
        match &self.scan {
            Scanning::Reading(scan, _) => scan.window_peak().unwrap_or(0),
            Scanning::Unread(_) | Scanning::Done => 0,
        }
    }
}

/// What a read hands to the shared state as it goes.
pub(super) enum Step {
    /// A block of rows, ready.
    Block(RowBlock),
    /// A child of the root other than `sheetData`, after this many rows.
    Other(usize, Arc<Element>),
    /// The part has a `sheetData`: its start tag and the root's ([`Read::scope`]).
    Data(String),
    /// A row ooxml-edit cannot number: its place and its `r`.
    BadNumber(usize, Box<str>),
    /// The part ended, how many nodes read; or an error was met.
    End(Result<usize, SheetsError>),
}

/// The most rows a block starting at the row `first` holds (a read that stops ends its block
/// sooner): few at first, more further on.
pub(super) fn block_rows(first: usize) -> usize {
    first.clamp(MIN_BLOCK_ROWS, MAX_BLOCK_ROWS)
}

/// How many rows past the row at `index` a read that needs it reads: a few at first, so a
/// read of the first rows reads little past them, and an eighth more as reads go further, so
/// a long read takes few steps.
fn ahead(index: usize) -> usize {
    (index / 8).clamp(8, MAX_BLOCK_ROWS)
}

/// Read the part on from `cursor` until the row at `index` is read, and a few rows past it
/// ([`ahead`]), or the part ends, or an error is met; handing each step to `publish`.
pub(super) fn extend(part: &str, limits: &Limits, cursor: &mut Cursor, index: usize, publish: &mut dyn FnMut(Step)) {
    let (mut scan, mut walk) = match std::mem::replace(&mut cursor.scan, Scanning::Done) {
        Scanning::Done => return,
        Scanning::Reading(scan, walk) => (scan, walk),
        Scanning::Unread(source) => match scan_stream(source, limits) {
            Ok(scan) => (Box::new(scan), Walk::default()),
            Err(error) => return publish(Step::End(Err(xml_error(part, error)))),
        },
    };
    let mut reading = Reading {
        cursor,
        wanted: index.saturating_add(ahead(index)),
        publish,
    };
    let end = match reading.on(&mut scan, &mut walk) {
        Ok(true) => Ok(scan.reset_nodes()),
        Ok(false) => {
            reading.cursor.scan = Scanning::Reading(scan, walk);
            return;
        }
        Err(error) => Err(xml_error(part, error)),
    };
    // the scan is let go here, with what it held
    drop(scan);
    (reading.publish)(Step::End(end));
}

struct Reading<'c> {
    cursor: &'c mut Cursor,
    wanted: usize,
    publish: &'c mut dyn FnMut(Step),
}

impl Reading<'_> {
    /// Read on with `walk`; whether the part ended (else the scan stands just past the last
    /// row read). The rows read before an error are published.
    fn on(&mut self, reader: &mut Scan<'_>, walk: &mut Walk) -> Result<bool, XmlError> {
        let mut block = RowBlock::default();
        let read = self.walk(reader, walk, &mut block);
        if block.rows() > 0 {
            (self.publish)(Step::Block(block.finish()));
        }
        read
    }

    fn walk(&mut self, reader: &mut Scan<'_>, walk: &mut Walk, block: &mut RowBlock) -> Result<bool, XmlError> {
        let mut cell = CellRead::default();
        let (cursor, wanted, publish) = (&mut *self.cursor, self.wanted, &mut *self.publish);
        let mut before = cursor.before;
        let mut first = cursor.rows - block.rows();
        let scope = RefCell::new(std::mem::take(&mut cursor.scope));
        // (the scope is taken as `sheetData` is met: none of it is kept for a tag after)
        let mut data = cursor.rows > 0;
        let mut seen = |token: &Token<'_>, _: usize, _: usize| {
            let Token::Start(tag) = token else { return };
            let is_data = is_tag(tag, "sheetData");
            if !data && (is_data || scope.borrow().is_empty()) {
                write_start(tag, &mut scope.borrow_mut());
            }
            data |= is_data;
        };
        let ended = walk_part_seen(reader, walk, &mut before, Some(&mut seen), &mut |reader, met| {
            match met {
                Met::Data => publish(Step::Data(scope.take())),
                Met::Other => {
                    let element = reader.element()?;
                    publish(Step::Other(cursor.rows, Arc::new(element)));
                }
                Met::Row(entry, bad) => {
                    block.read_row(reader, entry, &mut cell)?;
                    if let Some(text) = bad {
                        publish(Step::BadNumber(cursor.rows, text));
                    }
                    cursor.rows += 1;
                    if cursor.rows > wanted {
                        // the block read so far is published by `on`; the scan is kept
                        return Ok(false);
                    }
                    if block.rows() >= block_rows(first) {
                        first = cursor.rows;
                        let next = RowBlock::sized(block_rows(first), block);
                        let full = std::mem::replace(block, next);
                        publish(Step::Block(full.finish()));
                    }
                }
            }
            Ok(true)
        });
        self.cursor.before = before;
        self.cursor.scope = scope.into_inner();
        ended
    }
}

/// `tag`'s name, namespaces and attributes put after `out`, each in quotes no other holds.
fn write_start(tag: &ooxml_xml::Tag<'_>, out: &mut String) {
    use std::fmt::Write as _;
    let _ = write!(out, "{:?}", tag.name().qualified());
    for (prefix, uri) in tag.namespaces() {
        let _ = write!(out, " {prefix:?}={uri:?}");
    }
    for (name, value) in tag.attributes() {
        let _ = write!(out, " {:?}={value:?}", name.qualified());
    }
    out.push('>');
}

/// What a walk of a sheet part meets ([`walk_part_seen`]), for its reader to read.
pub(super) enum Met {
    /// `sheetData`'s start: its rows come next.
    Data,
    /// A child of the root other than `sheetData`, its start handed out last: to read whole.
    Other,
    /// A row of `sheetData`, its start handed out last: to read whole. Its entry, and its
    /// `r` when ooxml-edit cannot number it.
    Row(RowEntry, Option<Box<str>>),
}

/// A token a walk reads itself, with its text's start and end offsets.
pub(super) type Seen<'f> = &'f mut dyn FnMut(&Token<'_>, usize, usize);

/// Walk a sheet part on from `reader` (`walk`: where the walk is), handing each thing it
/// meets to `meet`, which reads a [`Met::Other`] or a [`Met::Row`] to its end and says
/// whether to walk on; `before` is the number 0.1 gave the row met last. Whether the part
/// ended (else `meet` stopped the walk, the scan standing just past what it read). Each token the
/// walk reads itself (not those `meet` reads) is handed to `seen` first.
///
/// # Errors
/// The part's XML error, or `meet`'s.
pub(super) fn walk_part_seen<'s>(
    reader: &mut Scan<'s>,
    walk: &mut Walk,
    before: &mut u32,
    mut seen: Option<Seen<'_>>,
    meet: &mut dyn FnMut(&mut Scan<'s>, Met) -> Result<bool, XmlError>,
) -> Result<bool, XmlError> {
    loop {
        let start = reader.offset();
        let Some((token, end)) = reader.next_spanned()? else {
            break;
        };
        if let Some(seen) = seen.as_deref_mut() {
            seen(&token, start, end);
        }
        let tag = match token {
            Token::Start(tag) => tag,
            Token::End => {
                walk.end();
                continue;
            }
            _ => continue,
        };
        let met = match walk.start(is_tag(&tag, "sheetData"), is_tag(&tag, "row")) {
            Place::Data => Met::Data,
            Place::On => continue,
            Place::Other => Met::Other,
            Place::Past => {
                reader.skip()?;
                walk.read_whole();
                continue;
            }
            Place::Row => {
                let (entry, bad) = row_entry(!tag.is(Some(SML_NS), "row"), |name| tag.attribute(None, name), *before);
                *before = entry.number;
                Met::Row(entry, bad)
            }
        };
        let whole = !matches!(met, Met::Data);
        let on = meet(reader, met)?;
        if whole {
            walk.read_whole();
        }
        if !on {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A row's entry, from its start tag's attributes, after the row 0.1 numbered `before`; and its
/// `r` when ooxml-edit cannot number it. `strict`: it is not a transitional `row`.
pub(super) fn row_entry<'t>(
    strict: bool,
    attribute: impl Fn(&str) -> Option<&'t str>,
    before: u32,
) -> (RowEntry, Option<Box<str>>) {
    let r = attribute("r");
    let number = match r.and_then(py_int) {
        Some(n) if (1..=i64::from(MAX_ROW)).contains(&n) => u32::try_from(n).unwrap_or(before + 1),
        _ => before + 1,
    };
    let mut flags = 0u8;
    // decision xlsx-zero-height-row-hidden-2026-12-10: a row of height 0 is hidden, as Excel
    // saves it (excel/observations/merge-excel.json, zero_height_row)
    let zero = on(attribute("customHeight")) && attribute("ht").and_then(|h| h.trim().parse::<f64>().ok()) == Some(0.0);
    if on(attribute("hidden")) || zero {
        flags |= HIDDEN;
    }
    if strict {
        flags |= STRICT;
    }
    let (mut given, mut bad) = (0i64, None);
    match r.filter(|r| !r.is_empty()) {
        None => flags |= NEXT,
        Some(text) => match py_int(text) {
            Some(n) => given = n,
            None => {
                flags |= BAD;
                bad = Some(Box::from(text));
            }
        },
    }
    (RowEntry { number, flags, given }, bad)
}
