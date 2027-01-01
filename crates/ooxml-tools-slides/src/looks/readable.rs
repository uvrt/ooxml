//! Owns: telling that the text colour a look gives reads poorly on the fill a call gives beside it
//! ([`Asked::unread`], decision look-text-unread-2027-01-01): of the shapes the call fills, those whose
//! record says the look gave their text its colour, weighed as the call leaves their slide, in one line
//! for all of them. The look's colour stays.
//!
//! Silent where the application's own minimum contrast is set and the same reply's check names the shape
//! (`crate::checks::contrast`), for a run with a colour of its own, for symbols, and on layouts and masters.
//!
//! Must not: weigh a text (`crate::check::contrast`), or choose the shapes that are asked about.

use super::words::LookWords;
use crate::call::{DeckCall, SmallPictures};
use crate::check::contrast::{Contrast, Only, Weigher};
use crate::checks::contrast::named;
use crate::checks::{ContrastAsked, Measuring};
use crate::edit::Working;
use crate::minimum::MinContrast;
use crate::read::sheet::Sheet;
use ooxml_base::context::NeverCancel;
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_slides::looks::Worn;
use ooxml_slides::{Deck, SlideEntry};
use ooxml_tools::ToolError;
use std::collections::BTreeSet;

/// WCAG's ratio for text, where the application sets none.
const RATIO: f64 = 4.5;
/// What the colour of text from a shape's own list style, where a look writes it, is said to come from.
const LISTED: &str = "list style";
/// What an entry calls a shape's own fill.
const OWN: &str = "fill";

/// How a call's texts are weighed.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    measuring: Measuring<'a>,
    /// The application's minimum, whose check the reply has too.
    minimum: Option<MinContrast>,
    pictures: Option<&'a dyn SmallPictures>,
}

impl<'a> Asked<'a> {
    pub(crate) fn of(call: &DeckCall<'a>) -> Asked<'a> {
        Asked {
            measuring: call.measuring(),
            minimum: call.checking.contrast,
            pictures: call.checking.pictures,
        }
    }

    /// The line that says which of the shapes `filled`, given a fill by the edit that `working` is at the
    /// end of, have their look's text in low contrast with it; `None` where none has.
    ///
    /// # Errors
    /// The deck as the edit leaves it does not read.
    pub(crate) fn unread(&self, working: &Working, filled: &[String]) -> Result<Option<String>, ToolError> {
        let ids = filled
            .iter()
            .filter_map(|address| address.split_once('.')?.0.parse().ok());
        let ids: BTreeSet<u32> = ids.collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let deck = working.deck_now()?;
        let minimum = self.minimum.unwrap_or_else(|| MinContrast::of(RATIO));
        let (mut low, mut slides) = (Vec::new(), Vec::new());
        for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
            let coloured = coloured(&deck, entry, filled);
            if coloured.is_empty() {
                continue;
            }
            let only = Only {
                shapes: &coloured,
                source: LISTED,
            };
            let weigher = Weigher::new(&deck, self.measuring, minimum, self.pictures, &NeverCancel).only(only);
            let found = weigher.slide(entry).measured;
            // (a text of a drawing stands on a shape of it)
            let on_it = |low: &Contrast| low.over == OWN || filled.contains(&low.over);
            low.extend(found.into_iter().filter(|low| low.symbol.is_none() && on_it(low)));
            slides.push(entry.id);
        }
        if let Some(minimum) = self.minimum.filter(|_| !low.is_empty()) {
            let asked = ContrastAsked {
                minimum,
                before: working.deck(),
                pictures: self.pictures,
                slides: &slides,
                wide: false,
            };
            let told = named(&deck, self.measuring, asked);
            low.retain(|low| !told.contains(&low.shape));
        }
        Ok(said(&low, minimum))
    }
}

/// The shapes of `filled` on the slide `entry` whose text has its colour from a look.
fn coloured(deck: &Deck, entry: &SlideEntry, filled: &[String]) -> Vec<String> {
    let Ok(sheet) = Sheet::of(deck, &entry.part) else {
        return Vec::new();
    };
    let gave = |worn: Worn| LookWords::kept(&worn.gave)?.text?.colour;
    let shapes = sheet.shapes().into_iter().filter_map(|shape| {
        let address = format!("{}.{}", entry.id, shape.local.as_deref()?);
        (filled.contains(&address) && Worn::of(shape.element).and_then(gave).is_some()).then_some(address)
    });
    shapes.collect()
}

/// The line that says `low`, the one that reads worst by name.
fn said(low: &[Contrast], minimum: MinContrast) -> Option<String> {
    let ratio = |low: &Contrast| low.ratio.unwrap_or_default();
    let worst = low.iter().min_by(|a, b| ratio(a).total_cmp(&ratio(b)))?;
    let limit = if worst.large { minimum.large } else { minimum.text };
    let (more, of) = match low.len() - 1 {
        0 => (String::new(), String::new()),
        more => (format!(" and {more} more"), format!(" ({})", worst.shape)),
    };
    // (never rounded up to the limit it is under)
    let shown = ((ratio(worst) * 10.0).floor() / 10.0).min(limit - 0.1);
    Some(format!(
        "{}{more}: the look's text on the fill you gave has contrast {shown:.1}:1{of}, under {}; another fill, or a \
         color on the text, makes it readable",
        worst.shape,
        fixed6_trimmed(limit)
    ))
}

#[cfg(test)]
mod tests;
