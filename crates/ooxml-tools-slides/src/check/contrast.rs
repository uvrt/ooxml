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
//!   under it; a gradient counts as its stops, a pattern as its two colours; a table, a chart
//!   or a diagram makes it `unknown`;
//! - a picture, a picture fill or a picture background is looked at ([`super::behind_picture`]):
//!   the text's lines' box is cut in cells, each cell's mean colour in the picture blended over
//!   what is beneath it (all of it, where the cell is beside the picture or over see-through
//!   pixels), and the text held to the worst cell once one in ten is left out: a speck does
//!   not count, a dark half does, which the box's mean would hide. A picture is weighed where
//!   any cell lies over it, a fill where it holds the centre of the shape's box. So does
//!   what cannot be told: text partly over a chart, a table or such a picture whose centre
//!   lies elsewhere is held to the rest alone, and may pass;
//! - WCAG 2's ratio ([`ooxml_colour::wcag::ratio`]), held to the threshold, two thirds of it
//!   for large text (18 pt, or 14 pt bold, at the stored autofit scale).
//!
//! - a table cell's text is held to its cell's fill as drawn (its own, else its table style's:
//!   banding, header, first and last row and column), then the table's own background, then what
//!   is beneath the table where the cell is drawn ([`tables`]).
//!
//! Every text is weighed by [`Weigher::weigh`] from what [`Text`] says of it: its runs' colours
//! and sizes, and what of its own is drawn behind it.
//!
//! - a chart's texts are held to what the chart draws beneath them ([`charts`]), a diagram's to
//!   its stored drawing ([`diagrams`]), alike ones of one chart or diagram one entry
//!   ([`alike`]); a chart that is not laid out and a diagram without a stored drawing are one
//!   entry each among those not measured.
//!
//! One entry per shape or cell, its worst run. Text whose background cannot be told is not among
//! the measured: it is listed and counted apart (`contrast_unknown`).
//! Left out: what a chart's layout does not draw (a data table, a second pair's axis titles), a
//! text colour's own transparency.
//!
//! Must not: paint, sample a render, read a picture itself, or resolve a colour itself (the resolver's).

mod alike;
mod charts;
pub(crate) mod covers;
mod diagrams;
mod tables;
mod templates;

use super::behind_picture::{cells, Frame, Placed, Samples, Seen};
use crate::call::{DeckCall, SmallPictures};
use crate::checks::chart_labels::{self, ChartLabels};
use crate::checks::Measuring;
use crate::minimum::MinContrast;
use crate::read::compact::{drawn_runs, Drawn};
use crate::read::sheet::{Shape, Sheet};
use ooxml_base::pyfmt::round2;
use ooxml_base::Cancel;
use ooxml_colour::wcag::ratio;
use ooxml_drawingml::resolve::Resolved;
use ooxml_drawingml::tree::Node;
use ooxml_slides::{Deck, SlideEntry, EMU_PER_POINT};
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::resolve::{Element, Kind, Layer, Paint, ResolvedSlide};
use ooxml_slides_layout::{resolve_slide, text_inks, Fitting, SheetContext};
use ooxml_tools::ToolError;
use ooxml_xml::view::{attr, child};
use serde_json::{Map, Value};
use std::cell::{Cell as Flag, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use templates::Templates;

pub(crate) use alike::Scope;

/// The texts listed per slide, lowest first; `contrast_left_out` counts the rest.
const PER_SLIDE: usize = 12;

/// The texts not measured listed per slide; `contrast_unknown_left_out` counts the rest.
const UNKNOWN_PER_SLIDE: usize = 4;

/// Said with the contrasts: what an entry measures; what large text is held to follows it.
const NOTE: &str = "contrast: measured, lowest first: WCAG 2 ratio of the text's colour as drawn \
(source: where it comes from) to what is behind it (over: its own fill, a shape beneath, or the \
background; a gradient's worst stop; alpha blended); large text (18 pt, 14 pt bold) held to ";

/// Said after [`NOTE`] where an entry was held to a picture.
const SAMPLED: &str = "; sampled: over a picture, an estimate: the text's box in cells, behind the \
mean colour of the worst but one in ten; to fix, give the text's shape a fill or change the text's colour";

/// Said after [`NOTE`] where a chart's or a diagram's text is listed.
pub(crate) const CHARTED: &str = "; a chart's text (part) is held to what the chart draws behind it: label:<series>/<point>, \
legend:<n>, axis:<name>, counted from 0 as edit_chart counts; count: alike ones (the first is named), of: out of all of that part; \
fix colours all the text of its kind and reads behind each; no fix: no one colour reads behind them all: change the fill \
behind these or move the labels. No tool colours a diagram's text";

/// Said with the texts not measured.
const UNKNOWN_NOTE: &str = "contrast_unknown: not measured, not known to be low: over names a chart, \
table, diagram or picture that cannot be sampled; look at the render, or give the text's shape a fill";

/// Words of the shape's text an entry quotes.
const WORDS: usize = 8;
/// A line's height in its text's size, for the size of the cells text over a picture is cut in.
const LINE: f64 = 1.2;
/// One cell in this many is left out, the worst first.
const SPARED: usize = 10;
/// What is behind text nothing can be told about.
pub(crate) const UNKNOWN: &str = "unknown";
/// What a slide is drawn on, beneath a background that is not opaque: white, as PowerPoint
/// composites a slide and the drawing draws it (`ooxml_slides_render::document::SLIDE_BASE`;
/// decision slide-base-white-2026-12-09).
const SLIDE_BASE: &str = "#FFFFFF";

/// A colour that may be drawn, `#RRGGBB`, with its opacity.
pub(crate) type Candidate = (String, f64);

/// One shape's or cell's text at its least contrast.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Contrast {
    pub shape: String,
    /// All its words.
    pub text: String,
    pub colour: String,
    pub behind: String,
    pub ratio: Option<f64>,
    pub source: String,
    pub over: String,
    pub large: bool,
    /// The cells below the threshold and the cells there are, for text over a picture.
    pub sampled: Option<(usize, usize)>,
    /// A chart's text: which it is (`label:0/2`).
    pub part: String,
    /// A chart's or a diagram's text: what it is alike others by.
    pub scope: Option<Scope>,
    /// How many alike ones it stands for, and how many texts their part has.
    pub count: usize,
    pub of: usize,
    /// The call that makes it read.
    pub fix: Option<Value>,
    /// Whether it stands for all the text of a chart or a diagram that is not measured.
    pub whole: bool,
}

