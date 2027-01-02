//! Owns: a slide's text-size facts as the checks list them (pptx-agent 0.1's
//! `Slide.text_below` and `Slide.size_overrides`, `effective.small_text_json` and
//! `size_overrides_json`): text drawn below the application's minimum, with where its size
//! comes from in words (`describe`), and placeholders whose slide sets a size other than the
//! one their layout or master gives, with the `ppt_format_text` item that removes it.
//!
//! A table is one `small_text` entry (its cells below the table minimum, the smallest size
//! and where it comes from), as 0.1's `small_text_json` groups it.
//!
//! A slide number, date or footer whose size its layout, its master or the presentation states is no
//! text of the slide's to mend: it is told once for the deck ([`template_small_json`]), by a check and
//! after a change of the template, whose text boxes with such a field are told then too
//! ([`template_fields`]).
//!
//! Must not: resolve a size (the resolver's `ResolvedParagraph`/`RunSources`).

use super::charts::{chart_text_below, PieceSize};
use crate::minimum::TextMinimums;
use ooxml_base::pyfmt::{fixed6_trimmed, repr_str, round2};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_slides_layout::placeholder;
use ooxml_slides_layout::resolve::{Element, Kind, ResolvedSlide, TableLook};
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_slides_layout::text_chain::{Layer, Source, DEFAULT_SIZE};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

/// What holds a piece of small text.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Holder {
    /// A shape (its address is the text's).
    Shape,
    /// A table's cell: the table's address.
    Table(String),
    /// A chart's text: its part (`charts::PARTS`).
    Chart(&'static str),
}

/// One run's text drawn below the minimum (0.1's `SmallText`): `address` the shape's, the
/// cell's or the chart's.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SmallText {
    pub address: String,
    pub size: f64,
    pub source: String,
    pub holder: Holder,
    /// A slide number, date or footer whose size its template states: its type.
    pub of_template: Option<&'static str>,
}

