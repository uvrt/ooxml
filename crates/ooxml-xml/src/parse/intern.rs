//! Owns: sharing while one part is parsed -- equal short strings become one [`Atom`], equal
//! names one [`Name`], equal heads one [`Head`], and equal small subtrees one element
//! (hash-consing, as rowan's node cache does). This is what keeps a tree near its XML's
//! size (design section 4: at most 2.5 times).
//!
//! Strings, heads and elements are shared through direct-mapped caches sized to the part: a
//! fast hash picks the slot, the slot is checked by comparing, and a miss overwrites it.
//! Sharing is best-effort (what is used often stays cached) and costs one lookup whatever the
//! input. Each cache has a slot for every so many bytes of the part, between a small floor and
//! a fixed ceiling, so a small part's tables stay small (a deck opens hundreds of small parts)
//! while a part of a megabyte or more gets the full tables. Names are resolved exactly, once per namespace
//! scope, in tables with the standard library's keyed hasher (so crafted input cannot make
//! them quadratic), behind a cache of the same kind.
//!
//! Under the `share-all` feature (tests only, enabled from dev-dependencies, never in a
//! published build), exact tables stand behind those caches and strings and text of any
//! length are shared: every equal string, head and small subtree of a part is then one
//! allocation, deterministically, so that code telling nodes apart by identity (which this
//! sharing may otherwise do by chance of where memory lands) fails on every run.
//!
//! Must not: outlive the parse (the tables are dropped with it; what they built is shared by
//! the tree), or decide anything a reader could observe other than which allocations are shared.

use crate::name::{Atom, Name, QName};
use crate::node::{Attribute, Element, Head, NamespaceDecl, Node};
use crate::rope::Children;
use std::collections::HashMap;
use std::sync::Arc;

/// Strings at most this long are shared (any, under `share-all`).
const SHARE_MAX: usize = 64;
/// Whether the `share-all` feature is on: every equal string, head and small subtree shared.
const SHARE_ALL: bool = cfg!(feature = "share-all");
/// Elements with at most this many children are hash-consed.
const CONS_MAX_CHILDREN: usize = 16;
/// The most slots in each cache (powers of two), reached by a part of `FULL_BYTES` or more.
const STRING_SLOTS: usize = 1 << 15;
const NAME_SLOTS: usize = 1 << 10;
const HEAD_SLOTS: usize = 1 << 15;
const ELEMENT_SLOTS: usize = 1 << 17;
const TAG_SLOTS: usize = 1 << 12;
/// The part size from which every cache has its most slots; below it, each cache has
/// proportionally fewer (a power of two, rounded down).
const FULL_BYTES: usize = 1 << 20;
/// The fewest slots in a cache.
const MIN_SLOTS: usize = 1 << 6;

/// Slots for a cache of at most `max` slots in a part of `len` bytes: `max` scaled by
/// `len / FULL_BYTES`, rounded down to a power of two, at least `MIN_SLOTS`.
fn slots_for(len: usize, max: usize) -> usize {
    let per_slot = (FULL_BYTES / max).max(1);
    let want = len / per_slot;
    let pow = if want == 0 { 1 } else { 1usize << want.ilog2() };
    pow.clamp(MIN_SLOTS, max)
}
/// Start tags at most this long are remembered.
const TAG_MAX: usize = 256;

/// A start tag remembered: its bytes and scope, and what they made.
pub(crate) struct Tag {
    scope: usize,
    bytes: Box<[u8]>,
    /// The head the tag made.
    pub(crate) head: Arc<Head>,
    /// Whether it was `/>`.
    pub(crate) empty: bool,
}

/// What a remembered tag gives back.
pub(crate) struct TagFound {
    /// The head.
    pub(crate) head: Arc<Head>,
    /// Whether it was `/>`.
    pub(crate) empty: bool,
}

/// One word folded into a running hash (FxHash's step).
fn mix(h: u64, word: u64) -> u64 {
    (h.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95)
}

/// A final avalanche (MurmurHash3's), so every bit of the key spreads to the low bits.
fn avalanche(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^ (h >> 33)
}

