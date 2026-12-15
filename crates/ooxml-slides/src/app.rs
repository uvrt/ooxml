//! Owns: `app.xml` brought up to date with the slides as a deck is saved (pptx-agent 0.1's
//! `refreshed_app`): what the extended properties say about the slides ([`DeckSummary`]:
//! their titles, how many have notes or are hidden, the words and paragraphs of their text),
//! and the part with only what an edit changed written in ([`refreshed_app`]): the slide
//! count, the other counts moved by the difference, the slide titles replaced as a group.
//! The edits never touch `app.xml`, so undo and redo stay exact; a deck saved with changes
//! that alter no count and no title keeps the part's bytes.
//!
//! PowerPoint's rules, as 0.1 measured them: a slide's title is its title placeholder's
//! text, a slide without one is listed as "PowerPoint Presentation"; `Paragraphs` counts
//! paragraphs with text and `Words` their words. The titles' `HeadingPairs` group is found
//! by its English name ("Slide Titles") or, in a localised file, as the group listing the
//! titles the deck was opened with.
//!
//! Must not: add the part, or write anything when nothing it describes changed.

use crate::deck::Deck;
use ooxml_base::pystr::{py_int, py_space};
use ooxml_opc::Package;
use ooxml_xml::view::{local, text};
use ooxml_xml::{Attribute, Children, Element, Node, QName};
use std::sync::Arc;

const APP_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";
const VT_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes";
const PML: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const DRAWINGML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const REL_APP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties";
/// A slide without a title, as PowerPoint lists it (in English).
pub const UNTITLED: &str = "PowerPoint Presentation";
const SLIDE_TITLES: &str = "Slide Titles";

/// What `app.xml` should say about a deck's slides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeckSummary {
    /// Each slide's title, in order ([`UNTITLED`] for one without).
    pub titles: Vec<String>,
    /// The slides with notes.
    pub notes: i64,
    /// The hidden slides.
    pub hidden: i64,
    /// The words of the paragraphs with text.
    pub words: i64,
    /// The paragraphs with text.
    pub paragraphs: i64,
}

/// `deck`'s summary (0.1's `deck_summary`).
#[must_use]
pub fn deck_summary(deck: &Deck) -> DeckSummary {
    let mut out = DeckSummary::default();
    for entry in deck.slides() {
        let tree = deck.package().tree(&entry.part).ok().flatten();
        let root = tree.as_ref().map(|t| t.root().as_ref());
        out.titles
            .push(root.and_then(slide_title).unwrap_or_else(|| UNTITLED.to_owned()));
        if entry.notes.as_deref().is_some_and(|p| deck.package().has_part(p)) {
            out.notes += 1;
        }
        if root
            .and_then(|r| r.attribute(None, "show"))
            .is_some_and(|s| s == "0" || s == "false")
        {
            out.hidden += 1;
        }
        let (words, paragraphs) = root.map_or((0, 0), text_counts);
        out.words += words;
        out.paragraphs += paragraphs;
    }
    out
}

