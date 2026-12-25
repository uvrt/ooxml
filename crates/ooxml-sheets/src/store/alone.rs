//! Owns: a sheet part read once from its start to its end by a reader that keeps nothing it
//! has passed ([`Alone`]): the store's walk of the part ([`super::index::walk_part_seen`]), kept
//! between reads so that a reader can stop and go on, its node limit (`max_nodes`) counted
//! per chunk of [`MAX_BLOCK_ROWS`] rows, as a streamed bulk read counts it per page (round
//! 69, Q4); and the part's rows decoded by the store's own reader into blocks of a given
//! number of rows, each handed out before the next is read ([`RowWindows`], round 71: the
//! workbook stream).
//!
//! Must not: keep a row it has handed out, or touch the sheet's store.

use super::block::CellRead;
use super::index::{walk_part_seen, Met, Placed, Seen};
use super::{xml_error, RowBlock, MAX_BLOCK_ROWS};
use crate::read::sheet::Walk;
use crate::SheetsError;
use ooxml_xml::{scan_stream, Element, Limits, Scan, XmlError};
use std::sync::Arc;

/// A store-less walk of a sheet part: the scan and where its walk of the part is.
pub(super) struct Alone {
    scan: Scan<'static>,
    walk: Walk,
    /// The number 0.1 gave the row met last.
    before: u32,
    /// The rows met so far.
    rows: usize,
    /// The nodes counted before the last reset of the count.
    nodes: usize,
    ended: bool,
}

impl Alone {
    /// The walk of the part `part`, read from `source` within `limits`, at its start.
    ///
    /// # Errors
    /// The part's XML error (its prolog).
    pub(super) fn new(
        part: &str,
        source: impl std::io::Read + Send + 'static,
        limits: &Limits,
    ) -> Result<Alone, SheetsError> {
        Ok(Alone {
            scan: scan_stream(source, limits).map_err(|e| xml_error(part, e))?,
            walk: Walk::default(),
            before: 0,
            rows: 0,
            nodes: 0,
            ended: false,
        })
    }

    /// Walk on, handing each thing the walk meets to `meet` (which reads a row or another
    /// child to its end, and says whether to walk on); whether the part ended (else `meet`
    /// stopped the walk, which goes on from there at the next call).
    ///
    /// # Errors
    /// The part's XML error, or `meet`'s.
    pub(super) fn walk(
        &mut self,
        meet: &mut dyn FnMut(&mut Scan<'static>, Met) -> Result<bool, XmlError>,
    ) -> Result<bool, XmlError> {
        self.walk_seen(None, meet)
    }

    /// [`Alone::walk`], each token the walk reads itself (not those `meet` reads) handed to
    /// `seen` first.
    ///
    /// # Errors
    /// As [`Alone::walk`].
    pub(super) fn walk_seen(
        &mut self,
        seen: Option<Seen<'_>>,
        meet: &mut dyn FnMut(&mut Scan<'static>, Met) -> Result<bool, XmlError>,
    ) -> Result<bool, XmlError> {
        if self.ended {
            return Ok(true);
        }
        let (rows, nodes) = (&mut self.rows, &mut self.nodes);
        let ended = walk_part_seen(
            &mut self.scan,
            &mut self.walk,
            &mut self.before,
            seen,
            &mut |reader, met| {
                let row = matches!(met, Met::Row(..));
                let on = meet(reader, met)?;
                if row {
                    *rows += 1;
                    if (*rows).is_multiple_of(MAX_BLOCK_ROWS) {
                        *nodes += reader.reset_nodes();
                    }
                }
                Ok(on)
            },
        );
        self.ended = !matches!(ended, Ok(false));
        ended
    }
}

impl Alone {
    /// The part's nodes met so far, all told (the per-chunk count added up).
    pub(super) fn nodes(&mut self) -> usize {
        self.nodes += self.scan.reset_nodes();
        self.nodes
    }
}

/// What [`RowWindows::next`] hands out, in the order of the file.
pub(crate) enum Window {
    /// A child of the root other than `sheetData`.
    Other(Element),
    /// The rows read since the last window (at most the window's size, at least one),
    /// decoded as the store decodes them.
    Rows(Placed),
}

/// A sheet part's rows read in blocks of at most a given number of rows, the root's other
/// children between them as the file places them.
pub(crate) struct RowWindows {
    part: String,
    alone: Alone,
    rows: usize,
    cell: CellRead,
    /// The rows met so far.
    index: usize,
    /// A child met while a block was being read: handed after it.
    other: Option<Element>,
}

impl RowWindows {
    /// The part `part`'s windows of at most `rows` rows (at least 1), read from `source`
    /// within `limits`.
    ///
    /// # Errors
    /// The part's XML error (its prolog).
    pub(crate) fn new(
        part: &str,
        source: impl std::io::Read + Send + 'static,
        limits: &Limits,
        rows: usize,
    ) -> Result<RowWindows, SheetsError> {
        Ok(RowWindows {
            part: part.to_owned(),
            alone: Alone::new(part, source, limits)?,
            rows: rows.max(1),
            cell: CellRead::default(),
            index: 0,
            other: None,
        })
    }

    /// The next window; `None` past the part's end.
    ///
    /// # Errors
    /// The part's XML error.
    pub(crate) fn next(&mut self) -> Result<Option<Window>, SheetsError> {
        if let Some(element) = self.other.take() {
            return Ok(Some(Window::Other(element)));
        }
        let (rows, cell, index, other) = (self.rows, &mut self.cell, &mut self.index, &mut self.other);
        let first = *index;
        let mut block = RowBlock::default();
        self.alone
            .walk(&mut |reader, met| {
                match met {
                    Met::Data => {}
                    Met::Other => {
                        *other = Some(reader.element()?);
                        return Ok(false);
                    }
                    Met::Row(entry, _) => {
                        block.read_row(reader, entry, cell)?;
                        *index += 1;
                        if block.rows() >= rows {
                            return Ok(false);
                        }
                    }
                }
                Ok(true)
            })
            .map_err(|e| xml_error(&self.part, e))?;
        if block.rows() > 0 {
            return Ok(Some(Window::Rows(Placed {
                first,
                block: Arc::new(block.finish()),
            })));
        }
        Ok(self.other.take().map(Window::Other))
    }
}
