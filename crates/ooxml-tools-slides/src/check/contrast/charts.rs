//! Owns: a chart's texts as contrast weighs them ([`Charts::low`]), from the chart as its drawing
//! lays it out, once a slide: the title, axis titles, axis labels, data labels and legend, each
//! held to what the chart draws beneath it at its place (the box its own part states, a bar, a
//! slice, an area, the plot area, the chart area), then to what is beneath the chart.
//!
//! - A text partly on a bar is held to all that lies behind it: its ink is cut in at most 18
//!   cells and the worst but one in ten counts, as over a picture. A white label half off a dark
//!   bar cannot be read there, which its centre alone would hide.
//! - Lines (gridlines, a series' line) do not count.
//! - A part is named as `edit_chart` counts: `label:<series>/<point>`, `legend:<n>`,
//!   `axis:<name>`; a series no read of ours names has none, and is not told.
//! - `fix` is the `edit_chart` call that makes all the text of that kind read: a colour that
//!   reads behind each of them, for the call colours them all; none where no one colour does.
//!
//! A chart made ready ([`Pieces`]: its texts and what it draws behind each, in its own frame) is
//! kept while its slide is weighed, and taken over by the version before a call where that shows
//! the same chart ([`Weigher::take_charts`]).
//!
//! Must not: lay a chart out (`ooxml_slides_render::laid_charts`), or weigh a text.

mod pieces;

use super::alike::{Alikes, Scope};
use super::{flatten, Beneath, Contrast, Layered, Shown, Text, Weigher};
use crate::charts::frame_chart_part;
use crate::checks::chart_labels::ChartLabels;
use crate::read::sheet::Shape;
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::resolve::Layer;
use ooxml_slides_render::laid_charts;
use pieces::{Piece, Pieces};
use serde_json::{json, Map, Value};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

/// A chart made ready is known by its part and its frame's size (as bits).
pub(crate) type Key = (String, u64, u64);
/// The charts of the slide weighed last, ready to weigh.
pub(crate) type Kept = HashMap<Key, Rc<Pieces>>;

/// The charts of a slide being weighed, laid out once, where asked.
pub(super) struct Charts<'w, 'd> {
    weigher: &'w Weigher<'d>,
    of: Shown<'w>,
    ready: OnceCell<HashMap<Vec<usize>, Rc<Pieces>>>,
}

impl<'w, 'd> Charts<'w, 'd> {
    pub fn new(weigher: &'w Weigher<'d>, of: Shown<'w>) -> Charts<'w, 'd> {
        Charts {
            weigher,
            of,
            ready: OnceCell::new(),
        }
    }

    /// The slide's charts by their frames' index paths: those kept, the others laid out; no
    /// other is kept from now on.
    fn ready(&self) -> HashMap<Vec<usize>, Rc<Pieces>> {
        let (deck, entry) = (self.weigher.deck, self.of.entry);
        let package = deck.package();
        let mut drawn = Vec::new();
        flatten(&self.of.slide.elements, &mut drawn);
        let sizes = drawn.iter().filter(|e| e.layer == Layer::Slide);
        let sizes: HashMap<&[usize], _> = sizes.map(|e| (e.path.as_slice(), &e.transform)).collect();
        let frames = self.of.sheet.shapes().into_iter().filter_map(|shape| {
            let part = frame_chart_part(package, &entry.part, shape.element)?;
            let size = sizes.get(shape.path.as_slice())?;
            let key = (part, size.extent_width.to_bits(), size.extent_height.to_bits());
            Some((shape.path, key))
        });
        let frames: HashMap<Vec<usize>, Key> = frames.collect();
        let mut kept = self.weigher.charts.borrow_mut();
        kept.retain(|key, _| frames.values().any(|own| own == key));
        let wanted = |path: &[usize]| frames.get(path).is_some_and(|key| !kept.contains_key(key));
        let laid = self.weigher.laid(self.of, |fitting, slide, _| {
            laid_charts(deck, entry, slide, fitting, &wanted)
        });
        for (path, chart) in laid.unwrap_or_default() {
            let Some(key) = frames.get(&path) else { continue };
            let Ok(Some(tree)) = package.tree(&key.0) else { continue };
            let ready = Pieces::of(&chart, tree.root(), self.weigher.measuring.office);
            kept.insert(key.clone(), Rc::new(ready));
        }
        let ready = |(path, key): (Vec<usize>, Key)| Some((path, Rc::clone(kept.get(&key)?)));
        frames.into_iter().filter_map(ready).collect()
    }

