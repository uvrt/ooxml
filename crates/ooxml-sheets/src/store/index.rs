//! Owns: the index pass over a sheet part ([`index`]): the whole part scanned and checked as
//! a full read checks it (its XML, its limits), every row of `sheetData` indexed
//! ([`RowEntry`]: its number as 0.1 reads it, ooxml-edit's, hidden, strict) with a mark to read
//! on from before every [`BLOCK_ROWS`]th row, and the root's other children kept as elements,
//! each with how many rows come before it.
//!
//! Must not: read a cell.

use super::BLOCK_ROWS;
use crate::address::MAX_ROW;
use crate::book::on;
use crate::items::is_tag;
use crate::read::sheet::{Place, Walk};
use crate::SML_NS;
use ooxml_xml::view::py_int;
use ooxml_xml::{scan_text, Element, Limits, Mark, PartText, Token, XmlError};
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

/// What the index pass found.
#[derive(Debug, Default)]
pub(super) struct Index {
    pub(super) rows: Vec<RowEntry>,
    /// Where to read on from before each block's first row.
    pub(super) marks: Vec<Mark>,
    pub(super) others: Vec<(usize, Arc<Element>)>,
    pub(super) has_data: bool,
    /// The `r` of each row ooxml-edit cannot number, by the row's place.
    bad_numbers: Vec<(usize, Box<str>)>,
}

impl Index {
    /// The `r` of the row at `index`, when ooxml-edit cannot number it.
    pub(super) fn bad_number(&self, index: usize) -> &str {
        self.bad_numbers
            .binary_search_by_key(&index, |(at, _)| *at)
            .ok()
            .and_then(|at| self.bad_numbers.get(at))
            .map_or("", |(_, text)| text)
    }

    /// The bytes it holds.
    pub(super) fn bytes(&self) -> usize {
        self.rows.capacity() * std::mem::size_of::<RowEntry>()
            + self.marks.capacity() * std::mem::size_of::<Mark>()
            + self.others.capacity() * std::mem::size_of::<(usize, Arc<Element>)>()
    }

    /// Whether the next row starts a block that has no mark yet.
    fn wants_mark(&self) -> bool {
        self.rows.len().is_multiple_of(BLOCK_ROWS) && self.marks.len() == self.rows.len() / BLOCK_ROWS
    }
}

/// Index the sheet part `text`, checking it whole within `limits`.
///
/// # Errors
/// The part's XML error.
pub(super) fn index(text: &PartText, limits: &Limits) -> Result<Index, XmlError> {
    scan_text(text, limits, |reader| {
        let mut walk = Walk::default();
        let mut found = Index::default();
        let mut mark: Option<Mark> = None;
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
                Place::Data => {
                    found.has_data = true;
                    if found.wants_mark() {
                        mark = reader.mark().or(mark);
                    }
                }
                Place::On => {}
                Place::Other => {
                    let element = reader.element()?;
                    found.others.push((found.rows.len(), Arc::new(element)));
                    walk.read_whole();
                }
                Place::Row => {
                    if found.wants_mark() {
                        let Some(taken) = mark.take() else {
                            return Err(XmlError::Syntax {
                                offset: 0,
                                message: "a row with no place to read on from",
                            });
                        };
                        found.marks.push(taken);
                    }
                    let entry = row_entry(&tag, &mut found);
                    found.rows.push(entry);
                    reader.skip()?;
                    walk.read_whole();
                    if found.wants_mark() {
                        mark = reader.mark();
                    }
                }
                Place::Past => {
                    reader.skip()?;
                    walk.read_whole();
                    if found.wants_mark() {
                        mark = reader.mark().or(mark);
                    }
                }
            }
        }
        Ok(found)
    })
}

/// A row's entry, from its start tag.
fn row_entry(tag: &ooxml_xml::Tag<'_>, found: &mut Index) -> RowEntry {
    let r = tag.attribute(None, "r");
    let before = found.rows.last().map_or(0, RowEntry::number);
    let number = match r.and_then(py_int) {
        Some(n) if (1..=i64::from(MAX_ROW)).contains(&n) => u32::try_from(n).unwrap_or(before + 1),
        _ => before + 1,
    };
    let mut flags = 0u8;
    if on(tag.attribute(None, "hidden")) {
        flags |= HIDDEN;
    }
    if !tag.is(Some(SML_NS), "row") {
        flags |= STRICT;
    }
    let mut given = 0i64;
    match r.filter(|r| !r.is_empty()) {
        None => flags |= NEXT,
        Some(text) => match py_int(text) {
            Some(n) => given = n,
            None => {
                flags |= BAD;
                found.bad_numbers.push((found.rows.len(), Box::from(text)));
            }
        },
    }
    RowEntry { number, flags, given }
}
