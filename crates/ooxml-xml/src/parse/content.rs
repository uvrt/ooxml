//! Owns: elements -- the core's start-tag reading (name, namespace declarations and
//! attributes as read, with libxml2's checks), end tags, namespace scopes and resolution, and
//! the duplicate-attribute check; and the tree parser's content loop (an explicit stack, so
//! depth costs no native stack) and start tags made heads.
//!
//! Must not: decode text or references (`text` does), or recurse.

use super::chars::is_qname;
use super::text::TextBuf;
use super::{Binding, Core, Decl, Parser, RawAttribute};
use crate::name::Name;
use crate::node::{Attribute, Element, Head, NamespaceDecl, Node};
use crate::XmlError;
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";

/// An element whose end tag has not been read.
struct Open<'a> {
    head: Arc<Head>,
    raw: &'a str,
    /// Where its children start in the shared child buffer.
    start: usize,
    scope_len: usize,
    scope_id: usize,
}

/// The offset of the `>` that ends the start tag at `start` (quoted values skipped), or
/// `None` when a `<` or the end of input comes first (the full parse then says why).
fn tag_end(s: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    loop {
        match s.get(i)? {
            b'>' => return Some(i),
            b'<' => return None,
            &q @ (b'"' | b'\'') => {
                let rest = s.get(i + 1..)?;
                i += 2 + rest.iter().position(|&c| c == q)?;
            }
            _ => i += 1,
        }
    }
}

/// A start tag as read.
pub(super) struct StartTag<'a> {
    pub(super) head: Arc<Head>,
    pub(super) raw: &'a str,
    pub(super) empty: bool,
    pub(super) scope_len: usize,
    pub(super) scope_id: usize,
}

/// The namespace a name resolved to, as a handle into the scope it was resolved in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ns {
    /// In no namespace.
    None,
    /// The `xml` prefix's namespace.
    Xml,
    /// The URI of the scope's binding at this index.
    Bound(usize),
}

/// libxml2's duplicate-attribute check over one start tag's attributes: a name written twice,
/// or two names in one namespace with one local part.
pub(super) struct Duplicates {
    /// A set once there are many, so crafted input cannot make the check quadratic.
    seen: Option<HashSet<(Option<String>, String)>>,
}

impl Duplicates {
    pub(super) fn new(count: usize) -> Self {
        Duplicates {
            seen: (count > 16).then(HashSet::new),
        }
    }

    /// Whether the attribute `qualified` (local part `local`, in `namespace`) repeats one of
    /// the attributes `before` it, given as (qualified, namespace, local).
    #[inline]
    pub(super) fn repeats<'n>(
        &mut self,
        qualified: &str,
        namespace: Option<&str>,
        local: &str,
        mut before: impl Iterator<Item = (&'n str, Option<&'n str>, &'n str)>,
    ) -> bool {
        match self.seen.as_mut() {
            Some(seen) => {
                let as_written = !seen.insert((None, qualified.to_owned()));
                as_written || namespace.is_some_and(|ns| !seen.insert((Some(ns.to_owned()), local.to_owned())))
            }
            None => before.any(|(q, ns, l)| q == qualified || (ns.is_some() && ns == namespace && l == local)),
        }
    }
}

/// Where a start tag's declarations and attributes go as the core reads them (each reader
/// keeps them its own way).
pub(super) trait TagSink<'a> {
    /// How many declarations and attributes so far.
    fn count(&self) -> usize;
    /// A namespace declaration: its prefix (`None` for `xmlns`) and URI, decoded.
    fn declaration(&mut self, prefix: Option<&'a str>, uri: Cow<'a, str>);
    /// An attribute: its name as written, its offset and its value, decoded.
    fn attribute(&mut self, name: &'a str, offset: usize, value: Cow<'a, str>);
}

impl<'a> TagSink<'a> for (&mut Vec<Decl<'a>>, &mut Vec<RawAttribute<'a>>) {
    fn count(&self) -> usize {
        self.0.len() + self.1.len()
    }

    fn declaration(&mut self, prefix: Option<&'a str>, uri: Cow<'a, str>) {
        self.0.push((prefix, uri));
    }

    fn attribute(&mut self, name: &'a str, offset: usize, value: Cow<'a, str>) {
        self.1.push((name, offset, value));
    }
}

/// The local part of a name as written (checked to be a QName).
#[inline]
pub(super) fn local_part(qualified: &str) -> &str {
    qualified.split_once(':').map_or(qualified, |(_, local)| local)
}

