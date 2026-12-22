//! Owns: giving one story part's blocks durable ids, as docx-agent's default stamping
//! policy does (`Document._stamp_document`): every paragraph and row without a valid and
//! unique `w14:paraId` gets a paraId and a textId, every drawing without a valid anchorId
//! and editId gets them, each kind drawn from its own seed in one draw (the part's name for
//! paragraphs, `part\0row`, `part\0drawing`) in document order; `w14` (and `wp14`) then
//! declared at the root ([`Unstamped::stamp`]).
//!
//! Must not: draw a value itself (the caller's draw does: a pool at open, an edit's sink
//! after a command), or stamp a block with a valid and unique id.

use super::declared::ensured_head;
use super::namespaces::cleaned;
use crate::ids::{valid_long_hex, Lacking, PartIds, Places, W14, WP, WP14};
use ooxml_xml::{Attribute, Children, Element, Head, Name, Node, QName, LEAF_MAX};
use std::collections::HashMap;
use std::sync::Arc;

/// The names of a pair of ids: their namespace, its usual prefix, and the two locals.
type Names = (&'static str, &'static str, [&'static str; 2]);

const BLOCK_IDS: Names = (W14, "w14", ["paraId", "textId"]);
const DRAWING_IDS: Names = (WP14, "wp14", ["anchorId", "editId"]);

/// The blocks of one story part that need ids ([`unstamped`]): what [`Unstamped::stamp`]
/// gives them.
#[derive(Debug)]
pub struct Unstamped<'p> {
    part: &'p str,
    root: &'p Arc<Element>,
    blocks: Lacking,
    drawings: Places,
}

/// The blocks of the part `part` (its root `root`, its index `ids`) without a durable id;
/// `None` when it has none. Drawings are looked for only where `drawings` says the part may
/// have one without its ids (a caller's memo).
#[must_use]
pub fn unstamped<'p>(part: &'p str, root: &'p Arc<Element>, ids: &PartIds, drawings: bool) -> Option<Unstamped<'p>> {
    // the index counts what lacks an id: a stamped part is not walked
    lacking(part, root, ids.lacking(), drawings)
}

/// [`unstamped`] of a part opened, which has no index yet.
pub(super) fn unstamped_at_open<'p>(part: &'p str, root: &'p Arc<Element>) -> Option<Unstamped<'p>> {
    lacking(part, root, Lacking::of(root), true)
}

fn lacking<'p>(part: &'p str, root: &'p Arc<Element>, blocks: Lacking, drawings: bool) -> Option<Unstamped<'p>> {
    let mut found = Places::default();
    if drawings {
        drawings_lacking(root, &mut Vec::new(), &mut found);
    }
    let none = blocks.paragraphs.is_empty() && blocks.rows.is_empty() && found.is_empty();
    (!none).then_some(Unstamped {
        part,
        root,
        blocks,
        drawings: found,
    })
}

/// The live drawings below `element` (at `path`) without both their ids, into `out`.
fn drawings_lacking(element: &Element, path: &mut Vec<u32>, out: &mut Places) {
    let lacks = |e: &Element| {
        (e.name().is(Some(WP), "inline") || e.name().is(Some(WP), "anchor"))
            && !(e.attribute(Some(WP14), "anchorId").is_some_and(valid_long_hex)
                && e.attribute(Some(WP14), "editId").is_some_and(valid_long_hex))
    };
    for (k, node) in element.children().iter().enumerate() {
        let Node::Element(child) = node else { continue };
        if crate::mc::unchosen(element, k) {
            continue;
        }
        path.push(u32::try_from(k).unwrap_or(u32::MAX));
        if lacks(child) {
            out.push(path, &[]);
        }
        drawings_lacking(child, path, out);
        path.pop();
    }
}

/// What stamping made of a part.
#[derive(Debug, Clone)]
pub struct Stamp<V> {
    /// The part's root, every block stamped.
    pub root: Arc<Element>,
    /// Every value drawn, in the order given: what the part's stamps are known by.
    pub given: Vec<V>,
}

/// An id as a draw gives it: a value, or the text an edit's draw stands in with.
pub trait DrawnId {
    /// It as an attribute holds it (a value as eight upper-case hex digits, as Word writes
    /// one).
    fn written(&self) -> Arc<str>;
}

impl DrawnId for u32 {
    fn written(&self) -> Arc<str> {
        let digits: [u8; 8] = std::array::from_fn(|k| {
            let digit = u8::try_from((self >> (28 - 4 * k)) & 0xF).unwrap_or(0);
            if digit < 10 {
                b'0' + digit
            } else {
                b'A' + digit - 10
            }
        });
        Arc::from(std::str::from_utf8(&digits).unwrap_or_default())
    }
}

impl DrawnId for String {
    fn written(&self) -> Arc<str> {
        Arc::from(self.as_str())
    }
}

/// What draws ids: a seed and a count give that many new values, or the caller's error.
pub type Draw<'a, V, E> = dyn FnMut(&str, usize) -> Result<Vec<V>, E> + 'a;

/// The ids of blocks another version holds, by place: each one's paraId and textId.
pub type Inherited = HashMap<Box<[u32]>, [String; 2]>;

/// One element to stamp: its place, and where its first drawn id is among those given
/// (`None`: it inherits its ids).
struct Slot<'s> {
    path: &'s [u32],
    given: Option<u32>,
}

