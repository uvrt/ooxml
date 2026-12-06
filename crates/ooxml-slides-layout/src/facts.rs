//! Owns: a slide's design facts ([`design_facts`], pptx-agent 0.1's `design.design_facts`):
//! what a reader sees, measured, never judged -- the palette in use by hue family, sets of
//! like shapes and the fills they carry with the legend that shows them, the largest empty
//! regions of an area with the panels in it, alignment lines and near-misses, the shape
//! vocabulary, the text sizes, and the lines that cross text with their z-order.
//!
//! Each shape comes in as a [`Leaf`]: its measured item ([`crate::Item`]) with what the reads
//! state of it (its colours as written and drawn, its outline, its preset, its text). The
//! only parameters are tolerances ([`Tolerances`]); what the facts mean is the caller's.
//! Lengths are EMU.
//!
//! Must not: read a part, resolve a colour or a size (the caller hands them in), or judge.

use crate::items::{Item, ItemKind, Rect};
use crate::resolve::geometry::length_inside;
use std::cmp::Ordering;

/// EMU per point.
const PT: f64 = 12_700.0;
/// Equal within this (EMU): rounding of the points a tool wrote.
const SAME: f64 = 0.05 * PT;
/// A line crosses text when this much of it (EMU) is inside the text.
const CROSSING: f64 = PT;
/// Theme slots that are accents.
const ACCENTS: [&str; 8] = [
    "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
];
/// Presets whose corners are rounded by an adjustment (its first, 0.1 reads, is the radius).
pub const ROUNDED: [&str; 7] = [
    "roundRect",
    "round1Rect",
    "round2SameRect",
    "round2DiagRect",
    "snipRoundRect",
    "flowChartAlternateProcess",
    "wedgeRoundRectCallout",
];
/// Presets that draw a line.
const LINES: [&str; 10] = [
    "line",
    "straightConnector1",
    "bentConnector2",
    "bentConnector3",
    "bentConnector4",
    "bentConnector5",
    "curvedConnector2",
    "curvedConnector3",
    "curvedConnector4",
    "curvedConnector5",
];

/// A colour as a shape states it.
#[derive(Debug, Clone, PartialEq)]
pub struct Colour {
    /// As the tools write it: `accent2 lumMod=75%`, `#1F4E79`.
    pub text: String,
    /// What it looks like, `#RRGGBB`, where it resolves.
    pub hex: Option<String>,
    /// Its theme slot, for a scheme colour.
    pub slot: Option<String>,
    /// Its kind and value (`system windowText`), the family of one that does not resolve.
    pub raw: String,
}

/// Where a shape uses a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// Its fill.
    Fill,
    /// Its outline.
    Line,
    /// Its text.
    Text,
}

impl Use {
    /// Its name: `fill`, `line`, `text`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Use::Fill => "fill",
            Use::Line => "line",
            Use::Text => "text",
        }
    }
}

/// A shape's own outline (`a:ln`), where it states one that is not `a:noFill`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outline {
    /// Its dash preset, as stated.
    pub dash: Option<String>,
    /// Whether it states a width other than 0.
    pub width: bool,
    /// Whether it states a solid colour.
    pub coloured: bool,
}

/// One shape of the slide, as the facts read it.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaf {
    /// Its address.
    pub id: String,
    /// It, measured.
    pub item: Item,
    /// Its text, trimmed (a shape's; empty for any other kind).
    pub text: String,
    /// Its own preset geometry (`custom` for a freeform).
    pub preset: Option<String>,
    /// Whether it is a placeholder.
    pub placeholder: bool,
    /// Whether it is a title placeholder.
    pub title: bool,
    /// The solid fill it is drawn with.
    pub fill: Option<Colour>,
    /// Every colour it states, with its use, in order: fill, outline, text runs.
    pub colours: Vec<(Use, Colour)>,
    /// Its outline.
    pub outline: Option<Outline>,
    /// A rounded preset's first adjust value, stated or default.
    pub adjustment: Option<f64>,
    /// The size (pt) each of its runs with text is drawn at.
    pub sizes: Vec<f64>,
}

impl Leaf {
    fn line(&self) -> bool {
        self.item.kind == ItemKind::Connector
            || (self.item.kind == ItemKind::Shape && self.preset.as_deref().is_some_and(|p| LINES.contains(&p)))
    }

    fn width(&self) -> f64 {
        self.item.bounds.2 - self.item.bounds.0
    }

    fn height(&self) -> f64 {
        self.item.bounds.3 - self.item.bounds.1
    }
}

