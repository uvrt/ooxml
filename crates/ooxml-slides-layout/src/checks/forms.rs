//! Owns: where a drawn form runs through another shape's letters ([`Forms::through`]): the outline
//! of a form without a fill, and the edge of a filled one a text lies half on and half off; and how
//! much of a line shows where it crosses a text ([`Forms::shown`]).
//!
//! Judged by what is drawn: the form's own path as the painter makes it
//! ([`ooxml_render::geometry`], [`ooxml_render::curves`]) with its stroke's width, turned and
//! grouped as its shape is, against each line's letters (from the capitals' top to the baseline,
//! across what is written). Not told: what a filled form between the two hides, a form too much
//! like what is behind it to be seen ([`EDGE_SEEN`], [`LINE_SEEN`]), and a text wholly on a stroke as
//! wide as a band. Where two texts meet and what turned shapes show is [`meet`]'s; a text past the
//! panel it stands on [`past`]'s; what hides the letters of a shape further back [`hides`]'s, those of a table's cells [`cells`]'s; the slide's
//! shapes over the texts of its layout and master [`template`]'s. What is behind is the slide's own shapes and its background: over a picture or a
//! pattern a form counts as seen, over a gradient where it stands out from one of its colours.
//!
//! Must not: lay text out, or say what a reply carries.

use super::{Overlap, CROSSING};
use crate::fit::{Fitting, TextFit};
use crate::items::{shown, Item, ItemKind, Rect};
use crate::opacity::Opacity;
use crate::resolve::geometry::{Placement, Point};
use crate::resolve::{Kind, Layer, ResolvedSlide, SheetContext};
use hides::Shown;
use ooxml_colour::{wcag, ResolvedColour};
use ooxml_drawingml::drawable::{self, TextRun};
use ooxml_drawingml::layout::metrics::line_font_size;
use ooxml_drawingml::layout::{Anchor, Column, LineContent, Segment};
use ooxml_drawingml::resolve::Resolved;
use ooxml_drawingml::units::{emu_to_px, px_to_emu};
use ooxml_render::curves::painted;
use ooxml_render::geometry::render_geometry;
use ooxml_slides::timing::Staged;
use std::cell::OnceCell;

/// The least contrast (WCAG's ratio) a filled form's edge has with what is behind it to be told:
/// pale panels side by side, as a matrix has, leave the text over them as it is.
const EDGE_SEEN: f64 = 1.5;
/// The same of a line: told however light, unless it cannot be seen.
const LINE_SEEN: f64 = 1.1;
/// A fill this opaque hides what is behind it.
const HIDES: f64 = 0.99;
/// The pieces each curve is cut in: within a tenth of a point of a circle as large as a slide.
const PIECES: u32 = 16;
/// How far (EMU, two inches) a form may draw past its frame: half its stroke, a callout's tail.
const REACH: f64 = 144.0 * CROSSING;
/// How high the capitals stand, in ems.
const CAPITALS: f64 = 0.7;
/// Spaces in a row that are a gap in the text, not a space between words.
const GAP: &str = "   ";

/// The letters of a line on the slide: its corners in turn.
type Letters = [Point; 4];

/// What a shape draws, on the slide.
struct Form {
    /// Its outline's paths, where it is drawn with one.
    strokes: Vec<Vec<Point>>,
    /// The outline's width, EMU.
    width: f64,
    /// Its outline's colours.
    ink: Vec<ResolvedColour>,
    /// What it fills: a point inside an odd number of them is in.
    rings: Vec<Vec<Point>>,
    /// Its fill's colours (`None`: a picture's or a pattern's).
    fill: Option<Vec<ResolvedColour>>,
    /// The box around its paths, the stroke's width included.
    around: Rect,
}

/// The forms and the letters of a slide's shapes, each made when first asked for.
pub(super) struct Forms<'a> {
    slide: &'a ResolvedSlide,
    sheet: &'a SheetContext<'a>,
    items: &'a [Item],
    texts: &'a [TextFit],
    made: Vec<OnceCell<Option<Form>>>,
    /// What each shows beside its fill, and what its picture hides ([`hides`]).
    shown: Vec<OnceCell<Shown>>,
    opacities: Vec<OnceCell<Option<Opacity>>>,
    /// The shapes the slide's animations bring in or take away, by id.
    staged: OnceCell<Staged>,
    fitting: &'a Fitting<'a>,
    /// How many pieces of paths were held against lines of letters.
    #[cfg(test)]
    looked: std::cell::Cell<usize>,
}

