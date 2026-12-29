//! Owns: a DrawingML text body given new text with its formatting kept ([`rewrite_body`]): the one
//! home of this rewrite, for a chart's title, a SmartArt node and a slide's shape or cell alike.
//! What the text becomes ([`NewText`]):
//! - a plain text: its paragraphs paired with the old ones ([`places`]), each word in the format of
//!   the one it is or replaces (`carry`); a line break (`\v`) is as tall as the text before it, a
//!   field left whole stays a field, a line added is spaced as those of its kind are;
//! - the old text with some characters replaced: those in the format of the first of them, every
//!   other as it was, byte for byte;
//! - a text spec: what its runs and paragraphs state, and what their silence means (`spec`).
//!
//! A paragraph left without text keeps its format on its end, as PowerPoint keeps it.
//!
//! And a body read as a text spec states it ([`stated`]), to be sent back or written elsewhere.
//!
//! Must not: know what the body belongs to (a chart title, a slide shape), or word what is told of
//! the new text ([`Told`]).

use crate::read::text::paragraph_text;
use carry::{carried, Old, Origin};
use look::{plain, Look};
use ooxml_base::difflib::{opcodes, Tag};
use ooxml_base::pystr::py_space;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{local, text};
use ooxml_xml::{Atom, Children, Element, Node, QName};
use std::ops::Range;
use std::sync::Arc;

pub use spec::SpecParagraph;
pub use stated::{stated, Stated, StatedPiece, EQUATION};

mod carry;
mod look;
mod spec;
mod stated;

/// A line break in a paragraph's text (`LINE_BREAK`).
const LINE_BREAK: char = '\u{b}';
/// DrawingML's namespace.
pub(crate) const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// What a body's text becomes.
#[derive(Debug, Clone, Copy)]
pub enum NewText<'a> {
    /// This text: `\n` between paragraphs, `\v` a line break.
    Plain(&'a str),
    /// This text, which is the old one with these characters replaced, in order.
    Replaced(&'a str, &'a [Replacement]),
    /// These paragraphs.
    Spec(&'a [SpecParagraph]),
}

/// Characters of a text, its paragraphs joined by `\n`, and what comes in their place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    /// Where they are.
    pub at: Range<usize>,
    /// What comes there.
    pub with: String,
}

/// What a reader of the new text should hear of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    /// The old text does not say which new words are marked as some of the old ones were: how
    /// (`bold`, `coloured`), those words, and the first of the new ones that are now, if any.
    Guessed(Vec<&'static str>, String, Option<String>),
    /// These new words have the link all the old ones had, which their spec does not state.
    Linked(String),
    /// These paragraphs (from 0) have a bullet of the old text's and the others none, which their
    /// spec does not state.
    Bulleted(Vec<usize>),
}

/// A body with its new text.
#[derive(Debug, Clone, PartialEq)]
pub struct Rewritten {
    /// The body.
    pub body: Element,
    /// What is told of it.
    pub told: Vec<Told>,
    /// The paragraphs (from 0) given a character bullet, which the caller hangs.
    pub bullets: Vec<usize>,
}

fn is_a(element: &Element, name: &str) -> bool {
    element.name().namespace() == Some(A) && local(element) == name
}

/// A run or a field (`RUN_TAGS`).
fn is_run(element: &Element) -> bool {
    is_a(element, "r") || is_a(element, "fld")
}

fn a_child<'e>(element: &'e Element, name: &str) -> Option<&'e Arc<Element>> {
    element.child_elements().find(|e| is_a(e, name))
}

/// A run's (or field's) text: its `a:t`'s.
fn run_text(run: &Element) -> String {
    a_child(run, "t").map(|t| text(t)).unwrap_or_default()
}

/// A new element `local_name` named as `like` is (its prefix and namespace).
fn like(like: &Element, local_name: &str, attributes: Vec<ooxml_xml::Attribute>, children: Vec<Node>) -> Element {
    let name = Arc::new(QName::new(like.name().prefix(), local_name, like.name().namespace()));
    Element::new(name, Vec::new(), attributes, children)
}

