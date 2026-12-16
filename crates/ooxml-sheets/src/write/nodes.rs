//! Owns: the element changes the writer makes on immutable trees -- an attribute set or
//! dropped (a new one goes last, an existing one keeps its place, as lxml's `set` does), a
//! child put in, replaced or taken out, and a new SpreadsheetML element named in the
//! namespace and prefix its parent uses.
//!
//! The names the writer gives (SpreadsheetML's elements without a prefix, unqualified
//! attributes), the head of an element without attributes, and the short attribute values it
//! writes again and again (a cell's type, a small style index) are shared ([`Shared`]): made
//! once per process and never changed, so a sheet of a million written cells does not hold a
//! million copies of `c`'s namespace (r61-append: about 1.1 KB a cell before, a quarter after).
//!
//! Must not: know what a cell, a row or a sheet is.

use crate::SML_NS;
use ooxml_xml::{Atom, Attribute, Children, Element, Head, Name, Node, QName};
use std::sync::{Arc, LazyLock};

/// SpreadsheetML elements the writer makes often, without a prefix: their names and the head
/// of each without attributes are shared.
const ELEMENTS: [&str; 10] = ["c", "v", "f", "is", "t", "row", "si", "r", "col", "cols"];
/// Unqualified attributes the writer sets often: their names are shared.
const ATTRIBUTES: [&str; 10] = [
    "r",
    "s",
    "t",
    "spans",
    "ref",
    "ht",
    "customHeight",
    "count",
    "uniqueCount",
    "customFormat",
];
/// Attribute values shared where written: a cell's types.
const VALUES: [&str; 7] = ["s", "str", "inlineStr", "b", "e", "n", "1"];
/// Style indexes below this are shared values.
const SHARED_STYLES: usize = 1024;

/// What the writer shares between the elements it makes: immutable once made (a
/// [`LazyLock`], read without a lock by every thread; only the reference counts change).
/// The parser shares small identical subtrees the same way, so no reader takes an element's
/// identity for its place.
struct Shared {
    /// Each of [`ELEMENTS`]: its name in SpreadsheetML's namespace, and its head without
    /// attributes.
    elements: Vec<(Name, Arc<Head>)>,
    /// Each of [`ATTRIBUTES`]: its name.
    attributes: Vec<Name>,
    /// Each of [`VALUES`], then `0`..[`SHARED_STYLES`].
    values: Vec<Atom>,
    /// `<v>n</v>` without a prefix for each `n` in `0`..[`SHARED_STYLES`]: a cell's value of
    /// a boolean, a small number or a shared string's small index.
    small_values: Vec<Arc<Element>>,
}

static SHARED: LazyLock<Shared> = LazyLock::new(|| {
    let elements: Vec<(Name, Arc<Head>)> = ELEMENTS
        .iter()
        .map(|local| {
            let name = Arc::new(QName::new(None, local, Some(SML_NS)));
            let head = Arc::new(Head {
                name: Arc::clone(&name),
                namespaces: Box::default(),
                attributes: Box::default(),
            });
            (name, head)
        })
        .collect();
    let values: Vec<Atom> = VALUES
        .iter()
        .map(|v| Atom::from(*v))
        .chain((0..SHARED_STYLES).map(|n| Atom::from(n.to_string())))
        .collect();
    let v_head = ELEMENTS
        .iter()
        .position(|known| *known == "v")
        .and_then(|at| elements.get(at))
        .map(|(_, head)| Arc::clone(head));
    let small_values = v_head
        .map(|head| {
            values
                .iter()
                .skip(VALUES.len())
                .map(|text| {
                    let text = Node::Text(Arc::clone(text));
                    Arc::new(Element::from_head(Arc::clone(&head), Children::one(text)))
                })
                .collect()
        })
        .unwrap_or_default();
    Shared {
        elements,
        attributes: ATTRIBUTES
            .iter()
            .map(|local| Arc::new(QName::new(None, local, None)))
            .collect(),
        values,
        small_values,
    }
});

/// SpreadsheetML's element `local` named with `prefix`, and its shared head without
/// attributes where it is one of [`ELEMENTS`] without a prefix.
fn element_name(prefix: Option<&str>, local: &str) -> (Name, Option<Arc<Head>>) {
    if prefix.is_none() {
        if let Some((name, head)) = ELEMENTS
            .iter()
            .position(|known| *known == local)
            .and_then(|at| SHARED.elements.get(at))
        {
            return (Arc::clone(name), Some(Arc::clone(head)));
        }
    }
    (Arc::new(QName::new(prefix, local, Some(SML_NS))), None)
}

/// The unqualified attribute name `local`, shared where it is one of [`ATTRIBUTES`].
fn attribute_name(local: &str) -> Name {
    ATTRIBUTES
        .iter()
        .position(|known| *known == local)
        .and_then(|at| SHARED.attributes.get(at))
        .map_or_else(|| Arc::new(QName::new(None, local, None)), Arc::clone)
}

