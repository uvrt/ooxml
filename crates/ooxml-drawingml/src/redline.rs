//! Owns: a DrawingML text body marked up against an earlier version of itself, for a redline
//! copy a reader compares by eye ([`marked_body`]): the paragraphs paired by `difflib` on
//! their text, each pair diffed by words ([`Tokenizer::ByScript`]); kept text as the new
//! version has it, deleted words in the old run's properties struck through in red
//! ([`DELETED`]), inserted words in the new run's properties bold and green ([`INSERTED`]);
//! and a whole body struck ([`struck_body`]) or marked inserted ([`inserted_body`]). Only
//! `b`, `strike` and the run's fill are written (in schema order, by
//! [`crate::text_format::format_run`]); faces and sizes stay as the runs have them.
//!
//! Fields and hyperlinked runs compare by the text they show; a slide number or a date field
//! is always equal (its text is the viewer's, not the author's). A deleted run (or field)
//! keeps no hyperlink and no relationship reference: the copy's part need not hold the old
//! part's relationships.
//!
//! Must not: know what the body belongs to (a slide shape, a table cell, a chart title), find
//! the earlier version, or decide whether a shape changed at all.

use std::sync::Arc;

use crate::text_edit::A;
use crate::text_format::{format_run, RunFormat};
use ooxml_base::difflib::words::{by_words, Tokenizer};
use ooxml_base::difflib::{opcodes, Tag};
use ooxml_colour::spec::parse as colour;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{local, text};
use ooxml_xml::{Atom, Children, Element, Node, QName};

/// A deleted word's colour (a solid fill, `srgbClr`).
pub const DELETED: &str = "C00000";
/// An inserted word's colour (a solid fill, `srgbClr`).
pub const INSERTED: &str = "00B050";
/// The officeDocument relationships namespace (`r:id`, `r:embed`, ...).
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// What a slide number or a date field compares as: one token, always equal.
const VIEWER_FIELD: char = '\u{fffc}';
/// A line break in a paragraph's text.
const LINE_BREAK: char = '\u{b}';

/// How a stretch of text is marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Kept,
    Deleted,
    Inserted,
}

fn is_a(element: &Element, name: &str) -> bool {
    element.name().namespace() == Some(A) && local(element) == name
}

fn a_child<'e>(element: &'e Element, name: &str) -> Option<&'e Arc<Element>> {
    element.child_elements().find(|e| is_a(e, name))
}

/// Whether `field` shows what the viewer supplies (a slide number, a date or time).
fn viewer_field(field: &Element) -> bool {
    field
        .attribute(None, "type")
        .is_some_and(|t| t.starts_with("slidenum") || t.starts_with("datetime"))
}

/// A paragraph read for the diff: the text it compares by, and for each character the
/// paragraph child it comes from.
struct Line {
    paragraph: Arc<Element>,
    chars: Vec<char>,
    from: Vec<usize>,
    /// How many characters each paragraph child gives.
    sizes: Vec<usize>,
}

impl Line {
    fn read(paragraph: &Arc<Element>) -> Line {
        let mut line = Line {
            paragraph: Arc::clone(paragraph),
            chars: Vec::new(),
            from: Vec::new(),
            sizes: vec![0; paragraph.children().len()],
        };
        for (at, node) in paragraph.children().iter().enumerate() {
            let Some(child) = node.as_element() else { continue };
            if is_a(child, "br") {
                line.chars.push(LINE_BREAK);
                line.from.push(at);
            } else if is_a(child, "fld") && viewer_field(child) {
                line.chars.push(VIEWER_FIELD);
                line.from.push(at);
            } else if is_a(child, "r") || is_a(child, "fld") {
                for c in shown(child).chars() {
                    line.chars.push(c);
                    line.from.push(at);
                }
            }
        }
        for &at in &line.from {
            if let Some(size) = line.sizes.get_mut(at) {
                *size += 1;
            }
        }
        line
    }

    fn key(&self) -> String {
        self.chars.iter().collect()
    }

    fn child(&self, at: usize) -> Option<&Arc<Element>> {
        self.paragraph.children().get(at).and_then(Node::as_element)
    }