/// `properties` (an `a:rPr` or `a:endParaRPr`, one type) copied under `name`.
fn renamed(properties: &Element, name: &str) -> Element {
    let name = Arc::new(QName::new(
        properties.name().prefix(),
        name,
        properties.name().namespace(),
    ));
    Element::new(
        name,
        properties.namespaces().to_vec(),
        properties.attributes().to_vec(),
        properties.children().to_vec(),
    )
}

/// `properties` copied as an `a:rPr` (an `a:endParaRPr` is the same type).
fn as_run_properties(properties: &Element) -> Element {
    renamed(properties, "rPr")
}

/// `make_run`.
fn make_run(paragraph: &Element, piece: &str, properties: Option<&Element>) -> Element {
    let mut children = Vec::new();
    if let Some(properties) = properties {
        children.push(Node::Element(Arc::new(as_run_properties(properties))));
    }
    let t = like(paragraph, "t", Vec::new(), vec![Node::Text(Atom::from(piece))]);
    children.push(Node::Element(Arc::new(t)));
    like(paragraph, "r", Vec::new(), children)
}

/// `make_break`.
fn make_break(paragraph: &Element, properties: Option<&Element>) -> Element {
    let children = properties
        .map(|p| vec![Node::Element(Arc::new(as_run_properties(p)))])
        .unwrap_or_default();
    like(paragraph, "br", Vec::new(), children)
}

/// `paragraph_like`: a new paragraph formatted like `template` (its `a:pPr`, its last run's
/// properties, its end's).
#[must_use]
pub fn paragraph_like(template: &Element, value: &str) -> Element {
    let mut children = Vec::new();
    if let Some(properties) = a_child(template, "pPr") {
        children.push(Node::Element(Arc::clone(properties)));
    }
    let last_run = template.child_elements().filter(|e| is_run(e)).last();
    let end = a_child(template, "endParaRPr");
    let properties = last_run.and_then(|r| a_child(r, "rPr")).or(end).map(|p| &**p);
    for (index, piece) in value.split(LINE_BREAK).enumerate() {
        if index > 0 {
            children.push(Node::Element(Arc::new(make_break(template, properties))));
        }
        if !piece.is_empty() {
            children.push(Node::Element(Arc::new(make_run(template, piece, properties))));
        }
    }
    if let Some(end) = end {
        children.push(Node::Element(Arc::clone(end)));
    }
    like(template, "p", Vec::new(), children)
}

/// `template` with no text: its properties, and those of its plain text on its end, as PowerPoint
/// keeps them of a line that was emptied, so the line keeps its height and text put there later
/// its format (`paragraph_like`, 0.1's, leaves them out).
#[must_use]
pub fn blank_like(template: &Element) -> Element {
    let line = Inline::read(template);
    let run = line.looks().plain.and_then(|at| line.run_at(at));
    let run = run.or_else(|| line.items.iter().rposition(|i| !is_a(i.element, "br")));
    blank_with(template, line.properties(run))
}

/// `template` with no text, its end with `properties` (none that show: as it is) but for a link, in
/// its own language where they name none.
fn blank_with(template: &Element, properties: Option<&Element>) -> Element {
    let properties = properties.filter(|p| Look::of(Some(p)) != Look::default());
    let old = a_child(template, "endParaRPr");
    let mut end = properties.map(|p| Owned::open(&renamed(p, "endParaRPr")));
    if let Some(end) = &mut end {
        if let Some(at) = end.place(look::LINK) {
            end.remove(at);
        }
        if let (None, Some(language)) = (end.attr("lang"), old.and_then(|e| e.attribute(None, "lang"))) {
            end.set_attr("lang", language);
        }
    }
    let end = end.map(|end| Arc::new(end.close())).or_else(|| old.cloned());
    let children = a_child(template, "pPr").cloned().into_iter().chain(end);
    template.with_children(children.map(Node::Element).collect())
}

/// A run, field or break of a paragraph (`_Item`), and where its text is in the paragraph's.
struct Item<'p> {
    element: &'p Arc<Element>,
    at: Range<usize>,
}

/// A paragraph read (`inline_items`): its runs, fields and breaks, its other inline elements by
/// offset, and its text.
struct Inline<'p> {
    paragraph: &'p Element,
    items: Vec<Item<'p>>,
    others: Vec<(usize, &'p Arc<Element>)>,
    chars: Vec<char>,
}

