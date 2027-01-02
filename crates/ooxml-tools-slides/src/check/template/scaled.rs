//! Owns: how a cell's or a shape's fill stands to the scales it keeps ([`Kept`],
//! `ooxml_slides::kept_scales`): one of a step whose value it says follows its scale ([`OfScale::Step`])
//! and departs from nothing; one of a step that is not its value's ([`OfScale::Other`]) does, and is
//! told with the scale's name; and how many follow each scale ([`Followed`]).
//!
//! A value is the whole text, else one written in it by reference and still there (a tile's name and
//! its score).
//!
//! Must not: read a scale's steps (the session's reading, handed in with the call), or change one.

use super::put_slides;
use crate::call::DeckCall;
use crate::scales::values_written;
use crate::text::Found;
use ooxml_numfmt::{Locale, EN_US};
use ooxml_slides::kept_scales::scales_of;
use ooxml_slides::provenance::Cell;
use ooxml_slides::Deck;
use ooxml_tools::scales::{KeptScale, ReadsScale};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};
use std::cell::OnceCell;
use std::collections::BTreeSet;

/// What the check reads a deck's scales with: the session's reading, and the locale its values are in.
#[derive(Clone, Copy)]
pub(in crate::check) struct Scales<'a> {
    pub(in crate::check) reads: Option<ReadsScale>,
    pub(in crate::check) locale: &'a Locale,
}

impl<'a> Scales<'a> {
    /// As `call` reads them.
    pub(in crate::check) fn of(call: &DeckCall<'a>) -> Scales<'a> {
        Scales {
            reads: call.checking.scales,
            locale: call.sources.locale.unwrap_or(&EN_US),
        }
    }
}

/// How a fill stands to the scales kept where it is.
pub(super) enum OfScale {
    /// None of them has it.
    None,
    /// The step of the scale so named that the value is in.
    Step(String),
    /// A step of the scale so named, and not the value's.
    Other(String),
}

/// The scales a shape, or a table for its cells, keeps.
pub(super) struct Kept<'a> {
    scales: Vec<Box<dyn KeptScale>>,
    locale: &'a Locale,
    shape: &'a Element,
    /// The values written in its texts by reference, read where a whole text is none.
    written: OnceCell<Vec<(Option<Cell>, String)>>,
}

impl<'a> Kept<'a> {
    pub(super) fn of(shape: &'a Element, with: Scales<'a>) -> Kept<'a> {
        let read = |reads: ReadsScale| scales_of(shape).iter().filter_map(reads).collect();
        Kept {
            scales: with.reads.map(read).unwrap_or_default(),
            locale: with.locale,
            shape,
            written: OnceCell::new(),
        }
    }

    /// How the fill of these `words` (`fill #F4B6B6`) stands to them where it is: `cell` of the table,
    /// else the shape itself, which is `found` in `deck`.
    pub(super) fn stands(&self, words: &str, cell: Option<Cell>, (deck, found): (&Deck, &Found)) -> OfScale {
        let Some(hex) = words.strip_prefix("fill #") else {
            return OfScale::None;
        };
        let giving: Vec<&dyn KeptScale> = self.scales.iter().map(|s| &**s).filter(|s| s.gives(hex)).collect();
        // (the newest first)
        let Some(newest) = giving.last() else {
            return OfScale::None;
        };
        let fits = |text: &str| giving.iter().rev().find(|scale| scale.fits(text, hex, self.locale));
        let whole = crate::text::facts::text_in(self.shape, cell).unwrap_or_default();
        let fitting = fits(whole.trim()).or_else(|| {
            let written = self.written.get_or_init(|| values_written(deck, found, self.shape));
            let mut here = written.iter().filter(|(at, _)| *at == cell);
            here.find_map(|(_, text)| fits(text))
        });
        match fitting {
            Some(scale) => OfScale::Step(scale.name().to_owned()),
            None => OfScale::Other(newest.name().to_owned()),
        }
    }
}

/// What follows one scale.
struct One {
    scale: String,
    cells: usize,
    shapes: usize,
    slides: BTreeSet<usize>,
}

/// What follows each scale, in the order met.
#[derive(Default)]
pub(super) struct Followed(Vec<One>);

impl Followed {
    /// A cell of a table on `slide`, or a shape there, follows `scale`.
    pub(super) fn add(&mut self, scale: String, slide: usize, cell: bool) {
        let at = self.0.iter().position(|one| one.scale == scale).unwrap_or(self.0.len());
        if at == self.0.len() {
            self.0.push(One {
                scale,
                cells: 0,
                shapes: 0,
                slides: BTreeSet::new(),
            });
        }
        let Some(one) = self.0.get_mut(at) else { return };
        *(if cell { &mut one.cells } else { &mut one.shapes }) += 1;
        one.slides.insert(slide);
    }

    /// An entry a scale: its name, how many cells and shapes, and their slides.
    pub(super) fn told(self) -> Vec<Value> {
        let told = self.0.into_iter().map(|one| {
            let mut out = Map::new();
            out.insert("scale".into(), json!(one.scale));
            for (name, count) in [("cells", one.cells), ("shapes", one.shapes)] {
                if count > 0 {
                    out.insert(name.into(), json!(count));
                }
            }
            put_slides(&mut out, one.slides.into_iter().collect());
            Value::Object(out)
        });
        told.collect()
    }
}
