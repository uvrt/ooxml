//! Owns: a sheet part read once from its start to its end for what a whole pass finds of it
//! ([`scan`]): each cell read for what the facts ask of it only ([`FactCell`]: where 0.1
//! places it, its kind, its last `v`, whether it has an `is`, its last `f`'s kind and `ref`)
//! and let go before the next is read; the root's other children handed out whole, in the
//! order of the file. Nothing is kept, and the sheet's store is not touched: a page read after
//! it reads the store only as far as the page.
//!
//! It reads a cell as the store does ([`super::block`]): the same walk of the part
//! ([`super::index::walk_part`]), the same rows and cells met, placed by the same rule
//! ([`super::block::placed`]), a `v` read with the same reader; only what the facts do not ask
//! for is passed over unread. `cells::whole`'s tests hold the two to the same facts.
//!
//! A reader that holds nothing per node it has passed, it counts the part's node limit
//! (`max_nodes`) per chunk of [`MAX_BLOCK_ROWS`] rows, as a streamed bulk read counts it per
//! page (round 69, Q4); the store, which keeps what it reads, counts it per part. A sheet past
//! the limit is scanned, and its store refuses where its reading gets past the limit.
//!
//! Must not: keep a cell, or type a value.

use super::block::{next, placed, FormulaKind, Kind};
use super::index::{walk_part, Met};
use super::{xml_error, RowEntry, MAX_BLOCK_ROWS};
use crate::items::is_tag;
use crate::read::sheet::Walk;
use crate::read::stream::lead;
use crate::SheetsError;
use ooxml_xml::{scan_stream, Element, Limits, Scan, Token, XmlError};

/// What [`scan`] meets, in the order of the file.
pub(crate) enum Fact<'s> {
    /// A child of the root other than `sheetData`.
    Other(&'s Element),
    /// A cell of a row of `sheetData`.
    Cell(FactCell<'s>),
}

/// A cell as [`scan`] reads it: what the store would give of it, as far as a whole pass's
/// facts ask.
pub(crate) struct FactCell<'s> {
    /// Its row as 0.1 places it.
    pub(crate) row: u32,
    /// Its column as 0.1 places it.
    pub(crate) column: u32,
    /// Whether 0.1 places it off the grid (and leaves it out).
    pub(crate) off_grid: bool,
    /// Its kind.
    pub(crate) kind: Kind,
    /// Its last `v`'s text, when its value is read from it (not an inline string's `is`).
    pub(crate) v: Option<&'s str>,
    /// Whether it is an inline string with an `is`.
    pub(crate) is: bool,
    /// Its last `f`'s kind and `ref`, when it has one.
    pub(crate) formula: Option<(FormulaKind, Option<&'s str>)>,
}

/// Hand each cell of the sheet part `part` (read from `source`, within `limits`) and each
/// other child of its root to `visit`, in the order of the file, the part read to its end.
///
/// # Errors
/// The part's XML error, as the store meets it (the node limit counted per chunk of rows).
pub(crate) fn scan(
    part: &str,
    source: impl std::io::Read + Send,
    limits: &Limits,
    visit: &mut dyn FnMut(Fact<'_>),
) -> Result<(), SheetsError> {
    let mut reader = scan_stream(source, limits).map_err(|e| xml_error(part, e))?;
    let (mut walk, mut before, mut rows) = (Walk::default(), 0u32, 0usize);
    let mut cell = Reading::default();
    walk_part(&mut reader, &mut walk, &mut before, &mut |reader, met| {
        match met {
            Met::Data => {}
            Met::Other => visit(Fact::Other(&reader.element()?)),
            Met::Row(entry, _) => {
                cell.row(reader, &entry, visit)?;
                rows += 1;
                if rows % MAX_BLOCK_ROWS == 0 {
                    reader.reset_nodes();
                }
            }
        }
        Ok(true)
    })
    .map_err(|e| xml_error(part, e))?;
    Ok(())
}

/// A cell as it is read, its texts in buffers reused from cell to cell.
#[derive(Default)]
struct Reading {
    reference: String,
    has_reference: bool,
    kind: String,
    has_kind: bool,
    v: String,
    has_v: bool,
    is: bool,
    formula: Option<FormulaKind>,
    formula_ref: String,
    has_formula_ref: bool,
}

impl Reading {
    /// The row whose start was handed out last, up to and with its end: each `c` read and
    /// handed to `visit`.
    fn row(
        &mut self,
        reader: &mut Scan<'_>,
        entry: &RowEntry,
        visit: &mut dyn FnMut(Fact<'_>),
    ) -> Result<(), XmlError> {
        let mut column = 0u32;
        loop {
            match next(reader)? {
                Token::End => return Ok(()),
                Token::Start(tag) if is_tag(&tag, "c") => {
                    put(&mut self.reference, &mut self.has_reference, tag.attribute(None, "r"));
                    put(&mut self.kind, &mut self.has_kind, tag.attribute(None, "t"));
                    (self.has_v, self.is, self.formula) = (false, false, None);
                    self.read(reader)?;
                    column = self.hand(entry, column, visit);
                }
                Token::Start(_) => reader.skip()?,
                _ => {}
            }
        }
    }

    /// The cell's children, up to and with its end: what the facts ask read, the rest passed.
    fn read(&mut self, reader: &mut Scan<'_>) -> Result<(), XmlError> {
        loop {
            match next(reader)? {
                Token::End => return Ok(()),
                Token::Start(tag) if is_tag(&tag, "v") => {
                    self.v.clear();
                    lead(reader, &mut self.v)?;
                    self.has_v = true;
                }
                Token::Start(tag) if is_tag(&tag, "f") => {
                    self.formula = Some(FormulaKind::of(tag.attribute(None, "t")));
                    put(
                        &mut self.formula_ref,
                        &mut self.has_formula_ref,
                        tag.attribute(None, "ref"),
                    );
                    reader.skip()?;
                }
                Token::Start(tag) if is_tag(&tag, "is") => {
                    self.is = true;
                    reader.skip()?;
                }
                Token::Start(_) => reader.skip()?,
                _ => {}
            }
        }
    }

    /// Hand the cell read to `visit`, in the row `entry` after the column `before` (0.1's);
    /// its column (0.1's).
    fn hand(&self, entry: &RowEntry, before: u32, visit: &mut dyn FnMut(Fact<'_>)) -> u32 {
        let reference = self
            .has_reference
            .then_some(self.reference.as_str())
            .filter(|r| !r.is_empty());
        let (row, column, off_grid) = placed(reference, entry, before);
        let column = u32::try_from(column).unwrap_or(u32::MAX);
        let kind = Kind::of(self.has_kind.then_some(self.kind.as_str()).filter(|t| !t.is_empty()));
        // an inline string's value is its `is`, as the store reads it
        let is = kind == Kind::Inline && self.is;
        visit(Fact::Cell(FactCell {
            row: u32::try_from(row).unwrap_or(u32::MAX),
            column,
            off_grid,
            kind,
            v: (self.has_v && !is).then_some(self.v.as_str()),
            is,
            formula: self
                .formula
                .map(|kind| (kind, self.has_formula_ref.then_some(self.formula_ref.as_str()))),
        }));
        column
    }
}

/// `text` into `buffer`, and whether there is one.
fn put(buffer: &mut String, set: &mut bool, text: Option<&str>) {
    buffer.clear();
    *set = text.is_some();
    if let Some(text) = text {
        buffer.push_str(text);
    }
}