/// The facts asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "one switch per kind of fact")]
pub struct Kinds {
    /// The palette.
    pub palette: bool,
    /// Sets of like shapes and legends.
    pub groups: bool,
    /// Empty regions and panels.
    pub empty: bool,
    /// Alignment lines and near-misses.
    pub alignment: bool,
    /// The shape vocabulary.
    pub vocabulary: bool,
    /// The text sizes.
    pub text_sizes: bool,
    /// Lines over text.
    pub z_order: bool,
}

/// The tolerances.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tolerances {
    /// EMU: edges closer than this, but not equal, are near-misses.
    pub within: f64,
    /// Degrees: RGB colours whose hue rounds to one step are one family.
    pub hue: f64,
    /// A fraction: shapes whose sizes agree within it (and share a preset) are like.
    pub size: f64,
    /// EMU: an empty region narrower or lower than this is not reported.
    pub min_empty: f64,
    /// How many empty regions to report.
    pub regions: usize,
}

impl Tolerances {
    /// 0.1's defaults, with `within` EMU.
    #[must_use]
    pub fn new(within: f64) -> Tolerances {
        Tolerances {
            within,
            hue: 20.0,
            size: 0.1,
            min_empty: 36.0 * PT,
            regions: 4,
        }
    }
}

/// One colour as written, where it is used and how often.
#[derive(Debug, Clone, PartialEq)]
pub struct ColourUse {
    /// The colour.
    pub colour: Colour,
    /// How often it is used.
    pub count: usize,
    /// How often by use, in the order first met.
    pub uses: Vec<(Use, usize)>,
    /// The shapes using it.
    pub shapes: Vec<String>,
}

/// Colours of one hue: a theme slot and its tints and shades, or RGB colours of one hue.
#[derive(Debug, Clone, PartialEq)]
pub struct Family {
    /// The slot (`accent2`), `gray`, or `hue 210`.
    pub name: String,
    /// Whether it is chromatic.
    pub accent: bool,
    /// Whether it is a theme slot.
    pub theme: bool,
    /// Its colours, most used first.
    pub variants: Vec<ColourUse>,
}

impl Family {
    /// How often its colours are used.
    #[must_use]
    pub fn count(&self) -> usize {
        self.variants.iter().map(|v| v.count).sum()
    }
}

/// A legend-like group: small swatches, each beside short text (or holding it).
#[derive(Debug, Clone, PartialEq)]
pub struct Legend {
    /// Swatches and their texts.
    pub shapes: Vec<String>,
    /// Each entry's swatch, text and colour as written.
    pub entries: Vec<(String, String, String)>,
    /// A set's fills it shows.
    pub covers: Vec<String>,
    /// A set's fills it does not.
    pub misses: Vec<String>,
}

/// A set of like shapes and the colours their fills carry.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// Their preset.
    pub preset: String,
    /// The shapes.
    pub shapes: Vec<String>,
    /// The typical width and height, EMU.
    pub size: (f64, f64),
    /// Distinct fills, as written.
    pub fills: Vec<String>,
    /// Distinct hue families of the fills.
    pub hues: Vec<String>,
    /// The chromatic ones among them.
    pub accent_hues: Vec<String>,
    /// The legend that shows most of its fills.
    pub legend: Option<Legend>,
}

/// An empty region of the area.
#[derive(Debug, Clone, PartialEq)]
pub struct Empty {
    /// Its box.
    pub rect: Rect,
    /// Its share of the area.
    pub share: f64,
}

/// A large filled shape without text in the area: a panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    /// The shape.
    pub shape: String,
    /// Its fill.
    pub fill: Colour,
    /// The fill's lightness, 0-1.
    pub lightness: Option<f64>,
    /// Its box within the area.
    pub rect: Rect,
}

/// Shapes sharing an edge.
#[derive(Debug, Clone, PartialEq)]
pub struct AlignLine {
    /// `left`, `center`, `right`, `top`, `middle` or `bottom`.
    pub edge: &'static str,
    /// Where, EMU.
    pub at: f64,
    /// The shapes.
    pub shapes: Vec<String>,
}

/// A shape whose edge is close to a line, but not on it.
#[derive(Debug, Clone, PartialEq)]
pub struct NearMiss {
    /// The edge.
    pub edge: &'static str,
    /// The shape off the line.
    pub shape: String,
    /// The line's first shape.
    pub other: String,
    /// The shape's edge less the line's, EMU.
    pub offset: f64,
}