/// The looks of a paragraph's text.
struct Looks {
    all: Vec<Look>,
    /// The number of each character's.
    of: Vec<usize>,
    /// The numbers of those its words have.
    used: Vec<usize>,
    /// The first character in the plain one; `None` where no text shows.
    plain: Option<usize>,
}

impl<'p> Inline<'p> {
    fn read(paragraph: &'p Element) -> Inline<'p> {
        let (mut items, mut others, mut chars) = (Vec::new(), Vec::new(), Vec::new());
        for element in paragraph.child_elements() {
            let start = chars.len();
            if is_run(element) {
                chars.extend(run_text(element).chars());
            } else if is_a(element, "br") {
                chars.push(LINE_BREAK);
            } else if is_a(element, "pPr") || is_a(element, "endParaRPr") {
                continue;
            } else {
                others.push((start, element));
                continue;
            }
            let at = start..chars.len();
            items.push(Item { element, at });
        }
        Inline {
            paragraph,
            items,
            others,
            chars,
        }
    }

    fn looks(&self) -> Looks {
        let (mut all, mut of): (Vec<Look>, Vec<usize>) = (Vec::new(), Vec::new());
        for (k, item) in self.items.iter().enumerate() {
            let look = Look::of(self.properties(Some(k)));
            let number = all.iter().position(|l| *l == look).unwrap_or(all.len());
            if number == all.len() {
                all.push(look);
            }
            of.resize(item.at.end, number);
        }
        let shown = |n: usize| {
            let chars = self.chars.iter().zip(&of).enumerate();
            chars.filter(move |(_, (c, of))| **of == n && !py_space(**c))
        };
        let used: Vec<usize> = (0..all.len()).filter(|n| shown(*n).next().is_some()).collect();
        let letters = |n: usize| shown(n).filter(|(_, (c, _))| c.is_alphanumeric()).count();
        let counted: Vec<(&Look, usize)> = used.iter().filter_map(|n| Some((all.get(*n)?, letters(*n)))).collect();
        let plain = plain(&counted).and_then(|k| shown(*used.get(k)?).next());
        let plain = plain.map(|(at, _)| at);
        Looks { all, of, used, plain }
    }

    fn item_at(&self, at: usize) -> Option<usize> {
        self.items.iter().position(|i| i.at.contains(&at))
    }

    /// The run or field the old character `at` is in; for a break the nearest before it, else after.
    fn run_at(&self, at: usize) -> Option<usize> {
        let here = self.item_at(at)?;
        let mut near = (0..=here).rev().chain(here + 1..self.items.len());
        near.find(|k| self.items.get(*k).is_some_and(|i| !is_a(i.element, "br")))
    }

    /// The properties of the text in the item `run`; of none, those of the paragraph's end.
    fn properties(&self, run: Option<usize>) -> Option<&'p Element> {
        let (of, name) = match run.and_then(|k| self.items.get(k)) {
            Some(item) => (&**item.element, "rPr"),
            None => (self.paragraph, "endParaRPr"),
        };
        a_child(of, name).map(|e| &**e)
    }

    /// The paragraph with the text `new`, each character as its origin says: a run for each stretch
    /// like one old run, that run itself where the stretch is all of it; a break that stays itself,
    /// another like the text before it, else after it. So is one without a size of its own, which is
    /// as tall as the place's text, but where the paragraph is left `exact`.
    fn with(&self, new: &[char], origins: &[Option<Origin>], exact: bool) -> Element {
        let origin = |k: usize| origins.get(k).copied().flatten();
        let run = |k: usize| origin(k).and_then(|o| self.run_at(o.at));
        let is_break = |k: &usize| new.get(*k) == Some(&LINE_BREAK);
        let sized = |p: Option<&Element>| p.is_some_and(|p| p.attribute(None, "sz").is_some());
        let mut built = Vec::new();
        let mut at = 0;
        while at < new.len() {
            let mut near = (0..=at).rev().chain(at..new.len());
            let like = self.properties(near.find(|k| !is_break(k)).and_then(run));
            let end = (at + 1..new.len()).find(|k| is_break(&at) || is_break(k) || run(*k) != run(at));
            let end = end.unwrap_or(new.len());
            let of = origin(at).and_then(|o| self.item_at(o.at));
            let whole = of.and_then(|k| self.items.get(k)).filter(|item| {
                let kept = (at..end).map(|k| origin(k).filter(|o| o.kept).map(|o| o.at));
                let low = !exact && is_break(&at) && !sized(self.properties(of)) && sized(like);
                !low && kept.eq(item.at.clone().map(Some))
            });
            let text: String = new.get(at..end).unwrap_or_default().iter().collect();
            let element = match whole {
                Some(item) => Element::clone(item.element),
                None if is_break(&at) => make_break(self.paragraph, like),
                None => make_run(self.paragraph, &text, like),
            };
            built.push((at, element));
            at = end;
        }
        self.assembled(built, origins)
    }