fn colours(fill: &Resolved) -> Option<Vec<ResolvedColour>> {
    match fill {
        Resolved::None => Some(Vec::new()),
        Resolved::Solid(colour) => Some(vec![*colour]),
        Resolved::Gradient(gradient) => Some(gradient.stops.iter().map(|s| s.colour).collect()),
        Resolved::Pattern { .. } | Resolved::Image(_) => None,
    }
}

/// Whether any of `colours` shows.
fn shows(colours: Option<&[ResolvedColour]>) -> bool {
    colours.is_none_or(|all| all.iter().any(|c| c.alpha > 0.0))
}

impl Form {
    /// What a shape or a connector drawn as `kind` and placed as `placement` draws; `None` for
    /// another member.
    fn of(kind: &Kind, placement: &Placement) -> Option<Form> {
        let (geometry, fill, outline) = match kind {
            Kind::Shape(look) => (&look.geometry, look.fill.as_ref(), look.outline.as_ref()),
            Kind::Connector { geometry, outline, .. } => (geometry, None, outline.as_ref()),
            _ => return None,
        };
        let frame = placement.frame.as_ref()?;
        let (width, height) = (emu_to_px(frame.width), emu_to_px(frame.height));
        let element = render_geometry(&drawable::Geometry::from(geometry), width, height, None);
        let paths = |paint: &str| -> Vec<Vec<Point>> {
            let place = |points: Vec<Point>| {
                let points: Vec<Point> = points.iter().map(|p| (px_to_emu(p.0), px_to_emu(p.1))).collect();
                placement.on_slide(&points)
            };
            painted(&element, paint)
                .iter()
                .filter_map(|s| place(s.points(PIECES)))
                .collect()
        };
        let fill = fill.map_or(Some(Vec::new()), |paint| colours(&paint.fill));
        let ink = outline.and_then(|o| colours(o.fill.as_ref()?)).unwrap_or_default();
        let width = outline.map_or(0.0, |o| o.width);
        let strokes = if shows(Some(&ink)) { paths("stroke") } else { Vec::new() };
        let rings = if shows(fill.as_deref()) {
            paths("fill")
        } else {
            Vec::new()
        };
        let (left, top, right, bottom) = around(strokes.iter().chain(&rings).flatten());
        let half = width / 2.0;
        Some(Form {
            around: (left - half, top - half, right + half, bottom + half),
            strokes,
            width,
            ink,
            rings,
            fill,
        })
    }

    /// What it is drawn around: its fill's paths, else its outline's.
    fn filled(&self) -> &[Vec<Point>] {
        if self.rings.is_empty() {
            &self.strokes
        } else {
            &self.rings
        }
    }

    /// Whether its fill hides what is behind it.
    fn is_solid(&self) -> bool {
        let solid = |all: &Vec<ResolvedColour>| !all.is_empty() && all.iter().all(|c| c.alpha >= HIDES);
        self.fill.as_ref().is_none_or(solid)
    }

    /// Whether its fill hides what is behind it at `p`.
    fn covers(&self, p: Point) -> bool {
        self.is_solid() && self.fills(p)
    }

    /// Whether its fill is all over `line`, or nowhere on it; `None` where its edge runs through.
    fn all_over(&self, line: &Letters) -> Option<bool> {
        let place = around(line.iter());
        let mut edges = self.rings.iter().flat_map(|ring| sides(ring));
        let cut = meets(self.around, place, 0.0)
            && edges.any(|(a, b)| meets(around([a, b].iter()), place, 0.0) && inside(a, b, line, 0.0).is_some());
        (!cut).then(|| self.fills(along(line[0], line[2], 0.5)))
    }

