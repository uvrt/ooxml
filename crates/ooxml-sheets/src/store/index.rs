//! Owns: reading a sheet part on, as far as a reader needs ([`extend`]): one scan of
//! the part, taken up from where the last read stopped (its [`Mark`]), each `row` of
//! `sheetData` indexed ([`RowEntry`]: its number as 0.1 reads it, ooxml-edit's, hidden, strict)
//! and decoded into blocks as it is read, and the root's other children kept as elements, each
//! with how many rows come before it. The part is read once, in the order of the file, and
//! never further than asked: an error is met where a full read meets it, and only by a read
//! that gets there.
//!
//! Must not: read a row twice, or past what was asked for (beyond the block it is in).

use super::block::{CellRead, RowBlock};
use super::{xml_error, MAX_BLOCK_ROWS, MIN_BLOCK_ROWS};
use crate::address::MAX_ROW;
use crate::book::on;
use crate::items::is_tag;
use crate::read::sheet::{Place, Walk};
use crate::SheetsError;
use crate::SML_NS;
use ooxml_base::pystr::py_int;
use ooxml_xml::{resume, scan_text, Element, Limits, Mark, PartText, Scan, Token, XmlError};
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

/// What has been read of the part so far: shared with every reader.
#[derive(Debug, Default)]
pub(super) struct Read {
    /// The rows' blocks, in order.
    pub(super) blocks: Vec<Arc<RowBlock>>,
    /// How many rows the blocks hold.
    pub(super) rows: usize,
    /// The root's children other than `sheetData` read so far, each with how many rows come
    /// before it.
    pub(super) others: Vec<(usize, Arc<Element>)>,
    pub(super) has_data: bool,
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
    pub(super) fn block_of(&self, index: usize) -> Option<&Arc<RowBlock>> {
        let at = self.blocks.partition_point(|b| b.first <= index).checked_sub(1)?;
        self.blocks.get(at).filter(|b| index < b.first + b.rows())
    }
}

/// Where the one scan of the part stopped: the part's text, the place to read on from, and
/// how far it got.
pub(super) struct Cursor {
    /// The part's text, while there is more to read: let go once the part is read to its end.
    text: Option<PartText>,
    /// `None` before the first read.
    mark: Option<Mark>,
    /// The rows read so far.
    rows: usize,
    /// The number 0.1 gave the row read last.
    before: u32,
}

impl Cursor {
    /// Before the first read of `text`.
    pub(super) fn new(text: PartText) -> Cursor {
        Cursor {
            text: Some(text),
            mark: None,
            rows: 0,
            before: 0,
        }
    }

    /// The size of the text it holds, in bytes.
    pub(super) fn text_len(&self) -> usize {
        self.text.as_ref().map_or(0, PartText::len)
    }
}

/// What a read hands to the shared state as it goes.
pub(super) enum Step {
    /// A block of rows, ready.
    Block(RowBlock),
    /// A child of the root other than `sheetData`, after this many rows.
    Other(usize, Arc<Element>),
    /// The part has a `sheetData`.
    Data,
    /// A row ooxml-edit cannot number: its place and its `r`.
    BadNumber(usize, Box<str>),
    /// The part ended, or an error was met.
    End(Result<(), SheetsError>),
}

/// The most rows a block starting at the row `first` holds (a read that stops ends its block
/// sooner): few at first, more further on.
fn block_rows(first: usize) -> usize {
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
    let Some(text) = cursor.text.clone() else {
        return;
    };
    let text = &text;
    let wanted = index.saturating_add(ahead(index));
    let mut reading = Reading {
        cursor,
        wanted,
        publish,
    };
    let result = match reading.cursor.mark.take() {
        None => scan_text(text, limits, |reader| reading.on(reader, Walk::default())),
        Some(mark) => resume(text, limits, &mark, |reader| {
            reading.on(reader, Walk::in_data(mark.depth()))
        }),
    };
    let end = match result {
        Ok(true) => Ok(()),
        Ok(false) => return,
        Err(error) => Err(xml_error(part, error)),
    };
    reading.cursor.text = None;
    (reading.publish)(Step::End(end));
}

struct Reading<'c> {
    cursor: &'c mut Cursor,
    wanted: usize,
    publish: &'c mut dyn FnMut(Step),
}

impl Reading<'_> {
    /// Read on with `walk`; whether the part ended (else the cursor holds where it stopped).
    /// The rows read before an error are published.
    fn on(&mut self, reader: &mut Scan<'_>, mut walk: Walk) -> Result<bool, XmlError> {
        let mut block = RowBlock::new(self.cursor.rows);
        let read = self.walk(reader, &mut walk, &mut block);
        if block.rows() > 0 {
            (self.publish)(Step::Block(block.finish()));
        }
        read
    }

    fn walk(&mut self, reader: &mut Scan<'_>, walk: &mut Walk, block: &mut RowBlock) -> Result<bool, XmlError> {
        let mut cell = CellRead::default();
        while let Some(token) = reader.next()? {
            let tag = match token {
                Token::Start(tag) => tag,
                Token::End => {
                    walk.end();
                    continue;
                }
                _ => continue,
            };
            match walk.start(is_tag(&tag, "sheetData"), is_tag(&tag, "row")) {
                Place::Data => (self.publish)(Step::Data),
                Place::On => {}
                Place::Other => {
                    let element = reader.element()?;
                    (self.publish)(Step::Other(self.cursor.rows, Arc::new(element)));
                    walk.read_whole();
                }
                Place::Past => {
                    reader.skip()?;
                    walk.read_whole();
                }
                Place::Row => {
                    let (entry, bad) = row_entry(&tag, self.cursor.before);
                    block.read_row(reader, entry, &mut cell)?;
                    walk.read_whole();
                    if let Some(text) = bad {
                        (self.publish)(Step::BadNumber(self.cursor.rows, text));
                    }
                    self.cursor.rows += 1;
                    self.cursor.before = entry.number;
                    if self.cursor.rows > self.wanted {
                        if let Some(mark) = reader.mark() {
                            // the block read so far is published by `on`
                            self.cursor.mark = Some(mark);
                            return Ok(false);
                        }
                    }
                    if block.rows() >= block_rows(block.first) {
                        let next = RowBlock::sized(self.cursor.rows, block_rows(self.cursor.rows), block);
                        let full = std::mem::replace(block, next);
                        (self.publish)(Step::Block(full.finish()));
                    }
                }
            }
        }
        Ok(true)
    }
}

/// A row's entry, from its start tag, after the row 0.1 numbered `before`; and its `r` when
/// ooxml-edit cannot number it.
fn row_entry(tag: &ooxml_xml::Tag<'_>, before: u32) -> (RowEntry, Option<Box<str>>) {
    let r = tag.attribute(None, "r");
    let number = match r.and_then(py_int) {
        Some(n) if (1..=i64::from(MAX_ROW)).contains(&n) => u32::try_from(n).unwrap_or(before + 1),
        _ => before + 1,
    };
    let mut flags = 0u8;
    // decision xlsx-zero-height-row-hidden-2026-12-10: a row of height 0 is hidden, as Excel
    // saves it (excel/observations/merge-excel.json, zero_height_row)
    let zero = on(tag.attribute(None, "customHeight"))
        && tag.attribute(None, "ht").and_then(|h| h.trim().parse::<f64>().ok()) == Some(0.0);
    if on(tag.attribute(None, "hidden")) || zero {
        flags |= HIDDEN;
    }
    if !tag.is(Some(SML_NS), "row") {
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