    /// The paragraph with `built` (each with its offset in the new text) for its runs and breaks,
    /// its other elements after the text they came after.
    fn assembled(&self, built: Vec<(usize, Element)>, origins: &[Option<Origin>]) -> Element {
        let others = self.others.iter().map(|(offset, element)| {
            let stays = |o: &Option<Origin>| o.is_some_and(|o| o.kept && o.at < *offset);
            let after = origins.iter().rposition(stays).map_or(0, |k| k + 1);
            let last = *offset >= self.chars.len();
            (if last { origins.len() } else { after }, Element::clone(element))
        });
        let mut all: Vec<(usize, Element)> = others.chain(built).collect();
        all.sort_by_key(|(at, _)| *at); // stable: another element before the text at its offset
        replace_inline(self.paragraph, all)
    }

    /// The paragraph with the characters `edits` name replaced, the others as they are.
    fn replaced(&self, edits: &[(Range<usize>, &str)]) -> Element {
        let end = self.chars.len();
        let (mut new, mut origins, mut from) = (Vec::new(), Vec::new(), 0);
        for (at, with) in edits.iter().chain(&[(end..end, "")]) {
            new.extend(self.chars.get(from..at.start).unwrap_or_default());
            origins.extend((from..at.start).map(|at| Some(Origin { at, kept: true })));
            new.extend(with.chars());
            let (at, kept) = (at.clone(), false);
            origins.resize(new.len(), Some(Origin { at: at.start, kept }));
            from = at.end;
        }
        if new.is_empty() {
            return blank_like(self.paragraph);
        }
        self.with(&new, &origins, true)
    }

    /// The paragraph with the text `value`, and what is told of it.
    fn over(&self, value: &str) -> (Element, Option<Told>) {
        let new: Vec<char> = value.chars().collect();
        if new.is_empty() {
            return (blank_like(self.paragraph), None);
        }
        let looks = self.looks();
        let old = Old {
            chars: &self.chars,
            looks: &looks.of,
            plain: looks.plain.unwrap_or(0),
        };
        let carried = carried(&old, &new);
        // (the first a reader has a word for: a raised figure that went is none)
        let mut guessed = carried.guessed.iter();
        let told = guessed.find_map(|was| looks.told(&self.chars, was.clone(), &new, &carried.origins));
        (self.with(&new, &carried.origins, false), told)
    }
}

impl Looks {
    /// What is told where only a guess placed the format of the old words `was`: how they stood out
    /// beside the plain text, and which of the `new` words do.
    fn told(&self, old: &[char], was: Range<usize>, new: &[char], origins: &[Option<Origin>]) -> Option<Told> {
        let number = self.of.get(was.start)?;
        let plain = self.all.get(*self.of.get(self.plain?)?)?;
        let marks = self.all.get(*number)?.beside(plain);
        let marked = |k: &usize| {
            let origin = origins.get(*k).copied().flatten();
            origin.is_some_and(|o| self.of.get(o.at) == Some(number))
        };
        let words = |all: &[char], at: Range<usize>| -> String {
            let words: String = all.get(at).unwrap_or_default().iter().collect();
            words.trim().to_owned()
        };
        let now = (0..new.len()).find(marked).map(|start| {
            let end = (start..new.len()).find(|k| !marked(k)).unwrap_or(new.len());
            words(new, start..end)
        });
        (!marks.is_empty()).then(|| Told::Guessed(marks, words(old, was), now))
    }
}