impl<'a> Core<'a> {
    pub(super) fn end_tag(&mut self, open: &[u8]) -> Result<(), XmlError> {
        self.i += 2;
        let name = self.name("an end tag's name was expected")?;
        if name.as_bytes() != open {
            return Err(self.err("an end tag does not match its start tag"));
        }
        self.skip_space();
        self.expect(b'>', "an end tag was not closed")
    }

    #[inline]
    pub(super) fn restore_scope(&mut self, len: usize, id: usize) {
        self.p.restore_scope(len, id);
    }

    /// The scope's length and id, to restore when the element being started ends.
    #[inline]
    pub(super) fn scope_mark(&self) -> (usize, usize) {
        (self.p.scope.len(), self.p.scope_id)
    }

    /// The start of a start tag at nesting `depth` (0 for the root): the depth limit, and the
    /// element counted as a node.
    #[inline]
    pub(super) fn open_tag(&mut self, depth: usize) -> Result<(), XmlError> {
        if depth >= self.limits.max_depth {
            return Err(XmlError::Limit {
                what: "element depth",
                limit: self.limits.max_depth,
            });
        }
        self.count_node()
    }

    /// A start tag's `<` and element name (a QName): the name as written and its offset.
    #[inline]
    pub(super) fn element_name(&mut self) -> Result<(&'a str, usize), XmlError> {
        self.i += 1;
        let at = self.i;
        let raw = self.name("an element name was expected")?;
        if !is_qname(raw) {
            return Err(XmlError::Syntax {
                offset: at,
                message: "an element name is not a valid QName",
            });
        }
        Ok((raw, at))
    }

    /// The declarations and attributes of a start tag, up to `>` or `/>`; whether it was
    /// `/>`.
    pub(super) fn tag_body(&mut self, out: &mut impl TagSink<'a>) -> Result<bool, XmlError> {
        loop {
            let spaced = self.skip_space();
            match self.peek() {
                Some(b'>') => {
                    self.i += 1;
                    return Ok(false);
                }
                Some(b'/') => {
                    self.i += 1;
                    self.expect(b'>', "a start tag was not closed")?;
                    return Ok(true);
                }
                _ if !spaced => return Err(self.err("attributes must be separated by whitespace")),
                _ => {}
            }
            let offset = self.i;
            let name = self.name("an attribute name was expected")?;
            self.skip_space();
            self.expect(b'=', "an attribute without a value")?;
            self.skip_space();
            let value = self.attribute_value()?;
            if out.count() >= self.limits.max_attributes {
                return Err(XmlError::Limit {
                    what: "attributes on an element",
                    limit: self.limits.max_attributes,
                });
            }
            match namespace_decl(name, offset, &value)? {
                Some(Some(prefix)) => out.declaration(prefix, value),
                Some(None) => {}
                None if name != "xmlns:xml" => out.attribute(name, offset, value),
                None => {}
            }
        }
    }

    /// Bring a start tag's declarations (prefix and URI) into scope.
    #[inline]
    pub(super) fn enter_scope<'d>(&mut self, declared: impl ExactSizeIterator<Item = (Option<&'d str>, &'d str)>) {
        if declared.len() == 0 {
            return;
        }
        self.p.scope.extend(declared.map(|(prefix, uri)| Binding {
            prefix: prefix.map(Box::from),
            uri: Box::from(uri),
        }));
        self.p.scopes_made += 1;
        self.p.scope_id = self.p.scopes_made;
    }

    /// The namespace of the name `raw` (an attribute's when `attribute`) in the current scope.
    pub(super) fn resolve(&self, raw: &str, attribute: bool, offset: usize) -> Result<Ns, XmlError> {
        match raw.split_once(':').map(|(p, _)| p) {
            Some("xml") => Ok(Ns::Xml),
            Some(p) => self
                .p
                .scope
                .iter()
                .rposition(|b| b.prefix.as_deref() == Some(p))
                .map(Ns::Bound)
                .ok_or_else(|| XmlError::UndefinedPrefix {
                    prefix: p.to_owned(),
                    offset,
                }),
            None if attribute => Ok(Ns::None),
            None => Ok(match self.p.scope.iter().rposition(|b| b.prefix.is_none()) {
                Some(at) if self.p.scope.get(at).is_some_and(|b| !b.uri.is_empty()) => Ns::Bound(at),
                _ => Ns::None,
            }),
        }
    }

    /// The URI of a resolved namespace.
    #[inline]
    pub(super) fn uri(&self, ns: Ns) -> Option<&str> {
        scope_uri(&self.p.scope, ns)
    }
}

