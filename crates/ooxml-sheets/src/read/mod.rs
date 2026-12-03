//! Owns: reading a workbook's large parts without their trees -- the shared-string table item
//! by item through the pull reader (`ooxml_xml::pull`), each item folded into an element of
//! its own, handed out and dropped ([`strings::read_items`]); or scanned with no element built
//! and nothing interned (`ooxml_xml::scan`): an element's leading text and a string item's
//! text ([`stream`]), and where a sheet part's start tags are ([`sheet::Walk`], for `store`).
//!
//! Must not: type a value or know what a cell means (that is `cells`' and the chart
//! reader's); read a part whole into a tree.

mod fold;
pub(crate) mod sheet;
pub(crate) mod stream;
pub(crate) mod strings;

pub(crate) use fold::fold;
