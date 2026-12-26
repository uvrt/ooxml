//! Owns: the records of a sample's colours a follow reads and writes
//! ([`ooxml_slides::sample_colours`]): the one of each copy it follows and, where the sample
//! changed a colour since, those of every other slide of the deck with a record of the sample
//! -- a copy not named in the call tells as much as one that is -- and the colours and numbers
//! these have of their own ([`Varied`], [`Own`]); each copy's record made the sample's as it is
//! now. The sample may be a revision of the slide a record is of ([`super::revision`]). What it
//! read the edit depends on.
//!
//! Must not: decide whose colour a copy keeps ([`super::colours`]).

use super::colours::{changed, varied, Varied};
use super::drawn::Drawn;
use super::own_numbers::Own;
use super::pair::Known;
use super::revision::Revision;
use crate::edit::Working;
use crate::place::slide_again;
use ooxml_opc::name::rels_for;
use ooxml_slides::provenance::tags::REL_TAGS;
use ooxml_slides::sample_colours::{recorded, records, Look, Record, Sample};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const WHERE: &str = "tools-slides:follow_sample";

/// How many slides a refusal or a hint names.
const NAMED: usize = 3;

/// What the reply says of the slide the copies were made from, where it is not the sample.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Hints {
    /// The slide of the sample's deck the records of copies nothing else was known of name.
    pub recorded: BTreeSet<u32>,
    /// The copies that still look as an earlier or later version of the sample did, by its id.
    pub left: BTreeMap<u32, Vec<u32>>,
}

/// The sample as it is now, and what the copies recorded of it.
pub(super) struct Memory<'d> {
    revision: Revision<'d>,
    look: Look,
    /// The records read, by slide.
    records: BTreeMap<u32, Vec<Record>>,
    /// What says what the sample had, by slide.
    bases: BTreeMap<u32, Record>,
    pub(super) hints: Hints,
    varied: Varied,
    own: Own,
    /// What the sample's texts inherit.
    drawn: Drawn<'d>,
    /// The sample's shapes whose look every copy takes, by id.
    take: BTreeSet<String>,
}

impl<'d> Memory<'d> {
    /// The sample `entry` of `sample_deck` (`elsewhere`: not the copies' deck), a revision of
    /// `was` where the call names one, and the records of `copies`.
    ///
    /// # Errors
    /// `not_found` at `was` for a slide gone, `invalid_arguments` where copies were not made from it; a slide that cannot be
    /// read, as an internal error.
    pub(super) fn read(
        working: &mut Working,
        (sample_deck, entry, elsewhere): (&'d Deck, &SlideEntry, bool),
        was: Option<u32>,
        copies: &[u32],
        take: BTreeSet<String>,
    ) -> Result<Memory<'d>, ToolError> {
        let was = was.map(|id| slide_again(sample_deck, id, "was")).transpose()?;
        let package = sample_deck.package();
        let tree = package.tree(&entry.part).ok().flatten();
        let unread = || ToolError::internal(format!("{} is not XML", entry.part), WHERE);
        let tree = tree.ok_or_else(unread)?;
        if !elsewhere {
            for slide in [Some(entry), was].into_iter().flatten() {
                read_records(working, slide);
                working.depends_on(&slide.part);
            }
        }
        let mut memory = Memory {
            revision: Revision::read(sample_deck, entry, was, elsewhere).ok_or_else(unread)?,
            look: Look::of(tree.root(), package, &entry.part),
            records: BTreeMap::new(),
            bases: BTreeMap::new(),
            hints: Hints::default(),
            varied: Varied::new(),
            own: Own::new(),
            drawn: Drawn::new(sample_deck, entry, working.office()),
            take,
        };
        let slides: Vec<SlideEntry> = working.deck().slides().to_vec();
        memory.of_copies(working, slides.iter().filter(|s| copies.contains(&s.id)))?;
        let is_changed = |id: &u32| memory.bases.get(id).is_some_and(|r| changed(r, &memory.look));
        if !copies.iter().any(is_changed) {
            return Ok(memory);
        }
        let versions = memory.revision.versions(memory.bases.values());
        for slide in &slides {
            let tree = working.tree(&slide.part)?;
            // (another version of the sample has no value of its own: it is no copy)
            let is_version = || Sample::of(slide.id, tree.root(), false).is_among(&versions);
            if !copies.contains(&slide.id) && (elsewhere || slide.id != entry.id) && !is_version() {
                memory.load(working, slide);
                let base = memory.records.get(&slide.id).and_then(|r| memory.revision.base(r));
                memory.bases.extend(base.map(|b| (slide.id, b)));
            }
            let Some(record) = memory.bases.get(&slide.id) else {
                continue;
            };
            let look = Look::of(tree.root(), working.deck().package(), &slide.part);
            let own = (slide.id, &mut memory.own);
            varied(record, tree.root(), &look, &mut memory.varied, own);
        }
        Ok(memory)
    }