impl Contrast {
    /// The text of the chart or diagram (`what`) at `address`, none of it measured.
    pub fn unmeasured(address: String, what: &str) -> Contrast {
        Contrast {
            shape: address,
            text: format!("the {what}'s own text"),
            behind: UNKNOWN.to_owned(),
            over: what.to_owned(),
            whole: true,
            ..Contrast::default()
        }
    }

    /// Whether `other`, of the same chart or diagram, is as hard to read for the same reason.
    pub fn alike(&self, other: &Contrast) -> bool {
        self.scope == other.scope
            && self.colour == other.colour
            && self.behind == other.behind
            && self.over == other.over
            && self.large == other.large
            && self.ratio == other.ratio
    }

    /// Whether `other` is this text, as hard to read for the same reason (of a chart's or a
    /// diagram's, whatever it says now).
    pub fn same(&self, other: &Contrast) -> bool {
        if self.scope.is_some() || other.scope.is_some() {
            return self.shape == other.shape && self.alike(other);
        }
        let what = |c: &Contrast| (c.ratio, c.large, c.ratio.is_none().then(|| c.over.clone()));
        self.shape == other.shape
            && self.text == other.text
            && self.colour == other.colour
            && self.behind == other.behind
            && what(self) == what(other)
    }

    pub fn to_json(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("shape".into(), Value::from(self.shape.clone()));
        if !self.part.is_empty() {
            out.insert("part".into(), Value::from(self.part.clone()));
        }
        if self.of > 1 {
            out.insert("count".into(), Value::from(self.count));
        }
        if self.of > self.count {
            out.insert("of".into(), Value::from(self.of));
        }
        out.insert("text".into(), Value::from(quoted(&self.text)));
        // (a chart or diagram that is not measured has no one colour)
        if !self.colour.is_empty() {
            out.insert("color".into(), Value::from(self.colour.clone()));
        }
        out.insert("behind".into(), Value::from(self.behind.clone()));
        if let Some(ratio) = self.ratio {
            out.insert("ratio".into(), Value::from(ratio));
        }
        if !self.source.is_empty() {
            out.insert("source".into(), Value::from(self.source.clone()));
        }
        out.insert("over".into(), Value::from(self.over.clone()));
        if self.large {
            out.insert("large".into(), Value::from(true));
        }
        if let Some((below, all)) = self.sampled {
            out.insert("sampled".into(), Value::from(format!("{below} of {all} cells below")));
        }
        if let Some(fix) = &self.fix {
            out.insert("fix".into(), fix.clone());
        }
        out
    }
}