/// `_replace_inline`: the paragraph's inline content swapped for `built`, before its
/// `a:endParaRPr` (the paragraph's leading text, its `a:pPr` and its end kept, with the text
/// after them).
fn replace_inline(paragraph: &Element, built: Vec<(usize, Element)>) -> Element {
    let mut kept: Vec<Node> = Vec::new();
    let mut keeping = true; // the text before the first child is the paragraph's own
    let mut end_at = None;
    for node in paragraph.children().iter() {
        match node {
            Node::Element(e) => {
                keeping = is_a(e, "pPr") || is_a(e, "endParaRPr");
                if keeping {
                    if is_a(e, "endParaRPr") && end_at.is_none() {
                        end_at = Some(kept.len());
                    }
                    kept.push(node.clone());
                }
            }
            Node::Text(_) if keeping => kept.push(node.clone()),
            _ => keeping = false,
        }
    }
    let new: Vec<Node> = built.into_iter().map(|(_, e)| Node::Element(Arc::new(e))).collect();
    let at = end_at.unwrap_or(kept.len());
    kept.splice(at..at, new);
    paragraph.with_children(ooxml_xml::Children::from_vec(kept))
}

/// An empty body (`c:rich`) given an `a:bodyPr`, an `a:lstStyle` (in its sequence) and a
/// paragraph, named with `prefix`.
fn give_paragraph(nodes: &mut Vec<Node>, prefix: Option<&str>) {
    let a_like = |name: &str| {
        Element::new(
            Arc::new(QName::new(prefix, name, Some(A))),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    };
    for (name, rank) in [("bodyPr", 0), ("lstStyle", 1)] {
        let has = nodes.iter().any(|n| n.as_element().is_some_and(|e| is_a(e, name)));
        if !has {
            let made = Node::Element(Arc::new(a_like(name)));
            // `c:rich`'s sequence: bodyPr, lstStyle, p
            let at = nodes
                .iter()
                .position(|n| {
                    n.as_element().is_some_and(|e| match local(e) {
                        "bodyPr" => false,
                        "lstStyle" => rank < 1,
                        _ => true,
                    })
                })
                .unwrap_or(nodes.len());
            nodes.insert(at, made);
        }
    }
    nodes.push(Node::Element(Arc::new(a_like("p"))));
}

/// The old paragraph a new one takes the place of (`own`), or is one more like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    like: usize,
    own: bool,
}

/// The place of each of the texts `new` among the `old`: those that stay first (`difflib`'s
/// opcodes), the others between them in order, text for text and blank for blank; one more is
/// like the nearest of its sort before it.
fn places(old: &[String], new: &[String]) -> Vec<Place> {
    let blank = |text: &str| text.chars().all(py_space);
    let mut out = Vec::new();
    for op in opcodes(old, new) {
        let mut free = op.i1;
        for text in new.get(op.j1..op.j2).unwrap_or_default() {
            let same = |at: &usize| old.get(*at).is_some_and(|o| blank(o) == blank(text));
            let near = (0..free).rev().chain(free..old.len()).find(same);
            // (none of its sort anywhere: whichever is free)
            let any = op.tag == Tag::Equal || near.is_none();
            let own = if any { Some(free) } else { (free..op.i2).find(same) };
            let own = own.filter(|at| *at < op.i2);
            let like = own.or(near).unwrap_or(free.saturating_sub(1));
            let own = own.is_some();
            out.push(Place { like, own });
            free = if own { like + 1 } else { free };
        }
    }
    out
}

/// A new paragraph and its place.
type Made = (Place, Arc<Element>);