    /// Whether its fill is at `p`.
    fn fills(&self, p: Point) -> bool {
        meets(self.around, (p.0, p.1, p.0, p.1), 0.0) && holds(&self.rings, p)
    }
}

fn length(a: Point, b: Point) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

fn along(a: Point, b: Point, t: f64) -> Point {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// The sides of a closed path of points.
fn sides(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1).take(points.len()))
}

fn holds(rings: &[Vec<Point>], (x, y): Point) -> bool {
    let crossed = rings
        .iter()
        .flat_map(|ring| sides(ring))
        .filter(|&((ax, ay), (bx, by))| (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax));
    crossed.count() % 2 == 1
}

/// The point of `a`-`b` nearest to `p`.
fn nearest(p: Point, a: Point, b: Point) -> Point {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let square = dx * dx + dy * dy;
    let t = if square == 0.0 {
        0.0
    } else {
        ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / square
    };
    along(a, b, t.clamp(0.0, 1.0))
}

/// The part of `a`-`b` (from and to, 0 to 1) inside `letters` grown by `by` on every side.
fn inside(a: Point, b: Point, letters: &Letters, by: f64) -> Option<(f64, f64)> {
    let turn: f64 = sides(letters).map(|(p, q)| p.0 * q.1 - q.0 * p.1).sum();
    let (mut low, mut high) = (0.0_f64, 1.0_f64);
    for (p, q) in sides(letters) {
        let side = length(p, q);
        if side == 0.0 {
            return None;
        }
        // how far inside this side
        let depth = |r: Point| ((q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)) / side * turn.signum() + by;
        let (from, to) = (depth(a), depth(b));
        if from < 0.0 && to < 0.0 {
            return None;
        }
        if from < 0.0 {
            low = low.max(from / (from - to));
        } else if to < 0.0 {
            high = high.min(from / (from - to));
        }
    }
    (low < high).then_some((low, high))
}

fn pieces(paths: &[Vec<Point>]) -> impl Iterator<Item = (Point, Point)> + '_ {
    paths
        .iter()
        .flat_map(|p| p.iter().copied().zip(p.iter().copied().skip(1)))
}

/// How much of `paths` is inside `letters`, each grown by `by`, where `seen` says so of the point
/// on the path and the letters' point nearest to it.
fn through(paths: &[Vec<Point>], letters: &[Letters], by: f64, seen: &dyn Fn(Point, Point) -> bool) -> f64 {
    let mut sum = 0.0;
    let all = around(letters.iter().flatten());
    for (a, b) in pieces(paths) {
        if !meets(around([a, b].iter()), all, by.max(0.0)) {
            continue;
        }
        for line in letters {
            let Some((from, to)) = inside(a, b, line, by) else {
                continue;
            };
            let long = (to - from) * length(a, b);
            // looked at every point's length
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a slide's length in points"
            )]
            let count = (long / CROSSING).ceil().max(1.0) as u32;
            for n in 0..count {
                let p = along(a, b, from + (f64::from(n) + 0.5) / f64::from(count) * (to - from));
                let on = if by > 0.0 && inside(p, (p.0 + 1.0, p.1), line, 0.0).is_none() {
                    let near = sides(line).map(|(c, d)| nearest(p, c, d));
                    near.min_by(|c, d| length(*c, p).total_cmp(&length(*d, p))).unwrap_or(p)
                } else {
                    p
                };
                if seen(p, on) {
                    sum += long / f64::from(count);
                }
            }
        }
    }
    sum
}