/// An unkeyed fast hash of a short byte string (for picking a cache slot only).
fn bytes_hash(seed: u64, bytes: &[u8]) -> u64 {
    let (words, tail) = bytes.as_chunks::<8>();
    let mut h = mix(seed, bytes.len() as u64);
    for w in words {
        h = mix(h, u64::from_le_bytes(*w));
    }
    let mut last = [0u8; 8];
    for (d, s) in last.iter_mut().zip(tail) {
        *d = *s;
    }
    avalanche(mix(h, u64::from_le_bytes(last)))
}

fn addr<T: ?Sized>(p: &Arc<T>) -> u64 {
    Arc::as_ptr(p).cast::<u8>() as usize as u64
}

/// A cached name: the scope it was resolved in, whether it is an attribute's, and the name.
type NameSlot = Option<(usize, bool, Name)>;

/// The parse's sharing tables.
pub(crate) struct Interner {
    strings: Vec<Option<Atom>>,
    recent_names: Vec<NameSlot>,
    /// Names per namespace scope and kind (element 0, attribute 1), by the name as written.
    names: Vec<[HashMap<Box<str>, Name>; 2]>,
    heads: Vec<Option<Arc<Head>>>,
    elements: Vec<Option<Arc<Element>>>,
    /// Start tags read before, by their bytes: a tag repeated in one scope makes the same
    /// head, so it is not read again (tags that declare namespaces are not remembered).
    tags: Vec<Option<Tag>>,
    /// The exact tables behind the caches (`share-all`; nothing otherwise).
    exact: Exact,
}

/// The exact tables `share-all` keeps behind the direct-mapped caches: what a cache missed
/// is found here when it was built before, so nothing equal is built twice.
#[cfg(feature = "share-all")]
#[derive(Default)]
struct Exact {
    strings: HashMap<Box<str>, Atom>,
    heads: HashMap<u64, Vec<Arc<Head>>>,
    elements: HashMap<u64, Vec<Arc<Element>>>,
}

/// Without `share-all`: no exact tables, sharing is the caches' alone.
#[cfg(not(feature = "share-all"))]
struct Exact;

#[cfg(feature = "share-all")]
impl Exact {
    fn new() -> Self {
        Exact::default()
    }

    fn atom(&mut self, s: &str) -> Atom {
        Arc::clone(self.strings.entry(s.into()).or_insert_with(|| Atom::from(s)))
    }

    fn head(&mut self, key: u64, same: impl Fn(&Head) -> bool, make: impl FnOnce() -> Arc<Head>) -> Arc<Head> {
        let bucket = self.heads.entry(key).or_default();
        if let Some(found) = bucket.iter().find(|h| same(h)) {
            return Arc::clone(found);
        }
        let made = make();
        bucket.push(Arc::clone(&made));
        made
    }

    fn element(&self, key: u64, head: &Arc<Head>, children: &[Node]) -> Option<Arc<Element>> {
        self.elements
            .get(&key)?
            .iter()
            .find(|f| Arc::ptr_eq(f.head(), head) && same_children(f.children(), children))
            .cloned()
    }

    fn remember(&mut self, key: u64, element: &Arc<Element>) {
        self.elements.entry(key).or_default().push(Arc::clone(element));
    }
}

#[cfg(not(feature = "share-all"))]
impl Exact {
    fn new() -> Self {
        Exact
    }

    #[allow(clippy::unused_self)]
    fn atom(&mut self, s: &str) -> Atom {
        Atom::from(s)
    }

    #[allow(clippy::unused_self)]
    fn head(&mut self, _key: u64, _same: impl Fn(&Head) -> bool, make: impl FnOnce() -> Arc<Head>) -> Arc<Head> {
        make()
    }

    #[allow(clippy::unused_self)]
    fn element(&self, _key: u64, _head: &Arc<Head>, _children: &[Node]) -> Option<Arc<Element>> {
        None
    }

    #[allow(clippy::unused_self)]
    fn remember(&mut self, _key: u64, _element: &Arc<Element>) {}
}

/// The slot of `hash` in a cache of `slots` (a power of two, at least one).
fn slot(hash: u64, slots: usize) -> usize {
    (hash as usize) & slots.saturating_sub(1)
}