/// The shape vocabulary.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Vocabulary {
    /// Shapes by preset (`placeholder` for a placeholder), most first.
    pub presets: Vec<(String, usize)>,
    /// Square-cornered shapes.
    pub square: usize,
    /// Rounded corners by radius (EMU, to the half point), smallest first.
    pub rounded: Vec<(f64, usize)>,
    /// Outlines by dash.
    pub dashes: Vec<(String, usize)>,
    /// Connectors by preset.
    pub connectors: Vec<(String, usize)>,
}

/// Text of one size.
#[derive(Debug, Clone, PartialEq)]
pub struct TextSize {
    /// The size, pt, one decimal.
    pub size: f64,
    /// Runs of it.
    pub count: usize,
    /// Shapes with it.
    pub shapes: Vec<String>,
}

/// A line crossing a shape's text.
#[derive(Debug, Clone, PartialEq)]
pub struct LineOverText {
    /// The line.
    pub line: String,
    /// The shape.
    pub shape: String,
    /// How much of the line is inside the text, EMU.
    pub crossing: f64,
    /// The line's place in the stacking order.
    pub line_z: usize,
    /// The shape's.
    pub shape_z: usize,
    /// Whether the shape hides what is behind it.
    pub shape_opaque: bool,
}

/// What [`design_facts`] measured; a kind not asked for is `None`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Facts {
    /// Hue families, most used first, and the colours that are not theme colours.
    pub palette: Option<(Vec<Family>, Vec<ColourUse>)>,
    /// Sets of like shapes, largest first, and the legends.
    pub groups: Option<(Vec<Group>, Vec<Legend>)>,
    /// The empty regions, largest first, and the panels.
    pub empty: Option<(Vec<Empty>, Vec<Panel>)>,
    /// Alignment lines and near-misses.
    pub alignment: Option<(Vec<AlignLine>, Vec<NearMiss>)>,
    /// The vocabulary.
    pub vocabulary: Option<Vocabulary>,
    /// Text sizes, largest first.
    pub text_sizes: Option<Vec<TextSize>>,
    /// Lines over text.
    pub z_order: Option<Vec<LineOverText>>,
}

/// The design facts of `leaves` (a slide's shapes, back to front), the empty regions of
/// `area`.
#[must_use]
pub fn design_facts(leaves: &[Leaf], area: Rect, kinds: Kinds, tolerances: Tolerances) -> Facts {
    Facts {
        palette: kinds.palette.then(|| palette(leaves, tolerances.hue)),
        groups: kinds.groups.then(|| groups(leaves, tolerances)),
        empty: kinds.empty.then(|| empty(leaves, area, tolerances)),
        alignment: kinds.alignment.then(|| alignment(leaves, tolerances.within)),
        vocabulary: kinds.vocabulary.then(|| vocabulary(leaves)),
        text_sizes: kinds.text_sizes.then(|| text_sizes(leaves)),
        z_order: kinds.z_order.then(|| lines_over_text(leaves)),
    }
}

