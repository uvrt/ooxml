//! Owns: the shared-string table read item by item: each `si` of the part's root folded into
//! an element of its own and handed out, in the table's order.
//!
//! Must not: say what an item's text is (that is the caller's reading of it).

use super::fold;
use crate::items::is_head;
use crate::SheetsError;
use ooxml_xml::{pull, Element, Event, Limits, XmlError};

/// Read the table `part`'s `bytes`, handing each item to `visit`.
///
/// # Errors
/// The part's XML error.
pub(crate) fn read_items(
    part: &str,
    bytes: &[u8],
    limits: &Limits,
    visit: &mut dyn FnMut(Element),
) -> Result<(), SheetsError> {
    pull(bytes, limits, |reader| {
        let mut depth = 0usize;
        while let Some(event) = reader.next()? {
            match event {
                Event::Start(head) if depth == 1 && is_head(&head, "si") => visit(fold(reader, head)?),
                Event::Start(head) if depth == 1 => {
                    fold(reader, head)?;
                }
                Event::Start(_) => depth += 1,
                Event::End => depth = depth.saturating_sub(1),
                Event::Node(_) => {}
            }
        }
        Ok(())
    })
    .map_err(|error: XmlError| {
        SheetsError::Package(ooxml_opc::OpcError::Xml {
            part: part.to_owned(),
            error,
        })
    })
}
