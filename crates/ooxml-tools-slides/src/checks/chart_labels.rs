//! Owns: the axes of a slide's charts whose names or numbers do not fit, as the checks tell them
//! (`chart_labels`, decision chart-labels-told-2026-12-27): how many PowerPoint turns, cuts, leaves
//! out or lays over each other, and the size of the chart at which all stand level and whole.
//! A check tells every chart's; a changing call those of the charts it touched, but for what was so
//! before it.
//!
//! Must not: lay a chart out (`ooxml_slides_render::laid_charts`), or reckon what fits (the layout
//! notes it: `ooxml_chart::layout::Crowded`).

use super::{Before, Measuring};
use crate::charts::frame_chart_part;
use crate::check::contrast::Shown;
use crate::read::sheet::{Shape, Sheet};
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_chart::data::axis_name_at;
use ooxml_chart::layout::Crowded;
use ooxml_slides::{Deck, EMU_PER_POINT};
use ooxml_slides_layout::{resolve_slide, SheetContext};
use ooxml_slides_render::laid_charts;
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::collections::HashSet;

/// The axes listed a slide; `chart_labels_left_out` counts the rest.
const PER_SLIDE: usize = 12;
const NOTE: &str = "chart_labels: names or numbers of a chart's axis that do not fit, counted as PowerPoint draws them: rotated by so many degrees, cut (or broken inside a word), skipped (left out), overlap (over each other). needs_width, needs_height: the chart's size (pt) at which all stand level and whole: ppt_set_shape w, h. Or shorter names (edit_chart rename_category)";
const WIDER: &str = ". wider_than_slide, taller_than_slide: this slide has not that room (no size told: no PowerPoint slide has): shorter names, or a new chart with its names down the side (edit_chart add, chart_type bar, or dot with orientation horizontal)";

/// One axis told: its chart's address, its name and what its labels came to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChartLabels {
    pub target: String,
    axis: &'static str,
    crowded: Crowded,
}

/// `crowded` of the chart part `root` at `target`.
pub(crate) fn of_chart(target: &str, root: &Element, crowded: &[Crowded]) -> Vec<ChartLabels> {
    let told = |found: &Crowded| ChartLabels {
        target: target.to_owned(),
        axis: found
            .axis
            .and_then(|place| axis_name_at(root, place))
            .unwrap_or("secondary"),
        crowded: found.clone(),
    };
    crowded.iter().map(told).collect()
}

/// The axes of the charts of a slide that are `wanted` (by address), laid out for it.
pub(super) fn of_slide(
    deck: &Deck,
    of: Shown<'_>,
    measuring: Measuring<'_>,
    wanted: &dyn Fn(&str) -> bool,
) -> Vec<ChartLabels> {
    let package = deck.package();
    let shapes = of.sheet.shapes();
    let framed = shapes.iter().filter_map(|shape: &Shape<'_>| {
        let address = format!("{}.{}", of.entry.id, shape.local.as_deref()?);
        let part = wanted(&address).then(|| frame_chart_part(package, &of.entry.part, shape.element))??;
        Some((&shape.path, address, part))
    });
    let framed: Vec<_> = framed.collect();
    if framed.is_empty() {
        return Vec::new();
    }
    let paths: HashSet<&[usize]> = framed.iter().map(|(path, ..)| path.as_slice()).collect();
    let fonts = measuring.measure(deck);
    let fitting = measuring.fitting(deck, of.entry, &fonts);
    let laid = laid_charts(deck, of.entry, of.slide, &fitting, &|path| paths.contains(path)).unwrap_or_default();
    let told = framed.iter().filter_map(|(path, address, part)| {
        let crowded = &laid.get(*path)?.laid.crowded;
        let tree = package.tree(part).ok()??;
        Some(of_chart(address, tree.root(), crowded))
    });
    told.flatten().collect()
}

