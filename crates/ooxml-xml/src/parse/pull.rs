//! Owns: the pull reader -- a part's root element read as events, one at a time, with the
//! tree parser's own rules: the same start and end tags, namespace scopes and resolution,
//! text runs, references, CDATA, comments, processing instructions and limits (the methods
//! the tree is built with). A reader that needs a large part's elements one after another
//! (a sheet's rows) reads them without building the part's tree.
//!
//! Folding the events (a start opens an element, nodes are its children, an end closes it)
//! gives the root element [`super::parse`] gives; the test `pull_folds_to_the_tree` checks
//! it.
//!
//! Must not: keep what it has handed out (beyond the open elements' names and scopes), or
//! read past an error.

use super::text::TextBuf;
use super::{decoded, Core, Parser};
use crate::node::{Head, Node};
use crate::XmlError;
use ooxml_base::XmlLimits;
use std::collections::VecDeque;
use std::sync::Arc;

/// What the reader meets next in the root element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// An element's start tag: its name, namespace declarations and attributes. An empty
    /// element (`<a/>`) is a start and an end.
    Start(Arc<Head>),
    /// The end of the element started last and not yet ended.
    End,
    /// A child that is no element: text (references decoded, CDATA as text, adjoining runs
    /// one node, as in the tree), a comment, a processing instruction, or an entity
    /// reference libxml2 keeps.
    Node(Node),
}

/// An element whose end tag has not been read.
struct Open<'a> {
    raw: &'a str,
    scope_len: usize,
    scope_id: usize,
}

/// Where the reader is.
#[derive(PartialEq, Eq)]
enum State {
    /// Before the root's start tag.
    Root,
    /// Inside the root.
    Content,
    /// The root ended, and what follows it was checked.
    Done,
}

/// A part read as events ([`pull`]).
pub struct Pull<'a> {
    parser: Parser<'a>,
    open: Vec<Open<'a>>,
    text: TextBuf<'a>,
    /// Children met and not yet handed out.
    nodes: Vec<Node>,
    ready: VecDeque<Event>,
    state: State,
}

