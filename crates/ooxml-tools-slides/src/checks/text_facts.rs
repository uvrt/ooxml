//! Owns: a slide's text-size facts as the checks list them (pptx-agent 0.1's
//! `Slide.text_below` and `Slide.size_overrides`, `effective.small_text_json` and
//! `size_overrides_json`): text drawn below the application's minimum, with where its size
//! comes from in words (`describe`), and placeholders whose slide sets a size other than the
//! one their layout or master gives, with the `ppt_format_text` item that removes it.
//!
//! Shapes' text only: a table's cells and a chart's text are listed once those slides are
//! served (their checks wait).
//!
//! Must not: resolve a size (the resolver's `ResolvedParagraph`/`RunSources`).

use ooxml_base::pyfmt::{g, repr_str, round2};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_slides_layout::placeholder;
use ooxml_slides_layout::resolve::{Kind, ResolvedSlide};
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_slides_layout::text_chain::{Layer, Source};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

/// PowerPoint's size where nothing states one.
const DEFAULT_SIZE: f64 = 18.0;

/// One run's text drawn below the minimum (0.1's `SmallText` of a shape).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SmallText {
    pub shape: String,
    pub size: f64,
    pub source: String,
}

impl SmallText {
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("shape".into(), Value::from(self.shape.as_str()));
        out.insert("size".into(), Value::from(self.size));
        out.insert("from".into(), Value::from(self.source.as_str()));
        Value::Object(out)
    }
}

/// One level of a placeholder whose slide sets other sizes than its layout gives (0.1's
/// `SizeOverride`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SizeOverride {
    pub shape: String,
    pub level: i64,
    /// Largest first.
    pub set: Vec<f64>,
    pub layout: f64,
}

/// The names a source is described with: the slide's layout and master, by part.
pub(super) struct Names<'d> {
    deck: &'d Deck,
    entry: &'d SlideEntry,
}

impl<'d> Names<'d> {
    pub fn new(deck: &'d Deck, entry: &'d SlideEntry) -> Names<'d> {
        Names { deck, entry }
    }

    /// `layout 'Title and Content'`, or `the layout's` where it has no name; with the type of
    /// its placeholder at `index` among its shapes.
    fn sheet(&self, layer: Layer, index: Option<usize>) -> Option<(String, Option<String>)> {
        let (sheet, kind) = match layer {
            Layer::Layout => (
                self.deck.layout(self.entry.layout.as_deref()?).ok()??.sheet.clone(),
                "layout",
            ),
            _ => (
                self.deck.master(self.entry.master.as_deref()?).ok()??.sheet.clone(),
                "master",
            ),
        };
        let named = match sheet.name.as_deref().filter(|n| !n.is_empty()) {
            Some(name) => format!("{kind} {}", repr_str(name)),
            None => format!("the {kind}'s"),
        };
        let placeholder_type = index
            .and_then(|i| sheet.shapes.get(i))
            .and_then(placeholder::of)
            .and_then(|ph| ph.kind.clone());
        Some((named, placeholder_type))
    }

    /// Where a run's size comes from, in words (0.1's `describe`), for a shape on the slide
    /// whose placeholder chain is `chain`.
    fn describe(&self, source: Source, chain: placeholder::Chain) -> String {
        let (layer, level) = match source {
            Source::Run => return "the run".into(),
            Source::Paragraph => return "the paragraph".into(),
            Source::Layer(layer, level) => (layer, level),
        };
        let suffix = if level == 0 {
            String::new()
        } else {
            format!(", level {}", level + 1)
        };
        match layer {
            Layer::ListStyle | Layer::FontRef | Layer::TableStyle => format!("the shape's list style{suffix}"),
            Layer::DefaultTextStyle => format!("the presentation's default text style{suffix}"),
            Layer::MasterText(style) => match self.sheet(layer, None) {
                Some((named, _)) => format!("{named} {}{suffix}", style.name()),
                None => format!("the master's {}{suffix}", style.name()),
            },
            Layer::Layout | Layer::Master => {
                let index = if layer == Layer::Layout {
                    chain.layout
                } else {
                    chain.master
                };
                let (named, kind) = self
                    .sheet(layer, index)
                    .unwrap_or_else(|| (format!("the {}'s", layer.name()), None));
                format!("{named} {} placeholder{suffix}", kind.as_deref().unwrap_or("content"))
            }
        }
    }
}

/// A run's size as drawn, points: stated (else 18), the stored autofit scale applied, two
/// decimals (0.1's `effective.size`).
fn drawn_size(stated: Option<f64>, scale: f64) -> f64 {
    round2(stated.unwrap_or(DEFAULT_SIZE) * scale)
}

/// The slide's shapes' text: each shape's address (by path), its chain, whether it is a
/// placeholder, and its body.
fn bodies<'s>(
    slide: &'s ResolvedSlide,
    ids: &'s HashMap<Vec<usize>, String>,
) -> impl Iterator<Item = (&'s str, placeholder::Chain, bool, &'s ResolvedBody)> {
    slide
        .elements
        .iter()
        .filter(|e| e.layer == ooxml_slides_layout::resolve::Layer::Slide)
        .filter_map(move |e| {
            let Kind::Shape(look) = &e.kind else {
                return None;
            };
            let id = ids.get(&e.path)?;
            Some((id.as_str(), e.chain, e.placeholder.is_some(), look.text.as_ref()?))
        })
}