    /// What says what the sample had, for each of the `copies`; what the reply says where that
    /// may be another slide's.
    fn of_copies<'s>(
        &mut self,
        working: &mut Working,
        copies: impl Iterator<Item = &'s SlideEntry>,
    ) -> Result<(), ToolError> {
        let mut others = Vec::new();
        for slide in copies {
            self.load(working, slide);
            let records = self.records.get(&slide.id).map_or(&[][..], Vec::as_slice);
            let mut base = self.revision.base(records);
            if self.revision.has_was() {
                let exact = self.revision.exact(records);
                if base.is_none() && (records.is_empty() || exact.is_some()) {
                    base = self.revision.live(working.deck(), slide, working.office())?;
                }
                base = base.or(exact);
                if base.is_none() {
                    others.push((slide.id, records.first().map(|r| r.sample.clone())));
                }
            } else if records.len() > 1 {
                if let Some(base) = &base {
                    let deck = working.deck();
                    let tree = deck.package().tree(&slide.part).ok().flatten();
                    let look = tree.map(|t| Look::of(t.root(), deck.package(), &slide.part));
                    let left = look.and_then(|l| self.revision.looks_like((records, base, &l), &self.look));
                    if let Some(version) = left {
                        self.hints.left.entry(version).or_default().push(slide.id);
                    }
                }
            }
            if let (None, Some(record)) = (&base, records.first()) {
                let named = self.revision.entry_of(&record.sample);
                self.hints.recorded.extend(named.map(|e| e.id));
            }
            self.bases.extend(base.map(|b| (slide.id, b)));
        }
        match others.is_empty() {
            true => Ok(()),
            false => Err(self.not_made_from(&others)),
        }
    }

    /// A `was` that `copies` were not made from: each with the slide its record names.
    fn not_made_from(&self, copies: &[(u32, Option<Sample>)]) -> ToolError {
        let mut said = Vec::new();
        let mut options = BTreeSet::new();
        for (id, named) in copies {
            let entry = named.as_ref().and_then(|s| self.revision.entry_of(s));
            options.extend(entry.map(|e| e.id));
            said.push(match (entry, named) {
                (Some(e), _) => format!("s:{id} (made from s:{})", e.id),
                (None, Some(_)) => format!("s:{id} (made from a slide of another deck, or one gone)"),
                (None, None) => format!("s:{id} (no record, and fewer than half of was's shapes)"),
            });
        }
        let more = said.len().saturating_sub(NAMED);
        said.truncate(NAMED);
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        let message = format!(
            "{} cop{} not made from was: {}{more}; nothing changed. Leave them out of copies, or follow them apart \
             with their own was",
            copies.len(),
            if copies.len() == 1 { "y was" } else { "ies were" },
            said.join(", ")
        );
        let way_out = WayOut::names(options.into_iter().map(|id| format!("s:{id}")));
        let way_out = way_out.unwrap_or_else(|| WayOut::one(Value::from("copies")));
        ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("was")
    }

    /// The records of `slide` read.
    fn load(&mut self, working: &mut Working, slide: &SlideEntry) {
        self.records
            .entry(slide.id)
            .or_insert_with(|| read_records(working, slide));
    }

    /// What a follow of the copy `id` knows.
    pub(super) fn known(&self, id: u32) -> Known<'_> {
        Known {
            record: self.bases.get(&id),
            varied: &self.varied,
            own: &self.own,
            drawn: &self.drawn,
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
        !self.bases.keys().any(|other| *other != id)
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
        let record = Record::new(self.revision.sample.clone(), &self.look, pairs);
        let held = self.records.get(&entry.id).map_or(&[][..], Vec::as_slice);
        let (record, others) = self.revision.renewed(record, self.bases.get(&entry.id), held);
        // (a record over its limit goes, and its tags part with it where nothing else is in it)
        let tree = working.tree(&entry.part)?;
        working.watch(&entry.part, &tree);
        let stored = recorded(&working.package_now()?, (entry.id, &entry.part), &record, &others)
            .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
        working.adopt_stored(&stored)
    }
}

/// The records of `slide` of the copies' deck, the edit depending on what they were read from.
fn read_records(working: &mut Working, slide: &SlideEntry) -> Vec<Record> {
    working.depends_on(&rels_for(&slide.part));
    let deck = working.deck().clone();
    let package = deck.package();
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
    found
}
