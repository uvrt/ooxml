//! Owns: the boxes `ppt_set_shape` leaves that its call does not say ([`Sent`]): a shape one of
//! whose sides is neither what the call sent for it nor what it was.
//!
//! Must not: change a shape.

use super::BOXES;
use crate::args::SetShapeItem;
use crate::read::sheet::{box_pt, Frame};
use crate::shapes::frames::slide_bounds;
use crate::shapes::{emu, shape_at};
use crate::text::Found;
use ooxml_fonts::OfficeTables;
use ooxml_slides::Deck;
use ooxml_slides_layout::SheetContext;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A hundredth of a point, EMU: what a reply rounds to.
const HAIR: i64 = 127;

/// The sides a call sends for each shape, by its address: `x`, `y`, `w` and `h`, EMU, the last
/// where it sends one twice.
#[derive(Default)]
pub(super) struct Sent(Vec<(String, [Option<i64>; 4])>);

impl Sent {
    /// `item` sends its sides for the shape `address`.
    pub(super) fn note(&mut self, address: &str, item: &SetShapeItem) {
        let sides = [item.x, item.y, item.w, item.h].map(|side| side.map(emu));
        if sides.iter().all(Option::is_none) {
            return;
        }
        match self.0.iter_mut().find(|(sent, _)| sent == address) {
            Some((_, before)) => {
                for (kept, side) in before.iter_mut().zip(sides) {
                    *kept = side.or(*kept);
                }
            }
            None => self.0.push((address.to_owned(), sides)),
        }
    }

    /// The boxes in the deck as the call left it, `now`, of the shapes whose box neither what
    /// was sent nor the deck as it `was` says: the first [`BOXES`], and how many more.
    pub(super) fn unlike(&self, (was, now): (&Deck, &Deck), office: &Arc<OfficeTables>) -> Value {
        let (mut was, mut now) = (Frames::of(was, office), Frames::of(now, office));
        let (mut boxes, mut more) = (Map::new(), 0);
        for (address, sent) in &self.0 {
            let Some(is) = now.frame(address) else { continue };
            let sides = |(x, y, w, h): Frame| [x, y, w, h];
            let before = was.frame(address).map_or([None; 4], |was| sides(was).map(Some));
            let said = sides(is)
                .into_iter()
                .zip(sent.iter().zip(before))
                .all(|(is, (sent, was))| sent.or(was).is_some_and(|said| (is - said).abs() <= HAIR));
            if said {
                continue;
            }
            if boxes.len() < BOXES {
                boxes.insert(address.clone(), box_pt(Some(is)));
            } else {
                more += 1;
            }
        }
        json!({"boxes": boxes, "boxes_left_out": (more > 0).then_some(more)})
    }
}

/// Where a deck's shapes are, each sheet read once.
struct Frames<'d> {
    deck: &'d Deck,
    office: &'d Arc<OfficeTables>,
    sheets: BTreeMap<String, Option<SheetContext<'d>>>,
}

impl<'d> Frames<'d> {
    fn of(deck: &'d Deck, office: &'d Arc<OfficeTables>) -> Self {
        let sheets = BTreeMap::new();
        Self { deck, office, sheets }
    }

    /// The frame on its slide of the shape at `address`, where the deck has one there.
    fn frame(&mut self, address: &str) -> Option<Frame> {
        let Found { part, local, .. } = shape_at(self.deck, address, "items").ok()?;
        let path = self.deck.shape_index(&part).ok()?.find(&local)?.path.clone();
        let (deck, office) = (self.deck, self.office);
        let read = || SheetContext::new(deck, office, &part).ok().flatten();
        let sheet = self.sheets.entry(part.clone()).or_insert_with(read);
        slide_bounds(&sheet.as_ref()?.placement(&path)?)
    }
}