/// The first [`WORDS`] words of `text`.
pub(crate) fn quoted(text: &str) -> String {
    let mut words = text.split_whitespace();
    let first = words.by_ref().take(WORDS).collect::<Vec<_>>().join(" ");
    first + if words.next().is_some() { "…" } else { "" }
}

/// `check`'s `contrast` of slides `ids`: each slide's text below `minimum`, lowest first, at
/// most [`PER_SLIDE`] a slide (`contrast_left_out` the rest), with the note when any is
/// listed; and apart from it, where there is any, the text whose background cannot be told
/// (`contrast_unknown`, at most [`UNKNOWN_PER_SLIDE`] a slide, `contrast_unknown_left_out`,
/// `contrast_unknown_note`). `with_labels`: also the charts' axes whose labels do not fit
/// (`chart_labels`), for the charts are laid out here.
///
/// # Errors
/// `timeout` where `cancel` asks to stop, asked after each slide and before each picture read.
pub(crate) fn contrast_json(
    call: &DeckCall<'_>,
    ids: &[u32],
    minimum: MinContrast,
    with_labels: bool,
    cancel: &dyn Cancel,
) -> Result<Map<String, Value>, ToolError> {
    let weigher = Weigher::new(call.deck, call.measuring(), minimum, call.checking.pictures, cancel);
    let (mut measured, mut unknown) = (Listed::default(), Listed::default());
    let (mut sampled, mut charted) = (false, false);
    let mut labels = chart_labels::Told::default();
    for entry in ids.iter().filter_map(|id| call.deck.slide(*id)) {
        let found = weigher.slide(entry);
        super::stopped(cancel, "check")?;
        labels.add(&found.labels, chart_labels::slide_size(call.deck));
        sampled |= found.measured.iter().take(PER_SLIDE).any(|c| c.sampled.is_some());
        charted |= found.measured.iter().take(PER_SLIDE).any(|c| c.scope.is_some());
        measured.add(&found.measured, PER_SLIDE);
        unknown.add(&found.unknown, UNKNOWN_PER_SLIDE);
    }
    let note = format!(
        "{NOTE}{}{}{}",
        minimum.large_said(),
        if sampled { SAMPLED } else { "" },
        if charted { CHARTED } else { "" }
    );
    let mut out = Map::new();
    if measured.entries.is_empty() {
        out.insert("contrast".into(), Value::from(Vec::<Value>::new()));
    }
    measured.give("contrast", note, &mut out);
    unknown.give("contrast_unknown", UNKNOWN_NOTE.to_owned(), &mut out);
    if with_labels {
        labels.into(&mut out);
    }
    Ok(out)
}

/// Texts listed, and how many more there are.
#[derive(Default)]
struct Listed {
    entries: Vec<Value>,
    left_out: usize,
}

impl Listed {
    /// The first `most` of a slide's `found`, the rest counted.
    fn add(&mut self, found: &[Contrast], most: usize) {
        self.left_out += found.len().saturating_sub(most);
        self.entries
            .extend(found.iter().take(most).map(|c| Value::Object(c.to_json())));
    }

    /// Into `out` under `name`, with how many are left out and `note`; nothing where none is
    /// listed.
    fn give(self, name: &str, note: String, out: &mut Map<String, Value>) {
        if self.entries.is_empty() {
            return;
        }
        out.insert(name.to_owned(), Value::from(self.entries));
        if self.left_out > 0 {
            out.insert(format!("{name}_left_out"), Value::from(self.left_out));
        }
        out.insert(format!("{name}_note"), Value::from(note));
    }
}

/// What lies behind the text, as contrast weighs it: a fill, a shape or a background.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Beneath {
    /// Drawn with these colours (none: no fill, or not drawn).
    Colours(Vec<Candidate>),
    /// A picture, a picture fill or a picture background.
    Picture(Box<Placed>),
    /// A graphic frame, or a picture with nothing to look at: what it shows cannot be told.
    Opaque,
    /// Drawn with these colours behind the text's cells that are so marked.
    Cut(Vec<Candidate>, Vec<bool>),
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

/// A slide's texts below the threshold, lowest first, and those that cannot be measured.
#[derive(Default)]
pub(crate) struct Found {
    pub measured: Vec<Contrast>,
    pub unknown: Vec<Contrast>,
    /// Its charts' axes whose labels do not fit, by the way.
    pub labels: Vec<ChartLabels>,
}