/// `value` as an atom, shared where it is one of [`VALUES`] or a small index.
fn value_atom(value: &str) -> Atom {
    // an index as written (no sign, no leading zero), so the shared atom is its text
    let index = || small_index(value).map(|n| VALUES.len() + n);
    let known = VALUES.iter().position(|known| *known == value).or_else(index);
    known
        .and_then(|at| SHARED.values.get(at))
        .map_or_else(|| Atom::from(value), Arc::clone)
}

/// `xml:space`'s namespace.
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// `element` with the unqualified attribute `local` set to `value`.
pub(crate) fn with_attr(element: &Element, local: &str, value: &str) -> Element {
    with_attr_ns(element, None, local, value)
}

fn with_attr_ns(element: &Element, namespace: Option<(&str, &str)>, local: &str, value: &str) -> Element {
    let uri = namespace.map(|(uri, _)| uri);
    let mut attributes: Vec<Attribute> = element.attributes().to_vec();
    match attributes.iter_mut().find(|a| a.name.is(uri, local)) {
        Some(found) if &*found.value == value => return element.clone(),
        Some(found) => found.value = value_atom(value),
        None => attributes.push(Attribute {
            name: match namespace {
                None => attribute_name(local),
                Some((uri, prefix)) => Arc::new(QName::new(Some(prefix), local, Some(uri))),
            },
            value: value_atom(value),
        }),
    }
    with_attributes(element, attributes)
}

/// `element` with the unqualified attribute `local` set to `value` and written first (where
/// Excel writes it first: `sheetView showGridLines`).
pub(crate) fn with_attr_first(element: &Element, local: &str, value: &str) -> Element {
    let rest = without_attr(element, local);
    let mut attributes = vec![Attribute {
        name: attribute_name(local),
        value: value_atom(value),
    }];
    attributes.extend(rest.attributes().iter().cloned());
    with_attributes(&rest, attributes)
}

/// `element` without the unqualified attribute `local`.
pub(crate) fn without_attr(element: &Element, local: &str) -> Element {
    without_attr_ns(element, None, local)
}

fn without_attr_ns(element: &Element, namespace: Option<&str>, local: &str) -> Element {
    if element.attribute(namespace, local).is_none() {
        return element.clone();
    }
    let attributes = element
        .attributes()
        .iter()
        .filter(|a| !a.name.is(namespace, local))
        .cloned()
        .collect();
    with_attributes(element, attributes)
}

fn with_attributes(element: &Element, attributes: Vec<Attribute>) -> Element {
    let head = element.head();
    element.with_head(Head {
        name: head.name.clone(),
        namespaces: head.namespaces.clone(),
        attributes: attributes.into(),
    })
}

/// `parent` with its child node at `index` replaced by `node`.
pub(crate) fn replace_child(parent: &Element, index: usize, node: Node) -> Element {
    splice(parent, index..index + 1, vec![node])
}

/// `parent` with `node` put in before its child node at `index` (at the end for its length).
pub(crate) fn insert_child(parent: &Element, index: usize, node: Node) -> Element {
    splice(parent, index..index, vec![node])
}

/// `parent` without its child node at `index`.
pub(crate) fn remove_child(parent: &Element, index: usize) -> Element {
    splice(parent, index..index + 1, Vec::new())
}

fn splice(parent: &Element, range: std::ops::Range<usize>, nodes: Vec<Node>) -> Element {
    let children = parent.children();
    // the callers give places among the children; a place past them changes nothing
    let spliced = children.splice(range, nodes).unwrap_or_else(|| children.clone());
    parent.with_children(spliced)
}

/// `parent` with `child` appended.
pub(crate) fn append_child(parent: &Element, child: Element) -> Element {
    insert_child(parent, parent.children().len(), Node::Element(Arc::new(child)))
}

/// A new SpreadsheetML element `local`, named with the prefix `parent` uses for the
/// namespace (an element lxml makes and then places takes the declaration in scope).
pub(crate) fn element(parent: &Element, local: &str, attributes: &[(&str, &str)], children: Vec<Node>) -> Element {
    let (name, bare) = element_name(sml_prefix(parent), local);
    if let (Some(head), true) = (bare, attributes.is_empty()) {
        return Element::from_head(head, Children::from_vec(children));
    }
    let attributes = attributes
        .iter()
        .map(|(name, value)| Attribute {
            name: attribute_name(name),
            value: value_atom(value),
        })
        .collect();
    Element::new(name, Vec::new(), attributes, children)
}

/// The prefix `parent` uses for SpreadsheetML's namespace, which a new child takes.
fn sml_prefix(parent: &Element) -> Option<&str> {
    parent
        .name()
        .prefix()
        .filter(|_| parent.name().namespace() == Some(SML_NS))
}

/// A cell's `t`.
pub(crate) enum CellType {
    /// None: a number, or a format alone.
    Number,
    /// `b`.
    Bool,
    /// `s`.
    Shared,
    /// `inlineStr`.
    Inline,
}