/// `small_text` as the checks list it (0.1's `small_text_json`): a shape's text one entry per
/// size and source; a table one entry -- how many of its cells are below its minimum, the
/// smallest size and where it comes from; a chart one entry -- each part's smallest size.
pub(super) fn small_text_json(found: &[SmallText], minimums: &TextMinimums) -> Vec<Value> {
    let minimum = |kind: &str| minimums.get(kind).copied().map_or(Value::Null, Value::from);
    // (entry, its table's cells) in the order found
    let mut out: Vec<(Map<String, Value>, Vec<&str>)> = Vec::new();
    for item in found {
        if let Holder::Chart(part) = item.holder {
            let at = out
                .iter()
                .position(|(e, _)| e.get("chart").and_then(Value::as_str) == Some(item.address.as_str()));
            let at = at.unwrap_or_else(|| {
                let mut entry = Map::new();
                entry.insert("chart".into(), Value::from(item.address.as_str()));
                entry.insert("min".into(), minimum("chart"));
                entry.insert("parts".into(), Value::Array(Vec::new()));
                out.push((entry, Vec::new()));
                out.len() - 1
            });
            if let Some(Value::Array(parts)) = out.get_mut(at).and_then(|(e, _)| e.get_mut("parts")) {
                if !parts
                    .iter()
                    .any(|p| p.get("part").and_then(Value::as_str) == Some(part))
                {
                    let mut entry = Map::new();
                    entry.insert("part".into(), Value::from(part));
                    entry.insert("size".into(), Value::from(item.size));
                    entry.insert("from".into(), Value::from(item.source.as_str()));
                    parts.push(Value::Object(entry));
                }
            }
            continue;
        }
        let Holder::Table(table) = &item.holder else {
            let mut entry = Map::new();
            entry.insert("shape".into(), Value::from(item.address.as_str()));
            entry.insert("size".into(), Value::from(item.size));
            entry.insert("from".into(), Value::from(item.source.as_str()));
            out.push((entry, Vec::new()));
            continue;
        };
        let at = out
            .iter()
            .position(|(e, _)| e.get("table").and_then(Value::as_str) == Some(table.as_str()));
        let Some(at) = at else {
            let mut entry = Map::new();
            entry.insert("table".into(), Value::from(table.as_str()));
            entry.insert("cells".into(), Value::Null);
            entry.insert("size".into(), Value::from(item.size));
            entry.insert("min".into(), minimum("table"));
            entry.insert("from".into(), Value::from(item.source.as_str()));
            out.push((entry, vec![item.address.as_str()]));
            continue;
        };
        let Some((entry, cells)) = out.get_mut(at) else {
            continue;
        };
        if !cells.contains(&item.address.as_str()) {
            cells.push(&item.address);
        }
        if entry.get("size").and_then(Value::as_f64).is_some_and(|s| item.size < s) {
            entry.insert("size".into(), Value::from(item.size));
            entry.insert("from".into(), Value::from(item.source.as_str()));
        }
    }
    out.into_iter()
        .map(|(mut entry, cells)| {
            if entry.contains_key("table") {
                entry.insert("cells".into(), Value::from(cells.len()));
            }
            Value::Object(entry)
        })
        .collect()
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

/// The slide's own elements, groups looked into (0.1's `_flatten`), a group before its
/// members.
pub(super) fn flattened(slide: &ResolvedSlide) -> Vec<&Element> {
    let mut out = drawn_elements(slide);
    out.retain(|e| e.layer == ooxml_slides_layout::resolve::Layer::Slide);
    out
}

/// Every element the slide draws, its layout's and master's included, groups looked into, a
/// group before its members.
fn drawn_elements(slide: &ResolvedSlide) -> Vec<&Element> {
    fn walk<'s>(elements: &'s [Element], out: &mut Vec<&'s Element>) {
        for element in elements {
            out.push(element);
            if let Kind::Group { children, .. } = &element.kind {
                walk(children, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&slide.elements, &mut out);
    out
}

/// The smallest text the slide draws, its size in points (the stored autofit scale applied,
/// as [`drawn_size`]) and its Latin face where resolved: shapes' and table cells' runs, those
/// without ink (empty or blank), on a hidden shape, or raised or lowered (a baseline shift:
/// drawn smaller than its size says, as Word's sizes leave them out) left out. `None`: no
/// such text. What `render` sizes its image by (decision render-width-smallest-text-2026-12-06).
#[must_use]
pub fn smallest_drawn(slide: &ResolvedSlide) -> Option<(f64, Option<String>)> {
    let mut smallest: Option<(f64, Option<String>)> = None;
    for element in drawn_elements(slide).into_iter().filter(|e| !e.info.hidden) {
        let bodies: Vec<&ResolvedBody> = match &element.kind {
            Kind::Shape(look) => look.text.iter().collect(),
            Kind::Table(look) => cells("", look).into_iter().map(|(_, body)| body).collect(),
            _ => Vec::new(),
        };
        for body in bodies {
            let scale = body.properties.font_scale;
            let runs = body.paragraphs.iter().flat_map(|p| &p.runs);
            for run in runs.filter(|r| !r.text.trim().is_empty() && r.properties.baseline == 0.0) {
                let size = drawn_size(run.properties.font_size, scale);
                if size > 0.0 && smallest.as_ref().is_none_or(|(s, _)| size < *s) {
                    smallest = Some((size, run.properties.font_family.clone()));
                }
            }
        }
    }
    smallest
}

/// The slide's shapes' text: each shape's address (by path), its chain, whether it is a
/// placeholder, and its body.
fn bodies<'s>(
    slide: &'s ResolvedSlide,
    ids: &'s HashMap<Vec<usize>, String>,
) -> impl Iterator<Item = (&'s str, placeholder::Chain, bool, &'s ResolvedBody)> {
    flattened(slide).into_iter().filter_map(move |e| {
        let Kind::Shape(look) = &e.kind else {
            return None;
        };
        let id = ids.get(&e.path)?;
        Some((id.as_str(), e.chain, e.placeholder.is_some(), look.text.as_ref()?))
    })
}

/// A table's cells' text, a position a merge covers left out: each cell's address
/// (`<table>/cell1,2`) and its body.
pub(super) fn cells<'s>(id: &str, look: &'s TableLook) -> Vec<(String, &'s ResolvedBody)> {
    let mut out = Vec::new();
    for (r, row) in look.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            if cell.h_merge || cell.v_merge {
                continue;
            }
            if let Some(body) = &cell.text {
                out.push((format!("{id}/cell{r},{c}"), body));
            }
        }
    }
    out
}

