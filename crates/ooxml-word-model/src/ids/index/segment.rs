//! Owns: one segment of a part's block index -- the live paragraphs, rows and tables found
//! in one child of the part's block container (the body's child, or a story root's), with
//! their places below that child, kinds, owning tables and paraIds as written -- and the
//! walk that finds them, as docx-agent's `PartIndex` walks: of an `mc:AlternateContent`,
//! the branch the readers read alone ([`crate::mc::chosen`]: a Choice they understand,
//! else the Fallback), so a text box's blocks are keyed from the branch the layout draws.
//!
//! Held small, as a document has a segment per block: a segment of one paragraph is one
//! allocation, and a paraId is held as its value, read from the element where it is asked as
//! written.
//!
//! Must not: know where its segment is (its place and order key belong to the index), or
//! name a block (names need the whole part: ordinals and repeats).

use crate::ids::{hex_value, MC, PARA_ID_LIMIT, W, W14};
use ooxml_xml::{Element, Node};
use std::ops::Deref;
use std::sync::Arc;

/// What a found block is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    P,
    Tr,
    Tbl,
}

/// A live block of a segment.
#[derive(Debug, Clone)]
pub(super) struct Block {
    pub(super) element: Arc<Element>,
    /// Its place below the segment's node (empty: the node itself).
    pub(super) rel: Rel,
    pub(super) kind: Kind,
    /// For a row, the place in the segment's blocks of its nearest table.
    pub(super) owner: Option<u32>,
    /// The `w14:paraId`'s value (paragraphs and rows), where it is hex.
    value: Option<u32>,
    /// Its ordinal among the segment's blocks of its kind (paragraphs, tables).
    pub(super) ordinal: u32,
}

impl Block {
    /// The `w14:paraId` as written (paragraphs and rows).
    pub(super) fn raw(&self) -> Option<&str> {
        match self.kind {
            Kind::Tbl => None,
            Kind::P | Kind::Tr => self.element.attribute(Some(W14), "paraId"),
        }
    }

    /// Its paraId as repeats compare it.
    pub(super) fn compared(&self) -> Option<Compared> {
        match self.value {
            Some(value) => Some(Compared::Value(value)),
            None => self.raw().map(Compared::of),
        }
    }

    /// Whether its paraId is `id`, as repeats compare it.
    pub(super) fn is_named(&self, id: &Compared) -> bool {
        match id {
            Compared::Value(value) => self.value == Some(*value),
            Compared::Text(_) => self.value.is_none() && self.compared().as_ref() == Some(id),
        }
    }

    /// Its paraId's value, where it is one Word keeps ([`crate::ids::valid_long_hex`]).
    pub(super) fn valid_value(&self) -> Option<u32> {
        self.value.filter(|v| *v > 0 && *v < PARA_ID_LIMIT)
    }

    /// Whether its paraId is one Word keeps.
    pub(super) fn valid(&self) -> bool {
        self.valid_value().is_some()
    }

    /// A paragraph or row whose paraId is missing or out of range (stamping gives it one).
    pub(super) fn unstamped(&self) -> bool {
        self.kind != Kind::Tbl && !self.valid()
    }
}

/// A paraId as repeats compare it: by value where it is hex, so `1A` and `0000001A` are one
/// id (Word's rule: the first occurrence keeps it), else upper-cased.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Compared {
    Value(u32),
    Text(Arc<str>),
}

impl Compared {
    pub(super) fn of(raw: &str) -> Compared {
        match hex_value(raw) {
            Some(value) => Compared::Value(value),
            None => Compared::Text(raw.to_uppercase().into()),
        }
    }
}

/// How many steps a place holds without an allocation: a paragraph's in a table's cell.
const STEPS: usize = 3;

/// A place below a segment's node.
#[derive(Debug, Clone)]
pub(super) enum Rel {
    Short(u8, [u32; STEPS]),
    // (boxed twice so that a place is no larger than a short one)
    #[allow(clippy::redundant_allocation)]
    Long(Box<Box<[u32]>>),
}