/// A slide as its texts are weighed on it: resolved, and as its part lists its shapes.
#[derive(Clone, Copy)]
pub(crate) struct Shown<'s> {
    pub entry: &'s SlideEntry,
    pub slide: &'s ResolvedSlide,
    pub context: &'s SheetContext<'s>,
    pub sheet: &'s Sheet,
}

/// A text to weigh: its words, its runs as drawn at `scale` (its stored autofit), what of its own
/// is drawn behind it, topmost first, the centre of its box and where its lines are.
struct Text<'t> {
    address: String,
    words: String,
    runs: Vec<Drawn<'t>>,
    scale: f64,
    own: &'t [Beneath],
    /// What an entry calls its own.
    named: &'static str,
    centre: Option<(f64, f64)>,
    area: &'t dyn Fn() -> Option<Rect>,
    /// The cells it is cut in, where its own are cut so ([`Beneath::Cut`]).
    cells: Option<&'t dyn Fn() -> Vec<Rect>>,
}

/// What weighs the texts of one version of a deck, slide by slide: how the call measures it, the
/// minimum, its pictures looked at and its templates read once over all its slides.
pub(crate) struct Weigher<'d> {
    deck: &'d Deck,
    measuring: Measuring<'d>,
    minimum: MinContrast,
    samples: Samples<'d>,
    templates: Templates<'d>,
    /// The charts of the slide weighed last, ready to weigh.
    charts: RefCell<charts::Kept>,
}

