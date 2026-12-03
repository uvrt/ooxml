//! Owns: the shared-string table read item by item: each `si` of the part's root folded into
//! an element of its own and handed out, in the table's order ([`read_items`]); or each
//! item's text read as a stream as xlsx-agent 0.1 reads it, no element built
//! ([`read_item_texts`]).
//!
//! Must not: decode an item's escapes, or say what an item's text is beyond 0.1's reading.

use super::fold;
use super::stream::{item, skip};
use crate::items::is_head;
use crate::SheetsError;
use ooxml_xml::{pull, Element, Event, Limits, XmlError};

/// Each item's text in the table `part`'s `bytes`, as 0.1 reads it ([`super::stream::item`],
/// escapes not decoded), in the table's order.
///
/// # Errors
/// The part's XML error.
pub(crate) fn read_item_texts(part: &str, bytes: &[u8], limits: &Limits) -> Result<Vec<String>, SheetsError> {
    pull(bytes, limits, |reader| {
        let mut texts = Vec::new();
        let mut depth = 0usize;
        while let Some(event) = reader.next()? {
            match event {
                Event::Start(head) if depth == 1 && is_head(&head, "si") => {
                    let mut text = String::new();
                    item(reader, &mut text)?;
                    texts.push(text);
                }
                Event::Start(_) if depth == 1 => skip(reader)?,
                Event::Start(_) => depth += 1,
                Event::End => depth = depth.saturating_sub(1),
                Event::Node(_) => {}
            }
        }
        Ok(texts)
    })
    .map_err(|error: XmlError| {
        SheetsError::Package(ooxml_opc::OpcError::Xml {
            part: part.to_owned(),
            error,
        })
    })
}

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