/// The slide's text drawn below its kind's minimum points (`body` a shape's, `table` a
/// table cell's, `chart` a chart's, `charts` the slide's by index path with their text): one
/// entry per shape or cell, size and source, smallest first within it; a chart's per part
/// (0.1's `Slide.text_below`), in the slide's order.
pub(super) fn text_below(
    slide: &ResolvedSlide,
    ids: &HashMap<Vec<usize>, String>,
    names: &Names<'_>,
    minimums: &TextMinimums,
    charts: &[(Vec<usize>, String, Vec<PieceSize>)],
) -> Vec<SmallText> {
    let mut out = Vec::new();
    let mut texts: Vec<Text<'_>> = Vec::new();
    for element in flattened(slide) {
        let Some(id) = ids.get(&element.path) else {
            continue;
        };
        match &element.kind {
            Kind::Shape(look) => {
                if let (Some(minimum), Some(body)) = (minimums.get("body"), look.text.as_ref()) {
                    let kind = element.placeholder.as_ref().and_then(|(kind, _)| furniture(kind));
                    texts.push((None, id.clone(), (element.chain, kind), body, *minimum));
                }
            }
            Kind::Table(look) => {
                if let Some(minimum) = minimums.get("table") {
                    texts.extend(cells(id, look).into_iter().map(|(cell, body)| {
                        (
                            Some(id.as_str()),
                            cell,
                            (placeholder::Chain::default(), None),
                            body,
                            *minimum,
                        )
                    }));
                }
            }
            _ => {
                let chart = charts.iter().find(|(path, _, _)| *path == element.path);
                if let (Some(minimum), Some((_, address, pieces))) = (minimums.get("chart"), chart) {
                    flush(&mut texts, &mut out, names);
                    out.extend(
                        chart_text_below(pieces.clone(), *minimum)
                            .into_iter()
                            .map(|p| SmallText {
                                address: address.clone(),
                                size: p.size,
                                source: p.source,
                                holder: Holder::Chart(p.part),
                                of_template: None,
                            }),
                    );
                }
            }
        }
    }
    flush(&mut texts, &mut out, names);
    out
}

/// The type of a slide number, date or footer, which a slide shows as its template has it.
fn furniture(kind: &str) -> Option<&'static str> {
    ["sldNum", "dt", "ftr"].into_iter().find(|own| *own == kind)
}

/// A text to measure: its table (a cell's), its address, its placeholder chain and, of a slide
/// number, date or footer, its type, its body and its kind's minimum.
type Text<'s> = (
    Option<&'s str>,
    String,
    (placeholder::Chain, Option<&'static str>),
    &'s ResolvedBody,
    f64,
);

/// The texts gathered so far, measured into `out` (in their order) and taken out.
fn flush(texts: &mut Vec<Text<'_>>, out: &mut Vec<SmallText>, names: &Names<'_>) {
    for (table, id, (chain, kind), body, minimum) in texts.drain(..) {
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
                    None => format!("PowerPoint's default {} pt", fixed6_trimmed(DEFAULT_SIZE)),
                };
                if scale != 1.0 {
                    source = format!(
                        "{source} at {}% autofit",
                        fixed6_trimmed((scale * 100.0).round_ties_even())
                    );
                }
                let inherited = matches!(
                    run.sources.size,
                    Some(Source::Layer(
                        Layer::Layout | Layer::Master | Layer::MasterText(_) | Layer::DefaultTextStyle,
                        _
                    ))
                );
                if !found.iter().any(|f| f.size == size && f.source == source) {
                    found.push(SmallText {
                        address: id.clone(),
                        size,
                        source,
                        holder: table.map_or(Holder::Shape, |t| Holder::Table(t.to_owned())),
                        // (one shrunk to fit is its slide's)
                        of_template: kind.filter(|_| inherited && scale == 1.0),
                    });
                }
            }
        }
        found.sort_by(|a, b| a.size.total_cmp(&b.size));
        out.extend(found);
    }
}

