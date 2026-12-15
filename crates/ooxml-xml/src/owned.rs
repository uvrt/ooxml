//! Owns: [`Owned`], an element opened for changes the way lxml changes one -- children put
//! in, taken out and moved, attributes and text set -- over the immutable tree: a child is
//! opened only when it is changed (every other subtree stays shared), and the element is
//! closed into an [`Element`] again when the change is done. A child is put among its
//! siblings where a schema sequence wants it ([`Owned::insert_ordered`], ooxml-edit
//! 0.1's Python `insert_in_order`, frozen reference), and a child taken out leaves the text around it (`remove` keeps a
//! tail). A child found or made is handed back opened ([`Owned::child_or_insert`],
//! [`Owned::put`]): what is put in is what is changed, with nothing to look up again.
//!
//! One home: a chart's edits and DrawingML text formatting (ooxml-drawingml's `text_format`) both
//! change elements through it.
//!
//! Must not: know what a document is.

use crate::view::local;
use crate::{Atom, Attribute, Element, NamespaceDecl, Node, QName};
use std::sync::Arc;

/// A schema sequence: the local names of each step (a choice lists several); the generated
/// ones are `ooxml_schema::orders::local`'s.
pub type Order = crate::orders::Steps;

/// One child of an [`Owned`] element: the node as it was (`kept`) until it is opened,
/// then the element opened (`open`, the one read and closed); made only by
/// [`Child::kept`] and [`Child::empty`] (then given its element at once).
#[derive(Debug, Clone)]
struct Child {
    kept: Option<Node>,
    open: Option<Owned>,
}

impl Child {
    /// A node as it was.
    fn kept(node: Node) -> Child {
        Child {
            kept: Some(node),
            open: None,
        }
    }

    /// A child about to be given its element ([`Option::insert`] on `open` hands it back).
    fn empty() -> Child {
        Child { kept: None, open: None }
    }

    /// The node as it was, where it is not opened.
    fn node(&self) -> Option<&Node> {
        self.kept.as_ref()
    }

    /// Its name, where it is an element.
    fn name(&self) -> Option<&crate::Name> {
        match (&self.open, &self.kept) {
            (Some(open), _) => Some(open.name()),
            (None, Some(Node::Element(e))) => Some(e.name()),
            _ => None,
        }
    }

    /// Its local name, where it is an element.
    fn local(&self) -> Option<&str> {
        match (&self.open, &self.kept) {
            (Some(open), _) => Some(open.local()),
            (None, Some(Node::Element(e))) => Some(local(e)),
            _ => None,
        }
    }

    /// The element, opened (where it is one).
    fn element(&mut self) -> Option<&mut Owned> {
        if let Some(Node::Element(e)) = &self.kept {
            let opened = Owned::open(e);
            self.kept = None;
            return Some(self.open.insert(opened));
        }
        self.open.as_mut()
    }

    /// The node it closes into.
    fn close(self) -> Option<Node> {
        match self.open {
            Some(owned) => Some(Node::Element(Arc::new(owned.close()))),
            None => self.kept,
        }
    }
}

/// An element opened for changes.
#[derive(Debug, Clone)]
pub struct Owned {
    name: crate::Name,
    namespaces: Vec<NamespaceDecl>,
    attributes: Vec<Attribute>,
    children: Vec<Child>,
}

impl Owned {
    /// `element` opened (its children shared until they are opened in turn).
    pub fn open(element: &Element) -> Owned {
        Owned {
            name: Arc::clone(element.name()),
            namespaces: element.namespaces().to_vec(),
            attributes: element.attributes().to_vec(),
            children: element.children().iter().cloned().map(Child::kept).collect(),
        }
    }

    /// A new element `local_name` named in the namespace and with the prefix of `like`.
    pub fn like(like: &crate::Name, local_name: &str) -> Owned {
        Owned::named(like.prefix(), local_name, like.namespace())
    }

    /// A new element `prefix:local_name` in `namespace`.
    pub fn named(prefix: Option<&str>, local_name: &str, namespace: Option<&str>) -> Owned {
        Owned {
            name: Arc::new(QName::new(prefix, local_name, namespace)),
            namespaces: Vec::new(),
            attributes: Vec::new(),
            children: Vec::new(),
        }
    }