fn around<'p>(points: impl Iterator<Item = &'p Point>) -> Rect {
    points.fold(
        (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
        |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
    )
}

fn meets(a: Rect, b: Rect, by: f64) -> bool {
    a.0 - by <= b.2 && b.0 <= a.2 + by && a.1 - by <= b.3 && b.1 <= a.3 + by
}

/// The letters of each line of `fit` on the slide; none of a vertical text's, nor of a line with a
/// gap in it (tabs, spaces in a row), where a form may stand.
fn letters(fit: &TextFit, placement: &Placement) -> Vec<Letters> {
    lines_of(fit, placement, 0.0, false)
}

/// The same with the lines that have a gap in them where `gaps`, down to `below` ems under the
/// baseline.
fn lines_of(fit: &TextFit, placement: &Placement, below: f64, gaps: bool) -> Vec<Letters> {
    if fit.layout.body.properties.vert != "horz" {
        return Vec::new();
    }
    let asked = rows(fit).into_iter().filter(|row| gaps || !row.has_gap());
    asked
        .filter_map(|row| {
            let (top, foot) = (row.base - CAPITALS * row.size, row.base + below * row.size);
            letters_at(fit, placement, (row.left, top, row.right, foot))
        })
        .collect()
}

/// A line of a text that shows something, as laid out in its frame, px.
struct Row<'t> {
    column: &'t Column,
    /// The runs of its paragraph, and its part of each.
    runs: &'t [TextRun],
    segments: &'t [Segment],
    anchor: Anchor,
    left: f64,
    right: f64,
    /// Its baseline, and the size of its letters.
    base: f64,
    size: f64,
}

impl Row<'_> {
    fn text(&self) -> String {
        self.segments.iter().map(|s| s.text.as_str()).collect()
    }

    fn has_gap(&self) -> bool {
        let text = self.text();
        text.contains('\t') || text.trim().contains(GAP)
    }
}

/// The lines of `fit` that show something.
fn rows(fit: &TextFit) -> Vec<Row<'_>> {
    let mut out = Vec::new();
    for column in &fit.layout.columns {
        for line in &column.lines {
            let LineContent::Text { segments, .. } = &line.content else {
                continue;
            };
            if segments.iter().all(|s| s.text.trim().is_empty()) {
                continue;
            }
            let paragraph = fit.layout.body.paragraphs.get(line.paragraph);
            let runs = paragraph.map_or(&[][..], |p| &p.runs);
            let own = segments.iter().filter_map(|s| runs.get(s.run)).map(|r| &r.properties);
            let width = line.drawn_width();
            let left = line.anchor.left(line.x, width);
            out.push(Row {
                column,
                runs,
                segments,
                anchor: line.anchor,
                left,
                right: left + width,
                base: column.y_start + line.baseline,
                size: line_font_size(own, column.default_size) * column.scale * 96.0 / 72.0,
            });
        }
    }
    out
}

/// The rectangle left, top, right, bottom of `fit`'s frame (px) on the slide, its corners in turn.
fn letters_at(fit: &TextFit, placement: &Placement, (left, top, right, foot): Rect) -> Option<Letters> {
    let own = placement.frame.as_ref()?;
    let scale = |outer: f64, own: f64| if own == 0.0 || outer == 0.0 { 1.0 } else { outer / own };
    let (sx, sy) = (scale(fit.outer.0, own.width), scale(fit.outer.1, own.height));
    let (ox, oy) = fit.area_offset;
    let corner = |x: f64, y: f64| ((ox + px_to_emu(x)) / sx, (oy + px_to_emu(y)) / sy);
    let corners = [
        corner(left, top),
        corner(right, top),
        corner(right, foot),
        corner(left, foot),
    ];
    match placement.on_slide(&corners).as_deref() {
        Some(&[a, b, c, d]) => Some([a, b, c, d]),
        _ => None,
    }
}