impl Unstamped<'_> {
    /// The part stamped, its ids drawn by `draw` (a seed and a count: that many new
    /// values): one draw per seed.
    ///
    /// # Errors
    /// What `draw` returns.
    pub fn stamp<V: DrawnId, E>(&self, draw: &mut Draw<'_, V, E>) -> Result<Stamp<V>, E> {
        self.stamp_inheriting(&HashMap::new(), draw)
    }

    /// The places of the paragraphs and rows to stamp, in document order.
    pub fn blocks(&self) -> impl Iterator<Item = &[u32]> + '_ {
        self.blocks.paragraphs.iter().chain(self.blocks.rows.iter())
    }

    /// [`Unstamped::stamp`], a paragraph or row whose place `inherited` holds given those
    /// ids (its paraId and textId) instead of drawn ones.
    ///
    /// # Errors
    /// What `draw` returns.
    pub fn stamp_inheriting<V: DrawnId, E>(
        &self,
        inherited: &Inherited,
        draw: &mut Draw<'_, V, E>,
    ) -> Result<Stamp<V>, E> {
        let part = self.part;
        let (paragraphs, rows) = (&self.blocks.paragraphs, &self.blocks.rows);
        let mut slots = Vec::with_capacity(paragraphs.len() + rows.len() + self.drawings.len());
        let mut given = Vec::new();
        let none = HashMap::new();
        // all of a seed's at once (one draw per seed: an edit's draw copies the version's id
        // maps)
        for (seed, places, inherited) in [
            ("", paragraphs, inherited),
            ("\0row", rows, inherited),
            ("\0drawing", &self.drawings, &none),
        ] {
            let mut next = given.len();
            let first = next;
            for path in places.iter() {
                let inherits = !inherited.is_empty() && inherited.contains_key(path);
                slots.push(Slot {
                    path,
                    given: if inherits { None } else { u32::try_from(next).ok() },
                });
                next += if inherits { 0 } else { 2 };
            }
            if next > first {
                let mut drawn = draw(&format!("{part}{seed}"), next - first)?;
                if given.is_empty() {
                    given = drawn;
                } else {
                    given.append(&mut drawn);
                }
            }
        }
        slots.sort_unstable_by(|a, b| a.path.cmp(b.path));
        let mut stamping = Stamping {
            given: &given,
            inherited,
            names: Vec::new(),
        };
        let mut root = stamping.element(self.root, 0, &slots, Prefixes::default());
        if !paragraphs.is_empty() {
            root = ensured(&root, false);
        }
        root = ensured(&root, !self.drawings.is_empty());
        Ok(Stamp { root, given })
    }
}

/// The prefixes in scope at an element for the namespaces of the ids: the nearest
/// declaration of each on the way down ([`prefix_at`]).
#[derive(Debug, Clone, Copy, Default)]
struct Prefixes<'t> {
    blocks: Option<&'t str>,
    drawings: Option<&'t str>,
}

impl<'t> Prefixes<'t> {
    fn below(self, element: &'t Element) -> Prefixes<'t> {
        if element.namespaces().is_empty() {
            return self;
        }
        Prefixes {
            blocks: declared_prefix(element, W14).or(self.blocks),
            drawings: declared_prefix(element, WP14).or(self.drawings),
        }
    }
}

/// How many children of one element are spliced in place; past it the children are built
/// again in one pass.
const SPLICES: usize = 32;

/// One stamping of a part: the ids given and the names they are written with.
struct Stamping<'s, V> {
    given: &'s [V],
    inherited: &'s Inherited,
    /// The names made so far, by namespace and prefix.
    names: Vec<(&'static str, &'s str, [Name; 2])>,
}

