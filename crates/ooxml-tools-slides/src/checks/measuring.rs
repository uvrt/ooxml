//! Owns: with what a deck is measured ([`Measuring`]).
//!
//! Must not: measure.

pub use crate::check::behind_picture::Opacities;
use ooxml_fonts::{FaceResolver, OfficeTables};
use ooxml_numfmt::{Locale, EN_US};
use ooxml_render::TableMeasurer;
use ooxml_slides::{Deck, SlideEntry};
use ooxml_slides_layout::faces::{deck_measure, FaceMemo};
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_layout::laid::{KeptLayouts, LayoutMemo};
use ooxml_slides_layout::Fitting;
use std::sync::Arc;

/// How a call measures a deck's text: the moment its date fields show, the application's
/// font folders (`font_dirs`, `OOXML_FONT_DIRS`), whose faces are measured ahead of the host's
/// and the Office tables (0.1's `user_metrics`), and the deck's embedded faces as its session
/// keeps them.
#[derive(Debug, Clone, Copy)]
pub struct Measuring<'a> {
    /// The moment a date field shows.
    pub clock: Clock,
    /// The deck's embedded faces' tables, kept across its versions (`None`: decoded for
    /// each measure, a deck no session holds).
    pub faces: Option<&'a FaceMemo>,
    /// The deck's text bodies laid out, kept across its versions by its session with its
    /// faces (`None`: each laid out every time, a deck no session holds).
    pub layouts: Option<&'a LayoutMemo>,
    /// The locale a chart's numbers are drawn in.
    pub numbers: &'a Locale,
    /// The Office tables (the font bundle's).
    pub office: &'a Arc<OfficeTables>,
    /// What reads how opaque the deck's pictures are, where one lies over a text.
    pub pictures: Opacities<'a>,
}

impl<'a> Measuring<'a> {
    /// At `clock`, with no font folder, the Office tables `office`'s.
    #[must_use]
    pub fn at(clock: Clock, office: &'a Arc<OfficeTables>) -> Measuring<'a> {
        Measuring {
            clock,
            faces: None,
            layouts: None,
            numbers: &EN_US,
            office,
            pictures: Opacities(None),
        }
    }

    /// What answers `deck`'s face names: the session's, else its own faces with no folder.
    #[must_use]
    pub fn resolver(&self, deck: &Deck) -> Arc<FaceResolver> {
        match self.faces {
            Some(faces) => faces.resolver(deck, self.office),
            None => FaceMemo::default().resolver(deck, self.office),
        }
    }

    /// The measure `deck`'s slides are laid out with (`ooxml_slides_layout::faces::deck_measure`).
    #[must_use]
    pub fn measure(&self, deck: &Deck) -> SlideMeasure {
        let faces = self.resolver(deck);
        SlideMeasure {
            measure: deck_measure(&faces, self.office),
            faces,
        }
    }

    /// The fitting of slide `entry` of `deck` at this clock with `measure` (made by
    /// [`Measuring::measure`]), its bodies kept in the deck's memo where it has one.
    #[must_use]
    pub fn fitting<'f>(&'f self, deck: &'f Deck, entry: &'f SlideEntry, measure: &'f SlideMeasure) -> Fitting<'f>
    where
        'a: 'f,
    {
        let mut fitting = Fitting::new(deck, entry, self.clock, &measure.measure, &measure.measure.office);
        fitting.numbers = self.numbers;
        fitting.pictures = Some(&self.pictures);
        match (self.faces, self.layouts) {
            (Some(_), Some(memo)) => fitting.keeping(KeptLayouts {
                memo,
                measure: &measure.faces,
            }),
            _ => fitting,
        }
    }
}

/// The measure a slide's text is laid out with, and what answers its face names (what a body
/// kept is laid out again by: [`Measuring::layouts`]).
pub struct SlideMeasure {
    /// The measure.
    pub measure: TableMeasurer,
    /// What answers its face names.
    pub faces: Arc<FaceResolver>,
}