impl Interner {
    /// The tables for a part of `len` bytes (its text, decoded).
    pub(crate) fn for_len(len: usize) -> Self {
        Interner {
            strings: vec![None; slots_for(len, STRING_SLOTS)],
            recent_names: vec![None; slots_for(len, NAME_SLOTS)],
            names: Vec::new(),
            heads: vec![None; slots_for(len, HEAD_SLOTS)],
            elements: vec![None; slots_for(len, ELEMENT_SLOTS)],
            tags: std::iter::repeat_with(|| None)
                .take(slots_for(len, TAG_SLOTS))
                .collect(),
            exact: Exact::new(),
        }
    }

    /// The bytes the caches take (their slots, not what the slots point at).
    #[cfg(test)]
    pub(crate) fn table_bytes(&self) -> usize {
        use std::mem::size_of_val;
        size_of_val(self.strings.as_slice())
            + size_of_val(self.recent_names.as_slice())
            + size_of_val(self.heads.as_slice())
            + size_of_val(self.elements.as_slice())
            + size_of_val(self.tags.as_slice())
    }

    /// The slots in each cache: strings, recent names, heads, elements, tags.
    #[cfg(test)]
    pub(crate) fn slots(&self) -> [usize; 5] {
        [
            self.strings.len(),
            self.recent_names.len(),
            self.heads.len(),
            self.elements.len(),
            self.tags.len(),
        ]
    }

    /// `s` as an atom, shared with earlier equal ones when short.
    pub(crate) fn atom(&mut self, s: &str) -> Atom {
        if s.len() > SHARE_MAX && !SHARE_ALL {
            return Atom::from(s);
        }
        let at = slot(bytes_hash(0, s.as_bytes()), self.strings.len());
        let Some(cached) = self.strings.get_mut(at) else {
            return self.exact.atom(s);
        };
        match cached {
            Some(a) if **a == *s => Arc::clone(a),
            _ => Arc::clone(cached.insert(self.exact.atom(s))),
        }
    }

    /// A name as written under namespace scope `scope`, made by `resolve` the first time.
    pub(crate) fn name<E>(
        &mut self,
        scope: usize,
        attribute: bool,
        qualified: &str,
        resolve: impl FnOnce(&mut Self) -> Result<Option<Atom>, E>,
    ) -> Result<Name, E> {
        let at = slot(
            bytes_hash(mix(scope as u64, u64::from(attribute)), qualified.as_bytes()),
            self.recent_names.len(),
        );
        if let Some(Some((s, a, n))) = self.recent_names.get(at) {
            if *s == scope && *a == attribute && n.qualified() == qualified {
                return Ok(Arc::clone(n));
            }
        }
        let kind = usize::from(attribute);
        let known = self
            .names
            .get(scope)
            .and_then(|t| t.get(kind))
            .and_then(|t| t.get(qualified))
            .cloned();
        let name = match known {
            Some(n) => n,
            None => {
                let namespace = resolve(self)?;
                let name = Arc::new(QName::from_parts(self.atom(qualified), namespace));
                if self.names.len() <= scope {
                    self.names.resize_with(scope + 1, Default::default);
                }
                if let Some(t) = self.names.get_mut(scope).and_then(|t| t.get_mut(kind)) {
                    t.insert(qualified.into(), Arc::clone(&name));
                }
                name
            }
        };
        if let Some(cached) = self.recent_names.get_mut(at) {
            *cached = Some((scope, attribute, Arc::clone(&name)));
        }
        Ok(name)
    }

    /// The head a start tag of these bytes made before in scope `scope`.
    pub(crate) fn tag(&self, scope: usize, bytes: &[u8]) -> Option<TagFound> {
        if bytes.len() > TAG_MAX {
            return None;
        }
        match self.tags.get(slot(bytes_hash(scope as u64, bytes), self.tags.len()))? {
            Some(t) if t.scope == scope && *t.bytes == *bytes => Some(TagFound {
                head: Arc::clone(&t.head),
                empty: t.empty,
            }),
            _ => None,
        }
    }

    /// Remember what a start tag of these bytes made in scope `scope`.
    pub(crate) fn remember_tag(&mut self, scope: usize, bytes: &[u8], head: &Arc<Head>, empty: bool) {
        if bytes.len() > TAG_MAX {
            return;
        }
        let at = slot(bytes_hash(scope as u64, bytes), self.tags.len());
        if let Some(cached) = self.tags.get_mut(at) {
            *cached = Some(Tag {
                scope,
                bytes: bytes.into(),
                head: Arc::clone(head),
                empty,
            });
        }
    }

