//! Owns: a sheet part read row by row: each `row` of its `sheetData` handed out as an element
//! of its own or, read as a stream, as its cells ([`RowCells`], no tree built), and each other
//! child of the part's root (`dimension`, `cols`, `mergeCells`...) as an element, in the order
//! of the file.
//!
//! Must not: hold more than one row, or say what a row's cells hold.

use super::fold;
use super::stream::{skip, RowCells};
use crate::items::is_head;
use crate::SheetsError;
use ooxml_xml::{pull, Element, Event, Limits, XmlError};

/// How a sheet's rows are handed out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowForm {
    /// Each row as an element, to keep.
    Tree,
    /// Each row's cells, read as a stream into one [`RowCells`] reused from row to row.
    Cells,
}

/// What a sheet part holds, handed out in the order of the file.
pub(crate) enum SheetItem<'r> {
    /// A row of `sheetData`, with its cells ([`RowForm::Tree`]).
    Row(Element),
    /// A row of `sheetData`'s cells ([`RowForm::Cells`]).
    Cells(&'r RowCells),
    /// A child of the root that is not `sheetData` (`dimension`, `cols`, `mergeCells`...).
    Other(Element),
}

/// Whether a visit goes on.
#[derive(PartialEq, Eq)]
pub(crate) enum Flow {
    /// Read on.
    Next,
    /// Stop here: what follows is not read.
    Stop,
}

/// Read the sheet `part`'s `bytes`, handing each item to `visit`, rows in the `form` asked
/// for, until it stops; whether the part has a `sheetData`.
///
/// # Errors
/// The part's XML error, or `visit`'s.
pub(crate) fn read_sheet(
    part: &str,
    bytes: &[u8],
    limits: &Limits,
    form: RowForm,
    visit: &mut dyn FnMut(SheetItem<'_>) -> Result<Flow, SheetsError>,
) -> Result<bool, SheetsError> {
    let mut failed: Option<SheetsError> = None;
    let mut cells = RowCells::default();
    let read = pull(bytes, limits, |reader| {
        // depth 1: the root; 2: its children; 3: sheetData's.
        let mut depth = 0usize;
        let mut has_data = false;
        let mut in_data = false;
        while let Some(event) = reader.next()? {
            let head = match event {
                Event::Start(head) => head,
                Event::End => {
                    if depth == 2 {
                        in_data = false;
                    }
                    depth = depth.saturating_sub(1);
                    continue;
                }
                Event::Node(_) => continue,
            };
            depth += 1;
            let item = match depth {
                2 if is_head(&head, "sheetData") => {
                    (in_data, has_data) = (true, true);
                    continue;
                }
                2 => SheetItem::Other(fold(reader, head)?),
                3 if in_data && is_head(&head, "row") && form == RowForm::Tree => SheetItem::Row(fold(reader, head)?),
                3 if in_data && is_head(&head, "row") => {
                    cells.read(reader, head)?;
                    SheetItem::Cells(&cells)
                }
                3 => {
                    skip(reader)?;
                    depth -= 1;
                    continue;
                }
                _ => continue,
            };
            depth -= 1;
            let flow = visit(item);
            match flow {
                Ok(Flow::Next) => {}
                Ok(Flow::Stop) => return Ok(has_data),
                Err(error) => {
                    failed = Some(error);
                    return Ok(has_data);
                }
            }
        }
        Ok(has_data)
    });
    if let Some(error) = failed {
        return Err(error);
    }
    read.map_err(|error: XmlError| {
        SheetsError::Package(ooxml_opc::OpcError::Xml {
            part: part.to_owned(),
            error,
        })
    })
}

/// How many cells of the sheet part `bytes` (SpreadsheetML's transitional `c`, at any depth)
/// hold a shared string (`t="s"`): counted from the start tags alone, no element built.
///
/// # Errors
/// The part's XML error.
pub(crate) fn shared_string_cells(part: &str, bytes: &[u8], limits: &Limits) -> Result<usize, SheetsError> {
    pull(bytes, limits, |reader| {
        let mut count = 0usize;
        while let Some(event) = reader.next()? {
            if let Event::Start(head) = event {
                if head.name.is(Some(crate::SML_NS), "c")
                    && head
                        .attributes
                        .iter()
                        .any(|a| a.name.namespace().is_none() && a.name.local() == "t" && &*a.value == "s")
                {
                    count += 1;
                }
            }
        }
        Ok(count)
    })
    .map_err(|error: XmlError| {
        SheetsError::Package(ooxml_opc::OpcError::Xml {
            part: part.to_owned(),
            error,
        })
    })
}
