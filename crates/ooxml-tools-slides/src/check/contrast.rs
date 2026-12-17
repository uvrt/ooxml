//! Owns: `check`'s `contrast` on a deck (pptx-agent 0.1's `Slide.contrast` and
//! `contrast_json`, round 60's R144): each shape's text drawn in low contrast with what is
//! behind it, lowest first ([`slide_contrast`]):
//! - the colour each run is drawn in, with where it comes from (the resolver's text chain,
//!   as the reads name it: [`crate::read::compact::drawn_runs`]);
//! - what is behind it: the shape's own fill as drawn; where it has none (or a translucent
//!   one), the shapes beneath it whose drawn box holds the centre of its box, topmost first
//!   -- the slide's, then those it shows from its layout and master (master lowest, as the
//!   resolver shows them: `showMasterSp`), addressed `L<n>.<id>` / `M<n>.<id>`; then the
//!   slide's background (white where none is stated), one that is not opaque over the slide's
//!   white base as PowerPoint composites it. Fills as the resolver resolves them,
//!   a placeholder's inherited along its chain. A translucent fill is blended over what is
//!   under it; a gradient counts as its stops, a pattern as its two colours; a picture, a
//!   picture fill, a table, a chart or a diagram makes it `unknown`;
//! - WCAG 2's ratio ([`ooxml_colour::wcag::ratio`]), held to the threshold, two thirds of it
//!   for large text (18 pt, or 14 pt bold, at the stored autofit scale).
//!
//! One entry per shape, its worst run; text with nothing known behind it after the measured.
//! Left out: table cells, chart and diagram text, a text colour's own transparency.
//!
//! Must not: paint or sample a render, or resolve a colour itself (the resolver's).

use crate::read::compact::{drawn_runs, Drawn};
use crate::read::sheet::{Shape, Sheet};
use ooxml_base::pyfmt::round2;
use ooxml_colour::wcag::{held_to, ratio};
use ooxml_drawingml::resolve::Resolved;
use ooxml_fonts::OfficeTables;
use ooxml_slides::{Deck, SlideEntry};
use ooxml_slides_layout::resolve::{Element, Kind, Layer, ResolvedSlide};
use ooxml_slides_layout::{resolve_slide, SheetContext};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// The texts listed per slide, lowest first; `contrast_left_out` counts the rest.
const PER_SLIDE: usize = 12;

/// Said with the contrasts: what an entry measures.
const NOTE: &str = "contrast: measured, lowest first: WCAG 2 ratio of the text's colour as drawn \
(source: where it comes from) to what is behind it (over: its own fill, a shape beneath, or the \
background; a gradient's worst stop; alpha blended); large text (18 pt, 14 pt bold) held to 2/3 \
of the threshold; behind unknown: a picture, table or chart there, not sampled";

/// Words of the shape's text an entry quotes.
const WORDS: usize = 8;
/// What is behind text nothing can be told about.
const UNKNOWN: &str = "unknown";
/// What a slide is drawn on, beneath a background that is not opaque: white, as PowerPoint
/// composites a slide and the drawing draws it (`ooxml_slides_render::document::SLIDE_BASE`;
/// decision slide-base-white-2026-12-09).
const SLIDE_BASE: &str = "#FFFFFF";

/// A colour that may be drawn, `#RRGGBB`, with its opacity.
type Candidate = (String, f64);

/// One shape's text at its least contrast.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Contrast {
    shape: String,
    text: String,
    colour: String,
    behind: String,
    ratio: Option<f64>,
    source: String,
    over: String,
    large: bool,
}

impl Contrast {
    fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("shape".into(), Value::from(self.shape.clone()));
        out.insert("text".into(), Value::from(self.text.clone()));
        out.insert("color".into(), Value::from(self.colour.clone()));
        out.insert("behind".into(), Value::from(self.behind.clone()));
        if let Some(ratio) = self.ratio {
            out.insert("ratio".into(), Value::from(ratio));
        }
        out.insert("source".into(), Value::from(self.source.clone()));
        out.insert("over".into(), Value::from(self.over.clone()));
        if self.large {
            out.insert("large".into(), Value::from(true));
        }
        Value::Object(out)
    }
}

/// `check`'s `contrast` of slides `ids`: each slide's text below `minimum`:1, lowest first, at
/// most [`PER_SLIDE`] a slide (`contrast_left_out` the rest), with the note when any is
/// listed.
pub(crate) fn contrast_json(deck: &Deck, office: &Arc<OfficeTables>, ids: &[u32], minimum: f64) -> Map<String, Value> {
    let (mut found, mut left_out) = (Vec::new(), 0);
    for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
        let measured = slide_contrast(deck, office, entry, minimum);
        left_out += measured.len().saturating_sub(PER_SLIDE);
        found.extend(measured.iter().take(PER_SLIDE).map(Contrast::to_json));
    }
    let mut out = Map::new();
    let listed = !found.is_empty();
    out.insert("contrast".into(), Value::from(found));
    if left_out > 0 {
        out.insert("contrast_left_out".into(), Value::from(left_out));
    }
    if listed {
        out.insert("contrast_note".into(), Value::from(NOTE));
    }
    out
}