/// The URI of `ns` in `scope`.
#[inline]
pub(super) fn scope_uri(scope: &[Binding], ns: Ns) -> Option<&str> {
    match ns {
        Ns::None => None,
        Ns::Xml => Some(XML_NAMESPACE),
        Ns::Bound(at) => scope.get(at).map(|b| &*b.uri),
    }
}

/// An attribute name's QName check.
#[inline]
pub(super) fn check_attribute_name(name: &str, offset: usize) -> Result<(), XmlError> {
    if is_qname(name) {
        Ok(())
    } else {
        Err(XmlError::Syntax {
            offset,
            message: "an attribute name is not a valid QName",
        })
    }
}

/// `xmlns` / `xmlns:p` as a declaration: `Some(Some(prefix))`; `Some(None)` for `xmlns:xml`
/// bound to its own URI (which libxml2 drops); `None` for an ordinary attribute.
fn namespace_decl<'a>(name: &'a str, offset: usize, uri: &str) -> Result<Option<Option<Option<&'a str>>>, XmlError> {
    let prefix = match name.strip_prefix("xmlns") {
        Some("") => None,
        Some(rest) => match rest.strip_prefix(':') {
            Some(p) => Some(p),
            None => return Ok(None),
        },
        None => return Ok(None),
    };
    match prefix {
        Some("xml") if uri == XML_NAMESPACE => return Ok(Some(None)),
        Some("xml" | "xmlns") => {
            return Err(XmlError::Syntax {
                offset,
                message: "a reserved prefix redeclared",
            })
        }
        Some(p) if p.contains(':') || p.is_empty() => {
            return Err(XmlError::Syntax {
                offset,
                message: "a namespace prefix is not a valid NCName",
            })
        }
        Some(_) if uri.is_empty() => {
            return Err(XmlError::Syntax {
                offset,
                message: "an empty namespace URI for a prefix",
            })
        }
        _ => {}
    }
    Ok(Some(Some(prefix)))
}

impl<'a> Parser<'a> {
    /// The root element and everything in it.
    pub(super) fn root_element(&mut self) -> Result<Arc<Element>, XmlError> {
        let mut stack: Vec<Open<'a>> = Vec::new();
        let mut kids: Vec<Node> = Vec::new();
        let mut text = TextBuf::default();
        let mut tag = self.start_tag(0)?;
        loop {
            if tag.empty {
                self.core.restore_scope(tag.scope_len, tag.scope_id);
                let at = kids.len();
                let element = self.interner.element(tag.head, &mut kids, at);
                if stack.is_empty() {
                    return Ok(element);
                }
                kids.push(Node::Element(element));
            } else {
                let start = kids.len();
                stack.push(Open {
                    head: tag.head,
                    raw: tag.raw,
                    start,
                    scope_len: tag.scope_len,
                    scope_id: tag.scope_id,
                });
            }
            // content up to the next start tag, closing elements on the way
            loop {
                match (self.core.peek(), self.core.peek_at(1)) {
                    (None, _) => return Err(self.core.err("premature end of data")),
                    (Some(b'<'), Some(b'/')) => {
                        self.flush(&mut text, &mut kids)?;
                        let open = stack
                            .pop()
                            .ok_or_else(|| self.core.err("an end tag without a start tag"))?;
                        self.core.end_tag(open.raw.as_bytes())?;
                        self.core.restore_scope(open.scope_len, open.scope_id);
                        let element = self.interner.element(open.head, &mut kids, open.start);
                        if stack.is_empty() {
                            return Ok(element);
                        }
                        kids.push(Node::Element(element));
                    }
                    (Some(b'<'), Some(b'!')) => self.markup_in_content(&mut text, &mut kids)?,
                    (Some(b'<'), Some(b'?')) => {
                        self.flush(&mut text, &mut kids)?;
                        let pi = self.pi()?;
                        kids.push(pi);
                    }
                    (Some(b'<'), _) => {
                        self.flush(&mut text, &mut kids)?;
                        tag = self.start_tag(stack.len())?;
                        break;
                    }
                    (Some(b'&'), _) => self.reference_in_content(&mut text, &mut kids)?,
                    (Some(_), _) => self.core.text_run(&mut text)?,
                }
            }
        }
    }

    /// `<!--` or `<![CDATA[` inside an element.
    pub(super) fn markup_in_content(&mut self, text: &mut TextBuf<'a>, kids: &mut Vec<Node>) -> Result<(), XmlError> {
        if self.core.starts(b"<!--") {
            self.flush(text, kids)?;
            let c = self.comment()?;
            kids.push(c);
            Ok(())
        } else {
            self.core.cdata(text)
        }
    }