impl<'a> Forms<'a> {
    pub fn new(
        fitting: &'a Fitting<'a>,
        slide: &'a ResolvedSlide,
        sheet: &'a SheetContext<'a>,
        items: &'a [Item],
        texts: &'a [TextFit],
    ) -> Forms<'a> {
        Forms {
            slide,
            sheet,
            items,
            texts,
            made: items.iter().map(|_| OnceCell::new()).collect(),
            shown: items.iter().map(|_| OnceCell::new()).collect(),
            opacities: items.iter().map(|_| OnceCell::new()).collect(),
            staged: OnceCell::new(),
            fitting,
            #[cfg(test)]
            looked: std::cell::Cell::new(0),
        }
    }

    /// Where `item` is among the items.
    pub fn place(&self, item: &Item) -> Option<usize> {
        self.items.iter().position(|i| std::ptr::eq(i, item))
    }

    /// The laid-out text of `item` and where it is placed.
    fn fit_of(&self, item: &Item) -> Option<(&TextFit, Placement)> {
        let own = |t: &&TextFit| t.layer == Layer::Slide && t.path == item.path;
        self.texts.iter().find(own).zip(self.sheet.placement(&item.path))
    }

    fn form(&self, at: usize) -> Option<&Form> {
        let made = self.made.get(at)?;
        made.get_or_init(|| self.items.get(at).and_then(|item| self.make(item)))
            .as_ref()
    }

    fn make(&self, item: &Item) -> Option<Form> {
        let element = shown(&self.slide.elements, &item.path)?;
        Form::of(&element.kind, &self.sheet.placement(&item.path)?)
    }

    /// Whether a shape in front of `of` and no further to the front than the text `text` hides `of`
    /// at `p`: a shape whose fill is opaque there, a picture, a table or a chart.
    fn hidden(&self, of: &Item, text: &Item, p: Point) -> bool {
        self.items
            .iter()
            .enumerate()
            .any(|(at, item)| of.order < item.order && item.order <= text.order && self.covers(at, item, p))
    }

    /// Whether the shape `item`, at `at` among them, hides what is behind it at `p`.
    fn covers(&self, at: usize, item: &Item, p: Point) -> bool {
        item.opaque
            && meets(item.bounds, (p.0, p.1, p.0, p.1), 0.0)
            && (item.kind != ItemKind::Shape || self.form(at).is_some_and(|f| f.covers(p)))
    }

    /// Whether `ink` stands out at `p` from what is behind the shape `of` there: the shape next
    /// behind it, else the slide's background; a picture's colour is not known, so it does.
    fn stands_out(&self, ink: Option<&[ResolvedColour]>, by: f64, of: &Item, p: Point) -> bool {
        let Some(ink) = ink else { return true };
        let behind = self.items.iter().enumerate().rev().find_map(|(at, item)| {
            let there = item.order < of.order && self.covers(at, item, p);
            // (a picture, a table or a chart has no one colour)
            there.then(|| self.form(at).and_then(|f| f.fill.clone()))
        });
        let behind = behind.unwrap_or_else(|| self.page());
        behind.is_none_or(|behind| seen_on(ink, &behind, by))
    }

    /// The colours of the slide's background (`None`: a picture's or a pattern's).
    fn page(&self) -> Option<Vec<ResolvedColour>> {
        let white = ResolvedColour {
            rgb: [255; 3],
            alpha: 1.0,
        };
        let stated = self.slide.background.as_ref();
        stated.map_or(Some(vec![white]), |b| colours(&b.fill))
    }

    /// Whether the text of the shape `text`, in front of `line`, stands on a fill that hides it.
    pub fn stands_on_fill(&self, text: usize) -> bool {
        self.items.get(text).is_some_and(|i| i.kind != ItemKind::Shape)
            || self
                .form(text)
                .is_some_and(|f| f.fill.as_ref().is_none_or(|all| all.iter().all(|c| c.alpha >= HIDES)))
    }

    /// How much of the line `line`'s `route` shows inside `region` of the shape `text`.
    pub fn shown(&self, line: &Item, route: &[Point], text: &Item, region: Rect) -> f64 {
        let (left, top, right, bottom) = region;
        let area = [(left, top), (right, top), (right, bottom), (left, bottom)];
        through(&[route.to_vec()], &[area], 0.0, &|p, _| !self.hidden(line, text, p))
    }

    /// Whether every letter of `lines` that shows is on the stroke of `form`: a text on a band.
    fn on_band(&self, form: &Form, of: &Item, text: &Item, lines: &[Letters]) -> bool {
        let half = form.width / 2.0;
        let on = |p: Point| {
            pieces(&form.strokes).any(|(a, b)| length(nearest(p, a, b), p) <= half) || self.hidden(of, text, p)
        };
        lines.iter().all(|&[a, b, c, d]| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "200 at most")]
            let across = (length(a, b) / (2.0 * CROSSING)).ceil().clamp(1.0, 200.0) as u32;
            (0..=across).all(|n| {
                let t = f64::from(n) / f64::from(across);
                on(along(a, b, t)) && on(along(d, c, t))
            })
        })
    }

    /// The forms that run through the letters of the shape at `text` among the items: each one's
    /// place there, how, and how much of its path is in them, EMU. Lines and connectors
    /// ([`Item::route`]) are not among them.
    pub fn through(&self, text: usize) -> Vec<(usize, Overlap, f64)> {
        let mut out = Vec::new();
        let Some(item) = self.items.get(text).filter(|i| i.kind == ItemKind::Shape && i.text) else {
            return out;
        };
        let Some((fit, placement)) = self.fit_of(item) else {
            return out;
        };
        let lines = letters(fit, &placement);
        if lines.is_empty() {
            return out;
        }
        let letters = around(lines.iter().flatten());
        for (at, of) in self.items.iter().enumerate() {
            let draws = matches!(of.kind, ItemKind::Shape | ItemKind::Connector) && of.route.is_none();
            // (its paths are made only where its frame is near)
            if at == text || !draws || !meets(of.bounds, letters, REACH) {
                continue;
            }
            let Some(form) = self.form(at).filter(|f| meets(f.around, letters, 0.0)) else {
                continue;
            };
            #[cfg(test)]
            self.looked.set(
                self.looked.get() + (form.strokes.iter().chain(&form.rings).map(Vec::len).sum::<usize>()) * lines.len(),
            );
            // a stroke as thin as a line touches where its middle does, a wider one a point in
            let grown = (form.width / 2.0 - CROSSING).max(0.0);
            let (detail, amount) = if form.rings.is_empty() {
                let seen = |p: Point, on: Point| {
                    !self.hidden(of, item, on) && self.stands_out(Some(&form.ink), LINE_SEEN, of, p)
                };
                let amount = through(&form.strokes, &lines, grown, &seen);
                let band = amount > CROSSING && grown > 0.0 && self.on_band(form, of, item, &lines);
                (Overlap::Line, if band { 0.0 } else { amount })
            } else {
                let outlined = |p: Point| {
                    !form.strokes.is_empty()
                        && self.stands_out(Some(&form.ink), EDGE_SEEN, of, p)
                        && form
                            .fill
                            .as_ref()
                            .is_none_or(|fill| fill.iter().any(|f| apart(f, &form.ink)))
                };
                let seen = |p: Point, _: Point| {
                    !self.hidden(of, item, p)
                        && (self.stands_out(form.fill.as_deref(), EDGE_SEEN, of, p) || outlined(p))
                };
                (Overlap::Edge, through(&form.rings, &lines, -CROSSING, &seen))
            };
            if amount > CROSSING {
                out.push((at, detail, amount));
            }
        }
        out
    }
}