/// Read the part `input` as events within `limits`: `read` is given the reader, whose
/// [`Pull::next`] hands out the root element's events in document order. The declaration,
/// the document type and what comes before and after the root are read as the tree parser
/// reads them, and handed out as no event.
///
/// # Errors
/// The input's encoding or characters, or `read`'s own error (the reader's included).
pub fn pull<T>(
    input: &[u8],
    limits: &XmlLimits,
    read: impl FnOnce(&mut Pull<'_>) -> Result<T, XmlError>,
) -> Result<T, XmlError> {
    let text = decoded(input)?;
    let mut parser = Parser::new(Core::new(&text, limits));
    parser.core.prolog(&mut |_| {})?;
    let mut reader = Pull {
        parser,
        open: Vec::new(),
        text: TextBuf::default(),
        nodes: Vec::new(),
        ready: VecDeque::new(),
        state: State::Root,
    };
    read(&mut reader)
}

impl Pull<'_> {
    /// The next event; `None` once the root element has ended (and the rest of the part was
    /// found well formed).
    ///
    /// # Errors
    /// The part's XML error where the tree parser meets it.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<Event>, XmlError> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Ok(Some(event));
            }
            match self.state {
                State::Done => return Ok(None),
                State::Root => {
                    self.state = State::Content;
                    self.start(0)?;
                }
                State::Content => self.step()?,
            }
        }
    }

    /// The nodes met so far, handed out in order.
    fn hand_out_nodes(&mut self) {
        self.ready.extend(self.nodes.drain(..).map(Event::Node));
    }

    /// A start tag at `depth`: its start (and end, when empty).
    fn start(&mut self, depth: usize) -> Result<(), XmlError> {
        let tag = self.parser.start_tag(depth)?;
        self.ready.push_back(Event::Start(tag.head));
        if tag.empty {
            self.parser.core.restore_scope(tag.scope_len, tag.scope_id);
            self.ended()
        } else {
            self.open.push(Open {
                raw: tag.raw,
                scope_len: tag.scope_len,
                scope_id: tag.scope_id,
            });
            Ok(())
        }
    }

    /// An element ended: its end, and the rest of the part checked after the root's.
    fn ended(&mut self) -> Result<(), XmlError> {
        self.ready.push_back(Event::End);
        if self.open.is_empty() {
            self.parser.core.epilog(&mut |_| {})?;
            self.state = State::Done;
        }
        Ok(())
    }

    /// Read on in the content until there is something to hand out: the tree parser's
    /// content loop, one turn.
    fn step(&mut self) -> Result<(), XmlError> {
        match (self.parser.core.peek(), self.parser.core.peek_at(1)) {
            (None, _) => return Err(self.parser.core.err("premature end of data")),
            (Some(b'<'), Some(b'/')) => {
                self.parser.flush(&mut self.text, &mut self.nodes)?;
                let Some(open) = self.open.pop() else {
                    return Err(self.parser.core.err("an end tag without a start tag"));
                };
                self.parser.core.end_tag(open.raw.as_bytes())?;
                self.parser.core.restore_scope(open.scope_len, open.scope_id);
                self.hand_out_nodes();
                self.ended()?;
            }
            (Some(b'<'), Some(b'!')) => {
                self.parser.markup_in_content(&mut self.text, &mut self.nodes)?;
                self.hand_out_nodes();
            }
            (Some(b'<'), Some(b'?')) => {
                self.parser.flush(&mut self.text, &mut self.nodes)?;
                let pi = self.parser.pi()?;
                self.nodes.push(pi);
                self.hand_out_nodes();
            }
            (Some(b'<'), _) => {
                self.parser.flush(&mut self.text, &mut self.nodes)?;
                self.hand_out_nodes();
                self.start(self.open.len())?;
            }
            (Some(b'&'), _) => {
                self.parser.reference_in_content(&mut self.text, &mut self.nodes)?;
                self.hand_out_nodes();
            }
            (Some(_), _) => self.parser.core.text_run(&mut self.text)?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::{Element, Tree};
    use crate::parse;

    /// The root element the events fold into.
    fn fold(input: &[u8]) -> Result<Arc<Element>, XmlError> {
        pull(input, &XmlLimits::default(), |reader| {
            let mut stack: Vec<(Arc<Head>, Vec<Node>)> = Vec::new();
            while let Some(event) = reader.next()? {
                match event {
                    Event::Start(head) => stack.push((head, Vec::new())),
                    Event::Node(node) => stack.last_mut().expect("inside an element").1.push(node),
                    Event::End => {
                        let (head, children) = stack.pop().expect("an open element");
                        let element = Arc::new(Element::from_head(head, crate::Children::from_vec(children)));
                        match stack.last_mut() {
                            Some(parent) => parent.1.push(Node::Element(element)),
                            None => return Ok(element),
                        }
                    }
                }
            }
            unreachable!("the root ends before the events do")
        })
    }

    fn same(input: &str) {
        let tree: Tree = parse(input.as_bytes(), &XmlLimits::default()).unwrap();
        assert_eq!(*fold(input.as_bytes()).unwrap(), **tree.root(), "{input}");
    }

    #[test]
    fn pull_folds_to_the_tree() {
        for input in [
            "<a/>",
            "<?xml version=\"1.0\"?>\n<!-- c --><a x='1'>t&amp;u<![CDATA[<v>]]>w\r\n<b/><c:d xmlns:c='u'><c:e c:f='&#65;'/></c:d><?p q?>x</a><!-- after -->",
            "<w xmlns='m'><r><c r='A1' t='s'><v>0</v></c><c><f>SUM(A1)</f><v>1</v></c></r>\n<r/></w>",
        ] {
            same(input);
        }
    }

    #[test]
    fn errors_are_the_tree_parser_s() {
        for input in [
            "<a><b></a>",
            "<a>",
            "<a/><b/>",
            "<a x='1' x='2'/>",
            "<p:a/>",
            "<a>&undefined;</a>",
            "",
        ] {
            let expected = parse(input.as_bytes(), &XmlLimits::default()).unwrap_err();
            assert_eq!(fold(input.as_bytes()).unwrap_err(), expected, "{input}");
        }
    }
}