/// Python's `colorsys.rgb_to_hls` of a `#RRGGBB`.
#[must_use]
pub fn hls(hex: Option<&str>) -> Option<(f64, f64, f64)> {
    let value = hex?.trim_start_matches('#');
    let channel = |at: usize| {
        value
            .get(at..at + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .map(|c| f64::from(c) / 255.0)
    };
    let (r, g, b) = (channel(0)?, channel(2)?, channel(4)?);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let (sum, range) = (high + low, high - low);
    let light = sum / 2.0;
    #[allow(clippy::float_cmp, reason = "as colorsys: one channel is the largest exactly")]
    {
        if low == high {
            return Some((0.0, light, 0.0));
        }
        let saturation = if light <= 0.5 {
            range / sum
        } else {
            range / (2.0 - high - low)
        };
        let (rc, gc, bc) = ((high - r) / range, (high - g) / range, (high - b) / range);
        let hue = if r == high {
            bc - gc
        } else if g == high {
            2.0 + rc - bc
        } else {
            4.0 + gc - rc
        };
        Some(((hue / 6.0).rem_euclid(1.0), light, saturation))
    }
}

/// A colour's family: `(name, accent, theme)`.
fn family(colour: &Colour, hue_tolerance: f64) -> (String, bool, bool) {
    if let Some(slot) = &colour.slot {
        return (slot.clone(), ACCENTS.contains(&slot.as_str()), true);
    }
    let Some((hue, light, saturation)) = hls(colour.hex.as_deref()) else {
        return (colour.raw.clone(), false, false);
    };
    if saturation < 0.15 || !(0.08..=0.95).contains(&light) {
        return ("gray".into(), false, false);
    }
    let step = hue_tolerance.max(1.0);
    #[allow(clippy::cast_possible_truncation, reason = "a hue is below 360")]
    let bucket = ((hue * 360.0 / step).round_ties_even() * step) as i64;
    (format!("hue {}", bucket.rem_euclid(360)), true, false)
}

fn palette(leaves: &[Leaf], hue_tolerance: f64) -> (Vec<Family>, Vec<ColourUse>) {
    let mut uses: Vec<ColourUse> = Vec::new();
    let mut families: Vec<(Family, Vec<usize>)> = Vec::new();
    for leaf in leaves {
        for (use_, colour) in &leaf.colours {
            let at = if let Some(at) = uses.iter().position(|u| u.colour.text == colour.text) {
                at
            } else {
                uses.push(ColourUse {
                    colour: colour.clone(),
                    count: 0,
                    uses: Vec::new(),
                    shapes: Vec::new(),
                });
                let (name, accent, theme) = family(colour, hue_tolerance);
                let at = uses.len() - 1;
                match families.iter_mut().find(|(f, _)| f.name == name) {
                    Some((_, members)) => members.push(at),
                    None => families.push((
                        Family {
                            name,
                            accent,
                            theme,
                            variants: Vec::new(),
                        },
                        vec![at],
                    )),
                }
                at
            };
            if let Some(entry) = uses.get_mut(at) {
                entry.count += 1;
                bump(&mut entry.uses, *use_);
                if !entry.shapes.contains(&leaf.id) {
                    entry.shapes.push(leaf.id.clone());
                }
            }
        }
    }
    let mut ordered: Vec<Family> = families
        .into_iter()
        .map(|(mut family, members)| {
            family.variants = members.iter().filter_map(|&k| uses.get(k).cloned()).collect();
            family.variants.sort_by_key(|v| std::cmp::Reverse(v.count));
            family
        })
        .collect();
    ordered.sort_by(|a, b| b.count().cmp(&a.count()).then_with(|| a.name.cmp(&b.name)));
    let mut non_theme: Vec<ColourUse> = uses.into_iter().filter(|u| u.colour.slot.is_none()).collect();
    non_theme.sort_by_key(|u| std::cmp::Reverse(u.count));
    (ordered, non_theme)
}

fn bump<K: PartialEq>(counts: &mut Vec<(K, usize)>, key: K) {
    match counts.iter_mut().find(|(k, _)| *k == key) {
        Some((_, n)) => *n += 1,
        None => counts.push((key, 1)),
    }
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance * a.abs().max(b.abs()).max(1.0)
}

/// Small filled shapes each beside short text (or holding it), two or more in a row or a
/// column: what reads as a legend.
fn legends(leaves: &[Leaf]) -> Vec<Legend> {
    let entries = swatches(leaves);
    if entries.len() < 2 {
        return Vec::new();
    }
    let tolerance = 4.0 * PT;
    let mut out = Vec::new();
    let mut used = vec![false; entries.len()];
    for (i, (swatch, _, _)) in entries.iter().enumerate() {
        if used.get(i).copied().unwrap_or(true) {
            continue;
        }
        let mut members = vec![i];
        for (j, (other, _, _)) in entries.iter().enumerate().skip(i + 1) {
            if used.get(j).copied().unwrap_or(true) {
                continue;
            }
            let (s, o) = (swatch.item.bounds, other.item.bounds);
            let same_size = close(swatch.width(), other.width(), 0.25) && close(swatch.height(), other.height(), 0.25);
            let column = (s.0 - o.0).abs() <= tolerance;
            let row = ((s.1 + s.3) / 2.0 - (o.1 + o.3) / 2.0).abs() <= tolerance;
            if same_size && (column || row) {
                members.push(j);
            }
        }
        if members.len() < 2 {
            continue;
        }
        let mut legend = Legend {
            shapes: Vec::new(),
            entries: Vec::new(),
            covers: Vec::new(),
            misses: Vec::new(),
        };
        for &k in &members {
            if let Some(flag) = used.get_mut(k) {
                *flag = true;
            }
            let Some((s, t, c)) = entries.get(k) else {
                continue;
            };
            legend.shapes.push(s.id.clone());
            if !std::ptr::eq(*s, *t) {
                legend.shapes.push(t.id.clone());
            }
            legend.entries.push((s.id.clone(), t.text.clone(), c.clone()));
        }
        out.push(legend);
    }
    out
}

/// Each small filled shape with its label: its own short text, else the nearest short text
/// beside it to the right; and its fill as written.
fn swatches(leaves: &[Leaf]) -> Vec<(&Leaf, &Leaf, String)> {
    let short = |leaf: &Leaf| !leaf.text.is_empty() && leaf.text.chars().count() <= 40;
    let texts: Vec<&Leaf> = leaves
        .iter()
        .filter(|l| short(l) && !l.line() && !l.text.contains('\n'))
        .collect();
    let mut out = Vec::new();
    for leaf in leaves {
        if leaf.line() || leaf.item.kind != ItemKind::Shape {
            continue;
        }
        let Some(colour) = &leaf.fill else {
            continue;
        };
        if leaf.width().max(leaf.height()) > 40.0 * PT {
            continue;
        }
        let b = leaf.item.bounds;
        let label = if short(leaf) {
            Some(leaf)
        } else {
            let mut best: Option<(f64, &Leaf)> = None;
            for &text in texts.iter().filter(|t| !std::ptr::eq(**t, leaf)) {
                let t = text.item.bounds;
                let gap = (t.0 - b.2).max(b.0 - t.2).max(0.0);
                let middle = (b.1 + b.3) / 2.0;
                let beside = t.1 - SAME <= middle && middle <= t.3 + SAME;
                if beside && gap <= 24.0 * PT && t.0 >= b.0 && best.is_none_or(|(g, _)| gap < g) {
                    best = Some((gap, text));
                }
            }
            best.map(|(_, text)| text)
        };
        if let Some(label) = label {
            out.push((leaf, label, colour.text.clone()));
        }
    }
    out
}

fn groups(leaves: &[Leaf], tolerances: Tolerances) -> (Vec<Group>, Vec<Legend>) {
    let legends = legends(leaves);
    let in_legend = |id: &str| legends.iter().any(|l| l.shapes.iter().any(|s| s == id));
    let candidates: Vec<&Leaf> = leaves
        .iter()
        .filter(|l| l.item.kind == ItemKind::Shape && !l.line() && !l.title && l.fill.is_some() && !in_legend(&l.id))
        .collect();
    let mut parent: Vec<usize> = (0..candidates.len()).collect();
    let tolerance = tolerances.size;
    for (i, a) in candidates.iter().enumerate() {
        for (j, b) in candidates.iter().enumerate().skip(i + 1) {
            if a.preset != b.preset {
                continue;
            }
            let like = (close(a.width(), b.width(), tolerance) && close(a.height(), b.height(), tolerance))
                // bars: one height, widths as long as their data
                || (close(a.height(), b.height(), tolerance) && a.text.is_empty() == b.text.is_empty());
            if like {
                let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
                if let Some(p) = parent.get_mut(rj) {
                    *p = ri;
                }
            }
        }
    }
    let mut sets: Vec<(usize, Vec<&Leaf>)> = Vec::new();
    for (i, leaf) in candidates.iter().enumerate() {
        let r = root(&mut parent, i);
        match sets.iter_mut().find(|(k, _)| *k == r) {
            Some((_, members)) => members.push(leaf),
            None => sets.push((r, vec![leaf])),
        }
    }
    let mut out: Vec<Group> = sets
        .into_iter()
        .filter(|(_, m)| m.len() >= 2)
        .map(|(_, members)| group(&members, &legends, tolerances.hue))
        .collect();
    out.sort_by(|a, b| {
        b.shapes
            .len()
            .cmp(&a.shapes.len())
            .then_with(|| a.preset.cmp(&b.preset))
    });
    (out, legends)
}

/// A set of like shapes with its fills, their hue families, and the legend that shows most
/// of them.
fn group(members: &[&Leaf], legends: &[Legend], hue_tolerance: f64) -> Group {
    let (mut fills, mut hues, mut accents) = (Vec::new(), Vec::new(), Vec::new());
    for colour in members.iter().filter_map(|l| l.fill.as_ref()) {
        if !fills.contains(&colour.text) {
            fills.push(colour.text.clone());
        }
        let (name, accent, _) = family(colour, hue_tolerance);
        if !hues.contains(&name) {
            if accent {
                accents.push(name.clone());
            }
            hues.push(name);
        }
    }
    let median = |mut values: Vec<f64>| {
        values.sort_by(|a, b| numeric(*a, *b));
        values.get(values.len() / 2).copied().unwrap_or(0.0)
    };
    let size = (
        median(members.iter().map(|l| l.width()).collect()),
        median(members.iter().map(|l| l.height()).collect()),
    );
    let mut best: Option<(&Legend, Vec<String>)> = None;
    for legend in legends {
        let covers: Vec<String> = fills
            .iter()
            .filter(|f| legend.entries.iter().any(|(_, _, c)| c == *f))
            .cloned()
            .collect();
        if !covers.is_empty() && best.as_ref().is_none_or(|(_, b)| covers.len() > b.len()) {
            best = Some((legend, covers));
        }
    }
    let legend = best.map(|(legend, covers)| Legend {
        shapes: legend.shapes.clone(),
        entries: legend.entries.clone(),
        misses: fills.iter().filter(|f| !covers.contains(f)).cloned().collect(),
        covers,
    });
    Group {
        preset: members
            .first()
            .and_then(|l| l.preset.clone())
            .unwrap_or_else(|| "custom".into()),
        shapes: members.iter().map(|l| l.id.clone()).collect(),
        size,
        fills,
        hues,
        accent_hues: accents,
        legend,
    }
}

/// A union-find root, halving the path.
fn root(parent: &mut [usize], mut i: usize) -> usize {
    loop {
        let Some(&p) = parent.get(i) else {
            return i;
        };
        if p == i {
            return i;
        }
        let grand = parent.get(p).copied().unwrap_or(p);
        if let Some(slot) = parent.get_mut(i) {
            *slot = grand;
        }
        i = grand;
    }
}

/// The largest empty rectangles of `area` among what the shapes show, greedily, and the
/// panels in it. Where a shape shows: its text's region for text with neither fill nor
/// outline ([`Item::region`]), else its box.
fn empty(leaves: &[Leaf], area: Rect, tolerances: Tolerances) -> (Vec<Empty>, Vec<Panel>) {
    let (ax0, ay0, ax1, ay1) = area;
    let total = ((ax1 - ax0) * (ay1 - ay0)).max(1.0);
    let mut obstacles = Vec::new();
    let mut panels = Vec::new();
    for leaf in leaves.iter().filter(|l| !l.title) {
        let shown = match (leaf.item.text, leaf.item.region) {
            (true, Some(region)) => region,
            _ => leaf.item.bounds,
        };
        let (x0, y0) = (shown.0.max(ax0), shown.1.max(ay0));
        let (x1, y1) = (shown.2.min(ax1), shown.3.min(ay1));
        if (x1 <= x0 && y1 <= y0) || x1 < x0 || y1 < y0 {
            continue;
        }
        let size = (x1 - x0) * (y1 - y0);
        if size >= 0.9 * total {
            continue; // a background, not content
        }
        if let (true, Some(fill)) = (leaf.text.is_empty(), &leaf.fill) {
            if size >= 0.04 * total {
                panels.push(Panel {
                    shape: leaf.id.clone(),
                    fill: fill.clone(),
                    lightness: hls(fill.hex.as_deref()).map(|(_, l, _)| l),
                    rect: (x0, y0, x1, y1),
                });
            }
        }
        // a line is an obstacle as thin as it is drawn
        obstacles.push((x0, y0, x1.max(x0 + 1.0), y1.max(y0 + 1.0)));
    }
    let mut found = Vec::new();
    for _ in 0..tolerances.regions {
        let Some(best) = largest_empty(&obstacles, area) else {
            break;
        };
        let (x0, y0, x1, y1) = best;
        if x1 - x0 < tolerances.min_empty || y1 - y0 < tolerances.min_empty {
            break;
        }
        found.push(Empty {
            rect: best,
            share: (x1 - x0) * (y1 - y0) / total,
        });
        obstacles.push(best);
    }
    (found, panels)
}

/// The largest rectangle of `area` no obstacle overlaps: on the grid of the obstacles'
/// edges, the largest rectangle under each row's histogram of free heights.
fn largest_empty(obstacles: &[Rect], area: Rect) -> Option<Rect> {
    let (ax0, ay0, ax1, ay1) = area;
    let edges = |low: f64, high: f64, values: &mut dyn Iterator<Item = f64>| {
        let mut out: Vec<f64> = vec![low, high];
        out.extend(values.filter(|v| low < *v && *v < high));
        out.sort_by(|a, b| numeric(*a, *b));
        out.dedup_by(|a, b| numeric(*a, *b).is_eq());
        out
    };
    let xs = edges(ax0, ax1, &mut obstacles.iter().flat_map(|o| [o.0, o.2]));
    let ys = edges(ay0, ay1, &mut obstacles.iter().flat_map(|o| [o.1, o.3]));
    let (nx, ny) = (xs.len().checked_sub(1)?, ys.len().checked_sub(1)?);
    if nx == 0 || ny == 0 {
        return None;
    }
    let right = |v: f64| xs.partition_point(|x| *x <= v);
    let left = |v: f64| xs.partition_point(|x| *x < v);
    let mut full = vec![vec![false; nx]; ny];
    for o in obstacles {
        let (i0, i1) = (right(o.0).saturating_sub(1), left(o.2).min(nx));
        let (j0, j1) = (
            ys.partition_point(|y| *y <= o.1).saturating_sub(1),
            ys.partition_point(|y| *y < o.3).min(ny),
        );
        for row in full.iter_mut().take(j1).skip(j0) {
            for cell in row.iter_mut().take(i1).skip(i0) {
                *cell = true;
            }
        }
    }
    let at = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(0.0);
    let mut prefix = vec![0.0];
    for i in 0..nx {
        prefix.push(at(&prefix, i) + (at(&xs, i + 1) - at(&xs, i)));
    }
    let mut heights = vec![0.0_f64; nx];
    let mut best = None;
    let mut best_area = 0.0;
    for (j, row) in full.iter().enumerate() {
        let h = at(&ys, j + 1) - at(&ys, j);
        for (height, blocked) in heights.iter_mut().zip(row) {
            *height = if *blocked { 0.0 } else { *height + h };
        }
        let mut stack: Vec<usize> = Vec::new();
        for i in 0..=nx {
            let current = if i < nx { at(&heights, i) } else { 0.0 };
            while let Some(&top) = stack.last() {
                let height = at(&heights, top);
                if height < current {
                    break;
                }
                stack.pop();
                let from = stack.last().map_or(0, |s| s + 1);
                let size = (at(&prefix, i) - at(&prefix, from)) * height;
                if height > 0.0 && size > best_area {
                    best_area = size;
                    let bottom = at(&ys, j + 1);
                    best = Some((at(&xs, from), bottom - height, at(&xs, i), bottom));
                }
            }
            stack.push(i);
        }
    }
    best
}

/// Where a box has an edge.
type Edge = fn(Rect) -> f64;

/// Each edge's name and where a box has it.
const EDGES: [(&str, Edge); 6] = [
    ("left", |b| b.0),
    ("center", |b| (b.0 + b.2) / 2.0),
    ("right", |b| b.2),
    ("top", |b| b.1),
    ("middle", |b| (b.1 + b.3) / 2.0),
    ("bottom", |b| b.3),
];

/// The alignment lines of `leaves` (edges and centres at most 0.05 pt apart, two shapes or
/// more) and their near misses (neighbouring lines more than 0.05 pt and at most `within`
/// apart, the smaller off the larger), lines, titles and empty boxes left out (0.1's
/// `design._alignment`): the design facts' and the check's one engine.
pub fn alignment(leaves: &[Leaf], within: f64) -> (Vec<AlignLine>, Vec<NearMiss>) {
    let shapes: Vec<&Leaf> = leaves
        .iter()
        .filter(|l| !l.line() && !l.title && l.width() > 0.0 && l.height() > 0.0)
        .collect();
    let mut lines = Vec::new();
    let mut misses = Vec::new();
    for (edge, value) in EDGES {
        let mut points: Vec<(f64, &str)> = shapes.iter().map(|l| (value(l.item.bounds), l.id.as_str())).collect();
        points.sort_by(|a, b| numeric(a.0, b.0).then_with(|| a.1.cmp(b.1)));
        let mut clusters: Vec<Vec<(f64, &str)>> = Vec::new();
        for point in points {
            match clusters.last_mut() {
                Some(last) if last.last().is_some_and(|p| point.0 - p.0 <= SAME) => last.push(point),
                _ => clusters.push(vec![point]),
            }
        }
        for cluster in clusters.iter().filter(|c| c.len() >= 2) {
            lines.push(AlignLine {
                edge,
                at: cluster.first().map_or(0.0, |p| p.0),
                shapes: cluster.iter().map(|(_, s)| (*s).to_owned()).collect(),
            });
        }
        for pair in clusters.windows(2) {
            let [first, second] = pair else {
                continue;
            };
            let (Some(last), Some(next)) = (first.last(), second.first()) else {
                continue;
            };
            let gap = next.0 - last.0;
            if SAME < gap && gap <= within {
                // the smaller cluster is the one off the line
                let (off, line) = if second.len() <= first.len() {
                    (second, first)
                } else {
                    (first, second)
                };
                let Some(&(at, other)) = line.first() else {
                    continue;
                };
                for (point, shape) in off {
                    misses.push(NearMiss {
                        edge,
                        shape: (*shape).to_owned(),
                        other: other.to_owned(),
                        offset: point - at,
                    });
                }
            }
        }
    }
    lines.sort_by(|a, b| {
        b.shapes
            .len()
            .cmp(&a.shapes.len())
            .then_with(|| a.edge.cmp(b.edge))
            .then_with(|| numeric(a.at, b.at))
    });
    (lines, misses)
}

fn vocabulary(leaves: &[Leaf]) -> Vocabulary {
    let mut out = Vocabulary::default();
    for leaf in leaves {
        match leaf.item.kind {
            ItemKind::Connector => {
                let kind = leaf.preset.clone().unwrap_or_else(|| "straightConnector1".into());
                bump(&mut out.connectors, kind);
            }
            ItemKind::Shape => {
                let preset = if leaf.placeholder {
                    "placeholder".to_owned()
                } else {
                    leaf.preset.clone().unwrap_or_else(|| "custom".into())
                };
                if ROUNDED.contains(&preset.as_str()) {
                    let adjustment = leaf.adjustment.unwrap_or(16_667.0);
                    let short = leaf.width().min(leaf.height());
                    let radius = (adjustment / 100_000.0 * short / PT * 2.0).round_ties_even() / 2.0 * PT;
                    match out.rounded.iter_mut().find(|(r, _)| numeric(*r, radius).is_eq()) {
                        Some((_, n)) => *n += 1,
                        None => out.rounded.push((radius, 1)),
                    }
                } else if matches!(preset.as_str(), "rect" | "flowChartProcess" | "snip1Rect") && !leaf.line() {
                    out.square += 1;
                }
                bump(&mut out.presets, preset);
            }
            _ => {}
        }
        if matches!(leaf.item.kind, ItemKind::Shape | ItemKind::Connector) {
            if let Some(outline) = &leaf.outline {
                if leaf.line() || outline.width || outline.coloured {
                    let dash = outline
                        .dash
                        .clone()
                        .filter(|d| !d.is_empty())
                        .unwrap_or_else(|| "solid".into());
                    bump(&mut out.dashes, dash);
                }
            }
        }
    }
    out.presets.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    out.rounded.sort_by(|a, b| numeric(a.0, b.0));
    out
}

fn text_sizes(leaves: &[Leaf]) -> Vec<TextSize> {
    let mut out: Vec<TextSize> = Vec::new();
    for leaf in leaves.iter().filter(|l| !l.text.is_empty()) {
        for &size in &leaf.sizes {
            let size = round_to(size, 1);
            let at = out
                .iter()
                .position(|s| numeric(s.size, size).is_eq())
                .unwrap_or_else(|| {
                    out.push(TextSize {
                        size,
                        count: 0,
                        shapes: Vec::new(),
                    });
                    out.len() - 1
                });
            if let Some(entry) = out.get_mut(at) {
                entry.count += 1;
                if !entry.shapes.contains(&leaf.id) {
                    entry.shapes.push(leaf.id.clone());
                }
            }
        }
    }
    out.sort_by(|a, b| numeric(b.size, a.size));
    out
}

/// Every line crossing a shape's text, in front of it or behind it: across its text area
/// where it is opaque, else across where its text shows.
fn lines_over_text(leaves: &[Leaf]) -> Vec<LineOverText> {
    let mut out = Vec::new();
    for line in leaves {
        let Some(route) = &line.item.route else {
            continue;
        };
        for leaf in leaves.iter().filter(|l| l.item.text && l.item.order != line.item.order) {
            let Some(region) = leaf.item.region else {
                continue;
            };
            let region = match (leaf.item.opaque, leaf.item.area) {
                (true, Some(area)) => area,
                _ => region,
            };
            let crossing = length_inside(route, region);
            if crossing > CROSSING {
                out.push(LineOverText {
                    line: line.id.clone(),
                    shape: leaf.id.clone(),
                    crossing,
                    line_z: line.item.order,
                    shape_z: leaf.item.order,
                    shape_opaque: leaf.item.opaque,
                });
            }
        }
    }
    out
}

/// Two numbers ordered as Python orders them: `-0.0` equal to `0.0`.
fn numeric(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// Python's `round(value, digits)`: the nearest, ties to even on the exact value.
#[must_use]
pub fn round_to(value: f64, digits: usize) -> f64 {
    format!("{value:.digits$}").parse().unwrap_or(value)
}

#[cfg(test)]
mod tests;