/// What a shape beneath the text is, as contrast weighs it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Beneath {
    /// A shape drawn with these colours (none: no fill, or not drawn); `None` for a fill
    /// that cannot be told (a picture fill).
    Shape(Option<Vec<Candidate>>),
    /// A picture or a graphic frame: what it shows cannot be told.
    Opaque,
    /// A connector: not weighed.
    Passed,
}

/// A shape beneath the text: its address, its drawn box (x, y, w, h), what it is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Layered {
    pub address: String,
    pub bounds: Option<(f64, f64, f64, f64)>,
    pub what: Beneath,
}

/// The text of a slide's shapes below `minimum`:1, lowest first, then the unknown.
fn slide_contrast(deck: &Deck, office: &Arc<OfficeTables>, entry: &SlideEntry, minimum: f64) -> Vec<Contrast> {
    let (Ok(Some(slide)), Ok(Some(context)), Ok(sheet)) = (
        resolve_slide(deck, office, entry),
        SheetContext::new(deck, office, &entry.part),
        Sheet::of(deck, &entry.part),
    ) else {
        return Vec::new();
    };
    let mut drawn: Vec<&Element> = Vec::new();
    flatten(&slide.elements, &mut drawn);
    let own: HashMap<&[usize], &Element> = drawn
        .iter()
        .filter(|e| e.layer == Layer::Slide)
        .map(|e| (e.path.as_slice(), *e))
        .collect();
    let mut beneath = templates_shown(deck, office, entry, &drawn);
    let background = background_of(&slide);
    let shapes: Vec<Shape<'_>> = sheet.shapes().into_iter().filter(|s| s.kind() != "grpSp").collect();
    let (mut measured, mut unknown) = (Vec::new(), Vec::new());
    for shape in &shapes {
        let address = format!("{}.{}", entry.id, shape.local.as_deref().unwrap_or_default());
        let bounds = drawn_bounds(&context, &shape.path);
        let element = own.get(shape.path.as_slice()).copied();
        let layered = Layered {
            address: address.clone(),
            bounds,
            what: what_of(shape.kind(), element),
        };
        if shape.kind() == "sp" {
            if let Some(found) = shape_contrast(shape, &context, element, &beneath, &background, minimum) {
                let entry = Contrast {
                    shape: address,
                    ..found
                };
                if entry.ratio.is_some() {
                    measured.push(entry);
                } else {
                    unknown.push(entry);
                }
            }
        }
        beneath.push(layered);
    }
    measured.sort_by(|a, b| a.ratio.unwrap_or(0.0).total_cmp(&b.ratio.unwrap_or(0.0)));
    measured.extend(unknown);
    measured
}

/// `shape`'s worst run against what is behind it; `None` where it holds no text or every run
/// reads.
fn shape_contrast(
    shape: &Shape<'_>,
    context: &SheetContext<'_>,
    element: Option<&Element>,
    beneath: &[Layered],
    background: &Option<Vec<Candidate>>,
    minimum: f64,
) -> Option<Contrast> {
    let text = shape.text();
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let quoted =
        words.iter().take(WORDS).copied().collect::<Vec<_>>().join(" ") + if words.len() > WORDS { "…" } else { "" };
    let resolved = context.shape(&shape.path)?;
    let Kind::Shape(look) = &resolved.kind else {
        return None;
    };
    let body = look.text.as_ref()?;
    let runs = drawn_runs(shape, Layer::Slide, body);
    let own = match element.map(|e| &e.kind) {
        Some(Kind::Shape(look)) => candidates(look.fill.as_ref().map(|p| &p.fill)),
        _ => Some(Vec::new()),
    };
    let (behind, over) = behind(
        own,
        shape_centre(drawn_bounds(context, &shape.path)),
        beneath,
        background,
    );
    let mut worst: Option<((f64, u8), Contrast)> = None;
    for run in runs.iter().filter(|r| r.weight > 0) {
        let Some((colour, source)) = &run.colour else {
            continue;
        };
        let size = drawn_size(run, body.properties.font_scale);
        let large = ooxml_colour::wcag::is_large(size, run.bold);
        let (key, behind_text, value) = match &behind {
            None => ((0.0, 0), UNKNOWN.to_owned(), None),
            Some(colours) => {
                let (value, against) = colours
                    .iter()
                    .map(|under| (ratio(colour, under), under))
                    .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)))?;
                let threshold = held_to(minimum, size, run.bold);
                if value >= threshold {
                    continue;
                }
                ((value / threshold, 1), against.clone(), Some(round2(value)))
            }
        };
        if worst
            .as_ref()
            .is_none_or(|(held, _)| key.0 < held.0 || (key.0 == held.0 && key.1 < held.1))
        {
            worst = Some((
                key,
                Contrast {
                    shape: String::new(),
                    text: quoted.clone(),
                    colour: colour.clone(),
                    behind: behind_text,
                    ratio: value,
                    source: source.clone(),
                    over: over.clone(),
                    large,
                },
            ));
        }
    }
    worst.map(|(_, found)| found)
}

