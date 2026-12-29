//! Owns: the slides' shapes over a text their layout or master draws, as the collisions list them
//! ([`list`]): `shape` over the text `other` (`L2.5`, `M0.7`), and `other_box`, where its lines are and
//! no shape should be. A text under more than [`EACH`] shapes, on one slide or on many, is one entry:
//! `shape` is the first, `also` holds the next, `more` counts those not listed. They stand before the
//! other collisions: one may be of many slides, and a save lists the first only. Of a chart only what
//! it shows counts ([`charts`]).
//!
//! Must not: judge what covers a text (`ooxml_slides_layout::checks` does).

mod charts;

use super::crossed::{EACH, LISTED};
use super::pt;
use crate::read::sheet::box_pt;
use crate::read::template_ids::TemplateIds;
use ooxml_drawingml::tree::Node;
use ooxml_slides::{Deck, SlideEntry, EMU_PER_POINT};
use ooxml_slides_layout::checks::{OnTemplate, Overlap, SlideReport};
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::resolve::Layer;
use ooxml_slides_layout::{Fitting, ResolvedSlide, SheetContext};
use ooxml_slides_render::laid_charts;
use serde_json::{Map, Value};
use std::collections::HashMap;

const NOTE: &str = "other L2.5 or M0.7: text the layout or master draws on each of its slides, at other_box (pt). Move or shrink the shape, not the text";

/// A slide's shape, by address, over a text of its layout or master.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Covered {
    pub detail: Overlap,
    pub shape: String,
    slide: u32,
    layer: Layer,
    text: Vec<usize>,
    amount: i64,
    at: Rect,
}

impl Covered {
    /// The address of the text (`L2.5`, `M0.7`) in the deck of `templates`.
    pub fn other(&self, deck: &Deck, templates: &TemplateIds<'_>) -> Option<String> {
        templates.address(deck.slide(self.slide)?, self.layer, &self.text)
    }
}

/// Those that `report` holds of the slide `entry` of `deck`, resolved as `slide` and laid out by
/// `fitting`, its shapes named by `ids`.
pub(crate) fn of_slide(
    (deck, entry): (&Deck, &SlideEntry),
    (slide, context): (&ResolvedSlide, &SheetContext<'_>),
    fitting: &Fitting<'_>,
    report: &SlideReport,
    ids: &HashMap<Vec<usize>, String>,
) -> Vec<Covered> {
    if report.on_template.is_empty() {
        return Vec::new();
    }
    let chart = |on: &&OnTemplate| matches!(context.node(&on.shape), Some(Node::Frame(f)) if f.what == "chart");
    let framed: Vec<&[usize]> = report
        .on_template
        .iter()
        .filter(chart)
        .map(|on| &on.shape[..])
        .collect();
    let laid = (!framed.is_empty()).then(|| laid_charts(deck, entry, slide, fitting, &|path| framed.contains(&path)));
    let laid = laid.and_then(Result::ok).unwrap_or_default();
    let shows = |on: &OnTemplate| {
        let chart = laid.get(&on.shape).zip(context.placement(&on.shape));
        let placed = chart.and_then(|(chart, at)| Some((chart, at.drawn_bounds(None)?, at.frame?)));
        let Some((chart, (x, y, w, h), own)) = placed else {
            return true; // (one that is not laid out counts by its frame)
        };
        let (across, down) = (own.width / w, own.height / h);
        on.letters.iter().any(|(left, top, right, bottom)| {
            let (left, right) = ((left - x) * across, (right - x) * across);
            let letters = (left, (top - y) * down, right, (bottom - y) * down);
            charts::shows(chart, (own.width, own.height), letters, fitting.office)
        })
    };
    let covered = report.on_template.iter().filter(|on| shows(on)).filter_map(|on| {
        Some(Covered {
            detail: on.detail,
            shape: ids.get(&on.shape)?.clone(),
            slide: entry.id,
            layer: on.layer,
            text: on.text.clone(),
            amount: on.amount,
            at: on.at,
        })
    });
    covered.collect()
}

/// Those `covered` on the slides of `deck` and after them `collisions` into `out`, with the note where
/// there is one.
pub(super) fn list(deck: &Deck, collisions: Vec<Value>, covered: &[Covered], out: &mut Map<String, Value>) {
    let templates = TemplateIds::new(deck);
    let mut texts: Vec<(String, Overlap, Vec<&Covered>)> = Vec::new();
    for one in covered {
        let Some(other) = one.other(deck, &templates) else {
            continue;
        };
        match texts
            .iter_mut()
            .find(|(text, how, _)| *text == other && *how == one.detail)
        {
            Some((.., all)) => all.push(one),
            None => texts.push((other, one.detail, vec![one])),
        }
    }
    let entries = texts.iter().flat_map(|(other, _, all)| {
        let together = if all.len() > EACH { all.len() } else { 1 };
        all.chunks(together).filter_map(|all| entry(other, all))
    });
    out.insert("collisions".into(), entries.chain(collisions).collect());
    if !covered.is_empty() {
        out.insert("collisions_note".into(), Value::from(NOTE));
    }
}

/// The entry of the shapes `all` over the text `other`: the first is its `shape`, the amount the largest.
fn entry(other: &str, all: &[&Covered]) -> Option<Value> {
    let (first, others) = all.split_first()?;
    let mut out = Map::new();
    out.insert("detail".into(), Value::from(first.detail.name()));
    out.insert("shape".into(), Value::from(first.shape.as_str()));
    if !others.is_empty() {
        let also = others.iter().take(LISTED - 1).map(|one| one.shape.as_str());
        out.insert("also".into(), Value::from(also.collect::<Vec<_>>()));
    }
    if all.len() > LISTED {
        out.insert("more".into(), Value::from(all.len() - LISTED));
    }
    out.insert("other".into(), Value::from(other));
    let amount = all.iter().map(|one| one.amount).max()?;
    if first.detail == Overlap::Line {
        #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
        out.insert("crossing".into(), pt(amount as f64));
    } else {
        out.insert("area".into(), area(amount));
    }
    let (left, top, right, bottom) = first.at;
    #[allow(clippy::cast_possible_truncation, reason = "a slide's EMU are far below 2^52")]
    let whole = [left, top, right - left, bottom - top].map(|v| v.round_ties_even() as i64);
    out.insert("other_box".into(), box_pt(Some(whole.into())));
    Some(Value::Object(out))
}

/// An area in square points, one decimal.
pub(super) fn area(amount: i64) -> Value {
    #[allow(clippy::cast_precision_loss, reason = "far below 2^52")]
    let area = amount as f64 / (EMU_PER_POINT * EMU_PER_POINT);
    Value::from((area * 10.0).round_ties_even() / 10.0)
}
