//! Owns: a sheet part read row by row: each `row` of its `sheetData` handed out as an element
//! of its own or, read as a stream, as its cells ([`RowCells`], no tree built), and each other
//! child of the part's root (`dimension`, `cols`, `mergeCells`...) as an element, in the order
//! of the file.
//!
//! Must not: hold more than one row, or say what a row's cells hold.

use super::stream::RowCells;
use super::{fold, skip};
use crate::items::{is_head, is_tag};
use crate::SheetsError;
use ooxml_xml::{pull, scan, Element, Event, Limits, Pull, Scan, Token, XmlError};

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

/// Where a start tag of a sheet part is, as its root's children and `sheetData`'s rows are
/// walked.
#[derive(Default)]
struct Walk {
    /// 1: the root; 2: its children; 3: sheetData's.
    depth: usize,
    has_data: bool,
    in_data: bool,
}

/// What to do with a start tag.
enum Place {
    /// `sheetData`: read on into it.
    Data,
    /// Another child of the root: hand it out whole.
    Other,
    /// A row of `sheetData`: hand it out.
    Row,
    /// Something else in `sheetData`: read past it.
    Past,
    /// The root, or deeper than anything handed out: read on.
    On,
}

impl Walk {
    /// A start tag, of SpreadsheetML's `sheetData` or `row` (`data`, `row`).
    fn start(&mut self, data: bool, row: bool) -> Place {
        self.depth += 1;
        match self.depth {
            2 if data => {
                (self.in_data, self.has_data) = (true, true);
                Place::Data
            }
            2 => Place::Other,
            3 if self.in_data && row => Place::Row,
            3 => Place::Past,
            _ => Place::On,
        }
    }

    /// The element started under [`Place::Other`], [`Place::Row`] or [`Place::Past`] was read
    /// to its end.
    fn read_whole(&mut self) {
        self.depth -= 1;
    }

    /// An end tag.
    fn end(&mut self) {
        if self.depth == 2 {
            self.in_data = false;
        }
        self.depth = self.depth.saturating_sub(1);
    }
}

/// Hand `item` to `visit`; whether to read on (an error is kept in `failed`).
fn hand_out(
    visit: &mut dyn FnMut(SheetItem<'_>) -> Result<Flow, SheetsError>,
    item: SheetItem<'_>,
    failed: &mut Option<SheetsError>,
) -> bool {
    match visit(item) {
        Ok(Flow::Next) => true,
        Ok(Flow::Stop) => false,
        Err(error) => {
            *failed = Some(error);
            false
        }
    }
}

/// Read the sheet `part`'s `bytes`, handing each item to `visit`, rows in the `form` asked
/// for, until it stops; whether the part has a `sheetData`. Rows as cells are scanned
/// (`ooxml_xml::scan`, nothing interned); rows as elements are pulled and folded.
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
    let read = match form {
        RowForm::Tree => pull(bytes, limits, |reader| rows_folded(reader, visit, &mut failed)),
        RowForm::Cells => scan(bytes, limits, |reader| rows_scanned(reader, visit, &mut failed)),
    };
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

/// [`read_sheet`] with each row folded into an element.
fn rows_folded(
    reader: &mut Pull<'_>,
    visit: &mut dyn FnMut(SheetItem<'_>) -> Result<Flow, SheetsError>,
    failed: &mut Option<SheetsError>,
) -> Result<bool, XmlError> {
    let mut walk = Walk::default();
    while let Some(event) = reader.next()? {
        let head = match event {
            Event::Start(head) => head,
            Event::End => {
                walk.end();
                continue;
            }
            Event::Node(_) => continue,
        };
        let item = match walk.start(is_head(&head, "sheetData"), is_head(&head, "row")) {
            Place::Data | Place::On => continue,
            Place::Other => SheetItem::Other(fold(reader, head)?),
            Place::Row => SheetItem::Row(fold(reader, head)?),
            Place::Past => {
                skip(reader)?;
                walk.read_whole();
                continue;
            }
        };
        walk.read_whole();
        if !hand_out(visit, item, failed) {
            break;
        }
    }
    Ok(walk.has_data)
}

/// [`read_sheet`] with each row's cells scanned into one [`RowCells`], reused.
fn rows_scanned(
    reader: &mut Scan<'_>,
    visit: &mut dyn FnMut(SheetItem<'_>) -> Result<Flow, SheetsError>,
    failed: &mut Option<SheetsError>,
) -> Result<bool, XmlError> {
    let mut walk = Walk::default();
    let mut cells = RowCells::default();
    while let Some(token) = reader.next()? {
        let tag = match token {
            Token::Start(tag) => tag,
            Token::End => {
                walk.end();
                continue;
            }
            _ => continue,
        };
        let item = match walk.start(is_tag(&tag, "sheetData"), is_tag(&tag, "row")) {
            Place::Data | Place::On => continue,
            Place::Other => SheetItem::Other(reader.element()?),
            Place::Row => {
                cells.start(&tag);
                cells.read(reader)?;
                SheetItem::Cells(&cells)
            }
            Place::Past => {
                reader.skip()?;
                walk.read_whole();
                continue;
            }
        };
        walk.read_whole();
        if !hand_out(visit, item, failed) {
            break;
        }
    }
    Ok(walk.has_data)
}

/// How many cells of the sheet part `bytes` (SpreadsheetML's transitional `c`, at any depth)
/// hold a shared string (`t="s"`): counted from the start tags alone, scanned.
///
/// # Errors
/// The part's XML error.
pub(crate) fn shared_string_cells(part: &str, bytes: &[u8], limits: &Limits) -> Result<usize, SheetsError> {
    scan(bytes, limits, |reader| {
        let mut count = 0usize;
        while let Some(token) = reader.next()? {
            if let Token::Start(tag) = token {
                if tag.is(Some(crate::SML_NS), "c") && tag.attribute(None, "t") == Some("s") {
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
