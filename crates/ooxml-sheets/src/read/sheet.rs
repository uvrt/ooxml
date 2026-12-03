//! Owns: where a start tag of a sheet part is, as its root's children and `sheetData`'s rows
//! are walked ([`Walk`]: a row, another child of the root, something else in `sheetData`),
//! for the readers that scan a sheet part (`store`'s index pass and its blocks); and the count
//! of a part's shared-string cells ([`shared_string_cells`]).
//!
//! Must not: hold a row, or say what a row's cells hold.

use crate::SheetsError;
use ooxml_xml::{scan, Limits, Token, XmlError};

/// Where a start tag of a sheet part is, as its root's children and `sheetData`'s rows are
/// walked.
#[derive(Default)]
pub(crate) struct Walk {
    /// 1: the root; 2: its children; 3: sheetData's.
    depth: usize,
    in_data: bool,
}

/// What to do with a start tag.
pub(crate) enum Place {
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
    /// A walk read on inside `sheetData`, `depth` elements open.
    pub(crate) fn in_data(depth: usize) -> Walk {
        Walk {
            depth,
            in_data: true,
        }
    }

    /// A start tag, of SpreadsheetML's `sheetData` or `row` (`data`, `row`).
    pub(crate) fn start(&mut self, data: bool, row: bool) -> Place {
        self.depth += 1;
        match self.depth {
            2 if data => {
                self.in_data = true;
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
    pub(crate) fn read_whole(&mut self) {
        self.depth -= 1;
    }

    /// An end tag.
    pub(crate) fn end(&mut self) {
        if self.depth == 2 {
            self.in_data = false;
        }
        self.depth = self.depth.saturating_sub(1);
    }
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