/// The size a run is drawn at, for WCAG's large text: the size stated along the chain (18 pt
/// where none is) times the stored autofit scale, two decimals.
fn drawn_size(run: &Drawn<'_>, scale: f64) -> f64 {
    round2(run.size.unwrap_or(18.0) * scale)
}

/// What is behind text whose own fill gives `own` and whose box's centre is `centre`, over
/// the shapes `beneath` it (back to front) and `background`: the colours that may be drawn
/// there (`None`: it cannot be told), and the topmost layer that gives them (0.1's
/// `_behind`).
pub(crate) fn behind(
    own: Option<Vec<Candidate>>,
    centre: Option<(f64, f64)>,
    beneath: &[Layered],
    background: &Option<Vec<Candidate>>,
) -> (Option<Vec<String>>, String) {
    let Some(own) = own else {
        return (None, "fill".into());
    };
    let opaque = |colours: &[Candidate]| colours.iter().all(|(_, alpha)| *alpha >= 1.0);
    let mut stack: Vec<(Vec<Candidate>, String)> = Vec::new();
    let translucent = !own.is_empty() && !opaque(&own);
    if !own.is_empty() {
        stack.push((own, "fill".into()));
    }
    if stack.is_empty() || translucent {
        if let Some((x, y)) = centre {
            for other in beneath.iter().rev() {
                let Some((bx, by, bw, bh)) = other.bounds else {
                    continue;
                };
                if !(bx <= x && x <= bx + bw && by <= y && y <= by + bh) {
                    continue;
                }
                match &other.what {
                    Beneath::Opaque | Beneath::Shape(None) => return (None, other.address.clone()),
                    Beneath::Passed => {}
                    Beneath::Shape(Some(colours)) if colours.is_empty() => {}
                    Beneath::Shape(Some(colours)) => {
                        stack.push((colours.clone(), other.address.clone()));
                        if opaque(colours) {
                            break;
                        }
                    }
                }
            }
        }
    }
    if stack.last().is_none_or(|(colours, _)| !opaque(colours)) {
        let Some(background) = background else {
            return (None, "background".into());
        };
        stack.push((background.clone(), "background".into()));
        if !opaque(background) {
            stack.push((vec![(SLIDE_BASE.to_owned(), 1.0)], "background".into()));
        }
    }
    let over = stack
        .first()
        .map_or_else(|| "background".to_owned(), |(_, over)| over.clone());
    let Some(((bottom, _), above)) = stack.split_last() else {
        return (None, over);
    };
    let mut colours: Vec<String> = bottom.iter().map(|(hex, _)| hex.clone()).collect();
    for (layer, _) in above.iter().rev() {
        colours = layer
            .iter()
            .flat_map(|(top, alpha)| {
                colours.iter().map(move |under| {
                    if *alpha < 1.0 {
                        blend(top, *alpha, under)
                    } else {
                        top.clone()
                    }
                })
            })
            .collect();
    }
    colours.sort();
    colours.dedup();
    (Some(colours), over)
}

