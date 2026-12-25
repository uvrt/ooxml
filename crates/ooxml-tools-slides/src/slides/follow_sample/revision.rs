//! Owns: what ties the slide followed to the one its copies were made from, where that is
//! another ([`Revision`]): the slides it came from ([`ooxml_slides::sample_origins`]), and the
//! one the call names (`was`). Which of a copy's records says what the sample had
//! ([`Revision::base`]), by the shapes' ids the revision has them under; the record a copy
//! without one is given of `was` as it looks now ([`Revision::live`]); which slides of the
//! copies' deck are versions of the sample, not copies ([`Revision::versions`]).
//!
//! Main's ruling `follow-revision-duplicate-2026-12-25`: by the slides' ids only, never by
//! what is on them; `was` wins; where a copy's record names another slide, `was` is wrong.
//!
//! Must not: decide what a copy keeps ([`super::whose`]), or word the reply.

use crate::like_shapes::top_shapes;
use ooxml_fonts::OfficeTables;
use ooxml_slides::copies_of::{identities, telling, Telling};
use ooxml_slides::reshape::shape_at;
use ooxml_slides::sample_colours::{records, Look, Record, Sample};
use ooxml_slides::sample_origins::{distinct, named_elsewhere, origins};
use ooxml_slides::{Deck, ShapeIndex, SlideEntry};
use ooxml_tools::ToolError;
use ooxml_xml::view::{attr, local};
use ooxml_xml::Element;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The slide `entry` of `deck`, as the copies' records name it.
fn sample_of(deck: &Deck, entry: &SlideEntry, elsewhere: bool) -> Option<Sample> {
    let tree = deck.package().tree(&entry.part).ok().flatten()?;
    Some(Sample::of(entry.id, tree.root(), elsewhere))
}

/// `sample`, the slide `entry` of `deck`, and the slides it came from, as the copies' records
/// name them.
fn line_of(deck: &Deck, entry: &SlideEntry, sample: &Sample) -> Vec<Sample> {
    let from = origins(deck, entry);
    let from = if sample.elsewhere { named_elsewhere(from) } else { from };
    std::iter::once(sample.clone()).chain(from).collect()
}

/// The record of the first slide of `line`, a slide and those it came from, the nearest first,
/// that `records` have one of; else the newest whose sample came from a slide of `line`, a
/// version later than it or beside it. In that order: a copy made of a filled copy has its
/// record too, and that is not what the sample had.
fn related<'r>(records: &'r [Record], line: &[Sample]) -> Option<&'r Record> {
    let direct = line.iter().find_map(|s| records.iter().find(|r| r.sample.is(s)));
    direct.or_else(|| records.iter().find(|r| is_related(r, line)))
}

fn is_related(record: &Record, line: &[Sample]) -> bool {
    record.lineage().any(|s| s.is_among(line))
}

/// The slide the call says the copies were made from.
struct Was {
    entry: SlideEntry,
    sample: Sample,
    line: Vec<Sample>,
}

/// The slide followed, and those it is a version of.
pub(super) struct Revision<'d> {
    deck: &'d Deck,
    pub(super) sample: Sample,
    /// The sample, then the slides it came from.
    line: Vec<Sample>,
    /// The records it keeps itself, as a duplicate has them.
    records: Vec<Record>,
    was: Option<Was>,
}