    /// A start tag at nesting `depth` (0 for the root): name, declarations, attributes.
    pub(super) fn start_tag(&mut self, depth: usize) -> Result<StartTag<'a>, XmlError> {
        self.core.open_tag(depth)?;
        let tag_start = self.core.i;
        let s = self.core.s;
        let tag = tag_end(s, tag_start).and_then(|end| s.get(tag_start..=end));
        if let Some(found) = tag.and_then(|bytes| self.interner.tag(self.core.p.scope_id, bytes)) {
            // a tag read before in this scope: the same head (it declares no namespaces)
            let raw = self
                .core
                .slice(tag_start + 1, tag_start + 1 + found.head.name.qualified().len());
            self.core.i = tag_start + tag.map_or(0, <[u8]>::len);
            let (scope_len, scope_id) = self.core.scope_mark();
            return Ok(StartTag {
                head: found.head,
                raw,
                empty: found.empty,
                scope_len,
                scope_id,
            });
        }
        let (raw, at) = self.core.element_name()?;
        let (scope_len, scope_id) = self.core.scope_mark();
        // the buffers are reused from tag to tag (taken here, given back below)
        let mut decls = std::mem::take(&mut self.tag_decls);
        let mut raw_attributes = std::mem::take(&mut self.tag_attributes);
        let mut namespaces = std::mem::take(&mut self.tag_namespaces);
        let mut attributes = std::mem::take(&mut self.tag_resolved);
        decls.clear();
        raw_attributes.clear();
        namespaces.clear();
        attributes.clear();
        let empty = self.core.tag_body(&mut (&mut decls, &mut raw_attributes));
        let head = empty.and_then(|empty| {
            self.core
                .enter_scope(decls.iter().map(|(prefix, uri)| (*prefix, &**uri)));
            namespaces.extend(decls.iter().map(|(prefix, uri)| NamespaceDecl {
                prefix: prefix.map(|p| self.interner.atom(p)),
                uri: self.interner.atom(uri),
            }));
            let name = self.resolve(raw, false, at)?;
            self.attributes(&raw_attributes, &mut attributes)?;
            Ok((self.interner.head(name, &namespaces, &attributes), empty))
        });
        self.tag_decls = decls;
        self.tag_attributes = raw_attributes;
        self.tag_namespaces = namespaces;
        self.tag_resolved = attributes;
        let (head, empty) = head?;
        if head.namespaces.is_empty() {
            if let Some(bytes) = s.get(tag_start..self.core.i) {
                self.interner.remember_tag(scope_id, bytes, &head, empty);
            }
        }
        Ok(StartTag {
            head,
            raw,
            empty,
            scope_len,
            scope_id,
        })
    }

    /// The shared name for `raw` in the current scope.
    fn resolve(&mut self, raw: &str, attribute: bool, offset: usize) -> Result<Name, XmlError> {
        let core = &self.core;
        self.interner.name(core.p.scope_id, attribute, raw, |interner| {
            let ns = core.resolve(raw, attribute, offset)?;
            Ok(core.uri(ns).map(|u| interner.atom(u)))
        })
    }

    /// Attributes resolved, with libxml2's duplicate checks (as written, and by namespace).
    fn attributes(&mut self, raw: &[RawAttribute<'a>], out: &mut Vec<Attribute>) -> Result<(), XmlError> {
        let mut duplicates = Duplicates::new(raw.len());
        for (name, offset, value) in raw {
            check_attribute_name(name, *offset)?;
            let name = self.resolve(name, true, *offset)?;
            let before = out
                .iter()
                .map(|a| (a.name.qualified(), a.name.namespace(), a.name.local()));
            if duplicates.repeats(name.qualified(), name.namespace(), name.local(), before) {
                return Err(XmlError::Syntax {
                    offset: *offset,
                    message: "an attribute is redefined",
                });
            }
            out.push(Attribute {
                name,
                value: self.interner.atom(value),
            });
        }
        Ok(())
    }
}

impl<'a> Core<'a> {
    /// `<![CDATA[` inside an element, appended to `text`; any other `<!` is an error.
    pub(super) fn cdata(&mut self, text: &mut TextBuf<'a>) -> Result<(), XmlError> {
        if self.starts(b"<![CDATA[") {
            self.i += 9;
            let body = self.until(b"]]>", "an unterminated CDATA section")?;
            self.append_text(text, body)
        } else {
            Err(self.err("markup not allowed in content"))
        }
    }
}
