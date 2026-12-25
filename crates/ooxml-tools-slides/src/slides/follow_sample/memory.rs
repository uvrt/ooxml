//! Owns: the records of a sample's colours a follow reads and writes
//! ([`ooxml_slides::sample_colours`]): the one of each copy it follows and, where the sample
//! changed a colour since, those of every other slide of the deck with a record of the sample
//! -- a copy not named in the call tells as much as one that is -- and the colours and numbers
//! these have of their own ([`Varied`], [`Own`]); each copy's record made the sample's as it is
//! now. What it read the edit depends on.
//!
//! Must not: decide whose colour a copy keeps ([`super::colours`]).

use super::colours::{changed, varied, Varied};
use super::own_numbers::Own;
use super::pair::Known;
use crate::edit::Working;
use ooxml_opc::name::rels_for;
use ooxml_slides::provenance::tags::REL_TAGS;
use ooxml_slides::sample_colours::{recorded, records, Look, Record, Sample};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_tools::ToolError;
use std::collections::{BTreeMap, BTreeSet};

const WHERE: &str = "tools-slides:follow_sample";

/// The sample as it is now, and what the copies recorded of it.
pub(super) struct Memory {
    sample: Sample,
    look: Look,
    /// The records read, by slide.
    records: BTreeMap<u32, Vec<Record>>,
    varied: Varied,
    own: Own,
    /// The sample's shapes whose look every copy takes, by id.
    take: BTreeSet<String>,
}

impl Memory {
    /// The sample `entry` of `sample_deck` (`elsewhere`: not the copies' deck), and the records
    /// of `copies`.
    ///
    /// # Errors
    /// A slide that cannot be read, as an internal error.
    pub(super) fn read(
        working: &mut Working,
        (sample_deck, entry, elsewhere): (&Deck, &SlideEntry, bool),
        copies: &[u32],
        take: BTreeSet<String>,
    ) -> Result<Memory, ToolError> {
        let package = sample_deck.package();
        let tree = package.tree(&entry.part).ok().flatten();
        let tree = tree.ok_or_else(|| ToolError::internal(format!("{} is not XML", entry.part), WHERE))?;
        let mut memory = Memory {
            sample: Sample::of(entry.id, tree.root(), elsewhere),
            look: Look::of(tree.root(), package, &entry.part),
            records: BTreeMap::new(),
            varied: Varied::new(),
            own: Own::new(),
            take,
        };
        let slides: Vec<SlideEntry> = working.deck().slides().to_vec();
        for slide in slides.iter().filter(|s| copies.contains(&s.id)) {
            memory.load(working, slide);
        }
        let is_changed = |id: &u32| memory.of(*id).is_some_and(|r| changed(r, &memory.look));
        if !copies.iter().any(is_changed) {
            return Ok(memory);
        }
        for slide in &slides {
            if elsewhere || slide.id != entry.id {
                memory.load(working, slide);
            }
            let Some(record) = memory.of(slide.id).cloned() else {
                continue;
            };
            let tree = working.tree(&slide.part)?;
            let look = Look::of(tree.root(), working.deck().package(), &slide.part);
            let own = (slide.id, &mut memory.own);
            varied(&record, tree.root(), &look, &mut memory.varied, own);
        }
        Ok(memory)
    }

    /// The records of `slide` read.
    fn load(&mut self, working: &mut Working, slide: &SlideEntry) {
        if self.records.contains_key(&slide.id) {
            return;
        }
        working.depends_on(&rels_for(&slide.part));
        let package = working.deck().package().clone();
        let deck = working.deck().clone();
        let (found, told) = records(&deck, slide);
        // (what the slide it was duplicated from keeps told whose the record is)
        if let Some(first) = told {
            working.depends_on(first);
            working.depends_on(&rels_for(first));
        }
        for part in [Some(slide.part.as_str()), told].into_iter().flatten() {
            let related = package.relationships(part).ok();
            for tags in related.iter().flat_map(|r| r.iter()).filter(|r| r.rel_type == REL_TAGS) {
                if let Some(part) = &tags.target_part {
                    working.depends_on(part);
                }
            }
        }
        self.records.insert(slide.id, found);
    }

    /// The record slide `id` has of the sample.
    fn of(&self, id: u32) -> Option<&Record> {
        self.records.get(&id)?.iter().find(|r| r.sample.is(&self.sample))
    }

    /// What a follow of the copy `id` knows.
    pub(super) fn known(&self, id: u32) -> Known<'_> {
        Known {
            record: self.of(id),
            varied: &self.varied,
            own: &self.own,
            take: &self.take,
        }
    }

    /// The numbers the copies have of their own.
    pub(super) fn own(&self) -> &Own {
        &self.own
    }

    /// Whether no slide but `id` has a record of the sample (asked where the sample changed a
    /// colour: the others' are read then).
    pub(super) fn is_alone(&self, id: u32) -> bool {
        !self
            .records
            .keys()
            .any(|other| *other != id && self.of(*other).is_some())
    }

    /// The copy `entry` recording the sample as it is now, by the shapes `pairs` (the
    /// sample's id and the copy's).
    ///
    /// # Errors
    /// The tag not written, as an internal error.
    pub(super) fn write(
        &self,
        working: &mut Working,
        entry: &SlideEntry,
        pairs: &[(String, String)],
    ) -> Result<(), ToolError> {
        let record = Record::new(self.sample.clone(), &self.look, pairs);
        let others = self.records.get(&entry.id).map_or(&[][..], Vec::as_slice);
        // (a record over its limit goes, and its tags part with it where nothing else is in it)
        let tree = working.tree(&entry.part)?;
        working.watch(&entry.part, &tree);
        let stored = recorded(&working.package_now()?, (entry.id, &entry.part), &record, others)
            .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
        working.adopt_stored(&stored)
    }
}