    /// The runs for `self.chars[start..end]` marked `mark`: one per child they come from (a
    /// field or a line break whole where the stretch holds all of it and it is not deleted).
    fn runs(&self, start: usize, end: usize, mark: Mark) -> Vec<Node> {
        let mut out = Vec::new();
        let mut at = start;
        while at < end {
            let Some(&child_at) = self.from.get(at) else { break };
            let mut stop = at + 1;
            while stop < end && self.from.get(stop) == Some(&child_at) {
                stop += 1;
            }
            if let Some(child) = self.child(child_at) {
                let whole = self.sizes.get(child_at) == Some(&(stop - at));
                out.push(Node::Element(Arc::new(self.run(child, at, stop, whole, mark))));
            }
            at = stop;
        }
        out
    }

    /// One run for the characters `start..end`, all from `child`.
    fn run(&self, child: &Element, start: usize, end: usize, whole: bool, mark: Mark) -> Element {
        let keep_whole = whole && mark != Mark::Deleted && (is_a(child, "fld") || is_a(child, "br"));
        let mut run = if keep_whole {
            Owned::open(child)
        } else if is_a(child, "br") {
            Owned::open(&Element::new(
                Arc::clone(child.name()),
                Vec::new(),
                Vec::new(),
                properties_of(child),
            ))
        } else {
            let piece: String = if self.chars.get(start) == Some(&VIEWER_FIELD) {
                shown(child)
            } else {
                self.chars.get(start..end).unwrap_or_default().iter().collect()
            };
            let mut children = properties_of(child);
            children.push(Node::Element(Arc::new(element_like(
                child,
                "t",
                vec![Node::Text(Atom::from(piece.as_str()))],
            ))));
            Owned::open(&element_like(child, "r", children))
        };
        mark_run(&mut run, mark);
        run.close()
    }
}

/// A run's or a field's shown text (its `a:t`).
fn shown(run: &Element) -> String {
    a_child(run, "t").map(|t| text(t)).unwrap_or_default()
}

/// `child`'s `a:rPr`, as a child list of one (or none).
fn properties_of(child: &Element) -> Vec<Node> {
    a_child(child, "rPr")
        .map(|p| vec![Node::Element(Arc::clone(p))])
        .unwrap_or_default()
}

/// A new element `local_name` named as `like` is, with `children`.
fn element_like(like: &Element, local_name: &str, children: Vec<Node>) -> Element {
    let name = Arc::new(QName::new(like.name().prefix(), local_name, like.name().namespace()));
    Element::new(name, Vec::new(), Vec::new(), children)
}

/// `run` (`a:r`, `a:fld` or `a:br`) marked: deleted struck in red without links or
/// relationship references, inserted bold in green.
fn mark_run(run: &mut Owned, mark: Mark) {
    let format = match mark {
        Mark::Kept => return,
        Mark::Deleted => RunFormat {
            strike: Some(true),
            colour: colour(DELETED, &[]).ok(),
            ..RunFormat::default()
        },
        Mark::Inserted => RunFormat {
            bold: Some(true),
            colour: colour(INSERTED, &[]).ok(),
            ..RunFormat::default()
        },
    };
    format_run(run, &format);
    if mark == Mark::Deleted {
        if let Some(properties) = run.child("rPr") {
            for link in ["hlinkClick", "hlinkMouseOver"] {
                while let Some(place) = properties.place(link) {
                    properties.remove(place);
                }
            }
            let cleaned = without_references(&properties.clone().close());
            *properties = Owned::open(&cleaned);
        }
    }
}

/// `element` with every relationship-namespace attribute taken out, at any depth.
fn without_references(element: &Element) -> Element {
    let attributes = element
        .attributes()
        .iter()
        .filter(|a| a.name.namespace() != Some(R_NS))
        .cloned()
        .collect();
    let children = element
        .children()
        .iter()
        .map(|node| match node.as_element() {
            Some(child) => Node::Element(Arc::new(without_references(child))),
            None => node.clone(),
        })
        .collect();
    Element::new(
        Arc::clone(element.name()),
        element.namespaces().to_vec(),
        attributes,
        children,
    )
}

/// `line`'s paragraph rebuilt: its properties, `runs`, and its end mark.
fn paragraph_with(line: &Line, runs: Vec<Node>) -> Element {
    let p = &line.paragraph;
    let mut children = Vec::new();
    if let Some(pp) = a_child(p, "pPr") {
        children.push(Node::Element(Arc::clone(pp)));
    }
    children.extend(runs);
    if let Some(end) = a_child(p, "endParaRPr") {
        children.push(Node::Element(Arc::clone(end)));
    }
    Element::new(
        Arc::clone(p.name()),
        p.namespaces().to_vec(),
        p.attributes().to_vec(),
        children,
    )
}

