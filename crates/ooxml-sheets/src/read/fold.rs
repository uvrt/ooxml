//! Owns: one element and what is in it, folded from the pull reader's events into an
//! [`Element`] -- the element the tree parser gives for it -- or read past ([`skip`]).
//!
//! Must not: read past the element's end.

use ooxml_xml::{Children, Element, Event, Head, Node, Pull, XmlError};
use std::sync::Arc;

/// The element whose start, `head`, the reader has just handed out, with everything in it,
/// read up to and with its end.
///
/// # Errors
/// The part's XML error, or the events ending inside the element.
pub(crate) fn fold(reader: &mut Pull<'_>, head: Arc<Head>) -> Result<Element, XmlError> {
    let mut stack: Vec<(Arc<Head>, Vec<Node>)> = vec![(head, Vec::new())];
    while let Some(event) = reader.next()? {
        match event {
            Event::Start(head) => stack.push((head, Vec::new())),
            Event::Node(node) => {
                if let Some((_, children)) = stack.last_mut() {
                    children.push(node);
                }
            }
            Event::End => {
                let Some((head, children)) = stack.pop() else { break };
                let element = Element::from_head(head, Children::from_vec(children));
                match stack.last_mut() {
                    Some((_, parent)) => parent.push(Node::Element(Arc::new(element))),
                    None => return Ok(element),
                }
            }
        }
    }
    Err(XmlError::Syntax {
        offset: 0,
        message: "premature end of data",
    })
}

/// Read past the rest of the element whose start the reader has just handed out, up to and
/// with its end.
///
/// # Errors
/// The part's XML error.
pub(crate) fn skip(reader: &mut Pull<'_>) -> Result<(), XmlError> {
    let mut depth = 1usize;
    while depth > 0 {
        match reader.next()? {
            Some(Event::Start(_)) => depth += 1,
            Some(Event::End) => depth -= 1,
            Some(Event::Node(_)) => {}
            None => {
                return Err(XmlError::Syntax {
                    offset: 0,
                    message: "premature end of data",
                })
            }
        }
    }
    Ok(())
}