    /// The element closed again.
    pub fn close(self) -> Element {
        let children = self.children.into_iter().filter_map(Child::close).collect();
        Element::new(self.name, self.namespaces, self.attributes, children)
    }

    /// The element's name.
    pub fn name(&self) -> &crate::Name {
        &self.name
    }

    /// Its local name.
    pub fn local(&self) -> &str {
        self.name.local()
    }

    /// Declare `prefix` for `uri` on this element.
    pub fn declare(&mut self, prefix: &str, uri: &str) {
        self.namespaces.push(NamespaceDecl {
            prefix: Some(Atom::from(prefix)),
            uri: Atom::from(uri),
        });
    }

    /// An attribute without a namespace.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|a| a.name.namespace().is_none() && a.name.local() == name)
            .map(|a| &*a.value)
    }

    /// Set the attribute `name` (no namespace) to `value`, in its place where it is there,
    /// last otherwise (as lxml sets one).
    pub fn set_attr(&mut self, name: &str, value: &str) {
        let found = self
            .attributes
            .iter_mut()
            .find(|a| a.name.namespace().is_none() && a.name.local() == name);
        match found {
            Some(attribute) => attribute.value = Atom::from(value),
            None => self.attributes.push(Attribute {
                name: Arc::new(QName::new(None, name, None)),
                value: Atom::from(value),
            }),
        }
    }

    /// Take out the attribute `name` (no namespace), where it is there (as lxml pops one).
    pub fn remove_attr(&mut self, name: &str) {
        self.attributes
            .retain(|a| !(a.name.namespace().is_none() && a.name.local() == name));
    }

    /// Take out the attribute `local` of `namespace`, where it is there (as lxml pops one).
    pub fn remove_ns_attr(&mut self, namespace: &str, local: &str) {
        self.attributes
            .retain(|a| !(a.name.namespace() == Some(namespace) && a.name.local() == local));
    }

    /// `self` with the attribute set (for building).
    pub fn with_attr(mut self, name: &str, value: &str) -> Owned {
        self.set_attr(name, value);
        self
    }

    /// `self` with the attribute `prefix:local` of `namespace` set last (for building).
    pub fn with_ns_attr(mut self, (prefix, namespace): (&str, &str), local: &str, value: &str) -> Owned {
        self.attributes.push(Attribute {
            name: Arc::new(QName::new(Some(prefix), local, Some(namespace))),
            value: Atom::from(value),
        });
        self
    }

    /// Set the attribute `local` of `namespace` to `value`, in its place where it is there,
    /// last otherwise, named with `prefix` (as lxml sets one).
    pub fn set_ns_attr(&mut self, (prefix, namespace): (&str, &str), local: &str, value: &str) {
        let found = self
            .attributes
            .iter_mut()
            .find(|a| a.name.namespace() == Some(namespace) && a.name.local() == local);
        match found {
            Some(attribute) => attribute.value = Atom::from(value),
            None => self.attributes.push(Attribute {
                name: Arc::new(QName::new(Some(prefix), local, Some(namespace))),
                value: Atom::from(value),
            }),
        }
    }

    /// `self` with `prefix` declared for `uri` (for building).
    pub fn declaring(mut self, prefix: &str, uri: &str) -> Owned {
        self.declare(prefix, uri);
        self
    }

    /// `self` with `child` last (for building).
    pub fn with(mut self, child: Owned) -> Owned {
        self.push(child);
        self
    }

    /// The text before the first child (lxml's `.text`).
    pub fn text(&self) -> String {
        let mut out = String::new();
        for child in &self.children {
            match child.node() {
                Some(Node::Text(text)) => out.push_str(text),
                Some(Node::EntityRef(_)) => {}
                _ => break,
            }
        }
        out
    }

    /// Set the text before the first child.
    pub fn set_text(&mut self, value: &str) {
        let first = self
            .children
            .iter()
            .position(|c| !matches!(c.node(), Some(Node::Text(_))))
            .unwrap_or(self.children.len());
        self.children.drain(..first);
        if !value.is_empty() {
            self.children.insert(0, Child::kept(Node::Text(Atom::from(value))));
        }
    }

    /// `self` with its text set (for building; an empty text is written, as lxml writes one
    /// set to `""`, `<c:v></c:v>`).
    pub fn with_text(mut self, value: &str) -> Owned {
        self.set_text("");
        self.children.insert(0, Child::kept(Node::Text(Atom::from(value))));
        self
    }

    /// How many children it has (elements, text, comments and processing instructions).
    pub fn len(&self) -> usize {
        self.children.len()
    }

    /// Whether it has no child.
    pub fn is_empty(&self) -> bool {
        self.children.is_empty()
    }

    /// The name of the child at `place`, where it is an element.
    pub fn name_at(&self, place: usize) -> Option<&crate::Name> {
        self.children.get(place).and_then(Child::name)
    }

    /// The place for a new first child that keeps the element's leading text first: the
    /// place of its first child that is not text (its end where every child is text).
    pub fn first_after_text(&self) -> usize {
        self.children
            .iter()
            .position(|c| !matches!(c.node(), Some(Node::Text(_))))
            .unwrap_or(self.children.len())
    }

    /// Take out the child at `place` together with the text right after it where that text
    /// is only white space (the line it stood on goes with it); text that holds more stays.
    /// Nothing where the child is not an element.
    pub fn remove_with_space(&mut self, place: usize) {
        if self.name_at(place).is_none() {
            return;
        }
        if self.tail(place).trim().is_empty() {
            while matches!(self.children.get(place + 1).and_then(Child::node), Some(Node::Text(_))) {
                self.children.remove(place + 1);
            }
        }
        self.remove(place);
    }

    /// The places of the element children, with their local names.
    pub fn elements(&self) -> Vec<(usize, String)> {
        self.children
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.local().map(|name| (i, name.to_owned())))
            .collect()
    }

    /// The places of the element children named `name` (local).
    pub fn places(&self, name: &str) -> Vec<usize> {
        self.elements()
            .into_iter()
            .filter(|(_, n)| n == name)
            .map(|(i, _)| i)
            .collect()
    }

    /// The place of the first element child named `name`.
    pub fn place(&self, name: &str) -> Option<usize> {
        self.places(name).into_iter().next()
    }

    /// The element child at `place`, read (closed again where it was opened).
    pub fn read(&self, place: usize) -> Option<Arc<Element>> {
        let child = self.children.get(place)?;
        match (&child.open, &child.kept) {
            (Some(open), _) => Some(Arc::new(open.clone().close())),
            (None, Some(Node::Element(e))) => Some(Arc::clone(e)),
            _ => None,
        }
    }

    /// The first element child named `name`, read.
    #[must_use]
    pub fn read_child(&self, name: &str) -> Option<Arc<Element>> {
        self.place(name).and_then(|at| self.read(at))
    }

    /// The element child at `place`, opened for changes.
    pub fn at(&mut self, place: usize) -> Option<&mut Owned> {
        self.children.get_mut(place)?.element()
    }

    /// The first element child named `name`, opened.
    pub fn child(&mut self, name: &str) -> Option<&mut Owned> {
        let place = self.place(name)?;
        self.at(place)
    }

    /// The first child named `name`, made in schema order (`order`) where there is none,
    /// in the namespace of `like` (ooxml-edit 0.1's Python `subelement`, frozen reference).
    pub fn sub(&mut self, like: &crate::Name, name: &str, order: Option<Order>) -> &mut Owned {
        self.child_or_insert(name, order, || Owned::like(like, name))
    }

    /// The first element child named `name`, opened; where there is none, the one `make`
    /// makes, put where `order` wants it (last where there is no order).
    pub fn child_or_insert(&mut self, name: &str, order: Option<Order>, make: impl FnOnce() -> Owned) -> &mut Owned {
        self.child_or_put(name, make, |me| me.ordered_place(order, name))
    }

    /// The first element child named `name`, opened; where there is none, the one `make`
    /// makes, put in before the child at the place `place` gives (past the last: last).
    pub fn child_or_put(
        &mut self,
        name: &str,
        make: impl FnOnce() -> Owned,
        place: impl FnOnce(&Owned) -> usize,
    ) -> &mut Owned {
        // a child found is taken out and put back opened, where it was
        let (at, child) = match self.place(name) {
            Some(at) => (at, self.remove(at).unwrap_or_else(make)),
            None => (place(self), make()),
        };
        self.put(at, child)
    }

    /// Take out the element child at `place` (the text around it stays); `None` where
    /// there is none.
    pub fn remove(&mut self, place: usize) -> Option<Owned> {
        self.children.get_mut(place)?.element()?;
        self.children.remove(place).open
    }

    /// Take out the element child at `place` with its tail, the text right after it (as
    /// lxml removes one); `None` where there is none.
    pub fn remove_with_tail(&mut self, place: usize) -> Option<Owned> {
        self.children.get_mut(place)?.element()?;
        while matches!(self.children.get(place + 1).and_then(Child::node), Some(Node::Text(_))) {
            self.children.remove(place + 1);
        }
        self.children.remove(place).open
    }

    /// Put `child` in before the child at `place`.
    pub fn insert(&mut self, place: usize, child: Owned) {
        self.put(place, child);
    }

    /// Put `child` in before the child at `place` (past the last: last); the child as it
    /// is there, to change it.
    pub fn put(&mut self, place: usize, child: Owned) -> &mut Owned {
        let place = place.min(self.children.len());
        self.children.insert_mut(place, Child::empty()).open.insert(child)
    }

    /// Put a text node in before the child at `place`.
    pub fn insert_text(&mut self, place: usize, text: &str) {
        let place = place.min(self.children.len());
        self.children.insert(place, Child::kept(Node::Text(Atom::from(text))));
    }

    /// The text right after the element child at `place` (lxml's `.tail`).
    pub fn tail(&self, place: usize) -> String {
        let mut out = String::new();
        for child in self.children.iter().skip(place + 1) {
            match child.node() {
                Some(Node::Text(text)) => out.push_str(text),
                _ => break,
            }
        }
        out
    }

    /// The place right after the element child at `place` and its tail (where lxml's
    /// `addnext` puts an element).
    pub fn after(&self, place: usize) -> usize {
        (place + 1..self.children.len())
            .find(|&i| !matches!(self.children.get(i).and_then(Child::node), Some(Node::Text(_))))
            .unwrap_or(self.children.len())
    }

    /// Move `from`'s element children here, last, each with the text after it (lxml's
    /// `append` of an element takes its tail along).
    pub fn take_elements(&mut self, from: &mut Owned) {
        let mut moving = false;
        for child in std::mem::take(&mut from.children) {
            if child.local().is_some() {
                moving = true;
                self.children.push(child);
            } else if moving && matches!(child.node(), Some(Node::Text(_))) {
                self.children.push(child);
            } else {
                moving = matches!(child.node(), Some(Node::Comment(_) | Node::Pi(_)));
                if moving {
                    self.children.push(child);
                } else {
                    from.children.push(child);
                }
            }
        }
    }

    /// Put `child` last.
    pub fn push(&mut self, child: Owned) {
        self.put(usize::MAX, child);
    }

    /// Put `child` where `order` wants it: before the first sibling ranked after it
    /// (siblings it does not name rank last), else last; last where `order` does not name it
    /// or there is none. Its place.
    pub fn insert_ordered(&mut self, order: Option<Order>, child: Owned) -> usize {
        let at = self.ordered_place(order, child.local());
        self.insert(at, child);
        at
    }

    /// Put `child` where `order` wants it ([`Owned::insert_ordered`]); the child as it is
    /// there, to change it.
    pub fn put_ordered(&mut self, order: Option<Order>, child: Owned) -> &mut Owned {
        let at = self.ordered_place(order, child.local());
        self.put(at, child)
    }

    /// Where `order` wants a child named `name` (local): before the first sibling ranked
    /// after it (siblings it does not name rank last), else last; last where `order` does
    /// not name it or there is none.
    fn ordered_place(&self, order: Option<Order>, name: &str) -> usize {
        let rank = |name: &str| order.and_then(|o| o.iter().position(|step| step.contains(&name)));
        match rank(name) {
            Some(own) => self
                .elements()
                .into_iter()
                .find(|(_, other)| rank(other).is_none_or(|other| other > own))
                .map_or(self.children.len(), |(i, _)| i),
            None => self.children.len(),
        }
    }
}