impl<'d> Weigher<'d> {
    pub fn new(
        deck: &'d Deck,
        measuring: Measuring<'d>,
        minimum: MinContrast,
        pictures: Option<&'d dyn SmallPictures>,
        cancel: &'d dyn Cancel,
    ) -> Weigher<'d> {
        Weigher {
            deck,
            measuring,
            minimum,
            samples: Samples::new(deck, pictures, cancel),
            templates: Templates::new(deck, measuring.office),
            charts: RefCell::default(),
        }
    }

    /// Take the charts `other` laid out last whose part its version and this one have alike, for
    /// a slide that shows them the same but for their frames (its colours, faces and size of text).
    pub fn take_charts(&self, other: &Weigher<'_>) {
        let (own, theirs) = (self.deck.package(), other.deck.package());
        let same = |part: &str| matches!((own.part(part), theirs.part(part)), (Some(a), Some(b)) if a.same(b));
        let alike = other.charts.borrow();
        let alike = alike.iter().filter(|((part, ..), _)| same(part));
        *self.charts.borrow_mut() = alike.map(|(key, chart)| (key.clone(), Rc::clone(chart))).collect();
    }

    /// The texts of the slide `entry` below the minimum; none where it cannot be resolved.
    pub fn slide(&self, entry: &SlideEntry) -> Found {
        let (deck, office) = (self.deck, self.measuring.office);
        let (Ok(Some(slide)), Ok(Some(context)), Ok(sheet)) = (
            resolve_slide(deck, office, entry),
            SheetContext::new(deck, office, &entry.part),
            Sheet::of(deck, &entry.part),
        ) else {
            return Found::default();
        };
        self.resolved(Shown {
            entry,
            slide: &slide,
            context: &context,
            sheet: &sheet,
        })
    }

    /// [`Weigher::slide`] of a slide resolved before.
    pub fn resolved(&self, of: Shown<'_>) -> Found {
        let mut found = Found::default();
        let mut drawn: Vec<&Element> = Vec::new();
        flatten(&of.slide.elements, &mut drawn);
        let own: HashMap<&[usize], &Element> = drawn
            .iter()
            .filter(|e| e.layer == Layer::Slide)
            .map(|e| (e.path.as_slice(), *e))
            .collect();
        let mut beneath = self.templates.shown(of.entry, &drawn);
        let background = background_of(of.slide, self.deck.size());
        // where the text's lines are, laid out only for a slide with text over a picture
        let inks: OnceCell<HashMap<Vec<usize>, Rect>> = OnceCell::new();
        let ink = |path: &[usize]| {
            inks.get_or_init(|| self.laid(of, text_inks).into_iter().collect())
                .get(path)
                .copied()
        };
        let tables = tables::Tables::new(self, of);
        let charts = charts::Charts::new(self, of);
        for shape in of.sheet.shapes().iter().filter(|s| s.kind() != "grpSp") {
            let address = format!("{}.{}", of.entry.id, shape.local.as_deref().unwrap_or_default());
            let bounds = drawn_bounds(of.context, &shape.path);
            let element = own.get(shape.path.as_slice()).copied();
            let what = [what_of(shape.kind(), element, of.context, &of.entry.part)];
            let mut weigh = |text: &Text<'_>| found.add(self.weigh(text, &beneath, &background));
            match shape.kind() {
                "sp" => {
                    let area = || ink(&shape.path).or_else(|| bounds.map(|(x, y, w, h)| (x, y, x + w, y + h)));
                    shape_text(shape, element, of.context, &mut |words, runs, scale| {
                        weigh(&Text {
                            address: address.clone(),
                            words,
                            runs,
                            scale,
                            own: &what,
                            named: "fill",
                            centre: shape_centre(bounds),
                            area: &area,
                            cells: None,
                        });
                    });
                }
                "graphicFrame" => {
                    tables.texts(shape, element, &address, &mut weigh);
                    if let (Some(element), Some(graphic)) = (element, graphic_of(shape.element)) {
                        let low = match &element.kind {
                            Kind::Diagram(look) if look.stored => {
                                let behind = (beneath.as_slice(), &background);
                                Some(diagrams::low(self, of, (element, look), &address, behind))
                            }
                            Kind::Frame(what) if what == "chart" => {
                                found.labels.extend(charts.labels(shape, &address));
                                charts.low(shape, &address, &beneath, &background)
                            }
                            _ => None,
                        };
                        let low = low.unwrap_or_else(|| vec![Contrast::unmeasured(address.clone(), graphic)]);
                        low.into_iter().for_each(|contrast| found.add(Some(contrast)));
                    }
                }
                _ => {}
            }
            let [what] = what;
            beneath.push(Layered { address, bounds, what });
        }
        found
            .measured
            .sort_by(|a, b| a.ratio.unwrap_or(0.0).total_cmp(&b.ratio.unwrap_or(0.0)));
        found
    }

    /// What `measure` makes of a slide laid out as the call measures.
    fn laid<T>(&self, of: Shown<'_>, measure: impl FnOnce(&Fitting<'_>, &ResolvedSlide, &SheetContext<'_>) -> T) -> T {
        let fonts = self.measuring.measure(self.deck);
        measure(
            &self.measuring.fitting(self.deck, of.entry, &fonts),
            of.slide,
            of.context,
        )
    }

    /// `text`'s worst run against what is behind it: its own, then what is `beneath` it, then the
    /// `background`; `None` where every run reads.
    fn weigh(&self, text: &Text<'_>, beneath: &[Layered], background: &Beneath) -> Option<Contrast> {
        let (cut, pictured) = (OnceCell::new(), Flag::new(false));
        let look_at = |picture: &Placed| {
            let cells = cut.get_or_init(|| {
                if let Some(cells) = text.cells {
                    return cells();
                }
                let smallest = text
                    .runs
                    .iter()
                    .filter(|r| r.weight > 0)
                    .map(|r| drawn_size(r, text.scale))
                    .fold(f64::INFINITY, f64::min);
                let line = if smallest.is_finite() { smallest } else { 18.0 } * LINE * EMU_PER_POINT;
                (text.area)().map(|area| cells(area, line)).unwrap_or_default()
            });
            let seen = self.samples.seen(picture, cells);
            pictured.set(pictured.get() || matches!(seen, Seen::Cells(_)));
            seen
        };
        let weighed = Weighed {
            own: text.own,
            named: text.named,
            centre: text.centre,
            beneath,
            background,
        };
        let (under, over) = behind(&weighed, &look_at);
        let mut worst: Option<((f64, u8), Contrast)> = None;
        for run in text.runs.iter().filter(|r| r.weight > 0) {
            let Some((colour, source)) = &run.colour else {
                continue;
            };
            let size = drawn_size(run, text.scale);
            let Some(held) = held(&under, &over, colour, self.minimum.held_to(size, run.bold)) else {
                continue;
            };
            let key = held.rank;
            if worst
                .as_ref()
                .is_some_and(|(held, _)| key.0 > held.0 || (key.0 == held.0 && key.1 >= held.1))
            {
                continue;
            }
            let found = Contrast {
                shape: text.address.clone(),
                text: text.words.clone(),
                colour: colour.clone(),
                behind: held.behind.to_owned(),
                ratio: held.ratio,
                source: source.clone(),
                over: held.over.to_owned(),
                large: ooxml_colour::wcag::is_large(size, run.bold),
                sampled: held.sampled.filter(|_| pictured.get()),
                ..Contrast::default()
            };
            worst = Some((key, found));
        }
        worst.map(|(_, found)| found)
    }
}

