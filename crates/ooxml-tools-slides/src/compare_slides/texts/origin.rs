//! Owns: which slides of its deck a slide was copied from ([`Origins`]), a copy of a copy back to the
//! first: by the record a copy keeps of its sample, in the file
//! (`ooxml_slides::sample_colours::records`), as long as at least half of the shapes recorded are
//! still on it. So a copy made into another kind of slide starts a run of its own.
//!
//! Must not: read a text, or take a slide for a copy by what is on it.

use crate::like_shapes::top_shapes;
use ooxml_fonts::OfficeTables;
use ooxml_slides::copies_of::still_there;
use ooxml_slides::sample_colours::{records, Sample};
use ooxml_slides::{Deck, SlideEntry};
use std::collections::HashMap;
use std::sync::Arc;

/// The slides a deck's slides were copied from, each looked for once.
pub(crate) struct Origins<'d> {
    deck: &'d Deck,
    office: &'d Arc<OfficeTables>,
    known: HashMap<u32, Option<&'d SlideEntry>>,
}

impl<'d> Origins<'d> {
    pub(crate) fn new(deck: &'d Deck, office: &'d Arc<OfficeTables>) -> Origins<'d> {
        Origins {
            deck,
            office,
            known: HashMap::new(),
        }
    }

    /// The slides `entry` came from, the nearest first; none where nothing says it is a copy.
    pub(crate) fn line(&mut self, entry: &SlideEntry) -> Vec<&'d SlideEntry> {
        let mut out: Vec<&'d SlideEntry> = Vec::new();
        let mut next = self.of(entry);
        while let Some(slide) = next {
            // (records that name each other in a ring end it)
            if slide.id == entry.id || out.iter().any(|met| met.id == slide.id) {
                break;
            }
            out.push(slide);
            next = self.of(slide);
        }
        out
    }

    fn of(&mut self, entry: &SlideEntry) -> Option<&'d SlideEntry> {
        if let Some(known) = self.known.get(&entry.id) {
            return *known;
        }
        let found = self.copied_from(entry);
        self.known.insert(entry.id, found);
        found
    }

    fn copied_from(&self, entry: &SlideEntry) -> Option<&'d SlideEntry> {
        let deck = self.deck;
        let (kept, duplicated) = records(deck, entry);
        // (PowerPoint duplicated it from the slide its record is on)
        if let Some(first) = duplicated.and_then(|part| deck.slides().iter().find(|s| s.part == part)) {
            return Some(first);
        }
        let copy = match kept.as_slice() {
            [] => return None,
            _ => top_shapes(deck, self.office, &entry.part).ok()?,
        };
        kept.iter().find_map(|record| {
            let sample = deck.slide(record.sample.id)?;
            let tree = deck.package().tree(&sample.part).ok().flatten()?;
            if !record.sample.is(&Sample::of(sample.id, tree.root(), false)) {
                return None;
            }
            let shapes = top_shapes(deck, self.office, &sample.part).ok()?;
            let pairs = record.shapes().map(|(theirs, mine, _)| (theirs, mine));
            still_there(pairs, &shapes, &copy).is_copy().then_some(sample)
        })
    }
}