/// The slide's shapes' text drawn below `minimum` points: one entry per shape, size and
/// source, smallest first within a shape (0.1's `effective.text_below`).
pub(super) fn text_below(
    slide: &ResolvedSlide,
    ids: &HashMap<Vec<usize>, String>,
    names: &Names<'_>,
    minimum: f64,
) -> Vec<SmallText> {
    let mut out = Vec::new();
    for (id, chain, _, body) in bodies(slide, ids) {
        let scale = body.properties.font_scale;
        let mut found: Vec<SmallText> = Vec::new();
        for paragraph in &body.paragraphs {
            for run in &paragraph.runs {
                if run.text.trim().is_empty() {
                    continue;
                }
                let size = drawn_size(run.properties.font_size, scale);
                if size >= minimum {
                    continue;
                }
                let mut source = match run.sources.size {
                    Some(source) => names.describe(source, chain),
                    None => format!("PowerPoint's default {} pt", g(DEFAULT_SIZE)),
                };
                if scale != 1.0 {
                    source = format!("{source} at {}% autofit", g((scale * 100.0).round_ties_even()));
                }
                if !found.iter().any(|f| f.size == size && f.source == source) {
                    found.push(SmallText {
                        shape: id.to_owned(),
                        size,
                        source,
                    });
                }
            }
        }
        found.sort_by(|a, b| a.size.total_cmp(&b.size));
        out.extend(found);
    }
    out
}

/// The slide's placeholders whose text states a size other than the one their layout or
/// master gives: one per shape and level (0.1's `effective.size_overrides`).
pub(super) fn size_overrides(slide: &ResolvedSlide, ids: &HashMap<Vec<usize>, String>) -> Vec<SizeOverride> {
    let mut out = Vec::new();
    for (id, _, is_placeholder, body) in bodies(slide, ids) {
        if !is_placeholder {
            continue;
        }
        // (level, the layout's size's bits) -> the sizes set, as the key sorts them
        let mut found: BTreeMap<(i64, u64), Vec<f64>> = BTreeMap::new();
        for paragraph in &body.paragraphs {
            let Some(layout) = paragraph.template_size else {
                continue;
            };
            for run in &paragraph.runs {
                if run.text.trim().is_empty() {
                    continue;
                }
                let stated = match run.sources.size {
                    Some(Source::Run | Source::Paragraph | Source::Layer(Layer::ListStyle, _)) => {
                        run.properties.font_size
                    }
                    _ => None,
                };
                let Some(stated) = stated else {
                    continue;
                };
                if round2(stated) != round2(layout) {
                    let level = paragraph.properties.level.clamp(0, 8);
                    let sizes = found.entry((level, layout.to_bits())).or_default();
                    if !sizes.contains(&round2(stated)) {
                        sizes.push(round2(stated));
                    }
                }
            }
        }
        let mut entries: Vec<((i64, u64), Vec<f64>)> = found.into_iter().collect();
        // sorted as Python sorts (level, layout): the layout by value, not by bits
        entries.sort_by(|a, b| {
            a.0 .0
                .cmp(&b.0 .0)
                .then(f64::from_bits(a.0 .1).total_cmp(&f64::from_bits(b.0 .1)))
        });
        for ((level, layout), mut set) in entries {
            set.sort_by(|a, b| b.total_cmp(a));
            out.push(SizeOverride {
                shape: id.to_owned(),
                level,
                set,
                layout: f64::from_bits(layout),
            });
        }
    }
    out
}

/// Points as 0.1 writes them in a reply: a whole number as an integer.
fn points_json(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

fn set_json(set: &[f64]) -> Value {
    match set {
        [one] => points_json(*one),
        many => Value::from(many.iter().map(|s| points_json(*s)).collect::<Vec<_>>()),
    }
}

/// `overrides` as the checks list them: one entry per shape, its sizes set and the layout's
/// (or per level, where its levels take different layout sizes), with its fix (0.1's
/// `size_overrides_json`).
pub(super) fn size_overrides_json(found: &[SizeOverride]) -> Vec<Value> {
    let mut by_shape: Vec<(&str, Vec<&SizeOverride>)> = Vec::new();
    for item in found {
        match by_shape.iter_mut().find(|(s, _)| *s == item.shape) {
            Some((_, items)) => items.push(item),
            None => by_shape.push((&item.shape, vec![item])),
        }
    }
    let mut out = Vec::new();
    for (address, items) in by_shape {
        let mut entry = Map::new();
        entry.insert("shape".into(), Value::from(address));
        entry.insert("overrides".into(), Value::from("size"));
        let first = items.first().map_or(0.0, |i| i.layout);
        if items.iter().all(|i| i.layout == first) {
            let mut sizes: Vec<f64> = Vec::new();
            for size in items.iter().flat_map(|i| i.set.iter()) {
                if !sizes.contains(size) {
                    sizes.push(*size);
                }
            }
            sizes.sort_by(|a, b| b.total_cmp(a));
            entry.insert("set".into(), set_json(&sizes));
            entry.insert("layout".into(), points_json(first));
        } else {
            let levels = items
                .iter()
                .map(|i| {
                    let mut level = Map::new();
                    level.insert("level".into(), Value::from(i.level));
                    level.insert("set".into(), set_json(&i.set));
                    level.insert("layout".into(), points_json(i.layout));
                    Value::Object(level)
                })
                .collect::<Vec<_>>();
            entry.insert("levels".into(), Value::from(levels));
        }
        let mut fix = Map::new();
        fix.insert("target".into(), Value::from(address));
        fix.insert("size".into(), Value::from(0));
        entry.insert("fix".into(), Value::Object(fix));
        out.push(Value::Object(entry));
    }
    out
}
