//! Owns: [`Orders`], child sequences as ranks with the prefixes their names are written with,
//! built from tables a caller hands in (`ooxml_schema::orders`, generated): what a format's
//! validation checks an element's children against, and its edits insert children by. One
//! home for Word's and a deck's (each a set of the tables' parents).
//!
//! Must not: hold an order or a namespace of its own, or know what a sequence means.

use crate::Element;
use std::collections::HashMap;

/// A parent's steps, in order; the names of one step share it.
pub type Steps = &'static [&'static [&'static str]];

/// Child sequences by parent, as ranks.
#[derive(Debug)]
pub struct Orders {
    /// Namespace to prefix: the first prefix listed for it.
    prefixes: HashMap<String, String>,
    /// Parent (`w:body`) to its children's ranks.
    ranks: HashMap<String, HashMap<String, usize>>,
}

impl Orders {
    /// The orders of `parents` among `orders`, their names prefixed as `namespaces` lists
    /// them (the first prefix listed for a namespace names it).
    #[must_use]
    pub fn new(namespaces: &[(&str, &str)], orders: &[(&str, Steps)], parents: &[&str]) -> Orders {
        let mut prefixes = HashMap::new();
        for (prefix, uri) in namespaces {
            prefixes
                .entry((*uri).to_owned())
                .or_insert_with(|| (*prefix).to_owned());
        }
        let mut ranks = HashMap::new();
        for (parent, steps) in orders.iter().filter(|(p, _)| parents.contains(p)) {
            let mut by_name = HashMap::new();
            for (rank, step) in steps.iter().enumerate() {
                for name in *step {
                    by_name.insert((*name).to_owned(), rank);
                }
            }
            ranks.insert((*parent).to_owned(), by_name);
        }
        Orders { prefixes, ranks }
    }

    /// An element's name as the tables name it: the listed prefix of its namespace, else its
    /// local name (ooxml-edit 0.1's Python `prefixed_name`, frozen reference).
    #[must_use]
    pub fn prefixed(&self, element: &Element) -> String {
        let name = element.name();
        self.prefixed_name(name.namespace(), name.local())
    }

    /// [`Orders::prefixed`] of a name given by its namespace and local name.
    #[must_use]
    pub fn prefixed_name(&self, namespace: Option<&str>, local: &str) -> String {
        match namespace.and_then(|ns| self.prefixes.get(ns)) {
            Some(prefix) => format!("{prefix}:{local}"),
            None => local.to_owned(),
        }
    }

    /// An element's rank in `ranks`: by its name as written when its prefix is the listed
    /// one (no string made), else by the listed name.
    #[must_use]
    pub fn rank(&self, ranks: &HashMap<String, usize>, element: &Element) -> Option<usize> {
        let name = element.name();
        let listed = name
            .namespace()
            .and_then(|ns| self.prefixes.get(ns))
            .map(String::as_str);
        if listed.is_some() && listed == name.prefix() {
            return ranks.get(name.qualified()).copied();
        }
        ranks.get(self.prefixed(element).as_str()).copied()
    }

    /// The ranks of `parent`'s children, when the tables have a sequence for it.
    #[must_use]
    pub fn ranks(&self, parent: &str) -> Option<&HashMap<String, usize>> {
        self.ranks.get(parent)
    }

    /// The first child of `element` out of its sequence, by its prefixed name (a name the
    /// sequence does not list ranks after every listed one), where the tables have a
    /// sequence for `element`; `None` where its children are in order.
    #[must_use]
    pub fn out_of_order(&self, element: &Element) -> Option<String> {
        let ranks = self.ranks(&self.prefixed(element)).filter(|r| !r.is_empty())?;
        let mut last = 0;
        for child in element.child_elements() {
            let rank = self.rank(ranks, child).unwrap_or(usize::MAX);
            if rank < last {
                return Some(self.prefixed(child));
            }
            last = last.max(rank);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{parse, Limits};

    const NAMESPACES: &[(&str, &str)] = &[("p", "urn:p"), ("q", "urn:p")];
    const ORDERS: &[(&str, Steps)] = &[("p:a", &[&["p:b"], &["p:c", "p:d"]]), ("p:x", &[&["p:y"]])];

    /// Only the parents asked for are ranked; a child out of its sequence, or one the
    /// sequence does not name followed by a named one, is the first out of order.
    #[test]
    fn a_child_out_of_its_sequence_is_found_by_its_listed_name() {
        let orders = Orders::new(NAMESPACES, ORDERS, &["p:a"]);
        assert!(orders.ranks("p:x").is_none());
        let tree = |xml: &str| parse(xml.as_bytes(), &Limits::default()).unwrap();
        let sound = tree(r#"<q:a xmlns:q="urn:p"><q:b/><q:d/><q:c/><q:z/></q:a>"#);
        assert_eq!(orders.out_of_order(sound.root()), None);
        let crossed = tree(r#"<q:a xmlns:q="urn:p"><q:c/><q:b/></q:a>"#);
        assert_eq!(orders.out_of_order(crossed.root()).as_deref(), Some("p:b"));
        let unknown = tree(r#"<q:a xmlns:q="urn:p" xmlns:o="urn:o"><o:z/><q:b/></q:a>"#);
        assert_eq!(orders.out_of_order(unknown.root()).as_deref(), Some("p:b"));
        assert_eq!(orders.prefixed(unknown.root().child_elements().next().unwrap()), "z");
    }
}
