//! Owns: reading a part into a [`Tree`] as libxml2 reads it with lxml's settings in
//! ooxml-edit 0.1's Python `xml.parse_xml` (frozen reference: `resolve_entities=False`, no
//! `huge_tree`): end-of-line and
//! attribute-value normalisation, character and predefined references decoded, CDATA as
//! text, whitespace outside the root dropped, entities never expanded, and libxml2's
//! well-formedness and namespace errors (an undeclared prefix, a duplicate attribute, `--`
//! in a comment, `]]>` in text, a character XML does not allow).
//!
//! One reading core, [`Core`], holds every reading rule: the document level here, tags,
//! namespace scopes and resolution in `content`, text and references in `text`, character
//! classes in `chars`. Two readers drive it: [`Parser`] builds the tree, sharing what it
//! builds through `intern` (and is what [`pull`] hands out as events), and [`scan`] hands out
//! borrowed tokens and builds nothing -- over a part in memory, or over a window of a part
//! read from a stream (`stream`). Both meet the same errors at the same offsets.
//!
//! Must not: expand an entity, fetch anything, or accept input beyond [`XmlLimits`].

mod chars;
mod content;
mod intern;
mod pull;
mod scan;
mod stream;
#[cfg(test)]
mod stream_tests;
mod text;

pub use pull::{pull, Event, Pull};
pub use scan::{
    resume, scan, scan_read, scan_read_with, scan_stream, scan_stream_with, scan_text, BorrowedName, Mark, PartText,
    Scan, Tag, Token,
};

use crate::encoding;
use crate::node::{Doctype, ExternalId, Node, Pi, Tree};
use crate::XmlError;
use chars::is_space;
use intern::Interner;
use ooxml_base::XmlLimits;
use std::borrow::Cow;
use std::sync::Arc;

/// Parse a part (UTF-8, UTF-16, US-ASCII or ISO-8859-1, as its byte-order mark or
/// declaration says) within `limits`.
pub fn parse(input: &[u8], limits: &XmlLimits) -> Result<Tree, XmlError> {
    let text = decoded(input)?;
    Parser::new(Core::new(&text, limits)).document()
}

/// A part's text: decoded as its byte-order mark or declaration says, every character one
/// XML allows.
fn decoded(input: &[u8]) -> Result<Cow<'_, str>, XmlError> {
    let text = encoding::decode(input)?;
    allowed(&text)?;
    Ok(text)
}

/// [`decoded`], the bytes handed over and kept as the text when they are UTF-8.
fn decoded_owned(input: Vec<u8>) -> Result<String, XmlError> {
    let text = encoding::decode_owned(input)?;
    allowed(&text)?;
    Ok(text)
}

/// Whether every character of `text` is one XML allows.
fn allowed(text: &str) -> Result<(), XmlError> {
    match encoding::first_invalid_char(text) {
        Some(offset) => Err(XmlError::Syntax {
            offset,
            message: "a character XML does not allow",
        }),
        None => Ok(()),
    }
}

/// A namespace binding in scope: the prefix as written (`None` for the default namespace)
/// and the URI, decoded. Owned, so a scope outlives the text it was read from (a scan's
/// window, a [`Mark`]); declarations are few.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Binding {
    prefix: Option<Box<str>>,
    uri: Box<str>,
}

/// A namespace declaration as read: its prefix (`None` for `xmlns`) and its URI, decoded.
pub(super) type Decl<'a> = (Option<&'a str>, Cow<'a, str>);

/// An attribute as read: its name as written, its offset and its value, decoded.
pub(super) type RawAttribute<'a> = (&'a str, usize, Cow<'a, str>);

/// A comment or processing instruction, as read.
pub(super) enum Misc<'a> {
    Comment(Cow<'a, str>),
    Pi(&'a str, Cow<'a, str>),
}

/// The reading core: the position in a part's text, its limits, what it carries from token to
/// token ([`Place`]), and every reading rule. It builds nothing; the reader driving it
/// ([`Parser`] or [`Scan`]) decides what is made of what it reads.
pub(super) struct Core<'a> {
    src: &'a str,
    s: &'a [u8],
    i: usize,
    limits: &'a XmlLimits,
    p: Place,
}

/// What reading carries from one token to the next, owning nothing of the text: the node
/// count, the namespace scope and the document's flags. A scan keeps it between tokens while
/// the text it reads moves ([`Scan`] over a stream), and a [`Mark`] keeps a copy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Place {
    nodes: usize,
    scope: Vec<Binding>,
    scope_id: usize,
    scopes_made: usize,
    standalone: bool,
    /// Whether an undeclared entity may stay a reference (an external DTD, not standalone).
    keep_entities: bool,
}

