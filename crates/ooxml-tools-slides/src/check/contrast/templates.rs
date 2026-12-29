//! Owns: a slide's layout's and master's members as contrast finds them beneath a text
//! ([`Templates::shown`]): each with its address and its drawn box, the templates read once for
//! all the slides weighed.
//!
//! Must not: weigh a text.

use super::{drawn_bounds, drawn_what, Layered};
use crate::read::template_ids::TemplateIds;
use ooxml_fonts::OfficeTables;
use ooxml_slides::{Deck, SlideEntry};
use ooxml_slides_layout::resolve::{Element, Layer};
use ooxml_slides_layout::SheetContext;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// A deck's layouts and masters, each read the first time a slide shows it.
pub(super) struct Templates<'d> {
    deck: &'d Deck,
    office: &'d Arc<OfficeTables>,
    ids: TemplateIds<'d>,
    contexts: RefCell<HashMap<String, Option<Rc<SheetContext<'d>>>>>,
}

impl<'d> Templates<'d> {
    pub fn new(deck: &'d Deck, office: &'d Arc<OfficeTables>) -> Templates<'d> {
        Templates {
            deck,
            office,
            ids: TemplateIds::new(deck),
            contexts: RefCell::default(),
        }
    }

    /// The layout's and master's members the slide `entry` shows, back to front (master first), each
    /// with its address (`L2.5`, `M0.7`) and its drawn box.
    pub fn shown(&self, entry: &SlideEntry, drawn: &[&Element]) -> Vec<Layered> {
        drawn
            .iter()
            .filter(|e| matches!(e.layer, Layer::Layout | Layer::Master))
            .filter_map(|e| {
                let of = self.ids.of(entry, e.layer)?;
                let context = self.context(&of.part)?;
                Some(Layered {
                    address: self.ids.address(entry, e.layer, &e.path)?,
                    bounds: drawn_bounds(&context, &e.path),
                    what: drawn_what(e, &context, &of.part),
                })
            })
            .collect()
    }

    /// The layout or master `part` read; `None` where it cannot be.
    fn context(&self, part: &str) -> Option<Rc<SheetContext<'d>>> {
        let mut kept = self.contexts.borrow_mut();
        let context = kept.entry(part.to_owned()).or_insert_with(|| {
            let context = SheetContext::new(self.deck, self.office, part).ok()??;
            Some(Rc::new(context))
        });
        context.clone()
    }
}