/// `line` whole, marked `mark`.
fn whole(line: &Line, mark: Mark) -> Element {
    paragraph_with(line, line.runs(0, line.chars.len(), mark))
}

/// The new paragraph `new` marked against the old `old`, word by word.
fn marked_paragraph(old: &Line, new: &Line) -> Element {
    let mut runs = Vec::new();
    for op in by_words(&old.chars, &new.chars, Tokenizer::ByScript) {
        if op.tag == Tag::Equal {
            runs.extend(new.runs(op.j1, op.j2, Mark::Kept));
        } else {
            runs.extend(old.runs(op.i1, op.i2, Mark::Deleted));
            runs.extend(new.runs(op.j1, op.j2, Mark::Inserted));
        }
    }
    paragraph_with(new, runs)
}

/// `body`'s paragraphs, read.
fn lines(body: &Element) -> Vec<Line> {
    body.child_elements().filter(|e| is_a(e, "p")).map(Line::read).collect()
}

/// `body` with its paragraphs replaced by `paragraphs` (where its first one was, else last).
fn body_with(body: &Element, paragraphs: Vec<Element>) -> Element {
    let mut nodes: Vec<Node> = Vec::new();
    let mut put = Some(paragraphs);
    for node in body.children().iter() {
        if node.as_element().is_some_and(|e| is_a(e, "p")) {
            if let Some(paragraphs) = put.take() {
                nodes.extend(paragraphs.into_iter().map(|p| Node::Element(Arc::new(p))));
            }
        } else {
            nodes.push(node.clone());
        }
    }
    if let Some(paragraphs) = put {
        nodes.extend(paragraphs.into_iter().map(|p| Node::Element(Arc::new(p))));
    }
    body.with_children(Children::from_vec(nodes))
}

/// The body `new` (`a:txBody`, `p:txBody`, `c:rich`) marked against `old`: its frame and
/// list styles as `new` has them; paragraphs alike in text kept as `new` has them; a pair of
/// changed paragraphs diffed by words (the paragraph's properties `new`'s); paragraphs only
/// `old` has struck whole, those only `new` has marked inserted whole.
#[must_use]
pub fn marked_body(old: &Element, new: &Element) -> Element {
    let (a, b) = (lines(old), lines(new));
    let keys = |lines: &[Line]| lines.iter().map(Line::key).collect::<Vec<_>>();
    let mut out = Vec::new();
    for op in opcodes(&keys(&a), &keys(&b)) {
        let olds = a.get(op.i1..op.i2).unwrap_or_default();
        let news = b.get(op.j1..op.j2).unwrap_or_default();
        if op.tag == Tag::Equal {
            out.extend(news.iter().map(|line| line.paragraph.as_ref().clone()));
            continue;
        }
        for pair in 0..olds.len().max(news.len()) {
            match (olds.get(pair), news.get(pair)) {
                (Some(old), Some(new)) => out.push(marked_paragraph(old, new)),
                (Some(old), None) => out.push(whole(old, Mark::Deleted)),
                (None, Some(new)) => out.push(whole(new, Mark::Inserted)),
                (None, None) => {}
            }
        }
    }
    body_with(new, out)
}

/// Whether the bodies `old` and `new` show the same text, paragraph by paragraph, as
/// [`marked_body`] compares them (a slide number or a date field always equal): where they
/// do, it would mark nothing.
#[must_use]
pub fn same_text(old: &Element, new: &Element) -> bool {
    let keys = |body: &Element| lines(body).iter().map(Line::key).collect::<Vec<_>>();
    keys(old) == keys(new)
}

/// `body` with every run struck through in red (a shape the new version no longer has).
#[must_use]
pub fn struck_body(body: &Element) -> Element {
    let out = lines(body).iter().map(|line| whole(line, Mark::Deleted)).collect();
    body_with(body, out)
}

/// `body` with every run bold and green (a shape only the new version has).
#[must_use]
pub fn inserted_body(body: &Element) -> Element {
    let out = lines(body).iter().map(|line| whole(line, Mark::Inserted)).collect();
    body_with(body, out)
}

#[cfg(test)]
#[path = "redline_tests.rs"]
mod tests;
