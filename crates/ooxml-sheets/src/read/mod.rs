//! Owns: reading a workbook's large parts without their trees -- a sheet row by row and the
//! shared-string table item by item -- through the pull reader (`ooxml_xml::pull`): each row,
//! item or other child of the part's root is folded into an element of its own, handed out
//! and dropped, so one is held at a time ([`sheet::read_sheet`], [`strings::read_items`]); or
//! scanned with no element built and nothing interned (`ooxml_xml::scan`) -- a row's cells,
//! an item's text ([`stream`]).
//!
//! Must not: type a value or know what a cell means (that is `cells`' and the chart
//! reader's); read a part whole into a tree.

mod fold;
pub(crate) mod sheet;
pub(crate) mod stream;
pub(crate) mod strings;

pub(crate) use fold::{fold, skip};