impl<'s, V: DrawnId> Stamping<'s, V> {
    /// `element` with the ids of `slots` set on the elements they name: each a path below
    /// `element` from `depth` on, sorted (an element's own before its descendants'); every
    /// unchanged subtree shared. One walk down the paths, each consumed once.
    fn element(
        &mut self,
        element: &'s Arc<Element>,
        depth: usize,
        slots: &[Slot<'_>],
        prefixes: Prefixes<'s>,
    ) -> Arc<Element> {
        let prefixes = prefixes.below(element);
        let (own, below) = match slots.split_first() {
            Some((own, below)) if own.path.len() == depth => (Some(own), below),
            _ => (None, slots),
        };
        let children = self.children(element.children(), depth, below, prefixes);
        match own {
            Some(slot) => {
                let head = self.head(element, slot, prefixes);
                Arc::new(Element::from_head(Arc::new(head), children))
            }
            None => Arc::new(element.with_children(children)),
        }
    }

    /// `children` with those `slots` reach stamped ([`Stamping::element`]).
    fn children(
        &mut self,
        children: &'s Children,
        depth: usize,
        slots: &[Slot<'_>],
        prefixes: Prefixes<'s>,
    ) -> Children {
        let groups = || slots.chunk_by(|a, b| a.path.get(depth) == b.path.get(depth));
        let stamped = groups().filter_map(|group| {
            let k = *group.first()?.path.get(depth)? as usize;
            let child = children.get(k)?.as_element()?;
            Some((k, Node::Element(self.element(child, depth + 1, group, prefixes))))
        });
        // a few of a wide element's: spliced, the rest of the rope shared (a narrow one's
        // children are one leaf, which any splice copies whole)
        if children.len() > LEAF_MAX && groups().count() <= SPLICES {
            return stamped.fold(children.clone(), |children, (k, node)| {
                children.splice(k..k + 1, vec![node]).unwrap_or(children)
            });
        }
        if slots.is_empty() {
            return children.clone();
        }
        let mut nodes = children.to_vec();
        for (k, node) in stamped {
            if let Some(slot) = nodes.get_mut(k) {
                *slot = node;
            }
        }
        Children::from_vec(nodes)
    }

    /// `element`'s head with the ids of `slot`: each in its place, or after the attributes.
    fn head(&mut self, element: &'s Element, slot: &Slot<'_>, prefixes: Prefixes<'s>) -> Head {
        let head = element.head();
        let names = if head.name.namespace() == Some(WP) {
            self.names(DRAWING_IDS, prefixes.drawings)
        } else {
            self.names(BLOCK_IDS, prefixes.blocks)
        };
        let ids: [Arc<str>; 2] = match slot.given {
            Some(at) => std::array::from_fn(|k| {
                self.given
                    .get(at as usize + k)
                    .map_or_else(|| Arc::from(""), DrawnId::written)
            }),
            None => match self.inherited.get(slot.path) {
                Some(pair) => pair.each_ref().map(|id| Arc::from(id.as_str())),
                None => [Arc::from(""), Arc::from("")],
            },
        };
        let mut attributes = Vec::with_capacity(head.attributes.len() + 2);
        attributes.extend(head.attributes.iter().cloned());
        for (name, value) in names.into_iter().zip(ids) {
            match attributes
                .iter_mut()
                .find(|a: &&mut Attribute| a.name.is(name.namespace(), name.local()))
            {
                Some(a) => a.value = value,
                None => attributes.push(Attribute { name, value }),
            }
        }
        Head {
            name: head.name.clone(),
            namespaces: head.namespaces.clone(),
            attributes: attributes.into(),
        }
    }

    /// The names of a pair of ids, written with `prefix` (`None`: the usual one).
    fn names(&mut self, (namespace, usual, locals): Names, prefix: Option<&'s str>) -> [Name; 2] {
        let prefix = prefix.unwrap_or(usual);
        let made = self.names.iter().find(|(n, p, _)| *n == namespace && *p == prefix);
        if let Some((_, _, names)) = made {
            return names.clone();
        }
        let names = locals.map(|local| Arc::new(QName::new(Some(prefix), local, Some(namespace))));
        self.names.push((namespace, prefix, names.clone()));
        names
    }
}

/// `root` with `w14` (and `wp14`) declared as docx-agent's `ensure_w14` leaves it.
fn ensured(root: &Arc<Element>, drawings: bool) -> Arc<Element> {
    match ensured_head(root, drawings, &[]) {
        None => Arc::clone(root),
        Some((head, declared)) => {
            let new = Arc::new(Element::from_head(Arc::new(head), root.children().clone()));
            if declared {
                cleaned(&new)
            } else {
                new
            }
        }
    }
}

/// The first prefix `element` itself declares for `namespace`.
fn declared_prefix<'t>(element: &'t Element, namespace: &str) -> Option<&'t str> {
    element
        .namespaces()
        .iter()
        .find(|d| &*d.uri == namespace && d.prefix.is_some())?
        .prefix
        .as_deref()
}

/// The prefix `namespace`'s attributes are written with at the element at `path` below
/// `root`: the nearest declaration on the way down, else the namespace's usual prefix.
#[must_use]
pub fn prefix_at(root: &Element, path: &[u32], namespace: &str, usual: &str) -> String {
    let mut found = declared_prefix(root, namespace);
    let mut at = root;
    for k in path {
        let Some(child) = at.children().get(*k as usize).and_then(Node::as_element) else {
            break;
        };
        at = child;
        found = declared_prefix(at, namespace).or(found);
    }
    found.unwrap_or(usual).to_owned()
}

/// `head` with the attribute `name` set to `value`: in its place when the element has it,
/// else after the others.
#[must_use]
pub fn with_attribute(head: &Head, name: &Name, value: &str) -> Head {
    let mut attributes = head.attributes.to_vec();
    let local = name.local();
    match attributes.iter_mut().find(|a| a.name.is(name.namespace(), local)) {
        Some(a) => a.value = Arc::from(value),
        None => attributes.push(Attribute {
            name: Arc::clone(name),
            value: Arc::from(value),
        }),
    }
    Head {
        name: head.name.clone(),
        namespaces: head.namespaces.clone(),
        attributes: attributes.into(),
    }
}
