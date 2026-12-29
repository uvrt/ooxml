//! Owns: the addresses of what a slide shows from its layout and its master (`L2.5`, `M0.7`;
//! [`TemplateIds`]), each layout and master read once.
//!
//! Must not: resolve a member, or say what it is.

use crate::read::sheet::Sheet;
use ooxml_slides::{Deck, SlideEntry, Template};
use ooxml_slides_layout::resolve::Layer;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;

/// A deck's layouts and masters with their members' addresses, each read the first time it is asked for.
pub(crate) struct TemplateIds<'d> {
    deck: &'d Deck,
    /// The layouts, then the masters.
    listed: OnceCell<[Vec<Template>; 2]>,
    /// By part, each member's by its index path.
    addresses: RefCell<HashMap<String, HashMap<Vec<usize>, String>>>,
}

impl<'d> TemplateIds<'d> {
    pub fn new(deck: &'d Deck) -> TemplateIds<'d> {
        TemplateIds {
            deck,
            listed: OnceCell::new(),
            addresses: RefCell::default(),
        }
    }

    /// The layout or the master, as `layer` says, of the slide `entry`.
    pub fn of(&self, entry: &SlideEntry, layer: Layer) -> Option<&Template> {
        let [layouts, masters] = self.listed.get_or_init(|| {
            [
                self.deck.layouts().unwrap_or_default(),
                self.deck.masters().unwrap_or_default(),
            ]
        });
        let layout = layouts.iter().find(|l| Some(&l.part) == entry.layout.as_ref())?;
        match layer {
            Layer::Layout => Some(layout),
            Layer::Master => masters.iter().find(|m| Some(&m.part) == layout.master.as_ref()),
            Layer::Slide | Layer::Notes => None,
        }
    }

    /// The address of the member at index `path` of the layout or master of the slide `entry`.
    pub fn address(&self, entry: &SlideEntry, layer: Layer, path: &[usize]) -> Option<String> {
        let of = self.of(entry, layer)?;
        let mut kept = self.addresses.borrow_mut();
        let read = || Sheet::of(self.deck, &of.part).map(|sheet| sheet.addresses(&of.key));
        let addresses = kept
            .entry(of.part.clone())
            .or_insert_with(|| read().unwrap_or_default());
        addresses.get(path).cloned()
    }
}