impl Place {
    /// One more node, within the limit.
    #[inline]
    pub(super) fn count_node(&mut self, limits: &XmlLimits) -> Result<(), XmlError> {
        self.nodes += 1;
        if self.nodes > limits.max_nodes {
            return Err(XmlError::Limit {
                what: "nodes in a part",
                limit: limits.max_nodes,
            });
        }
        Ok(())
    }

    /// Back to the scope an element's start found.
    #[inline]
    pub(super) fn restore_scope(&mut self, len: usize, id: usize) {
        self.scope.truncate(len);
        self.scope_id = id;
    }
}

/// The tree parser: the core, the sharing tables, and buffers reused from tag to tag.
pub(crate) struct Parser<'a> {
    core: Core<'a>,
    interner: Interner,
    tag_decls: Vec<Decl<'a>>,
    tag_attributes: Vec<RawAttribute<'a>>,
    tag_namespaces: Vec<crate::node::NamespaceDecl>,
    tag_resolved: Vec<crate::node::Attribute>,
}

impl<'a> Parser<'a> {
    fn new(core: Core<'a>) -> Self {
        Parser {
            interner: Interner::for_len(core.s.len()),
            core,
            tag_decls: Vec::new(),
            tag_attributes: Vec::new(),
            tag_namespaces: Vec::new(),
            tag_resolved: Vec::new(),
        }
    }

    fn document(mut self) -> Result<Tree, XmlError> {
        let (doctype, prolog) = self.prolog()?;
        let root = self.root_element()?;
        let epilog = self.epilog()?;
        Ok(Tree::new(doctype, prolog, root, epilog))
    }

    /// A comment or processing instruction as a node.
    fn misc_node(interner: &mut Interner, misc: Misc<'_>) -> Node {
        match misc {
            Misc::Comment(body) => Node::Comment(interner.atom(&body)),
            Misc::Pi(target, data) => {
                let data = interner.atom(&data);
                Node::Pi(Arc::new(Pi {
                    target: interner.atom(target),
                    data,
                }))
            }
        }
    }

    /// The document type and the nodes before the root element, up to its `<`.
    pub(super) fn prolog(&mut self) -> Result<(Option<Doctype>, Vec<Node>), XmlError> {
        let mut prolog = Vec::new();
        let interner = &mut self.interner;
        let doctype = self
            .core
            .prolog(&mut |misc| prolog.push(Self::misc_node(interner, misc)))?;
        Ok((doctype, prolog))
    }

    /// The nodes after the root element.
    pub(super) fn epilog(&mut self) -> Result<Vec<Node>, XmlError> {
        let mut epilog = Vec::new();
        let interner = &mut self.interner;
        self.core
            .epilog(&mut |misc| epilog.push(Self::misc_node(interner, misc)))?;
        Ok(epilog)
    }

    /// A comment in content, as a node.
    pub(super) fn comment(&mut self) -> Result<Node, XmlError> {
        let body = self.core.comment()?;
        Ok(Self::misc_node(&mut self.interner, Misc::Comment(body)))
    }

    /// A processing instruction in content, as a node.
    pub(super) fn pi(&mut self) -> Result<Node, XmlError> {
        let (target, data) = self.core.pi()?;
        Ok(Self::misc_node(&mut self.interner, Misc::Pi(target, data)))
    }
}

impl<'a> Core<'a> {
    #[inline]
    pub(super) fn new(src: &'a str, limits: &'a XmlLimits) -> Self {
        Core::at(src, limits, 0, Place::default())
    }

    /// The core at `i` in `src`, carrying `place`.
    #[inline]
    pub(super) fn at(src: &'a str, limits: &'a XmlLimits, i: usize, place: Place) -> Self {
        Core {
            src,
            s: src.as_bytes(),
            i,
            limits,
            p: place,
        }
    }

    /// Where the core stands, and what it carries.
    #[inline]
    pub(super) fn into_place(self) -> (usize, Place) {
        (self.i, self.p)
    }

    /// Read on in `src` (the text the core reads, or a prefix of it ending where a piece may
    /// be cut), from the same position.
    #[inline]
    pub(super) fn within(&mut self, src: &'a str) {
        self.src = src;
        self.s = src.as_bytes();
    }

    #[inline]
    pub(super) fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    #[inline]
    pub(super) fn peek_at(&self, ahead: usize) -> Option<u8> {
        self.s.get(self.i + ahead).copied()
    }

    #[inline]
    pub(super) fn starts(&self, prefix: &[u8]) -> bool {
        self.s.get(self.i..).is_some_and(|rest| rest.starts_with(prefix))
    }

