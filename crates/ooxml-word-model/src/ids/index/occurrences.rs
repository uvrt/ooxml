//! Owns: where each paraId of a part is written ([`Occurrences`]): the labels of the segments
//! holding it, in document order, a label once per block. A document's many ids that never
//! change are held as they were counted, in two sorted lists ([`Base`]); an id whose blocks
//! changed since is held apart, in a persistent map, and read there first -- so a version
//! costs the ids it changed.
//!
//! Must not: read a tree (it is given the segments).

use super::segment::{Body, Compared};
use ooxml_derive::PersistentMap;
use std::collections::HashMap;
use std::sync::Arc;

/// Every paraId's occurrences in one part.
#[derive(Debug, Clone)]
pub(super) struct Occurrences {
    base: Arc<Base>,
    /// The ids changed since `base` was counted (none left: no labels), and every id that is
    /// not hex.
    changed: PersistentMap<Compared, Arc<[u64]>>,
    /// How many ids occur more than once.
    repeated: usize,
}

/// The hex paraIds as counted: each occurrence's value and label, by value, then label.
#[derive(Debug, Default)]
struct Base {
    values: Box<[u32]>,
    labels: Box<[u64]>,
}

impl Base {
    fn get(&self, value: u32) -> &[u64] {
        let from = self.values.partition_point(|v| *v < value);
        let same = self.values.iter().skip(from).take_while(|v| **v == value).count();
        self.labels.get(from..from + same).unwrap_or_default()
    }
}

impl Occurrences {
    /// Those of `bodies`, given with their labels in document order, of `blocks` blocks in
    /// all.
    pub(super) fn of<'b>(blocks: usize, bodies: impl Iterator<Item = (&'b Body, u64)>) -> Occurrences {
        let mut found: Vec<(u32, u64)> = Vec::with_capacity(blocks);
        let mut texts: HashMap<Compared, Vec<u64>> = HashMap::new();
        for (body, label) in bodies {
            for id in body.blocks.iter().filter_map(super::segment::Block::compared) {
                match id {
                    Compared::Value(value) => found.push((value, label)),
                    text @ Compared::Text(_) => texts.entry(text).or_default().push(label),
                }
            }
        }
        // (labels grow in document order)
        found.sort_unstable();
        let mut repeated = found.chunk_by(|a, b| a.0 == b.0).filter(|same| same.len() > 1).count();
        let mut changed = PersistentMap::new();
        for (id, labels) in texts {
            repeated += usize::from(labels.len() > 1);
            changed.insert(id, labels.into());
        }
        Occurrences {
            base: Arc::new(Base {
                values: found.iter().map(|(value, _)| *value).collect(),
                labels: found.iter().map(|(_, label)| *label).collect(),
            }),
            changed,
            repeated,
        }
    }

    /// The labels of the segments holding `id`, in document order.
    pub(super) fn get(&self, id: &Compared) -> &[u64] {
        match (self.changed.get(id), id) {
            (Some(labels), _) => labels,
            (None, Compared::Value(value)) => self.base.get(*value),
            (None, Compared::Text(_)) => &[],
        }
    }

    /// How many ids occur more than once.
    pub(super) fn repeated(&self) -> usize {
        self.repeated
    }

    /// An occurrence of `id` in the segment labelled `label` taken out.
    pub(super) fn remove(&mut self, id: Compared, label: u64) {
        let mut labels = self.get(&id).to_vec();
        let Some(at) = labels.iter().position(|l| *l == label) else {
            return;
        };
        labels.remove(at);
        if labels.len() == 1 {
            self.repeated = self.repeated.saturating_sub(1);
        }
        self.changed.insert(id, labels.into());
    }

    /// An occurrence of `id` in the segment labelled `label` put in.
    pub(super) fn insert(&mut self, id: Compared, label: u64) {
        let mut labels = self.get(&id).to_vec();
        labels.insert(labels.partition_point(|l| *l <= label), label);
        if labels.len() == 2 {
            self.repeated += 1;
        }
        self.changed.insert(id, labels.into());
    }
}