/// `top` at `alpha` over `under`, each `#RRGGBB`.
fn blend(top: &str, alpha: f64, under: &str) -> String {
    let channel = |hex: &str, at: usize| {
        f64::from(
            hex.trim_start_matches('#')
                .get(at..at + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .unwrap_or(0),
        )
    };
    let mixed: Vec<String> = [0, 2, 4]
        .iter()
        .map(|&at| {
            let value = (channel(top, at) * alpha + channel(under, at) * (1.0 - alpha)).round_ties_even();
            format!("{value:02X}", value = value as u8)
        })
        .collect();
    format!("#{}", mixed.concat())
}

/// A resolved fill's colours: one, a gradient's stops, a pattern's two; none for no fill;
/// `None` for one that cannot be told (a picture fill).
pub(crate) fn candidates(fill: Option<&Resolved>) -> Option<Vec<Candidate>> {
    let hex = |rgb: [u8; 3]| format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
    match fill {
        None | Some(Resolved::None) => Some(Vec::new()),
        Some(Resolved::Solid(colour)) => Some(vec![(hex(colour.rgb), colour.alpha)]),
        Some(Resolved::Gradient(gradient)) => Some(
            gradient
                .stops
                .iter()
                .map(|s| (hex(s.colour.rgb), s.colour.alpha))
                .collect(),
        ),
        Some(Resolved::Pattern {
            foreground, background, ..
        }) => Some(vec![
            (hex(foreground.rgb), foreground.alpha),
            (hex(background.rgb), background.alpha),
        ]),
        Some(Resolved::Image(_)) => None,
    }
}

/// The slide's background colours: white where nothing states one (as PowerPoint draws it);
/// `None` for a picture.
fn background_of(slide: &ResolvedSlide) -> Option<Vec<Candidate>> {
    let found = candidates(slide.background.as_ref().map(|p| &p.fill))?;
    Some(if found.is_empty() {
        vec![(SLIDE_BASE.to_owned(), 1.0)]
    } else {
        found
    })
}

/// What a slide shape of kind `kind` drawn as `element` is beneath text.
fn what_of(kind: &str, element: Option<&Element>) -> Beneath {
    match kind {
        "pic" | "graphicFrame" => Beneath::Opaque,
        "sp" => Beneath::Shape(match element.map(|e| &e.kind) {
            Some(Kind::Shape(look)) => candidates(look.fill.as_ref().map(|p| &p.fill)),
            _ => Some(Vec::new()),
        }),
        _ => Beneath::Passed,
    }
}

/// What a layout's or master's member shown on the slide is beneath text.
fn template_what(element: &Element) -> Beneath {
    match &element.kind {
        Kind::Shape(look) => Beneath::Shape(candidates(look.fill.as_ref().map(|p| &p.fill))),
        Kind::Picture { .. } | Kind::Table(_) | Kind::Diagram(_) | Kind::Frame(_) => Beneath::Opaque,
        Kind::Connector { .. } | Kind::Group { .. } => Beneath::Passed,
    }
}

/// Every member of `elements` that is not a group, back to front.
fn flatten<'e>(elements: &'e [Element], out: &mut Vec<&'e Element>) {
    for element in elements {
        match &element.kind {
            Kind::Group { children, .. } => flatten(children, out),
            _ => out.push(element),
        }
    }
}

/// The layout's and master's members the slide shows, back to front (master first), each
/// with its address (`L2.5`, `M0.7`) and its drawn box.
fn templates_shown(deck: &Deck, office: &Arc<OfficeTables>, entry: &SlideEntry, drawn: &[&Element]) -> Vec<Layered> {
    let layouts = deck.layouts().unwrap_or_default();
    let masters = deck.masters().unwrap_or_default();
    let layout = layouts.iter().find(|l| Some(&l.part) == entry.layout.as_ref());
    let master = layout
        .and_then(|l| l.master.as_ref())
        .and_then(|part| masters.iter().find(|m| &m.part == part));
    let mut sheets = Vec::new();
    for (layer, template) in [(Layer::Layout, layout), (Layer::Master, master)] {
        let Some(template) = template else {
            continue;
        };
        let (Ok(sheet), Ok(Some(context))) = (
            Sheet::of(deck, &template.part),
            SheetContext::new(deck, office, &template.part),
        ) else {
            continue;
        };
        let locals: HashMap<Vec<usize>, String> = sheet
            .shapes()
            .into_iter()
            .filter_map(|s| Some((s.path.clone(), s.local?)))
            .collect();
        sheets.push((layer, template.key.to_string(), locals, context));
    }
    drawn
        .iter()
        .filter(|e| matches!(e.layer, Layer::Layout | Layer::Master))
        .filter_map(|e| {
            let (_, key, locals, context) = sheets.iter().find(|(layer, ..)| *layer == e.layer)?;
            Some(Layered {
                address: format!("{key}.{}", locals.get(&e.path)?),
                bounds: drawn_bounds(context, &e.path),
                what: template_what(e),
            })
        })
        .collect()
}

/// The box the member at `path` draws (x, y, w, h), each a whole EMU (ties to even), as 0.1's
/// `drawn_bounds`.
fn drawn_bounds(context: &SheetContext<'_>, path: &[usize]) -> Option<(f64, f64, f64, f64)> {
    let (x, y, w, h) = context.placement(path)?.drawn_bounds(None)?;
    Some((
        x.round_ties_even(),
        y.round_ties_even(),
        w.round_ties_even(),
        h.round_ties_even(),
    ))
}

fn shape_centre(bounds: Option<(f64, f64, f64, f64)>) -> Option<(f64, f64)> {
    bounds.map(|(x, y, w, h)| (x + w / 2.0, y + h / 2.0))
}

#[cfg(test)]
mod tests;