    /// The head of `name`, `namespaces` and `attributes`, shared with an equal one built
    /// before (built only when there is none).
    pub(crate) fn head(&mut self, name: Name, namespaces: &[NamespaceDecl], attributes: &[Attribute]) -> Arc<Head> {
        let mut h = mix(0x9e37_79b9_7f4a_7c15, addr(&name));
        for ns in namespaces {
            h = mix(mix(h, ns.prefix.as_ref().map_or(1, addr)), addr(&ns.uri));
        }
        for a in attributes {
            h = mix(mix(h, addr(&a.name)), addr(&a.value));
        }
        let make = || {
            Arc::new(Head {
                name: name.clone(),
                namespaces: namespaces.into(),
                attributes: attributes.into(),
            })
        };
        let key = avalanche(h);
        let same = |f: &Head| f.name == name && *f.namespaces == *namespaces && *f.attributes == *attributes;
        let at = slot(key, self.heads.len());
        let Some(cached) = self.heads.get_mut(at) else {
            return self.exact.head(key, same, make);
        };
        match cached {
            Some(f) if same(f) => Arc::clone(f),
            _ => Arc::clone(cached.insert(self.exact.head(key, same, make))),
        }
    }

    /// An element of `head` and the children `kids[start..]` (taken from `kids`), or an
    /// equal small one built before.
    pub(crate) fn element(&mut self, head: Arc<Head>, kids: &mut Vec<Node>, start: usize) -> Arc<Element> {
        let children = kids.get(start..).unwrap_or_default();
        let Some(key) = cons_key(&head, children) else {
            return Arc::new(Element::from_head(head, Children::from_drain(kids, start)));
        };
        let at = slot(key, self.elements.len());
        let Some(cached) = self.elements.get_mut(at) else {
            return Arc::new(Element::from_head(head, Children::from_drain(kids, start)));
        };
        match cached {
            Some(f) if Arc::ptr_eq(f.head(), &head) && same_children(f.children(), children) => {
                let shared = Arc::clone(f);
                kids.truncate(start);
                shared
            }
            _ => {
                let made = match self.exact.element(key, &head, children) {
                    Some(found) => {
                        kids.truncate(start);
                        found
                    }
                    None => {
                        let made = Arc::new(Element::from_head(head, Children::from_drain(kids, start)));
                        self.exact.remember(key, &made);
                        made
                    }
                };
                Arc::clone(cached.insert(made))
            }
        }
    }
}

/// The hash-consing key of a small element whose children are elements and shared text.
fn cons_key(head: &Arc<Head>, children: &[Node]) -> Option<u64> {
    if children.len() > CONS_MAX_CHILDREN {
        return None;
    }
    let mut h = mix(0x2545_f491_4f6c_dd1d, addr(head));
    for c in children {
        h = match c {
            Node::Element(e) => mix(h, addr(e)),
            Node::Text(t) if t.len() <= SHARE_MAX || SHARE_ALL => mix(mix(h, 3), addr(t)),
            _ => return None,
        };
    }
    Some(avalanche(h))
}