    /// The text from `a` to `b` (both on character boundaries by construction).
    #[inline]
    pub(super) fn slice(&self, a: usize, b: usize) -> &'a str {
        self.src.get(a..b).unwrap_or_default()
    }

    #[inline]
    pub(super) fn err(&self, message: &'static str) -> XmlError {
        XmlError::Syntax {
            offset: self.i,
            message,
        }
    }

    /// Skip whitespace; whether there was any.
    #[inline]
    pub(super) fn skip_space(&mut self) -> bool {
        let start = self.i;
        while self.peek().is_some_and(is_space) {
            self.i += 1;
        }
        self.i > start
    }

    #[inline]
    pub(super) fn expect(&mut self, b: u8, message: &'static str) -> Result<(), XmlError> {
        if self.peek() == Some(b) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.err(message))
        }
    }

    /// Advance past the next `delimiter`, returning what came before it.
    #[inline]
    pub(super) fn until(&mut self, delimiter: &[u8], message: &'static str) -> Result<&'a str, XmlError> {
        let rest = self.s.get(self.i..).unwrap_or_default();
        let at = rest
            .windows(delimiter.len())
            .position(|w| w == delimiter)
            .ok_or_else(|| self.err(message))?;
        let found = self.slice(self.i, self.i + at);
        self.i += at + delimiter.len();
        Ok(found)
    }

    /// A name at the current position.
    #[inline(always)]
    pub(super) fn name(&mut self, message: &'static str) -> Result<&'a str, XmlError> {
        let len = chars::name_len(self.slice(self.i, self.s.len()));
        if len == 0 {
            return Err(self.err(message));
        }
        if len > self.limits.max_name_len {
            return Err(XmlError::Limit {
                what: "name length",
                limit: self.limits.max_name_len,
            });
        }
        let name = self.slice(self.i, self.i + len);
        self.i += len;
        Ok(name)
    }

    #[inline]
    pub(super) fn count_node(&mut self) -> Result<(), XmlError> {
        self.p.count_node(self.limits)
    }

    /// The XML declaration, the document type and what comes before the root element, up to
    /// its `<`; each comment and processing instruction handed to `misc`.
    pub(super) fn prolog(&mut self, misc: &mut dyn FnMut(Misc<'a>)) -> Result<Option<Doctype>, XmlError> {
        self.declaration_first()?;
        let mut doctype = None;
        while self.prolog_item(&mut doctype, misc)? {}
        self.prolog_end()?;
        Ok(doctype)
    }

    /// The XML declaration, if the text starts with one (at its start only).
    pub(super) fn declaration_first(&mut self) -> Result<(), XmlError> {
        if self.starts(b"<?xml") && self.peek_at(5).is_some_and(is_space) {
            self.declaration()?;
        }
        Ok(())
    }

    /// The next document type declaration, comment or processing instruction before the root
    /// (the document type into `doctype`, the others handed to `misc`); `false` when none is
    /// next.
    pub(super) fn prolog_item(
        &mut self,
        doctype: &mut Option<Doctype>,
        misc: &mut dyn FnMut(Misc<'a>),
    ) -> Result<bool, XmlError> {
        self.skip_space();
        if self.starts(b"<!DOCTYPE") {
            if doctype.is_some() {
                return Err(self.err("a second document type declaration"));
            }
            *doctype = Some(self.doctype()?);
            Ok(true)
        } else {
            self.misc(misc)
        }
    }

    /// The prolog's end: the root element's `<` next.
    pub(super) fn prolog_end(&self) -> Result<(), XmlError> {
        match self.peek() {
            Some(b'<') => Ok(()),
            None => Err(self.err("the document is empty")),
            Some(_) => Err(self.err("content before the root element")),
        }
    }

    /// What comes after the root element: comments and processing instructions only, each
    /// handed to `misc`.
    pub(super) fn epilog(&mut self, misc: &mut dyn FnMut(Misc<'a>)) -> Result<(), XmlError> {
        while self.epilog_item(misc)? {}
        Ok(())
    }

    /// The next comment or processing instruction after the root element, handed to `misc`;
    /// `false` at the end of the text.
    pub(super) fn epilog_item(&mut self, misc: &mut dyn FnMut(Misc<'a>)) -> Result<bool, XmlError> {
        self.skip_space();
        if self.peek().is_none() {
            return Ok(false);
        }
        if self.misc(misc)? {
            Ok(true)
        } else {
            Err(self.err("extra content at the end of the document"))
        }
    }

    /// A comment or processing instruction outside the root; `false` when neither is next.
    fn misc(&mut self, out: &mut dyn FnMut(Misc<'a>)) -> Result<bool, XmlError> {
        if self.starts(b"<!--") {
            let c = self.comment()?;
            out(Misc::Comment(c));
        } else if self.starts(b"<?") {
            let (target, data) = self.pi()?;
            out(Misc::Pi(target, data));
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// `<?xml version=... encoding=... standalone=...?>`: only `standalone` matters after
    /// decoding (the writer always writes its own declaration).
    fn declaration(&mut self) -> Result<(), XmlError> {
        self.i += 5;
        let mut seen_version = false;
        loop {
            let spaced = self.skip_space();
            if self.starts(b"?>") {
                self.i += 2;
                break;
            }
            if !spaced {
                return Err(self.err("malformed XML declaration"));
            }
            let key = self.name("malformed XML declaration")?;
            self.skip_space();
            self.expect(b'=', "malformed XML declaration")?;
            self.skip_space();
            let value = self.literal()?;
            match key {
                "version" if !seen_version && value.starts_with("1.") => seen_version = true,
                "encoding" if seen_version => {}
                "standalone" if seen_version && (value == "yes" || value == "no") => self.p.standalone = value == "yes",
                _ => return Err(self.err("malformed XML declaration")),
            }
        }
        if seen_version {
            Ok(())
        } else {
            Err(self.err("the XML declaration has no version"))
        }
    }

    /// A quoted literal (no references; DTD and declaration values).
    fn literal(&mut self) -> Result<&'a str, XmlError> {
        let quote = match self.peek() {
            Some(q @ (b'"' | b'\'')) => q,
            _ => return Err(self.err("a quoted value was expected")),
        };
        self.i += 1;
        self.until(&[quote], "an unterminated quoted value")
    }

    /// `<!DOCTYPE name (SYSTEM "s" | PUBLIC "p" "s")? >`; an internal subset is refused.
    fn doctype(&mut self) -> Result<Doctype, XmlError> {
        self.i += 9;
        if !self.skip_space() {
            return Err(self.err("space required after DOCTYPE"));
        }
        let name = self.name("a DOCTYPE name was expected")?;
        let spaced = self.skip_space();
        let external = if spaced && self.starts(b"SYSTEM") {
            self.i += 6;
            self.require_space()?;
            Some(ExternalId::System(self.literal()?.into()))
        } else if spaced && self.starts(b"PUBLIC") {
            self.i += 6;
            self.require_space()?;
            let public = self.literal()?;
            self.require_space()?;
            Some(ExternalId::Public(public.into(), self.literal()?.into()))
        } else {
            None
        };
        self.skip_space();
        if self.peek() == Some(b'[') {
            return Err(XmlError::Unsupported {
                what: "an internal DTD subset",
                offset: self.i,
            });
        }
        self.expect(b'>', "DOCTYPE improperly terminated")?;
        self.p.keep_entities = external.is_some() && !self.p.standalone;
        Ok(Doctype {
            name: name.into(),
            external,
        })
    }

    fn require_space(&mut self) -> Result<(), XmlError> {
        if self.skip_space() {
            Ok(())
        } else {
            Err(self.err("space required"))
        }
    }

    /// `<!-- ... -->`, with no `--` inside and no `-` last: its text, a node counted.
    pub(super) fn comment(&mut self) -> Result<Cow<'a, str>, XmlError> {
        self.i += 4;
        let start = self.i;
        let body = self.until(b"-->", "an unterminated comment")?;
        if body.contains("--") || body.ends_with('-') {
            return Err(XmlError::Syntax {
                offset: start,
                message: "double hyphen within a comment",
            });
        }
        self.count_node()?;
        Ok(normalise_eol(body))
    }

    /// `<?target data?>`: the whitespace after the target dropped, the data as written; a
    /// node counted.
    pub(super) fn pi(&mut self) -> Result<(&'a str, Cow<'a, str>), XmlError> {
        self.i += 2;
        let target = self.name("a processing instruction's target was expected")?;
        if target.eq_ignore_ascii_case("xml") {
            return Err(self.err("an XML declaration is allowed only at the start of the document"));
        }
        let data = if self.starts(b"?>") {
            self.i += 2;
            ""
        } else {
            self.require_space()?;
            self.skip_space();
            self.until(b"?>", "an unterminated processing instruction")?
        };
        self.count_node()?;
        Ok((target, normalise_eol(data)))
    }
}

/// `\r\n` and `\r` as `\n` (XML 1.0 section 2.11).
fn normalise_eol(s: &str) -> Cow<'_, str> {
    if s.contains('\r') {
        Cow::Owned(s.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(s)
    }
}