impl From<&[u32]> for Rel {
    fn from(path: &[u32]) -> Rel {
        let mut steps = [0; STEPS];
        match (steps.get_mut(..path.len()), u8::try_from(path.len())) {
            (Some(own), Ok(len)) => {
                own.copy_from_slice(path);
                Rel::Short(len, steps)
            }
            _ => Rel::Long(Box::new(path.into())),
        }
    }
}

impl Deref for Rel {
    type Target = [u32];

    fn deref(&self) -> &[u32] {
        match self {
            Rel::Short(len, steps) => steps.get(..usize::from(*len)).unwrap_or_default(),
            Rel::Long(path) => path,
        }
    }
}

impl PartialEq for Rel {
    fn eq(&self, other: &Rel) -> bool {
        **self == **other
    }
}

/// A segment's blocks: the one of a paragraph held in place.
#[derive(Debug)]
pub(super) enum Blocks {
    One([Block; 1]),
    Many(Box<[Block]>),
}

impl Default for Blocks {
    fn default() -> Blocks {
        Blocks::Many(Box::default())
    }
}

impl Deref for Blocks {
    type Target = [Block];

    fn deref(&self) -> &[Block] {
        match self {
            Blocks::One(one) => one,
            Blocks::Many(many) => many,
        }
    }
}

/// Places in a segment's blocks, in order; the first block alone is `None`.
#[derive(Debug)]
pub(super) struct Places(Option<Box<[u32]>>);

impl Default for Places {
    fn default() -> Places {
        Places(Some(Box::default()))
    }
}

impl Deref for Places {
    type Target = [u32];

    fn deref(&self) -> &[u32] {
        self.0.as_deref().unwrap_or(&[0])
    }
}

impl Places {
    /// The places in `blocks` of those of `kind`, each told its ordinal among them.
    fn number(blocks: &mut [Block], kind: Kind) -> Places {
        let count = blocks.iter().filter(|b| b.kind == kind).count();
        let mut places = Vec::with_capacity(if blocks.len() == 1 { 0 } else { count });
        for (k, block) in blocks.iter_mut().enumerate().filter(|(_, b)| b.kind == kind) {
            if count == 1 && k == 0 {
                return Places(None);
            }
            block.ordinal = u32::try_from(places.len()).unwrap_or(u32::MAX);
            places.push(u32::try_from(k).unwrap_or(u32::MAX));
        }
        Places(Some(places.into()))
    }
}

/// What a walk of a segment uses, kept from one segment to the next.
#[derive(Debug, Default)]
pub(super) struct Walk {
    path: Vec<u32>,
    /// The places in `blocks` of the tables the walk is in.
    tables: Vec<u32>,
    /// The blocks found, in document order.
    pub(super) blocks: Vec<Block>,
}

impl Walk {
    /// The blocks of `node` (a container child) in place of what was found before.
    pub(super) fn segment(&mut self, node: &Node) -> &mut Vec<Block> {
        self.blocks.clear();
        self.path.clear();
        self.tables.clear();
        if let Node::Element(element) = node {
            if !element.name().is(Some(MC), "Fallback") {
                self.visit(element);
            }
        }
        &mut self.blocks
    }

    /// Record `element` (at the walk's place) when it is a block, and everything below it.
    fn visit(&mut self, element: &Arc<Element>) {
        let kind = kind_of(element);
        if let Some(kind) = kind {
            let value = match kind {
                Kind::Tbl => None,
                Kind::P | Kind::Tr => element.attribute(Some(W14), "paraId").and_then(hex_value),
            };
            self.blocks.push(Block {
                element: Arc::clone(element),
                rel: Rel::from(&*self.path),
                kind,
                owner: if kind == Kind::Tr {
                    self.tables.last().copied()
                } else {
                    None
                },
                value,
                ordinal: 0,
            });
            if kind == Kind::Tbl {
                self.tables
                    .push(u32::try_from(self.blocks.len() - 1).unwrap_or(u32::MAX));
            }
        }
        for (k, node) in element.children().iter().enumerate() {
            let Node::Element(child) = node else { continue };
            if crate::mc::unchosen(element, k) {
                continue;
            }
            self.path.push(u32::try_from(k).unwrap_or(u32::MAX));
            self.visit(child);
            self.path.pop();
        }
        if kind == Some(Kind::Tbl) {
            self.tables.pop();
        }
    }
}