/// Whether one of `ink`, laid over one of `behind`, has a contrast of `by` with it.
fn seen_on(ink: &[ResolvedColour], behind: &[ResolvedColour], by: f64) -> bool {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a level, 0 to 255"
    )]
    let hex = |rgb: [f64; 3]| {
        let [r, g, b] = rgb.map(|v| format!("{:02X}", v.round().clamp(0.0, 255.0) as u8));
        r + &g + &b
    };
    ink.iter().any(|ink| {
        behind.iter().any(|under| {
            let under = under.rgb.map(f64::from);
            let mut over = ink.rgb.map(f64::from);
            for (o, u) in over.iter_mut().zip(under) {
                *o = *o * ink.alpha + u * (1.0 - ink.alpha);
            }
            wcag::ratio(&hex(over), &hex(under)) >= by
        })
    })
}

/// Whether one of `ink` stands out from `fill`.
fn apart(fill: &ResolvedColour, ink: &[ResolvedColour]) -> bool {
    let hex = |c: &ResolvedColour| c.rgb.map(|v| format!("{v:02X}")).concat();
    ink.iter().any(|i| wcag::ratio(&hex(i), &hex(fill)) >= EDGE_SEEN)
}

pub use cells::OverCells;
pub use template::OnTemplate;

mod cells;
#[cfg(test)]
mod cells_tests;
mod hides;
#[cfg(test)]
mod hides_tests;
mod meet;
mod past;
mod template;
#[cfg(test)]
mod template_tests;
#[cfg(test)]
mod tests;