impl Found {
    fn add(&mut self, contrast: Option<Contrast>) {
        if let Some(contrast) = contrast {
            let kind = if contrast.ratio.is_some() {
                &mut self.measured
            } else {
                &mut self.unknown
            };
            kind.push(contrast);
        }
    }
}

/// The words of `shape`, drawn as `element`, with its runs and its stored autofit scale, given to
/// `weigh`; nothing where it holds no word.
fn shape_text<'t>(
    shape: &Shape<'t>,
    element: Option<&Element>,
    context: &SheetContext<'_>,
    weigh: &mut dyn FnMut(String, Vec<Drawn<'t>>, f64),
) {
    let words = shape.text();
    if words.trim().is_empty() {
        return;
    }
    // one not drawn (hidden) is resolved as where it shows
    let hidden = if element.is_none() {
        context.shape(&shape.path)
    } else {
        None
    };
    let Some(Kind::Shape(look)) = element.or(hidden.as_ref()).map(|e| &e.kind) else {
        return;
    };
    if let Some(body) = &look.text {
        weigh(words, drawn_runs(shape, Layer::Slide, body), body.properties.font_scale);
    }
}

/// A run held to what is behind it, below its threshold or not measured.
struct Held<'u> {
    /// Its place among its shape's runs: the least first, one not measured before all.
    rank: (f64, u8),
    behind: &'u str,
    ratio: Option<f64>,
    over: &'u str,
    sampled: Option<(usize, usize)>,
}

/// A run drawn in `colour` held to `threshold`:1 against what is `under` it, which `over` gives;
/// `None` where it reads.
fn held<'u>(under: &'u Under, over: &'u str, colour: &str, threshold: f64) -> Option<Held<'u>> {
    let (value, behind, over, sampled) = match under {
        Under::Unknown => {
            return Some(Held {
                rank: (0.0, 0),
                behind: UNKNOWN,
                ratio: None,
                over,
                sampled: None,
            })
        }
        Under::Colours(colours) => {
            let (value, behind) = lowest(colour, colours)?;
            (value, behind, over, None)
        }
        Under::Cells(cells) => {
            let mut weighed: Vec<(f64, &str, &str)> = cells
                .iter()
                .filter_map(|cell| {
                    let (value, behind) = lowest(colour, &cell.colours)?;
                    Some((value, behind, cell.over.as_str()))
                })
                .collect();
            weighed.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (value, behind, over) = *weighed.get(weighed.len() / SPARED)?;
            let below = weighed.iter().filter(|(value, ..)| *value < threshold).count();
            (value, behind, over, Some((below, weighed.len())))
        }
    };
    (value < threshold).then(|| Held {
        rank: (value / threshold, 1),
        behind,
        ratio: Some(round2(value)),
        over,
        sampled,
    })
}

/// The least contrast of `colour` with one of `colours`, and that one.
fn lowest<'c>(colour: &str, colours: &'c [String]) -> Option<(f64, &'c str)> {
    colours
        .iter()
        .map(|under| (ratio(colour, under), under.as_str()))
        .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)))
}

/// The size a run is drawn at, for WCAG's large text: the size stated along the chain (18 pt
/// where none is) times the stored autofit scale, two decimals.
fn drawn_size(run: &Drawn<'_>, scale: f64) -> f64 {
    round2(run.size.unwrap_or(18.0) * scale)
}

/// What a text is weighed against: its own fills, topmost first, the centre of its shape's box, the
/// shapes beneath it (back to front) and the slide's background.
pub(crate) struct Weighed<'a> {
    pub own: &'a [Beneath],
    /// What an entry calls its own.
    pub named: &'static str,
    pub centre: Option<(f64, f64)>,
    pub beneath: &'a [Layered],
    pub background: &'a Beneath,
}

/// What is behind a text.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Under {
    /// It cannot be told.
    Unknown,
    /// The colours that may be drawn there.
    Colours(Vec<String>),
    /// Over a picture, or partly over something of a chart: what is behind each of the text's cells.
    Cells(Vec<Cell>),
}

/// What is behind one cell of a text: the colours that may be drawn there, and the topmost
/// layer that shows in it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cell {
    pub colours: Vec<String>,
    pub over: String,
}

/// A layer behind the text.
enum Stacked {
    /// The same colours behind all of it.
    Flat(Vec<Candidate>),
    /// A picture: one colour a cell.
    Cells(Vec<Candidate>),
    /// The same colours behind some cells, nothing behind the others.
    Cut(Vec<Candidate>, Vec<bool>),
}

