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
//! The same pass finds a writer's rows ([`super::rows`], round 69): with a [`Found`], every
//! token of `sheetData` is also weighed for it, so a first write reads the sheet once, its
//! facts and its rows together. A cell is read from its tokens as they come (each token
//! weighed once by both), not by a reader that passes over what it does not ask for.
//!
//! Must not: keep a cell, or type a value.

use super::block::{placed, FormulaKind, Kind};
use super::index::{walk_part_seen, Met};
use super::rows::Found;
use super::{xml_error, RowEntry, MAX_BLOCK_ROWS};
use crate::items::is_tag;
use crate::read::sheet::Walk;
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
    pass(part, source, limits, Some(visit), None).map(|_| ())
}

/// The one pass over the sheet part `part`: [`scan`]'s, handing `visit` (when given) the
/// facts, and every token of `sheetData` and around it to `found` (when given); the part's
/// nodes, all told.
///
/// # Errors
/// As [`scan`].
pub(super) fn pass(
    part: &str,
    source: impl std::io::Read + Send,
    limits: &Limits,
    visit: Option<&mut dyn FnMut(Fact<'_>)>,
    found: Option<&mut Found>,
) -> Result<usize, SheetsError> {
    let facts = visit.is_some();
    let mut none = |_: Fact<'_>| {};
    let mut visit: &mut dyn FnMut(Fact<'_>) = match visit {
        Some(visit) => visit,
        None => &mut none,
    };
    let mut reader = scan_stream(source, limits).map_err(|e| xml_error(part, e))?;
    let (mut walk, mut before, mut rows, mut nodes) = (Walk::default(), 0u32, 0usize, 0usize);
    let mut cell = Reading::default();
    // the walk's own tokens (handed to `seen`) and the rows' (read below) both go to `found`,
    // never at once
    let found = found.map(std::cell::RefCell::new);
    let mut seen = |token: &Token<'_>, start: usize, end: usize| {
        if let Some(found) = &found {
            found.borrow_mut().token(token, start, end);
        }
    };
    let seen: Option<super::index::Seen<'_>> = if found.is_some() { Some(&mut seen) } else { None };
    walk_part_seen(&mut reader, &mut walk, &mut before, seen, &mut |reader, met| {
        let mut found = found.as_ref().map(|f| f.borrow_mut());
        match met {
            Met::Data => {}
            Met::Other => {
                if facts {
                    visit(Fact::Other(&reader.element()?));
                } else {
                    reader.skip()?;
                }
                if let Some(found) = found.as_mut() {
                    found.read_whole();
                }
            }
            Met::Row(entry, _) => {
                cell.row(
                    reader,
                    &entry,
                    facts.then_some(&mut visit),
                    found.as_mut().map(|f| &mut ***f),
                )?;
                rows += 1;
                if rows % MAX_BLOCK_ROWS == 0 {
                    nodes += reader.reset_nodes();
                }
            }
        }
        Ok(true)
    })
    .map_err(|e| xml_error(part, e))?;
    Ok(nodes + reader.reset_nodes())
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
    /// Whether the `v` being read still takes text: up to its first token that is not text
    /// (as 0.1 reads a `v`'s leading text).
    taking: bool,
    is: bool,
    formula: Option<FormulaKind>,
    formula_ref: String,
    has_formula_ref: bool,
    /// The column 0.1 gave the row's cell read last.
    column: u32,
    /// Whether the row's child open is a `c`.
    in_cell: bool,
}

impl Reading {
    /// The row whose start was handed out last, up to and with its end, each token handed to
    /// `found` (when given) and, with `visit`, each `c` read for its facts and handed to it.
    fn row(
        &mut self,
        reader: &mut Scan<'_>,
        entry: &RowEntry,
        mut visit: Option<&mut &mut dyn FnMut(Fact<'_>)>,
        mut found: Option<&mut Found>,
    ) -> Result<(), XmlError> {
        self.column = 0;
        // the elements open inside the row
        let mut open = 0usize;
        loop {
            let start = reader.offset();
            let Some((token, end)) = reader.next_spanned()? else {
                return Err(XmlError::Syntax {
                    offset: 0,
                    message: "premature end of data",
                });
            };
            if let Some(found) = found.as_deref_mut() {
                found.token(&token, start, end);
            }
            let ended = matches!(token, Token::End) && open == 0;
            if let Some(visit) = visit.as_mut() {
                self.token(&token, open, entry, &mut **visit);
            }
            match token {
                Token::Start(_) => open += 1,
                Token::End if ended => return Ok(()),
                Token::End => open -= 1,
                _ => {}
            }
        }
    }

    /// The row's `token`, met with `open` elements open inside the row: a cell's start, its
    /// children's starts and its `v`'s text taken, its end handed to `visit`.
    fn token(&mut self, token: &Token<'_>, open: usize, entry: &RowEntry, visit: &mut dyn FnMut(Fact<'_>)) {
        match (token, open) {
            (Token::Start(tag), 0) => {
                self.in_cell = is_tag(tag, "c");
                self.taking = false;
                if !self.in_cell {
                    return;
                }
                put(&mut self.reference, &mut self.has_reference, tag.attribute(None, "r"));
                put(&mut self.kind, &mut self.has_kind, tag.attribute(None, "t"));
                (self.has_v, self.is, self.formula, self.taking) = (false, false, None, false);
            }
            (Token::Start(tag), 1) if is_tag(tag, "v") => {
                self.v.clear();
                self.has_v = true;
                self.taking = true;
            }
            (Token::Start(tag), 1) if is_tag(tag, "f") => {
                self.formula = Some(FormulaKind::of(tag.attribute(None, "t")));
                put(
                    &mut self.formula_ref,
                    &mut self.has_formula_ref,
                    tag.attribute(None, "ref"),
                );
            }
            (Token::Start(tag), 1) if is_tag(tag, "is") => self.is = true,
            (Token::Text(run), 2) if self.taking => self.v.push_str(run),
            // a cell's end (a row's other children, and what they hold, pass)
            (Token::End, 1) if self.in_cell => {
                self.column = self.hand(entry, self.column, visit);
                self.in_cell = false;
            }
            _ => self.taking = false,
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