/// `found`, but for what the same charts of the deck `before` the call showed already; it is read
/// only where there is anything to compare.
pub(super) fn new_since(
    found: Vec<ChartLabels>,
    before: Option<Before<'_>>,
    measuring: Measuring<'_>,
) -> Vec<ChartLabels> {
    let Some(before) = before.filter(|_| !found.is_empty()).and_then(|read| read()) else {
        return found;
    };
    let charts: HashSet<String> = found.iter().map(|told| told.target.clone()).collect();
    let then = || {
        let entry = before.slide(super::slide_id_of(charts.iter().next()?)?)?;
        let slide = resolve_slide(&before, measuring.office, entry).ok()??;
        let context = SheetContext::new(&before, measuring.office, &entry.part).ok()??;
        let sheet = Sheet::of(&before, &entry.part).ok()?;
        let of = Shown {
            entry,
            slide: &slide,
            context: &context,
            sheet: &sheet,
        };
        // (the memos kept across versions are the newest's)
        let measuring = Measuring {
            layouts: None,
            ..measuring
        };
        Some(of_slide(&before, of, measuring, &|address| charts.contains(address)))
    };
    let then = then().unwrap_or_default();
    found.into_iter().filter(|told| !then.contains(told)).collect()
}

/// The axes gathered over the slides.
#[derive(Default)]
pub(crate) struct Told {
    entries: Vec<Value>,
    left_out: usize,
    wider: bool,
}

impl Told {
    /// A slide's `found`, the first [`PER_SLIDE`] listed; `size` is the slide's, points.
    pub fn add(&mut self, found: &[ChartLabels], size: (f64, f64)) {
        self.left_out += found.len().saturating_sub(PER_SLIDE);
        for told in found.iter().take(PER_SLIDE) {
            let entry = told.json(size);
            self.wider |= entry.contains_key("wider_than_slide") || entry.contains_key("taller_than_slide");
            self.entries.push(Value::Object(entry));
        }
    }

    /// `chart_labels` in `out`; nothing where all fit.
    pub fn into(self, out: &mut Map<String, Value>) {
        if self.entries.is_empty() {
            return;
        }
        out.insert("chart_labels".into(), Value::Array(self.entries));
        if self.left_out > 0 {
            out.insert("chart_labels_left_out".into(), Value::from(self.left_out));
        }
        let note = format!("{NOTE}{}", if self.wider { WIDER } else { "" });
        out.insert("chart_labels_note".into(), Value::from(note));
    }
}

/// `deck`'s slide size, points.
#[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
pub(crate) fn slide_size(deck: &Deck) -> (f64, f64) {
    let (width, height) = deck.size();
    (width as f64 / EMU_PER_POINT, height as f64 / EMU_PER_POINT)
}

/// A whole number as one, any other as it is.
fn number(value: f64) -> Value {
    fixed6_trimmed(value)
        .parse::<i64>()
        .map_or_else(|_| Value::from(value), Value::from)
}

impl ChartLabels {
    /// The same of the chart at `target`.
    pub fn at(&self, target: &str) -> ChartLabels {
        ChartLabels {
            target: target.to_owned(),
            ..self.clone()
        }
    }

    /// The entry: each count left out where it is none.
    fn json(&self, (width, height): (f64, f64)) -> Map<String, Value> {
        let mut entry = Map::new();
        entry.insert("target".into(), Value::from(self.target.as_str()));
        entry.insert("axis".into(), Value::from(self.axis));
        let told = &self.crowded;
        if told.rotated != 0.0 {
            entry.insert("rotated".into(), number(told.rotated));
        }
        for (name, count) in [("cut", told.cut), ("skipped", told.skipped), ("overlap", told.overlap)] {
            if count > 0 {
                entry.insert(name.into(), Value::from(count));
            }
        }
        for ((needed, past), name, most, over) in [
            (
                (told.needs_width, told.too_wide),
                "needs_width",
                width,
                "wider_than_slide",
            ),
            (
                (told.needs_height, told.too_tall),
                "needs_height",
                height,
                "taller_than_slide",
            ),
        ] {
            if let Some(needed) = needed {
                entry.insert(name.into(), number(needed));
            }
            // (past the largest slide there is, no size is told)
            if past || needed.is_some_and(|needed| needed > most) {
                entry.insert(over.into(), Value::Bool(true));
            }
        }
        entry
    }
}