/// A new cell `c` under `row`, as [`element`] makes it with the attributes `r` (`reference`),
/// then `s` where `style` is not 0, then `t` where `kind` has one, and `content` its
/// children: built at once, the names and the short values shared (phase 5 A3, a cell of a
/// row written whole).
pub(crate) fn new_cell_element(
    row: &Element,
    reference: &str,
    style: u32,
    kind: &CellType,
    content: Children,
) -> Element {
    let (name, _) = element_name(sml_prefix(row), "c");
    let shared = &*SHARED;
    let named = |local: &str| {
        ATTRIBUTES
            .iter()
            .position(|known| *known == local)
            .and_then(|at| shared.attributes.get(at))
            .map_or_else(|| Arc::new(QName::new(None, local, None)), Arc::clone)
    };
    let t = match kind {
        CellType::Number => None,
        CellType::Bool => Some("b"),
        CellType::Shared => Some("s"),
        CellType::Inline => Some("inlineStr"),
    };
    // sized exactly, so the list becomes the head's without being copied
    let mut attributes = Vec::with_capacity(1 + usize::from(style != 0) + usize::from(t.is_some()));
    attributes.push(Attribute {
        name: named("r"),
        value: Atom::from(reference),
    });
    if style != 0 {
        attributes.push(Attribute {
            name: named("s"),
            value: index_atom(style),
        });
    }
    if let Some(t) = t {
        attributes.push(Attribute {
            name: named("t"),
            value: value_atom(t),
        });
    }
    let head = Head {
        name,
        namespaces: Box::default(),
        attributes: attributes.into(),
    };
    Element::from_head(Arc::new(head), content)
}

/// The number `n` as an attribute value: shared where it is a small index.
fn index_atom(n: u32) -> Atom {
    usize::try_from(n)
        .ok()
        .filter(|n| *n < SHARED_STYLES)
        .and_then(|n| SHARED.values.get(VALUES.len() + n))
        .map_or_else(|| Atom::from(n.to_string()), Arc::clone)
}

/// A new value `v` under `row` holding `text`, as [`element`] makes it: shared where it is
/// unprefixed and `text` a small index as written (`0`..`1023`).
pub(crate) fn value_element(row: &Element, text: &str) -> Arc<Element> {
    let prefix = sml_prefix(row);
    if prefix.is_none() {
        if let Some(found) = small_index(text).and_then(|n| SHARED.small_values.get(n)) {
            return Arc::clone(found);
        }
    }
    let (name, bare) = element_name(prefix, "v");
    let text = Node::Text(Atom::from(text));
    Arc::new(match bare {
        Some(head) => Element::from_head(head, Children::one(text)),
        None => Element::new(name, Vec::new(), Vec::new(), vec![text]),
    })
}

/// `value` as a small index (`0`..[`SHARED_STYLES`]) where it is one as written: digits, no
/// sign, no leading zero.
fn small_index(value: &str) -> Option<usize> {
    let digits = !value.is_empty() && value.len() <= 4 && value.bytes().all(|b| b.is_ascii_digit());
    let canonical = value == "0" || !value.starts_with('0');
    (digits && canonical)
        .then(|| value.parse::<usize>().ok())
        .flatten()
        .filter(|n| *n < SHARED_STYLES)
}

/// A text `t` under `parent`, holding `text`: `xml:space="preserve"` where Python's
/// `strip()` would change the text or it holds a line break (ooxml-edit's `_set_text`).
pub(crate) fn text_element(parent: &Element, text: &str) -> Element {
    let node = element(parent, "t", &[], text_nodes(text));
    let kept = text != text.trim_matches(ooxml_base::pystr::py_space) || text.contains('\n');
    if kept {
        with_attr_ns(&node, Some((XML_NS, "xml")), "space", "preserve")
    } else {
        without_attr_ns(&node, Some(XML_NS), "space")
    }
}

/// An element's text as its children: one text node, empty or not (lxml writes an element
/// whose text was set to `""` as `<t></t>`, not `<t/>`).
pub(crate) fn text_nodes(text: &str) -> Vec<Node> {
    vec![Node::Text(Atom::from(text))]
}

/// The node of `parent` at `index` as an element.
pub(crate) fn element_at(parent: &Element, index: usize) -> Option<&Arc<Element>> {
    parent.children().get(index).and_then(Node::as_element)
}

/// The places of `parent`'s element children named SpreadsheetML's `local`, with them.
pub(crate) fn places<'a>(parent: &'a Element, local: &'a str) -> impl Iterator<Item = (usize, &'a Arc<Element>)> + 'a {
    parent
        .children()
        .iter()
        .enumerate()
        .filter_map(|(i, n)| n.as_element().map(|e| (i, e)))
        .filter(move |(_, e)| e.name().is(Some(SML_NS), local))
}
