//! Owns: shared strings ([`Atom`]) and qualified names ([`QName`]): a name as written
//! (`w:p`) with the namespace its prefix resolved to where it was parsed.
//!
//! A name carries its key ([`name_key`]): a hash of its namespace and local name computed
//! once when the name is made, so a reader can reject a name that is not the one it wants
//! with one integer compare. A key match never decides a name by itself: readers confirm it
//! by comparing the strings.
//!
//! Must not: know any OOXML name or namespace.

use std::fmt;
use std::sync::Arc;

/// An immutable shared string. The parser shares equal short values (most attribute values
/// are short and repeated, like `w:val="24"`), so equal atoms are often the same allocation.
pub type Atom = Arc<str>;

/// A qualified name as written, plus the namespace URI its prefix resolved to.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct QName {
    qualified: Atom,
    /// The colon's byte index in `qualified`, or 0 when there is no prefix (a prefix is
    /// never empty, so 0 is free).
    colon: u32,
    namespace: Option<Atom>,
    /// [`name_key`] of the namespace and local name.
    key: u32,
}

/// The key of the name `{namespace}local`: FNV-1a over a namespace marker and the namespace's bytes, a separator no
/// UTF-8 text holds, and the local name's. Equal names have equal keys; different names
/// usually differ (a reader still compares the strings on a match). `const`, so a reader's
/// table of the names it knows is built at compile time with the same function.
#[must_use]
pub const fn name_key(namespace: Option<&str>, local: &str) -> u32 {
    const BASIS: u32 = 0x811c_9dc5;
    const PRIME: u32 = 0x0100_0193;
    const fn fold(mut h: u32, mut bytes: &[u8]) -> u32 {
        while let [first, rest @ ..] = bytes {
            h = (h ^ *first as u32).wrapping_mul(PRIME);
            bytes = rest;
        }
        h
    }
    let h = match namespace {
        // 0xFE (never in UTF-8 either) marks a namespace, so no namespace and "" differ
        Some(ns) => fold((BASIS ^ 0xFE).wrapping_mul(PRIME), ns.as_bytes()),
        None => BASIS,
    };
    // 0xFF never occurs in UTF-8, so `{a}bc` and `{ab}c` fold different byte strings
    fold((h ^ 0xFF).wrapping_mul(PRIME), local.as_bytes())
}

/// A shared [`QName`]; elements and attributes hold names this way.
pub type Name = Arc<QName>;

impl QName {
    /// A name from its parts: `prefix:local` (or `local`) in `namespace`.
    pub fn new(prefix: Option<&str>, local: &str, namespace: Option<&str>) -> QName {
        let (qualified, colon) = match prefix {
            Some(p) if !p.is_empty() => (format!("{p}:{local}"), u32::try_from(p.len()).unwrap_or(0)),
            _ => (local.to_owned(), 0),
        };
        QName {
            key: name_key(namespace, local),
            qualified: qualified.into(),
            colon,
            namespace: namespace.map(Atom::from),
        }
    }

    /// A name from its qualified form as written and its resolved namespace (the parser's
    /// constructor; `qualified` was checked to hold at most one colon, not at either end).
    pub(crate) fn from_parts(qualified: Atom, namespace: Option<Atom>) -> QName {
        let colon = qualified.find(':').and_then(|i| u32::try_from(i).ok()).unwrap_or(0);
        let local = match colon {
            0 => &*qualified,
            c => qualified.get(c as usize + 1..).unwrap_or_default(),
        };
        QName {
            key: name_key(namespace.as_deref(), local),
            qualified,
            colon,
            namespace,
        }
    }

    /// The name as written: `w:p`.
    pub fn qualified(&self) -> &str {
        &self.qualified
    }

    /// The prefix, if any: `w`.
    pub fn prefix(&self) -> Option<&str> {
        match self.colon {
            0 => None,
            c => self.qualified.get(..c as usize),
        }
    }

    /// The local part: `p`.
    pub fn local(&self) -> &str {
        match self.colon {
            0 => &self.qualified,
            c => self.qualified.get(c as usize + 1..).unwrap_or_default(),
        }
    }

    /// The namespace URI, if the name is in one.
    pub fn namespace(&self) -> Option<&str> {
        self.namespace.as_deref()
    }

    /// Its key ([`name_key`] of its namespace and local name): a name with another key is
    /// another name; one with the same key is the same name only if its strings match.
    pub fn key(&self) -> u32 {
        self.key
    }

    /// Whether this is `{namespace}local`.
    pub fn is(&self, namespace: Option<&str>, local: &str) -> bool {
        self.local() == local && self.namespace() == namespace
    }
}

impl fmt::Debug for QName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.namespace {
            Some(ns) => write!(f, "{{{ns}}}{}", self.qualified),
            None => write!(f, "{}", self.qualified),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts() {
        let n = QName::new(Some("w"), "p", Some("urn:w"));
        assert_eq!(
            (n.qualified(), n.prefix(), n.local(), n.namespace()),
            ("w:p", Some("w"), "p", Some("urn:w"))
        );
        assert!(n.is(Some("urn:w"), "p"));
        let m = QName::new(None, "a", None);
        assert_eq!((m.qualified(), m.prefix(), m.local()), ("a", None, "a"));
        assert_eq!(QName::from_parts("x:y".into(), None).prefix(), Some("x"));
    }

    #[test]
    fn a_key_is_of_the_namespace_and_local_name_whatever_the_prefix() {
        let parsed = QName::from_parts("w:p".into(), Some("urn:w".into()));
        assert_eq!(parsed.key(), name_key(Some("urn:w"), "p"));
        assert_eq!(QName::new(Some("x"), "p", Some("urn:w")).key(), parsed.key());
        assert_eq!(QName::new(None, "p", Some("urn:w")).key(), parsed.key());
        assert_ne!(QName::new(None, "p", None).key(), parsed.key());
        assert_ne!(name_key(Some("urn:w"), "pp"), parsed.key());
        // the separator keeps the namespace's bytes apart from the local name's
        assert_ne!(name_key(Some("ab"), "c"), name_key(Some("a"), "bc"));
        assert_ne!(name_key(None, "c"), name_key(Some(""), "c"));
        assert_eq!(std::mem::size_of::<QName>(), 40, "the key fits in the name's padding");
    }
}