/// A slide's title placeholder's text, its paragraphs and breaks joined by spaces (0.1's
/// `slide_title`); `None` without one, or when it holds no text.
#[must_use]
pub fn slide_title(root: &Element) -> Option<String> {
    let shape = title_shape(root, &mut Vec::new())??;
    let body = shape.find(Some(PML), "txBody")?;
    let lines: Vec<String> = body
        .child_elements()
        .filter(|p| p.name().is(Some(DRAWINGML), "p"))
        .map(|paragraph| {
            let mut line = String::new();
            for node in paragraph.child_elements() {
                match local(node) {
                    "r" | "fld" => {
                        if let Some(t) = node.find(Some(DRAWINGML), "t") {
                            line.push_str(&text(t));
                        }
                    }
                    "br" => line.push(' '),
                    _ => {}
                }
            }
            line
        })
        .collect();
    let joined = lines
        .iter()
        .filter(|l| !l.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = joined.trim_matches(py_space);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Under `element`, `Some` once the first title placeholder in document order is reached:
/// its shape (the placeholder's great-grandparent, `chain` holding the ancestors walked),
/// whatever the shape holds.
fn title_shape<'a>(element: &'a Element, chain: &mut Vec<&'a Element>) -> Option<Option<&'a Element>> {
    if element.name().is(Some(PML), "ph") && matches!(element.attribute(None, "type"), Some("title" | "ctrTitle")) {
        let at = chain.len().checked_sub(3);
        return Some(at.and_then(|at| chain.get(at).copied()));
    }
    chain.push(element);
    for child in element.child_elements() {
        if let Some(found) = title_shape(child, chain) {
            return Some(found);
        }
    }
    chain.pop();
    None
}

/// `(words, paragraphs)`: the paragraphs with text in the slide's shape tree, and their words.
fn text_counts(root: &Element) -> (i64, i64) {
    let Some(tree) = root.find(Some(PML), "cSld").and_then(|c| c.find(Some(PML), "spTree")) else {
        return (0, 0);
    };
    let mut counts = (0, 0);
    walk(tree, &mut |element| {
        if element.name().is(Some(DRAWINGML), "p") {
            let mut said = String::new();
            walk(element, &mut |e| {
                if e.name().is(Some(DRAWINGML), "t") {
                    said.push_str(&text(e));
                }
            });
            let words = said.split(py_space).filter(|w| !w.is_empty()).count();
            if words > 0 {
                counts.0 += words as i64;
                counts.1 += 1;
            }
        }
    });
    counts
}

/// `visit` on `element` and each element under it, in document order.
fn walk(element: &Element, visit: &mut impl FnMut(&Element)) {
    visit(element);
    for child in element.child_elements() {
        walk(child, visit);
    }
}

/// The deck's `app.xml` part, where the package's relationships name one that is there.
#[must_use]
pub fn app_part(package: &Package) -> Option<String> {
    let rels = package.relationships("").ok()?;
    let found = rels
        .targets_of_type(REL_APP)
        .find(|p| package.has_part(p))
        .map(str::to_owned);
    found
}

/// Whether the changes from `opened` to `package` reach the slides (0.1's `_slides_changed`):
/// the main part, a slide's or notes' part, or their relationships.
fn slides_changed(deck: &Deck, opened: &Package) -> bool {
    let changed = deck.package().changed_parts(opened);
    let folder = |path: &str| path.rsplit_once('/').map_or("", |(f, _)| f).to_owned();
    let mut folders = vec!["ppt/slides".to_owned(), "ppt/notesSlides".to_owned()];
    folders.extend(deck.slides().iter().map(|s| folder(&s.part)));
    changed.iter().any(|path| {
        let at = folder(path);
        path == deck.presentation()
            || folders.contains(&at)
            || folders.iter().any(|f| at.strip_suffix("/_rels") == Some(f))
    })
}

/// The package a save writes: `deck`'s, with `app.xml` brought up to date with the slides
/// as they were opened (`opened`), when an edit changed what it describes.
///
/// # Errors
/// When the new part cannot be put in the package.
pub fn saved_with_app(deck: &Deck, opened: &Deck) -> Result<Package, ooxml_opc::OpcError> {
    let package = deck.package();
    if !slides_changed(deck, opened.package()) {
        return Ok(package.clone());
    }
    match refreshed_app(package, &deck_summary(deck), &deck_summary(opened)) {
        Some((part, root)) => {
            let Some(tree) = package.tree(&part)? else {
                return Ok(package.clone());
            };
            package.with_tree(&part, tree.with_root(Arc::new(root)))
        }
        None => Ok(package.clone()),
    }
}

/// `app.xml`'s part and its new root with what differs between `before` and `now` written
/// in, or `None` without the part, when it is not XML, or when nothing it describes changed
/// (0.1's `refreshed_app`).
#[must_use]
pub fn refreshed_app(package: &Package, now: &DeckSummary, before: &DeckSummary) -> Option<(String, Element)> {
    let part = app_part(package)?;
    let tree = package.tree(&part).ok()??;
    let mut root = Element::clone(tree.root());
    let mut changed = false;
    let shifts = [
        ("Slides", now.titles.len() as i64, before.titles.len() as i64, true),
        ("Notes", now.notes, before.notes, false),
        ("HiddenSlides", now.hidden, before.hidden, false),
        ("Words", now.words, before.words, false),
        ("Paragraphs", now.paragraphs, before.paragraphs, false),
    ];
    for (tag, current, previous, absolute) in shifts {
        let Some(at) = position(&root, APP_NS, tag) else {
            continue;
        };
        if current == previous {
            continue;
        }
        let Some(node) = element_at(&root, at) else {
            continue;
        };
        let old = text(node);
        let value = if absolute {
            current
        } else {
            py_int(if old.is_empty() { "0" } else { &old }).map_or(current, |v| (v + current - previous).max(0))
        };
        let value = value.to_string();
        if old != value {
            let set = with_text(node, &value);
            root = with_child(&root, at, set);
            changed = true;
        }
    }
    if now.titles != before.titles {
        if let Some(new_root) = with_titles(&root, &now.titles, &before.titles) {
            root = new_root;
            changed = true;
        }
    }
    changed.then_some((part, root))
}

/// `root` with the slide titles' group replaced by `titles`, or `None` when the group is
/// not found (the counts do not add up, no group is the titles').
fn with_titles(root: &Element, titles: &[String], before: &[String]) -> Option<Element> {
    let pairs_at = position(root, APP_NS, "HeadingPairs")?;
    let pairs = element_at(root, pairs_at)?;
    let pairs_vector_at = position(pairs, VT_NS, "vector")?;
    let pairs_vector = element_at(pairs, pairs_vector_at)?;
    let titles_at = position(root, APP_NS, "TitlesOfParts")?;
    let parts = element_at(root, titles_at)?;
    let titles_vector_at = position(parts, VT_NS, "vector")?;
    let titles_vector = element_at(parts, titles_vector_at)?;

    let entries = indices(titles_vector, "lpstr");
    let span = titles_span(pairs_vector, titles_vector, &entries, before)?;
    let new_titles_vector = replaced_titles(titles_vector, &entries, &span, titles);
    let count_variant = element_at(pairs_vector, span.count_at)?;
    let new_count = with_text(element_at(count_variant, span.count)?, &titles.len().to_string());
    let new_pairs_vector = with_child(
        pairs_vector,
        span.count_at,
        with_child(count_variant, span.count, new_count),
    );
    let root = with_child(root, pairs_at, with_child(pairs, pairs_vector_at, new_pairs_vector));
    let parts = element_at(&root, titles_at)?;
    let new_parts = with_child(parts, titles_vector_at, new_titles_vector);
    Some(with_child(&root, titles_at, new_parts))
}

/// The slide titles' group: where its count is in the heading pairs, and which of the
/// titles' entries it lists.
struct Span {
    /// The child index of its count's variant in the pairs' vector.
    count_at: usize,
    /// The child index of the count (`vt:i4`) in that variant.
    count: usize,
    /// Its first entry, by entry.
    first: usize,
    /// Past its last entry, by entry.
    last: usize,
}

/// The child indices of `parent`'s children named `local` in the vector types' namespace.
fn indices(parent: &Element, local: &str) -> Vec<usize> {
    parent
        .children()
        .iter()
        .enumerate()
        .filter_map(|(i, n)| n.as_element().filter(|e| e.name().is(Some(VT_NS), local)).map(|_| i))
        .collect()
}

/// The slide titles' group (0.1's search): the one named "Slide Titles", else the last
/// listing the titles the deck was opened with (`before`); `None` when the groups' counts
/// do not add up to the entries.
fn titles_span(pairs_vector: &Element, titles_vector: &Element, entries: &[usize], before: &[String]) -> Option<Span> {
    let variants = indices(pairs_vector, "variant");
    let mut spans = Vec::new();
    let mut start = 0usize;
    for [name_at, count_at] in variants.as_chunks::<2>().0 {
        let name = element_at(pairs_vector, *name_at)?.find(Some(VT_NS), "lpstr");
        let count_variant = element_at(pairs_vector, *count_at)?;
        let (Some(name), Some(count)) = (name, position(count_variant, VT_NS, "i4")) else {
            continue;
        };
        let size = text(element_at(count_variant, count)?);
        let size = usize::try_from(py_int(if size.is_empty() { "0" } else { &size })?).ok()?;
        spans.push((
            text(name),
            Span {
                count_at: *count_at,
                count,
                first: start,
                last: start + size,
            },
        ));
        start += size;
    }
    if spans.is_empty() || start != entries.len() {
        return None;
    }
    let listed = |span: &Span| -> Vec<String> {
        entries
            .get(span.first..span.last)
            .unwrap_or_default()
            .iter()
            .filter_map(|&i| titles_vector.children().get(i)?.as_element().map(|e| text(e)))
            .collect()
    };
    let at = spans.iter().position(|(name, _)| name == SLIDE_TITLES).or_else(|| {
        spans.iter().rposition(|(_, span)| {
            let had = listed(span);
            had.len() == before.len() && had.iter().zip(before).all(|(a, b)| a == b || b == UNTITLED)
        })
    })?;
    Some(spans.swap_remove(at).1)
}

/// `titles_vector` with the entries `span` lists replaced by `titles`, its `size` restated.
fn replaced_titles(titles_vector: &Element, entries: &[usize], span: &Span, titles: &[String]) -> Element {
    let lpstr = Arc::new(QName::new(titles_vector.name().prefix(), "lpstr", Some(VT_NS)));
    let made: Vec<Node> = titles
        .iter()
        .map(|t| {
            Node::Element(Arc::new(Element::new(
                Arc::clone(&lpstr),
                Vec::new(),
                Vec::new(),
                vec![Node::Text(Arc::from(t.as_str()))],
            )))
        })
        .collect();
    let removed = entries.get(span.first..span.last).unwrap_or_default();
    let anchor = span.first.checked_sub(1).and_then(|i| entries.get(i).copied());
    let mut nodes: Vec<Node> = Vec::new();
    if anchor.is_none() {
        nodes.extend(made.iter().cloned());
    }
    for (i, node) in titles_vector.children().iter().enumerate() {
        if !removed.contains(&i) {
            nodes.push(node.clone());
        }
        if Some(i) == anchor {
            nodes.extend(made.iter().cloned());
        }
    }
    let size = nodes
        .iter()
        .filter(|n| n.as_element().is_some_and(|e| e.name().is(Some(VT_NS), "lpstr")))
        .count();
    with_attribute(
        &titles_vector.with_children(Children::from_vec(nodes)),
        "size",
        &size.to_string(),
    )
}

/// The child index of `parent`'s first child element named `local` in `namespace`.
fn position(parent: &Element, namespace: &str, local: &str) -> Option<usize> {
    parent
        .children()
        .iter()
        .position(|n| n.as_element().is_some_and(|e| e.name().is(Some(namespace), local)))
}

/// `parent`'s child at `at`, an element.
fn element_at(parent: &Element, at: usize) -> Option<&Element> {
    parent.children().get(at)?.as_element().map(AsRef::as_ref)
}

/// `parent` with its child at `at` replaced by `child`.
fn with_child(parent: &Element, at: usize, child: Element) -> Element {
    let mut nodes = parent.children().to_vec();
    if let Some(slot) = nodes.get_mut(at) {
        *slot = Node::Element(Arc::new(child));
    }
    parent.with_children(Children::from_vec(nodes))
}

/// `element` with its text (before its first child element) set to `value`, as lxml's
/// `.text =` sets it.
fn with_text(element: &Element, value: &str) -> Element {
    let mut nodes: Vec<Node> = element.children().to_vec();
    let first = nodes
        .iter()
        .position(|n| !matches!(n, Node::Text(_)))
        .unwrap_or(nodes.len());
    nodes.drain(..first);
    nodes.insert(0, Node::Text(Arc::from(value)));
    element.with_children(Children::from_vec(nodes))
}

/// `element` with its unqualified attribute `name` set to `value` (added last when missing).
fn with_attribute(element: &Element, name: &str, value: &str) -> Element {
    let mut head = ooxml_xml::Head::clone(element.head());
    let mut attributes = head.attributes.to_vec();
    match attributes.iter_mut().find(|a| a.name.is(None, name)) {
        Some(found) => found.value = Arc::from(value),
        None => attributes.push(Attribute {
            name: Arc::new(QName::new(None, name, None)),
            value: Arc::from(value),
        }),
    }
    head.attributes = attributes.into_boxed_slice();
    element.with_head(head)
}

#[cfg(test)]
mod tests;