impl<'d> Revision<'d> {
    /// The slide `entry` of `deck` (`elsewhere`: not the copies'), `was` the one named beside
    /// it; `None` where its part is not XML.
    pub(super) fn read(
        deck: &'d Deck,
        entry: &SlideEntry,
        was: Option<&SlideEntry>,
        elsewhere: bool,
    ) -> Option<Revision<'d>> {
        let sample = sample_of(deck, entry, elsewhere)?;
        let was = was.filter(|w| w.id != entry.id).and_then(|w| {
            let sample = sample_of(deck, w, elsewhere)?;
            Some(Was {
                line: line_of(deck, w, &sample),
                entry: w.clone(),
                sample,
            })
        });
        Some(Revision {
            deck,
            line: line_of(deck, entry, &sample),
            records: records(deck, entry).0,
            sample,
            was,
        })
    }

    pub(super) fn has_was(&self) -> bool {
        self.was.is_some()
    }

    /// The record of a copy's `records` that says what the sample had, its shapes under the
    /// sample's ids: `was`'s or one of its versions' where the call names it, else the sample's.
    pub(super) fn base(&self, records: &[Record]) -> Option<Record> {
        let found = match &self.was {
            Some(was) => related(records, &was.line),
            None => related(records, &self.line),
        };
        found.map(|record| self.with_texts(record).under(&self.ids_from(&record.sample)))
    }

    /// `record`, its sample's texts as they are now where it is of an earlier release and that
    /// slide is still there beside its revision.
    fn with_texts(&self, record: &Record) -> Record {
        let record = record.clone();
        // (the sample itself is revised: what it is now tells nothing)
        if record.has_texts() || record.sample.is(&self.sample) {
            return record;
        }
        let package = self.deck.package();
        let part = self.entry_of(&record.sample).map(|e| e.part.as_str());
        let tree = part.and_then(|p| package.tree(p).ok().flatten());
        match part.zip(tree) {
            Some((part, tree)) => record.assuming(&Look::of(tree.root(), package, part)),
            None => record,
        }
    }

    /// The sample's own of a copy's `records`.
    pub(super) fn exact(&self, records: &[Record]) -> Option<Record> {
        records.iter().find(|r| r.sample.is(&self.sample)).cloned()
    }

    /// The ids the sample has the shapes of its other version `older` under, where they
    /// differ: as its own record of that slide says, or that slide's of it.
    fn ids_from(&self, older: &Sample) -> BTreeMap<String, String> {
        if older.is(&self.sample) {
            return BTreeMap::new();
        }
        if let Some(record) = self.records.iter().find(|r| self.names(r, older)) {
            return record.renamed().clone();
        }
        let theirs = self.entry_of(older).map(|e| records(self.deck, e).0);
        let theirs = theirs.unwrap_or_default();
        let back = theirs.iter().find(|r| self.names(r, &self.sample));
        let back = back.map(|r| r.renamed().iter().map(|(a, b)| (b.clone(), a.clone())));
        back.into_iter().flatten().collect()
    }

    /// Whether the sample of `record`, one a slide of the sample's deck keeps, is `slide`.
    fn names(&self, record: &Record, slide: &Sample) -> bool {
        let named = vec![record.sample.clone()];
        let named = if self.sample.elsewhere {
            named_elsewhere(named)
        } else {
            named
        };
        slide.is_among(&named)
    }

    /// The slide of the sample's deck a copy's record names as `sample`.
    pub(super) fn entry_of(&self, sample: &Sample) -> Option<&'d SlideEntry> {
        let entry = self.deck.slide(sample.id)?;
        sample_of(self.deck, entry, self.sample.elsewhere)?
            .is(sample)
            .then_some(entry)
    }

    /// What a copy of `was` without a record of it had, by `was` as it looks now, for the
    /// shapes both have; `None` where fewer than half of its telling shapes are on the copy
    /// `entry` of `deck` (or none tells): nothing says it was made from it.
    ///
    /// # Errors
    /// A slide that cannot be read, as an internal error.
    pub(super) fn live(
        &self,
        deck: &Deck,
        entry: &SlideEntry,
        office: &Arc<OfficeTables>,
    ) -> Result<Option<Record>, ToolError> {
        let Some(was) = &self.was else { return Ok(None) };
        let shapes = top_shapes(self.deck, office, &was.entry.part)?;
        let wanted: Vec<Vec<Telling>> = shapes.iter().map(|s| telling(s, true)).collect();
        let wanted: Vec<&Vec<Telling>> = wanted.iter().filter(|k| !k.is_empty()).collect();
        let have = identities(&top_shapes(deck, office, &entry.part)?, true);
        let answered = wanted.iter().filter(|k| k.iter().any(|k| have.contains(k))).count();
        if answered == 0 || 2 * answered < wanted.len() {
            return Ok(None);
        }
        let root = |deck: &Deck, part: &str| deck.package().tree(part).ok().flatten();
        let (Some(theirs), Some(mine)) = (root(self.deck, &was.entry.part), root(deck, &entry.part)) else {
            return Ok(None);
        };
        let held = named_shapes(mine.root());
        let shared = named_shapes(theirs.root())
            .into_iter()
            .filter(|(id, named)| held.get(id) == Some(named));
        let pairs: Vec<(String, String)> = shared.map(|(id, _)| (id.clone(), id)).collect();
        let look = Look::of(theirs.root(), self.deck.package(), &was.entry.part);
        let record = Record::new(was.sample.clone(), &look, &pairs).assuming(&look);
        Ok(Some(record.under(&self.ids_from(&was.sample))))
    }

    /// The slides the sample is a version of, or came from beside it, by the copies' `bases`.
    pub(super) fn versions<'r>(&self, bases: impl IntoIterator<Item = &'r Record>) -> Vec<Sample> {
        let was = self.was.iter().flat_map(|w| w.line.iter().cloned());
        let bases = bases.into_iter().flat_map(|r| r.lineage().cloned());
        let mut out: Vec<Sample> = Vec::new();
        for sample in self.line.iter().cloned().chain(was).chain(bases) {
            if !sample.is_among(&out) {
                out.push(sample);
            }
        }
        out
    }

    /// What a copy that followed the sample keeps: `record` of it, naming what it came from,
    /// and of `records` those of other samples. The one it was compared with (`base`), and any
    /// of another version, would be out of date from here on.
    pub(super) fn renewed(&self, record: Record, base: Option<&Record>, records: &[Record]) -> (Record, Vec<Record>) {
        let line = self.versions(None);
        let others = records
            .iter()
            .filter(|r| !is_related(r, &line) && base.is_none_or(|b| !b.sample.is(&r.sample)));
        let from = distinct(self.versions(base), &self.sample);
        (record.with_from(from), others.cloned().collect())
    }

    /// The version of the sample a copy still looks like where it silently kept what it has:
    /// it looks (`look`) as one of its other `records` says, the sample does not, and by `base`
    /// the sample never changed there. A slide of the sample's deck, by its id.
    pub(super) fn looks_like(&self, (records, base, look): (&[Record], &Record, &Look), sample: &Look) -> Option<u32> {
        let is_left = |record: &&Record| {
            let of_ours = self.sample.elsewhere || record.sample.is_among(&self.line);
            if !of_ours || record.sample.is(&self.sample) || record.sample.is(&base.sample) {
                return false;
            }
            let old = record.under(&self.ids_from(&record.sample));
            let left = old.shapes().any(|(id, mine, was)| {
                // (the copy's as the version's, the sample's not, and that unchanged)
                let box_left = old.placed(id, mine).is_some_and(|was| {
                    let now = sample.placed(id);
                    look.placed(mine) == Some(was) && now != Some(was) && base.placed(id, mine) == now
                });
                let now = sample.get(id);
                box_left || (look.get(mine) == Some(was) && now != Some(was) && base.base(id, mine) == now)
            });
            left
        };
        let found = records.iter().filter(is_left).find_map(|r| self.entry_of(&r.sample));
        found.map(|entry| entry.id)
    }
}

/// Each shape of a slide by its `cNvPr@id`: its kind and name.
fn named_shapes(root: &Element) -> BTreeMap<String, (String, Option<String>)> {
    let index = ShapeIndex::of_part(root);
    let shapes = index.shapes().iter().filter_map(|shape| {
        let element = shape_at(root, &shape.path)?;
        let name = super::pair::cnv_pr(element).and_then(|p| attr(p, "name"));
        Some((
            shape.cnv_id.clone()?,
            (local(element).to_owned(), name.map(str::to_owned)),
        ))
    });
    shapes.collect()
}