/// The slide numbers and dates in text boxes of the slide's layout and master, below the `minimum` of
/// a shape's text: what its template draws of them beside its placeholders, as a change of the
/// template tells it.
pub(super) fn template_fields(slide: &ResolvedSlide, names: &Names<'_>, minimum: f64) -> Vec<SmallText> {
    use ooxml_slides_layout::resolve::Layer as From;
    let mut out: Vec<SmallText> = Vec::new();
    for element in drawn_elements(slide) {
        let layer = match element.layer {
            From::Layout => Layer::Layout,
            From::Master => Layer::Master,
            _ => continue,
        };
        let Kind::Shape(look) = &element.kind else { continue };
        let Some(body) = look.text.as_ref().filter(|_| !element.info.hidden) else {
            continue;
        };
        for run in body.paragraphs.iter().flat_map(|paragraph| &paragraph.runs) {
            let kind = match run.field_type.as_deref() {
                Some("slidenum") => "sldNum",
                Some(field) if field.starts_with("datetime") => "dt",
                _ => continue,
            };
            let size = drawn_size(run.properties.font_size, body.properties.font_scale);
            if size >= minimum {
                continue;
            }
            let (sheet, _) = names.sheet(layer, None).unwrap_or_default();
            out.push(SmallText {
                address: String::new(),
                size,
                source: format!("{sheet} text box"),
                holder: Holder::Shape,
                of_template: Some(kind),
            });
        }
    }
    out
}

/// The small text of the template on each slide, by its number, as the checks list it: an entry a
/// type, size and source, for all of the slides that show it.
pub(super) fn template_small_json(found: &[(usize, SmallText)]) -> Vec<Value> {
    /// The most slides an entry lists.
    const SLIDES: usize = 12;
    let mut out: Vec<(&SmallText, Vec<usize>)> = Vec::new();
    for (slide, text) in found {
        let same = |(one, _): &&mut (&SmallText, Vec<usize>)| {
            one.of_template == text.of_template && one.size == text.size && one.source == text.source
        };
        match out.iter_mut().find(same) {
            Some((_, slides)) if slides.last() == Some(slide) => {}
            Some((_, slides)) => slides.push(*slide),
            None => out.push((text, vec![*slide])),
        }
    }
    let entry = |(text, mut slides): (&SmallText, Vec<usize>)| {
        let mut entry = Map::new();
        entry.insert("type".into(), Value::from(text.of_template));
        entry.insert("size".into(), Value::from(text.size));
        entry.insert("from".into(), Value::from(text.source.as_str()));
        let more = slides.len().saturating_sub(SLIDES);
        slides.truncate(SLIDES);
        entry.insert("slides".into(), Value::from(slides));
        if more > 0 {
            entry.insert("more_slides".into(), Value::from(more));
        }
        Value::Object(entry)
    };
    out.into_iter().map(entry).collect()
}

/// The slide's placeholders whose text states a size other than the one their layout or
/// master gives: one per shape and level (0.1's `effective.size_overrides`).
pub(super) fn size_overrides(slide: &ResolvedSlide, ids: &HashMap<Vec<usize>, String>) -> Vec<SizeOverride> {
    let mut out = Vec::new();
    for (id, _, is_placeholder, body) in bodies(slide, ids) {
        if !is_placeholder {
            continue;
        }
        let found = overrides_of(body);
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

/// A placeholder body's text the slide sizes other than its layout or master: the sizes set
/// (two decimals, each once) by (level, the layout's size's bits), as the key sorts them
/// (0.1's `effective.size_overrides` of one shape).
pub(crate) fn overrides_of(body: &ResolvedBody) -> BTreeMap<(i64, u64), Vec<f64>> {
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
                Some(Source::Run | Source::Paragraph | Source::Layer(Layer::ListStyle, _)) => run.properties.font_size,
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
    found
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
