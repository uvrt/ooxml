//! Owns: a sheet part read once from its start to its end for what a whole pass finds of it
//! ([`scan`]): each row decoded as the store decodes it ([`super::block`]), handed out, and let
//! go before the next is read; the root's other children handed out whole, in the order of the
//! file. Nothing is kept, and the sheet's store is not touched: a page read after it reads the
//! store only as far as the page.
//!
//! A reader that holds nothing per node it has passed, it counts the part's node limit
//! (`max_nodes`) per chunk of [`MAX_BLOCK_ROWS`] rows, as a streamed bulk read counts it per
//! page (round 69, Q4); the store, which keeps what it reads, counts it per part. A sheet past
//! the limit is scanned, and its store refuses where its reading gets past the limit.
//!
//! Must not: keep a row, or type a value.

use super::block::{CellRead, RowBlock};
use super::index::{walk_part, Met};
use super::{xml_error, Item, MAX_BLOCK_ROWS};
use crate::read::sheet::Walk;
use crate::SheetsError;
use ooxml_xml::{scan_stream, Limits};

/// Hand each row of the sheet part `part` (read from `source`, within `limits`) and each
/// other child of its root to `visit`, in the order of the file, the part read to its end.
///
/// # Errors
/// The part's XML error, as the store meets it (the node limit counted per chunk of rows).
pub(crate) fn scan(
    part: &str,
    source: impl std::io::Read + Send,
    limits: &Limits,
    visit: &mut dyn FnMut(Item<'_>),
) -> Result<(), SheetsError> {
    let mut reader = scan_stream(source, limits).map_err(|e| xml_error(part, e))?;
    let (mut walk, mut before, mut rows) = (Walk::default(), 0u32, 0usize);
    let (mut block, mut cell) = (RowBlock::new(0), CellRead::default());
    walk_part(&mut reader, &mut walk, &mut before, &mut |reader, met| {
        match met {
            Met::Data => {}
            Met::Other => visit(Item::Other(&reader.element()?)),
            Met::Row(entry, _) => {
                block.read_alone(rows, reader, entry, &mut cell)?;
                if let Some(view) = block.row(0) {
                    visit(Item::Row(view));
                }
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