/// The text `value` over the paragraphs `old`, whose texts are `texts`.
fn plain_text(old: &[Arc<Element>], texts: &[String], value: &str) -> (Vec<Made>, Vec<Told>) {
    let new: Vec<String> = value.split('\n').map(str::to_owned).collect();
    let (mut made, mut told) = (Vec::new(), Vec::new());
    for (k, (place, text)) in places(texts, &new).into_iter().zip(&new).enumerate() {
        let Some(like) = old.get(place.like) else { continue };
        let mut paragraph = Arc::clone(like);
        if texts.get(place.like) != Some(text) {
            let (written, guess) = Inline::read(like).over(text);
            told.extend(guess);
            paragraph = Arc::new(written);
        }
        // an old end between other lines now: spaced as those of its kind are
        if place.like + 1 == old.len() && k + 1 < new.len() {
            paragraph = spec::spaced(old, place.like, "spcAft", paragraph);
        }
        if place.like == 0 && k > 0 {
            paragraph = spec::spaced(old, place.like, "spcBef", paragraph);
        }
        made.push((place, paragraph));
    }
    (made, told)
}

/// The paragraphs `old` with the characters `edits` name replaced; `None` where one holds the end
/// of a paragraph, or puts one in.
fn replaced(old: &[Arc<Element>], texts: &[String], edits: &[Replacement]) -> Option<Vec<Made>> {
    let mut made = Vec::new();
    let mut edits = edits.iter().peekable();
    let mut start = 0;
    for (like, (paragraph, text)) in old.iter().zip(texts).enumerate() {
        let end = start + text.chars().count();
        let mut here = Vec::new();
        while let Some(edit) = edits.next_if(|edit| edit.at.start <= end) {
            if edit.at.end > end || edit.with.contains('\n') {
                return None;
            }
            here.push((edit.at.start - start..edit.at.end - start, edit.with.as_str()));
        }
        let new = (!here.is_empty()).then(|| Arc::new(Inline::read(paragraph).replaced(&here)));
        made.push((Place { like, own: true }, new.unwrap_or_else(|| Arc::clone(paragraph))));
        start = end + 1;
    }
    Some(made)
}

/// The body `body` (`c:rich`, `a:txBody`) with its text what `new` makes it, its formatting kept;
/// an empty body gets an `a:bodyPr`, an `a:lstStyle` and a paragraph.
#[must_use]
pub fn rewrite_body(body: &Element, new: &NewText<'_>) -> Rewritten {
    let mut nodes: Vec<Node> = body.children().to_vec();
    let paragraph = |n: &Node| n.as_element().filter(|e| is_a(e, "p")).cloned();
    if nodes.iter().all(|n| paragraph(n).is_none()) {
        let mut named = nodes.iter().filter_map(Node::as_element);
        let named = named.find(|e| e.name().namespace() == Some(A));
        let prefix = named.map_or(Some("a".to_owned()), |e| e.name().prefix().map(str::to_owned));
        give_paragraph(&mut nodes, prefix.as_deref());
    }
    let old: Vec<Arc<Element>> = nodes.iter().filter_map(paragraph).collect();
    let texts: Vec<String> = old.iter().map(|p| paragraph_text(p)).collect();
    let mut bullets = Vec::new();
    let (made, told) = match new {
        NewText::Plain(value) => plain_text(&old, &texts, value),
        NewText::Replaced(value, edits) => match replaced(&old, &texts, edits) {
            Some(made) => (made, Vec::new()),
            None => plain_text(&old, &texts, value),
        },
        NewText::Spec(paragraphs) => spec::specified(&old, &texts, paragraphs, &mut bullets),
    };
    // each where its old one stood, one more after the one before it, before them all where none is
    let mut there: Vec<Vec<Node>> = vec![Vec::new(); old.len()];
    let (mut first, mut last) = (Vec::new(), None);
    for (place, paragraph) in made {
        last = if place.own { Some(place.like) } else { last };
        let there = last.and_then(|k| there.get_mut(k)).unwrap_or(&mut first);
        there.push(Node::Element(paragraph));
    }
    let mut there = there.into_iter();
    let mut out = Vec::new();
    for node in nodes {
        if paragraph(&node).is_some() {
            out.append(&mut first);
            out.extend(there.next().unwrap_or_default());
        } else {
            out.push(node);
        }
    }
    Rewritten {
        body: body.with_children(Children::from_vec(out)),
        told,
        bullets,
    }
}

/// `replace_body_text`: `body` with the plain text `value` ([`rewrite_body`]).
#[must_use]
pub fn replace_body_text(body: &Element, value: &str) -> Element {
    rewrite_body(body, &NewText::Plain(value)).body
}

#[cfg(test)]
mod tests;
