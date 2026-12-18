//! Owns: the write contract for a touched part (ADR-004) -- the bytes libxml2's xmlsave
//! writes for `etree.tostring(tree, xml_declaration=True, encoding="UTF-8",
//! standalone=True)`, which ooxml-edit 0.1's Python `xml.serialize` wrote (frozen reference). The algorithm, so
//! that no library defines it:
//!
//! 1. The declaration `<?xml version='1.0' encoding='UTF-8' standalone='yes'?>` and a line
//!    feed, whatever the part's own declaration said (or if it had none).
//! 2. A document type declaration, if any: `<!DOCTYPE name`, then ` PUBLIC "p" "s"` or
//!    ` SYSTEM "s"` (a literal holding `"` and no `'` in single quotes), then `>` and a line
//!    feed.
//! 3. Comments and processing instructions before the root, with nothing between them; the
//!    root; those after the root, with nothing between them. No trailing line feed.
//! 4. An element: `<` and its name as written; each namespace declaration
//!    (` xmlns="u"` / ` xmlns:p="u"`), then each attribute (` n="v"`), in order; `/>` when
//!    it has no children, else `>`, the children and `</name>`.
//! 5. Text with `&`, `<`, `>` and carriage return escaped (`&amp;` `&lt;` `&gt;` `&#13;`);
//!    attribute values and namespace URIs with `&` `<` `>` `"` and line feed, carriage
//!    return and tab escaped (`&quot;` `&#10;` `&#13;` `&#9;`). Everything else, non-ASCII
//!    included, as UTF-8.
//! 6. A comment `<!--c-->`; a processing instruction `<?target data?>` (`<?target?>` with no
//!    data); an entity reference `&name;`.
//!
//! Must not: write any other form, pretty-print, or depend on how the part was read.

use crate::escape::{lxml_attribute_table, lxml_text_table, write_with};
use crate::node::{Doctype, Element, ExternalId, Node, Tree};
use crate::rope::Iter;

const DECLARATION: &[u8] = b"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n";

impl Tree {
    /// The part's bytes in the write contract's form.
    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.write_to(&mut out);
        out
    }

    /// Append the part's bytes to `out`.
    pub fn write_to(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(DECLARATION);
        if let Some(d) = self.doctype() {
            write_doctype(d, out);
        }
        self.prolog().iter().for_each(|n| write_leaf(n, out));
        write_element(self.root(), out);
        self.epilog().iter().for_each(|n| write_leaf(n, out));
    }
}

impl Tree {
    /// [`Tree::write`] cut around the content of the root's child element at `place`: the
    /// bytes up to and including that element's start tag (written `>`, never `/>`), and
    /// from its end tag on. Its children are left out: a caller that keeps them in another
    /// form writes them between, and gets what [`Tree::write`] writes for the element with
    /// those children. `None` where the root has no element at `place`.
    pub fn write_around(&self, place: usize) -> Option<(Vec<u8>, Vec<u8>)> {
        let root = self.root();
        let Some(Node::Element(cut)) = root.children().get(place) else {
            return None;
        };
        let mut before = DECLARATION.to_vec();
        if let Some(d) = self.doctype() {
            write_doctype(d, &mut before);
        }
        self.prolog().iter().for_each(|n| write_leaf(n, &mut before));
        write_open(root, &mut before);
        let mut after = Vec::new();
        for (i, node) in root.children().iter().enumerate() {
            let out = if i < place { &mut before } else { &mut after };
            match node {
                _ if i == place => {
                    write_open(cut, &mut before);
                    write_end(cut, &mut after);
                }
                Node::Element(e) => write_element(e, out),
                leaf => write_leaf(leaf, out),
            }
        }
        write_end(root, &mut after);
        self.epilog().iter().for_each(|n| write_leaf(n, &mut after));
        Some((before, after))
    }
}

impl Element {
    /// The element and everything in it, in the write contract's form, without a
    /// declaration (lxml's `tostring(element)`): for a part whose writer gives the
    /// declaration itself.
    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        write_element(self, &mut out);
        out
    }
}