    /// The axes of the chart in `frame`, at `address`, whose labels do not fit.
    pub fn labels(&self, frame: &Shape<'_>, address: &str) -> Vec<ChartLabels> {
        let chart = self.ready.get_or_init(|| self.ready()).get(&frame.path);
        let of = |chart: &Rc<Pieces>| chart.labels.iter().map(|own| own.at(address)).collect();
        chart.map(of).unwrap_or_default()
    }

    /// The texts of the chart in `frame`, at `address`, below the minimum over what is `beneath`
    /// it and the `background`, alike ones as one; `None` where the chart is not laid out.
    pub fn low(
        &self,
        frame: &Shape<'_>,
        address: &str,
        beneath: &[Layered],
        background: &Beneath,
    ) -> Option<Vec<Contrast>> {
        let chart = self.ready.get_or_init(|| self.ready()).get(&frame.path)?;
        let placement = self.of.context.placement(&frame.path)?;
        let on_slide = |rect: Rect| placement.rect_on_slide(rect, (1.0, 1.0));
        let weigh = |piece: &Piece, colour: Option<&str>| {
            let area = on_slide(piece.ink);
            let text = Text {
                address: address.to_owned(),
                words: piece.words.clone(),
                runs: piece.runs(colour),
                scale: 1.0,
                own: &piece.own,
                named: "chart",
                centre: area.map(|(l, t, r, b)| ((l + r) / 2.0, (t + b) / 2.0)),
                area: &|| area,
                cells: Some(&|| piece.cells.iter().filter_map(|cell| on_slide(*cell)).collect()),
            };
            self.weigher.weigh(&text, beneath, background)
        };
        let mut alike = Alikes::default();
        for piece in &chart.texts {
            let mut found = weigh(piece, None);
            for contrast in &mut found {
                contrast.part.clone_from(&piece.part);
            }
            alike.add(piece.scope, found);
        }
        let mut found = alike.into_found();
        chart.mend(address, &mut found, &|piece, colour| {
            weigh(piece, Some(colour)).is_empty()
        });
        Some(found.into_iter().map(|(_, contrast)| contrast).collect())
    }
}

impl Pieces {
    /// Each text `found` hard to read with the call that makes it read, where there is one:
    /// `reads` says whether a text reads in a colour.
    fn mend(&self, address: &str, found: &mut [(Scope, Contrast)], reads: &dyn Fn(&Piece, &str) -> bool) {
        let mut fixes: HashMap<&'static str, Option<Value>> = HashMap::new();
        for (scope, contrast) in found.iter_mut().filter(|(_, c)| c.ratio.is_some()) {
            let Some(part) = self.texts.iter().find(|p| p.scope == *scope).map(|p| p.styled) else {
                continue;
            };
            let fix = fixes.entry(part).or_insert_with(|| {
                let all = self.texts.iter().filter(|p| p.styled == part);
                let colour = self
                    .colours
                    .iter()
                    .find(|(_, hex)| all.clone().all(|p| reads(p, hex)))?
                    .0;
                let mut style = Map::from_iter([("color".to_owned(), Value::from(colour))]);
                // (new properties of these take the application's size, not the one they inherit)
                let size = self.size(part).filter(|_| !part.contains("title"));
                if let Some(size) = size {
                    style.insert("size".to_owned(), size);
                }
                Some(json!({"action": "set_text_style", "target": address, "part": part, "style": style}))
            });
            contrast.fix.clone_from(fix);
        }
    }
}

#[cfg(test)]
mod tests;
