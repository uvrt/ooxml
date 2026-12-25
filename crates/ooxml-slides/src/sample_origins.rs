//! Owns: which slides a slide was made from, a duplicate of a duplicate back to the first
//! ([`origins`]): what its records of its samples name ([`crate::sample_colours`]), and each
//! record's own list of the slides its sample came from (`from`: ids only, at most
//! [`ORIGINS`], the nearest first). By it `ppt_follow_sample` knows a revision that is a
//! duplicate of the slide its copies were made from, also where a version between was deleted.
//!
//! A slide is told by its id, its `p14:creationId` and whether it is in the deck of the slide
//! that names it ([`Sample::is`]), never by what is on it. Two decks may give slides of theirs
//! the same two ids, so a slide here is never taken for one elsewhere.
//!
//! Must not: decide what follows (the tool does).

use crate::sample_colours::{records, Sample};
use crate::{Deck, SlideEntry};
use serde_json::{json, Value};

/// The most slides a record names its sample came from.
pub const ORIGINS: usize = 16;

impl Sample {
    /// Whether it is one of `line`.
    #[must_use]
    pub fn is_among(&self, line: &[Sample]) -> bool {
        line.iter().any(|other| self.is(other))
    }

    /// As kept in `from`: its id, its creation id, and `true` where it is in another deck.
    pub(crate) fn kept(&self) -> Value {
        match self.elsewhere {
            true => json!([self.id, self.creation, true]),
            false => json!([self.id, self.creation]),
        }
    }

    /// What `value` keeps.
    pub(crate) fn parse(value: &Value) -> Option<Sample> {
        Some(Sample {
            id: u32::try_from(value.get(0)?.as_u64()?).ok()?,
            creation: value.get(1).and_then(Value::as_str).map(str::to_owned),
            elsewhere: value.get(2).and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// `samples` each once, the first [`ORIGINS`] of them, `but` left out.
#[must_use]
pub fn distinct(samples: impl IntoIterator<Item = Sample>, but: &Sample) -> Vec<Sample> {
    let mut out: Vec<Sample> = Vec::new();
    for sample in samples {
        if out.len() < ORIGINS && !sample.is(but) && !sample.is_among(&out) {
            out.push(sample);
        }
    }
    out
}

/// `samples` as another deck names them. One that is in a third deck and has no creation id
/// cannot be told there, and is left out.
#[must_use]
pub fn named_elsewhere(samples: Vec<Sample>) -> Vec<Sample> {
    let told = samples.into_iter().filter(|s| !s.elsewhere || s.creation.is_some());
    told.map(|s| Sample { elsewhere: true, ..s }).collect()
}

/// The slides the slide `entry` of `deck` was made from, the nearest first; none where nothing
/// it keeps says so.
#[must_use]
pub fn origins(deck: &Deck, entry: &SlideEntry) -> Vec<Sample> {
    let (records, told) = records(deck, entry);
    // (PowerPoint duplicated it from the slide its record is on)
    let first = told.and_then(|part| {
        let first = deck.slides().iter().find(|s| s.part == part)?;
        let tree = deck.package().tree(part).ok().flatten()?;
        Some(Sample::of(first.id, tree.root(), false))
    });
    let Some(own) = deck.package().tree(&entry.part).ok().flatten() else {
        return Vec::new();
    };
    let named = records.iter().flat_map(|r| r.lineage().cloned());
    distinct(first.into_iter().chain(named), &Sample::of(entry.id, own.root(), false))
}