fn same_children(have: &Children, want: &[Node]) -> bool {
    have.as_slice().is_some_and(|have| {
        have.len() == want.len()
            && have.iter().zip(want).all(|(a, b)| match (a, b) {
                (Node::Element(x), Node::Element(y)) => Arc::ptr_eq(x, y),
                (Node::Text(x), Node::Text(y)) => Arc::ptr_eq(x, y),
                _ => false,
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{parse, Core, Parser};
    use crate::Node;
    use ooxml_base::XmlLimits;

    /// The tables a parse of `text` starts with.
    fn tables_for(text: &str) -> Interner {
        let limits = XmlLimits::default();
        Parser::new(Core::new(text, &limits)).interner
    }

    /// A made-up part of about `len` bytes: rows of repeated cells.
    fn part(len: usize) -> String {
        let mut s = String::from("<sheet xmlns='urn:made-up'>");
        let mut i = 0usize;
        while s.len() < len {
            s.push_str(&format!(
                "<row r='{i}'><c t='s'><v>{}</v></c><c><v>7</v></c></row>",
                i % 50
            ));
            i += 1;
        }
        s.push_str("</sheet>");
        s
    }

    #[test]
    fn a_tiny_part_gets_small_tables() {
        for len in [0, 10, 300, 4_000, 40_000, 400_000] {
            let text = part(len);
            let bytes = tables_for(&text).table_bytes();
            assert!(
                bytes <= 4 * text.len() + 64 * 1024,
                "{bytes} table bytes for a part of {} bytes",
                text.len()
            );
        }
        assert_eq!(tables_for("<a/>").slots(), [MIN_SLOTS; 5]);
    }

    #[test]
    fn a_large_part_gets_the_full_tables() {
        let full = [STRING_SLOTS, NAME_SLOTS, HEAD_SLOTS, ELEMENT_SLOTS, TAG_SLOTS];
        assert_eq!(tables_for(&part(FULL_BYTES)).slots(), full);
        assert_eq!(tables_for(&part(3 * FULL_BYTES)).slots(), full);
        let half = tables_for(&part(FULL_BYTES / 2)).slots();
        assert!(half.iter().zip(full).all(|(h, f)| *h == f / 2), "{half:?}");
    }

    #[test]
    fn slots_scale_by_powers_of_two() {
        let mut last = 0;
        for shift in 0..24 {
            let n = slots_for(1 << shift, ELEMENT_SLOTS);
            assert!(n.is_power_of_two() && (MIN_SLOTS..=ELEMENT_SLOTS).contains(&n));
            assert!(n >= last);
            last = n;
        }
        assert_eq!(slots_for(usize::MAX, TAG_SLOTS), TAG_SLOTS);
    }

    #[test]
    fn small_tables_still_share_and_read_the_same() {
        // A part with more rows than its smallest tables have slots: misses overwrite, the tree
        // is the one the full tables make, and repeated small subtrees are still shared.
        let text = part(20_000);
        let tree = parse(text.as_bytes(), &XmlLimits::default()).unwrap();
        let limits = XmlLimits::default();
        let mut full = Parser::new(Core::new(&text, &limits));
        full.interner = Interner::for_len(FULL_BYTES);
        assert_eq!(full.document().unwrap(), tree);
        let rows: Vec<_> = tree
            .root()
            .children()
            .iter()
            .filter_map(|n| match n {
                Node::Element(e) => Some(Arc::clone(e)),
                _ => None,
            })
            .collect();
        assert!(rows.len() > tables_for(&text).slots()[4]);
        let cells = |r: &Arc<Element>, k: usize| match r.children().iter().nth(k) {
            Some(Node::Element(e)) => Arc::clone(e),
            other => panic!("not a cell: {other:?}"),
        };
        // The second cell of every row is `<c><v>7</v></c>`: shared, bar the odd eviction.
        let shared = rows
            .windows(2)
            .filter(|w| Arc::ptr_eq(&cells(&w[0], 1), &cells(&w[1], 1)))
            .count();
        assert!(shared * 10 >= rows.len() * 9, "{shared} of {} rows share", rows.len());
        assert_eq!(tree.root().children().iter().count(), rows.len());
    }

    /// Under `share-all`, every equal small subtree is one node, whatever the tables' size
    /// and however long its text.
    #[cfg(feature = "share-all")]
    #[test]
    fn share_all_shares_every_equal_subtree() {
        let long = "x".repeat(200);
        let mut text = String::from("<sheet xmlns='urn:made-up'>");
        for i in 0..5_000 {
            text.push_str(&format!(
                "<row r='{i}'><c><v>7</v></c><c t='{long}'><v>{long}</v></c></row>"
            ));
        }
        text.push_str("</sheet>");
        let tree = parse(text.as_bytes(), &XmlLimits::default()).unwrap();
        let cells: Vec<(Arc<Element>, Arc<Element>)> = tree
            .root()
            .child_elements()
            .map(|row| {
                let mut c = row.child_elements().cloned();
                (c.next().unwrap(), c.next().unwrap())
            })
            .collect();
        let (first, second) = &cells[0];
        assert!(cells
            .iter()
            .all(|(a, b)| Arc::ptr_eq(a, first) && Arc::ptr_eq(b, second)));
    }
}
