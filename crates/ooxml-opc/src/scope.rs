//! Owns: [`TreeScope`], a cache of the trees a version of a package parses, owned by that
//! version and its clones instead of the package's parts ([`crate::Package::scoped`]): a
//! reader that reads a large package a piece at a time (the deck stream, a slide at a time)
//! keeps what each piece parsed only as long as it holds the piece's version, while the parts
//! every piece reads (a deck's templates) are parsed once and kept as a package keeps them.
//!
//! Must not: change what a part reads as (a scoped tree is the tree [`crate::Package::tree`]
//! parses), or keep a tree past the last version holding the scope.

use crate::package::RawPart;
use crate::OpcError;
use ooxml_xml::Tree;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// What a scope keeps of one raw part: the part's cache cell, held so that its address
/// names no other part while the scope lives, and the tree parsed from it.
type Held = (Arc<dyn Send + Sync>, Result<Tree, OpcError>);

/// The trees a scoped version parses of the raw parts it does not share: kept here, dropped
/// with the scope.
pub struct TreeScope {
    shared: Box<dyn Fn(&str) -> bool + Send + Sync>,
    trees: Mutex<HashMap<usize, Held>>,
}

impl std::fmt::Debug for TreeScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TreeScope")
            .field("held", &self.held())
            .finish_non_exhaustive()
    }
}

impl TreeScope {
    /// A scope that keeps the trees of every raw part `shared` does not name; a part it
    /// names is parsed once and kept by the part, as an unscoped package keeps it.
    #[must_use]
    pub fn new(shared: impl Fn(&str) -> bool + Send + Sync + 'static) -> Arc<TreeScope> {
        Arc::new(TreeScope {
            shared: Box::new(shared),
            trees: Mutex::new(HashMap::new()),
        })
    }

    /// The trees it holds.
    #[must_use]
    pub fn held(&self) -> usize {
        self.trees.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// Whether the scope keeps the tree of the part `name`.
    pub(crate) fn takes(&self, name: &str) -> bool {
        !(self.shared)(name)
    }

    /// The tree of `raw`, parsed by `parse` once in this scope.
    pub(crate) fn tree(&self, raw: &RawPart, parse: impl FnOnce() -> Result<Tree, OpcError>) -> Result<Tree, OpcError> {
        let key = raw.cell_address();
        if let Some((_, found)) = self.trees.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return found.clone();
        }
        // parsed outside the lock: another thread may parse it too, and the first kept wins
        let parsed = parse();
        let mut trees = self.trees.lock().unwrap_or_else(PoisonError::into_inner);
        trees.entry(key).or_insert_with(|| (raw.cell(), parsed)).1.clone()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Limits, Package};
    use ooxml_zip::{Method, NewEntry, Writer};

    fn package() -> Package {
        let mut w = Writer::new();
        for (name, data) in [("kept.xml", "<a><b/></a>"), ("passing.xml", "<c><d/></c>")] {
            let entry = NewEntry {
                name: name.into(),
                method: Method::Deflated,
                dos_time: 0,
                dos_date: 33,
                external_attr: 0,
                create_system: 0,
            };
            w.add(&entry, data.as_bytes()).unwrap();
        }
        Package::open(Arc::from(w.finish(b"").unwrap()), &Limits::default()).unwrap()
    }

    #[test]
    fn a_scoped_tree_goes_with_the_scope_and_the_package_keeps_none() {
        let base = package();
        let scope = TreeScope::new(|name| name == "kept.xml");
        let weak = Arc::downgrade(&scope);
        let scoped = base.scoped(scope);
        let root = Arc::downgrade(scoped.tree("passing.xml").unwrap().unwrap().root());
        scoped.tree("kept.xml").unwrap().unwrap();
        assert_eq!(
            scoped.tree("passing.xml").unwrap(),
            package().tree("passing.xml").unwrap()
        );
        assert_eq!(weak.upgrade().map(|s| s.held()), Some(1), "only the part it takes");
        assert!(!base.holds_tree("passing.xml"), "the part's cell stays empty");
        assert!(base.holds_tree("kept.xml"), "a shared part is kept by the part");
        assert!(root.upgrade().is_some());
        let derived = scoped.with_bytes("new.xml", Arc::from(&b"<e/>"[..]));
        drop(scoped);
        assert!(root.upgrade().is_some(), "a version made from it holds the scope");
        drop(derived);
        assert!(
            weak.upgrade().is_none() && root.upgrade().is_none(),
            "the tree went with the scope"
        );
    }
}