impl Stacked {
    /// Its colours behind the cell `at`.
    fn behind(&self, at: usize) -> &[Candidate] {
        match self {
            Stacked::Flat(colours) => colours,
            Stacked::Cells(cells) => cells.get(at..=at).unwrap_or_default(),
            Stacked::Cut(colours, covered) if covered.get(at) == Some(&true) => colours,
            Stacked::Cut(..) => &[],
        }
    }
}

/// The layers behind a text, topmost first, while they are gathered.
struct Stack<'a> {
    look: &'a dyn Fn(&Placed) -> Seen,
    layers: Vec<(Stacked, String)>,
}

impl Stack<'_> {
    /// `what` beneath the layers so far: whether it hides all that is beneath it; `None` where
    /// it cannot be told. `centred`: whether it holds the centre of the text's shape, where a
    /// fill counts and a picture that cannot be told hides what is behind the text.
    fn lay(&mut self, what: &Beneath, address: &str, centred: bool) -> Option<bool> {
        let (layer, hides) = match what {
            Beneath::Passed => return Some(false),
            Beneath::Opaque => return (!centred).then_some(false),
            Beneath::Colours(colours) if colours.is_empty() || !centred => return Some(false),
            Beneath::Colours(colours) => (Stacked::Flat(colours.clone()), opaque(colours)),
            Beneath::Cut(colours, covered) => {
                let all = covered.iter().all(|c| *c);
                let layer = if all {
                    Stacked::Flat(colours.clone())
                } else {
                    Stacked::Cut(colours.clone(), covered.clone())
                };
                (layer, all && opaque(colours))
            }
            Beneath::Picture(picture) => match (self.look)(picture) {
                Seen::Untold => return (!centred).then_some(false),
                Seen::Nothing => return Some(false),
                Seen::Cells(cells) => {
                    let hides = opaque(&cells);
                    (Stacked::Cells(cells), hides)
                }
            },
        };
        self.layers.push((layer, address.to_owned()));
        Some(hides)
    }

    /// Every layer a `weighed` text has behind it, down to one that hides the rest or the
    /// slide's white base; `Err` the address of one that cannot be told.
    fn gather(&mut self, weighed: &Weighed<'_>) -> Result<(), String> {
        let told = |hides: Option<bool>, address: &str| hides.ok_or_else(|| address.to_owned());
        for own in weighed.own {
            if told(self.lay(own, weighed.named, true), weighed.named)? {
                return Ok(());
            }
        }
        for other in weighed.beneath.iter().rev() {
            let Some((bx, by, bw, bh)) = other.bounds else {
                continue;
            };
            let centred = weighed
                .centre
                .is_some_and(|(x, y)| bx <= x && x <= bx + bw && by <= y && y <= by + bh);
            if told(self.lay(&other.what, &other.address, centred), &other.address)? {
                return Ok(());
            }
        }
        if !told(self.lay(weighed.background, "background", true), "background")? {
            let base = Stacked::Flat(vec![(SLIDE_BASE.to_owned(), 1.0)]);
            self.layers.push((base, "background".to_owned()));
        }
        Ok(())
    }

    /// The colours that may be drawn behind the cell `at` of the text, each layer blended over
    /// those beneath it.
    fn blended(&self, at: usize) -> Vec<String> {
        let mut colours: Vec<String> = Vec::new();
        for (layer, _) in self.layers.iter().rev() {
            let layer = layer.behind(at);
            if layer.is_empty() {
                continue;
            }
            colours = if colours.is_empty() {
                layer.iter().map(|(hex, _)| hex.clone()).collect()
            } else {
                layer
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
                    .collect()
            };
            colours.sort();
            colours.dedup();
        }
        colours
    }
}

/// Whether every one of `colours` hides what is beneath.
fn opaque(colours: &[Candidate]) -> bool {
    colours.iter().all(|(_, alpha)| *alpha >= 1.0)
}

