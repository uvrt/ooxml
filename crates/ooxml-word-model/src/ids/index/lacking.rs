//! Owns: which paragraphs and rows of a part have no paraId of their own -- none, one out of
//! range, or a repeat of an earlier block's -- by place, in the order stamping draws for
//! them ([`Lacking`]): from a part's index ([`PartIds::lacking`]), or from its tree in one
//! walk, without an index ([`Lacking::of`], an opened part's, whose index is made of the
//! part stamped). Both read each segment's blocks by the one rule here.
//!
//! Must not: draw an id or change a tree.

use super::build::{container, container_children};
use super::segment::{Block, Body, Kind, Walk};
use super::PartIds;
use ooxml_xml::Element;
use std::collections::HashSet;

/// Places in a part (child indexes from the root), held as one list of steps.
#[derive(Debug, Clone, Default)]
pub struct Places {
    steps: Vec<u32>,
    /// Where each place ends in `steps`.
    ends: Vec<usize>,
}

impl Places {
    /// The place `rel` below the place `base` added.
    pub fn push(&mut self, base: &[u32], rel: &[u32]) {
        self.steps.extend_from_slice(base);
        self.steps.extend_from_slice(rel);
        self.ends.push(self.steps.len());
    }

    /// How many.
    #[must_use]
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// None.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// Each place, in the order added.
    pub fn iter(&self) -> impl Iterator<Item = &[u32]> {
        let starts = std::iter::once(0).chain(self.ends.iter().copied());
        starts
            .zip(&self.ends)
            .map(|(from, to)| self.steps.get(from..*to).unwrap_or_default())
    }
}

/// The blocks of a part without a paraId of their own.
#[derive(Debug, Clone, Default)]
pub struct Lacking {
    /// The paragraphs', in document order.
    pub paragraphs: Places,
    /// The rows', table by table in document order (each table's own rows in order).
    pub rows: Places,
}

/// The finding: what was found, and each valid value seen.
#[derive(Default)]
struct Finding {
    found: Lacking,
    seen: HashSet<u32>,
    /// Of the segment read, whether each block lacks an id (kept from one to the next).
    lacks: Vec<bool>,
}

impl Finding {
    /// The next segment's blocks (`base`: the place they are below), in document order.
    fn read(&mut self, base: &[u32], blocks: &[Block]) {
        self.lacks.clear();
        for block in blocks {
            // a repeat of a valid value: only a valid one's earlier uses count
            let own = block.valid_value().is_some_and(|value| self.seen.insert(value));
            self.lacks.push(!own);
            if !own && block.kind == Kind::P {
                self.found.paragraphs.push(base, &block.rel);
            }
        }
        for table in (0..blocks.len()).filter(|k| blocks.get(*k).is_some_and(|b| b.kind == Kind::Tbl)) {
            for (row, block) in PartIds::own_rows(blocks, table) {
                if self.lacks.get(row) == Some(&true) {
                    self.found.rows.push(base, &block.rel);
                }
            }
        }
    }
}

impl Lacking {
    /// Those of the part whose root is `root`.
    #[must_use]
    pub fn of(root: &Element) -> Lacking {
        let at = container(root).map(|(k, _)| k);
        let (before, after) = match at {
            Some(k) => Body::outer(root, Some(k)),
            None => Default::default(),
        };
        let mut finding = Finding::default();
        finding.read(&[], &before.blocks);
        let mut walk = Walk::default();
        let mut base: Vec<u32> = at.and_then(|k| u32::try_from(k).ok()).into_iter().collect();
        let depth = base.len();
        for (node, k) in container_children(root, at).into_iter().flatten().zip(0u32..) {
            base.truncate(depth);
            base.push(k);
            finding.read(&base, walk.segment(node));
        }
        finding.read(&[], &after.blocks);
        finding.found
    }
}

impl PartIds {
    /// The paragraphs and rows without a paraId of their own: what stamping gives one. A
    /// part all of whose blocks have one is not walked.
    #[must_use]
    pub fn lacking(&self) -> Lacking {
        if self.fully_stamped() {
            return Lacking::default();
        }
        let mut finding = Finding::default();
        for at in self.located() {
            finding.read(&at.base, &at.body.blocks);
        }
        finding.found
    }
}