/// The blocks of one container child.
#[derive(Debug, Default)]
pub(super) struct Body {
    /// The child (compared by allocation with a later version's).
    pub(super) node: Option<Node>,
    /// Its blocks in document order (their `rel`s sorted).
    pub(super) blocks: Blocks,
    /// The places in `blocks` of its paragraphs, in order.
    pub(super) paragraphs: Places,
    /// The places in `blocks` of its tables, in order.
    pub(super) tables: Places,
    /// How many of its paragraphs and rows are unstamped.
    pub(super) unstamped: u32,
}

impl Body {
    /// The segment of `node` (a container child), found with `walk`.
    pub(super) fn of(node: &Node, walk: &mut Walk) -> Body {
        Body::from_blocks(Some(node.clone()), walk.segment(node))
    }

    /// The blocks below `root` outside its child `skip` (the container), split at it:
    /// those before and those after, with places from the root.
    pub(super) fn outer(root: &Element, skip: Option<usize>) -> (Body, Body) {
        let (mut before, mut after) = (Walk::default(), Walk::default());
        for (k, node) in root.children().iter().enumerate() {
            if Some(k) == skip {
                continue;
            }
            let Node::Element(child) = node else { continue };
            if crate::mc::unchosen(root, k) {
                continue;
            }
            let into = if skip.is_some_and(|s| k > s) {
                &mut after
            } else {
                &mut before
            };
            into.path = vec![u32::try_from(k).unwrap_or(u32::MAX)];
            into.tables.clear();
            into.visit(child);
        }
        (
            Body::from_blocks(None, &mut before.blocks),
            Body::from_blocks(None, &mut after.blocks),
        )
    }

    fn from_blocks(node: Option<Node>, found: &mut Vec<Block>) -> Body {
        let paragraphs = Places::number(found, Kind::P);
        let tables = Places::number(found, Kind::Tbl);
        let unstamped = found.iter().filter(|b| b.unstamped()).count();
        let one = if found.len() == 1 { found.pop() } else { None };
        Body {
            node,
            blocks: match one {
                Some(block) => Blocks::One([block]),
                None => Blocks::Many(found.drain(..).collect()),
            },
            paragraphs,
            tables,
            unstamped: u32::try_from(unstamped).unwrap_or(u32::MAX),
        }
    }

    /// The block at `rel`, with its place.
    pub(super) fn at(&self, rel: &[u32]) -> Option<(usize, &Block)> {
        let k = self.blocks.binary_search_by(|b| b.rel.cmp(rel)).ok()?;
        Some((k, self.blocks.get(k)?))
    }

    /// The local name of the segment's node (an element's, whatever its namespace).
    pub(super) fn local(&self) -> Option<&str> {
        match self.node.as_ref()? {
            Node::Element(e) => Some(e.name().local()),
            _ => None,
        }
    }

    /// The place in [`super::TOP_NAMES`] of the segment's node's local name.
    pub(super) fn top_name(&self) -> Option<usize> {
        let local = self.local()?;
        super::TOP_NAMES.iter().position(|n| *n == local)
    }

    /// Whether this segment was read from `node` (the same allocation).
    pub(super) fn is_of(&self, node: &Node) -> bool {
        self.node.as_ref().is_some_and(|n| n.same(node))
    }
}

fn kind_of(element: &Element) -> Option<Kind> {
    let name = element.name();
    // the local name first: most elements are not blocks, and it is the shorter compare
    let kind = match name.local() {
        "p" => Kind::P,
        "tr" => Kind::Tr,
        "tbl" => Kind::Tbl,
        _ => return None,
    };
    (name.namespace() == Some(W)).then_some(kind)
}