/// What is behind a `weighed` text, and the topmost layer that gives it, or that cannot be told
/// (0.1's `_behind`); `look`: what a picture shows of the text's cells.
pub(crate) fn behind(weighed: &Weighed<'_>, look: &dyn Fn(&Placed) -> Seen) -> (Under, String) {
    let mut stack = Stack {
        look,
        layers: Vec::new(),
    };
    if let Err(address) = stack.gather(weighed) {
        return (Under::Unknown, address);
    }
    let over = stack
        .layers
        .first()
        .map_or_else(|| "background".to_owned(), |(_, over)| over.clone());
    let cells = stack.layers.iter().find_map(|(layer, _)| match layer {
        Stacked::Cells(cells) => Some(cells.len()),
        Stacked::Cut(_, covered) => Some(covered.len()),
        Stacked::Flat(_) => None,
    });
    let Some(count) = cells else {
        return (Under::Colours(stack.blended(0)), over);
    };
    let cells = (0..count)
        .map(|at| Cell {
            colours: stack.blended(at),
            over: stack
                .layers
                .iter()
                .find(|(layer, _)| layer.behind(at).iter().any(|(_, alpha)| *alpha > 0.0))
                .map_or_else(|| over.clone(), |(_, over)| over.clone()),
        })
        .collect();
    (Under::Cells(cells), over)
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

/// `chart` or `diagram`, where the graphic frame `frame` shows one.
pub(crate) fn graphic_of(frame: &ooxml_xml::Element) -> Option<&'static str> {
    let data = child(frame, "graphic").and_then(|g| child(g, "graphicData"))?;
    let last = attr(data, "uri")?.rsplit('/').next()?;
    ["chart", "diagram"].into_iter().find(|what| last.starts_with(what))
}

/// A fill as contrast weighs it: a solid's colour, a gradient's stops, a pattern's two, a
/// picture over `frame`; no colours for no fill.
fn fill_of(paint: Option<&Paint>, frame: impl Fn() -> Option<Frame>) -> Beneath {
    let hex = |rgb: [u8; 3]| format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
    let Some(paint) = paint else {
        return Beneath::Colours(Vec::new());
    };
    Beneath::Colours(match &paint.fill {
        Resolved::None => Vec::new(),
        Resolved::Solid(colour) => vec![(hex(colour.rgb), colour.alpha)],
        Resolved::Gradient(gradient) => gradient
            .stops
            .iter()
            .map(|s| (hex(s.colour.rgb), s.colour.alpha))
            .collect(),
        Resolved::Pattern {
            foreground, background, ..
        } => vec![
            (hex(foreground.rgb), foreground.alpha),
            (hex(background.rgb), background.alpha),
        ],
        Resolved::Image(image) => {
            return frame().map_or(Beneath::Opaque, |frame| {
                Beneath::Picture(Box::new(Placed::fill(image, &paint.part, frame)))
            })
        }
    })
}

/// The slide's background: white where nothing states one (as PowerPoint draws it).
pub(crate) fn background_of(slide: &ResolvedSlide, (width, height): (i64, i64)) -> Beneath {
    #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
    let frame = Frame::slide((width as f64, height as f64));
    match fill_of(slide.background.as_ref(), || Some(frame)) {
        Beneath::Colours(colours) if colours.is_empty() => Beneath::Colours(vec![(SLIDE_BASE.to_owned(), 1.0)]),
        what => what,
    }
}

/// What a slide shape of kind `kind` drawn as `element` (`None`: not drawn) is beneath text.
fn what_of(kind: &str, element: Option<&Element>, context: &SheetContext<'_>, part: &str) -> Beneath {
    match (kind, element) {
        ("graphicFrame", _) => Beneath::Opaque,
        ("sp" | "pic", Some(element)) => drawn_what(element, context, part),
        ("sp" | "pic", None) => Beneath::Colours(Vec::new()),
        _ => Beneath::Passed,
    }
}

/// What a member of `part`, whose context is `context`, is beneath text as drawn.
pub(crate) fn drawn_what(element: &Element, context: &SheetContext<'_>, part: &str) -> Beneath {
    let frame = || Frame::of(&context.placement(&element.path)?);
    match &element.kind {
        Kind::Shape(look) => fill_of(look.fill.as_ref(), frame),
        Kind::Picture { blip_effects, .. } => match (context.node(&element.path), frame()) {
            (Some(Node::Picture(picture)), Some(frame)) => Placed::picture(picture, blip_effects.as_ref(), part, frame)
                .map_or(Beneath::Opaque, |placed| Beneath::Picture(Box::new(placed))),
            _ => Beneath::Opaque,
        },
        Kind::Table(_) | Kind::Diagram(_) | Kind::Frame(_) => Beneath::Opaque,
        Kind::Connector { .. } | Kind::Group { .. } => Beneath::Passed,
    }
}

/// Every member of `elements` that is not a group, back to front.
pub(crate) fn flatten<'e>(elements: &'e [Element], out: &mut Vec<&'e Element>) {
    for element in elements {
        match &element.kind {
            Kind::Group { children, .. } => flatten(children, out),
            _ => out.push(element),
        }
    }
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
