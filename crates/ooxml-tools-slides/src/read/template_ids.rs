//! Owns: the addresses of what a slide shows from its layout and its master (`L2.5`, `M0.7`;
//! [`TemplateIds`]), each layout and master read once.
//!
//! Must not: resolve a member, or say what it is.

use crate::read::sheet::Sheet;
use ooxml_slides::{Deck, SlideEntry, Template};
use ooxml_slides_layout::resolve::Layer;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// The local ids of a part's members, by index path.
type Locals = HashMap<Vec<usize>, String>;

/// A deck's layouts and masters with their members' ids, each read the first time it is asked for.
pub(crate) struct TemplateIds<'d> {
    deck: &'d Deck,
    /// The layouts, then the masters.
    listed: OnceCell<[Vec<Template>; 2]>,
    locals: RefCell<HashMap<String, Rc<Locals>>>,
}

impl<'d> TemplateIds<'d> {
    pub fn new(deck: &'d Deck) -> TemplateIds<'d> {
        TemplateIds {
            deck,
            listed: OnceCell::new(),
            locals: RefCell::default(),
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
        Some(format!("{}.{}", of.key, self.locals(&of.part).get(path)?))
    }

    fn locals(&self, part: &str) -> Rc<Locals> {
        let read = || {
            let sheet = Sheet::of(self.deck, part).ok()?;
            let shapes = sheet.shapes().into_iter();
            Some(shapes.filter_map(|s| Some((s.path.clone(), s.local?))).collect())
        };
        let mut kept = self.locals.borrow_mut();
        let locals = kept.entry(part.to_owned());
        Rc::clone(locals.or_insert_with(|| Rc::new(read().unwrap_or_default())))
    }
}
