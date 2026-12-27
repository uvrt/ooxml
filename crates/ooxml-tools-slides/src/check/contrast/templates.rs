//! Owns: a slide's layout's and master's members as contrast finds them beneath a text
//! ([`Templates::shown`]): each with its address and its drawn box, the templates read once for
//! all the slides weighed.
//!
//! Must not: weigh a text.

use super::{drawn_bounds, drawn_what, Layered};
use crate::read::sheet::Sheet;
use ooxml_fonts::OfficeTables;
use ooxml_slides::{Deck, SlideEntry, Template};
use ooxml_slides_layout::resolve::{Element, Layer};
use ooxml_slides_layout::SheetContext;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// A layout or master read: its members' local ids by index path, and its context.
struct Read<'d> {
    locals: HashMap<Vec<usize>, String>,
    context: SheetContext<'d>,
}

/// A deck's layouts and masters, each read the first time a slide shows it.
pub(super) struct Templates<'d> {
    deck: &'d Deck,
    office: &'d Arc<OfficeTables>,
    /// The layouts, then the masters.
    listed: OnceCell<(Vec<Template>, Vec<Template>)>,
    read: RefCell<HashMap<String, Option<Rc<Read<'d>>>>>,
}

impl<'d> Templates<'d> {
    pub fn new(deck: &'d Deck, office: &'d Arc<OfficeTables>) -> Templates<'d> {
        Templates {
            deck,
            office,
            listed: OnceCell::new(),
            read: RefCell::default(),
        }
    }

    /// The layout's and master's members the slide `entry` shows, back to front (master first), each
    /// with its address (`L2.5`, `M0.7`) and its drawn box.
    pub fn shown(&self, entry: &SlideEntry, drawn: &[&Element]) -> Vec<Layered> {
        let template = |e: &&&Element| matches!(e.layer, Layer::Layout | Layer::Master);
        if !drawn.iter().any(|e| template(&e)) {
            return Vec::new();
        }
        let (layouts, masters) = self.listed.get_or_init(|| {
            (
                self.deck.layouts().unwrap_or_default(),
                self.deck.masters().unwrap_or_default(),
            )
        });
        let layout = layouts.iter().find(|l| Some(&l.part) == entry.layout.as_ref());
        let master = layout
            .and_then(|l| l.master.as_ref())
            .and_then(|part| masters.iter().find(|m| &m.part == part));
        drawn
            .iter()
            .filter(template)
            .filter_map(|e| {
                let of = if e.layer == Layer::Layout { layout } else { master }?;
                let read = self.read(&of.part)?;
                Some(Layered {
                    address: format!("{}.{}", of.key, read.locals.get(&e.path)?),
                    bounds: drawn_bounds(&read.context, &e.path),
                    what: drawn_what(e, &read.context, &of.part),
                })
            })
            .collect()
    }

    /// The layout or master `part` read; `None` where it cannot be.
    fn read(&self, part: &str) -> Option<Rc<Read<'d>>> {
        if let Some(read) = self.read.borrow().get(part) {
            return read.clone();
        }
        let read = || {
            let sheet = Sheet::of(self.deck, part).ok()?;
            let context = SheetContext::new(self.deck, self.office, part).ok()??;
            let shapes = sheet.shapes().into_iter();
            let locals = shapes.filter_map(|s| Some((s.path.clone(), s.local?))).collect();
            Some(Rc::new(Read { locals, context }))
        };
        let read = read();
        self.read.borrow_mut().insert(part.to_owned(), read.clone());
        read
    }
}