fn write_doctype(d: &Doctype, out: &mut Vec<u8>) {
    out.extend_from_slice(b"<!DOCTYPE ");
    out.extend_from_slice(d.name.as_bytes());
    match &d.external {
        Some(ExternalId::Public(public, system)) => {
            out.extend_from_slice(b" PUBLIC ");
            write_quoted(public, out);
            out.push(b' ');
            write_quoted(system, out);
        }
        Some(ExternalId::System(system)) => {
            out.extend_from_slice(b" SYSTEM ");
            write_quoted(system, out);
        }
        None => {}
    }
    out.extend_from_slice(b">\n");
}

/// libxml2's `xmlBufWriteQuotedString`.
fn write_quoted(s: &str, out: &mut Vec<u8>) {
    if s.contains('"') {
        if s.contains('\'') {
            out.push(b'"');
            out.extend_from_slice(s.replace('"', "&quot;").as_bytes());
            out.push(b'"');
        } else {
            out.push(b'\'');
            out.extend_from_slice(s.as_bytes());
            out.push(b'\'');
        }
    } else {
        out.push(b'"');
        out.extend_from_slice(s.as_bytes());
        out.push(b'"');
    }
}

fn write_attribute(name: &[u8], value: &str, out: &mut Vec<u8>) {
    out.push(b' ');
    out.extend_from_slice(name);
    out.extend_from_slice(b"=\"");
    write_with(value, out, lxml_attribute_table);
    out.push(b'"');
}

/// A node that is not an element.
fn write_leaf(node: &Node, out: &mut Vec<u8>) {
    match node {
        Node::Element(e) => write_element(e, out),
        Node::Text(t) => write_with(t, out, lxml_text_table),
        Node::Comment(c) => {
            out.extend_from_slice(b"<!--");
            out.extend_from_slice(c.as_bytes());
            out.extend_from_slice(b"-->");
        }
        Node::Pi(p) => {
            out.extend_from_slice(b"<?");
            out.extend_from_slice(p.target.as_bytes());
            if !p.data.is_empty() {
                out.push(b' ');
                out.extend_from_slice(p.data.as_bytes());
            }
            out.extend_from_slice(b"?>");
        }
        Node::EntityRef(name) => {
            out.push(b'&');
            out.extend_from_slice(name.as_bytes());
            out.push(b';');
        }
    }
}

/// Write the start tag; whether the element has children (then the end tag is owed).
fn write_start(e: &Element, out: &mut Vec<u8>) -> bool {
    write_head(e, out);
    if e.children().is_empty() {
        out.extend_from_slice(b"/>");
        false
    } else {
        out.push(b'>');
        true
    }
}

/// Write the start tag as one with children (`>`), whatever the element holds.
fn write_open(e: &Element, out: &mut Vec<u8>) {
    write_head(e, out);
    out.push(b'>');
}

/// The start tag up to its end: the name, namespace declarations and attributes.
fn write_head(e: &Element, out: &mut Vec<u8>) {
    out.push(b'<');
    out.extend_from_slice(e.name().qualified().as_bytes());
    for ns in e.namespaces() {
        match &ns.prefix {
            Some(p) => {
                out.extend_from_slice(b" xmlns:");
                out.extend_from_slice(p.as_bytes());
            }
            None => out.extend_from_slice(b" xmlns"),
        }
        out.extend_from_slice(b"=\"");
        write_with(&ns.uri, out, lxml_attribute_table);
        out.push(b'"');
    }
    for a in e.attributes() {
        write_attribute(a.name.qualified().as_bytes(), &a.value, out);
    }
}

fn write_end(e: &Element, out: &mut Vec<u8>) {
    out.extend_from_slice(b"</");
    out.extend_from_slice(e.name().qualified().as_bytes());
    out.push(b'>');
}

/// An element and everything in it, with an explicit stack (no recursion).
fn write_element(root: &Element, out: &mut Vec<u8>) {
    let mut stack: Vec<(&Element, Iter<'_>)> = Vec::new();
    if write_start(root, out) {
        stack.push((root, root.children().iter()));
    }
    while let Some((element, children)) = stack.last_mut() {
        match children.next() {
            Some(Node::Element(child)) => {
                if write_start(child, out) {
                    stack.push((child, child.children().iter()));
                }
            }
            Some(leaf) => write_leaf(leaf, out),
            None => {
                write_end(element, out);
                stack.pop();
            }
        }
    }
}
