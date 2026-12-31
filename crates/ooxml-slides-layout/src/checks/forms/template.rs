//! Owns: the slide's shapes over the texts its layout and master draw ([`Forms::over_template`]).
//!
//! Judged by the letters: each line from its capitals' top, as high as its face's are measured, to
//! its baseline. A shape is over them where its fill, picture or rows are, and where its own letters
//! are; one that shows none of these there by its outline or line. A diagram shows its shapes; what a
//! chart shows is not known here: it counts by its frame, but for the edge it leaves empty ([`EMPTY`]),
//! until the caller has it laid out.
//!
//! Not told, for nobody sees it or it is meant:
//! - letters off the slide, behind what the template draws in front of them, or hardly unlike what is
//!   behind them ([`EDGE_SEEN`]), and those a shape further back covers already (a label on a card);
//! - a fill that leaves them to be read ([`VEIL`]);
//! - a picture or a fill over the whole text that is the ground of that part of the slide
//!   ([`is_ground`]);
//! - a placeholder where the template itself puts it over the text, but for its letters;
//! - a text as large as a watermark or a quotation mark ([`LARGE`]) where content goes.
//!
//! Must not: hold two of the template's shapes against each other, or two of the slide's.

use super::meet::area_in;
use super::past::GROUND;
use super::{
    along, around, colours, holds, letters_at, meets, rows, seen_on, through, Form, Forms, Letters, Row, CAPITALS,
    EDGE_SEEN, GAP, LINE_SEEN, REACH,
};
use crate::checks::{Overlap, CROSSING};
use crate::fit::{Fitting, TextFit};
use crate::items::{shown, text_rects, Item, ItemKind, Rect};
use crate::placeholder::{self, BODY_TYPES};
use crate::resolve::geometry::{Placement, Point};
use crate::resolve::{DiagramLook, Element, Kind, Layer};
use ooxml_colour::transform::hex_channels;
use ooxml_colour::ResolvedColour;
use ooxml_drawingml::drawable::Colour;
use ooxml_drawingml::layout::metrics::setting;
use ooxml_drawingml::layout::{vertical, Anchor};
use ooxml_drawingml::units::px_to_emu;
use ooxml_text::DrawingMeasure;
use std::cell::OnceCell;

/// How much of a chart's frame along its edge the chart leaves empty, EMU: five points.
const EMPTY: f64 = 5.0 * CROSSING;
/// The capitals of a watermark or a quotation mark are higher than this part of the slide's shorter
/// side.
const LARGE: f64 = 0.05;
/// The part of the slide a ground takes that reaches from one edge to the opposite one.
const PART: f64 = 0.25;
/// How far from the slide's edge, as a part of its width or height, a shape still reaches it.
const EDGE: f64 = 0.02;
/// A fill less opaque than this leaves the letters under it to be read.
const VEIL: f64 = 0.5;
/// The most squares a line of letters is cut in along a side ([`area_in`]).
pub(super) const SQUARES: f64 = 400.0;

/// One of the slide's shapes over a text of its layout or master.
#[derive(Debug, Clone, PartialEq)]
pub struct OnTemplate {
    /// How: [`Overlap::Text`], its letters are covered, or [`Overlap::Line`].
    pub detail: Overlap,
    /// The slide's shape.
    pub shape: Vec<usize>,
    /// Whether the layout or the master draws the text.
    pub layer: Layer,
    /// The text's index path in that part's shape tree.
    pub text: Vec<usize>,
    /// The area of the letters covered (EMU²) or the length of the line in them (EMU), rounded.
    pub amount: i64,
    /// Where the text's lines are.
    pub at: Rect,
    /// The letters it was held against, the box around each line's.
    pub letters: Vec<Rect>,
}

/// The letters of a line, or of a piece of it on one side of a gap.
pub(super) struct Line {
    pub letters: Letters,
    /// How high its capitals are, EMU.
    tall: f64,
    /// The colours it is set in; `None` where one is not known.
    ink: Option<Vec<ResolvedColour>>,
}

/// The members a slide's layout and master draw, back to front, each with its form.
type Members<'e> = Vec<(&'e Element, Option<Form>)>;

/// What one of the slide's shapes shows over letters.
pub(super) struct Over<'f> {
    /// The form whose fill it is.
    fill: Option<&'f Form>,
    /// The lines of its text; its picture, its rows, or each shape of a diagram: the paths around each.
    areas: Vec<Vec<Vec<Point>>>,
}

impl Over<'_> {
    pub fn at(&self, p: Point) -> bool {
        self.fill.is_some_and(|form| holds(&form.rings, p)) || self.areas.iter().any(|rings| holds(rings, p))
    }
}

impl Row<'_> {
    /// How wide the first `bytes` of its text are, px.
    fn width(&self, mut bytes: usize, measure: &dyn DrawingMeasure) -> f64 {
        let mut width = 0.0;
        for segment in self.segments {
            let text = segment.text.get(..bytes).unwrap_or(&segment.text);
            bytes -= text.len();
            if let Some(run) = self.runs.get(segment.run) {
                let size = run.properties.font_size.filter(|size| *size != 0.0);
                let size = size.unwrap_or(self.column.default_size) * self.column.scale;
                width += setting(&run.properties, size).width(text, measure);
            }
        }
        width
    }

    /// Where its letters are across its frame, px: from end to end, or each piece of a line with gaps in
    /// it. What stands after a tab is left out: where that is, is the painter's to say.
    fn written(&self, measure: &dyn DrawingMeasure) -> Vec<(f64, f64)> {
        if !self.has_gap() {
            return vec![(self.left, self.right)];
        }
        let text = self.text();
        let known = text.split('\t').next().unwrap_or_default();
        if known.len() < text.len() && self.anchor != Anchor::Start {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut at = 0;
        for piece in known.split(GAP) {
            let word = piece.trim();
            if !word.is_empty() {
                let from = at + piece.len() - piece.trim_start().len();
                let place = |bytes: usize| self.left + self.width(bytes, measure);
                out.push((place(from), place(from + word.len())));
            }
            at += piece.len() + GAP.len();
        }
        out
    }

    /// The colours it is set in; `None` where one is not known.
    fn ink(&self) -> Option<Vec<ResolvedColour>> {
        let runs = self.segments.iter().filter(|s| !s.text.trim().is_empty());
        let runs = runs.filter_map(|s| self.runs.get(s.run));
        runs.map(|run| known(run.properties.colour.as_ref()?)).collect()
    }
}

fn known(colour: &Colour) -> Option<ResolvedColour> {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a level, 0 to 255"
    )]
    let level = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    Some(ResolvedColour {
        rgb: hex_channels(&colour.hex).ok()?.map(level),
        alpha: colour.alpha,
    })
}

/// The letters of the lines of `fit` on the slide; none of a stacked text's, nor of one turned within
/// its frame (`bodyPr@rot`).
pub(super) fn lines(fit: &TextFit, placement: &Placement, fitting: &Fitting<'_>) -> Vec<Line> {
    let properties = &fit.layout.body.properties;
    let (width, height) = fit.layout.frame;
    let mut out = Vec::new();
    for row in rows(fit).into_iter().filter(|_| properties.rotation == 0.0) {
        let face = row
            .segments
            .iter()
            .find_map(|s| row.runs.get(s.run)?.properties.font_family.as_deref());
        let capitals = face.and_then(|face| fitting.office.cap_ratio(face)).unwrap_or(CAPITALS) * row.size;
        let (top, foot, ink) = (row.base - capitals, row.base, row.ink());
        for (left, right) in row.written(fitting.measure) {
            // (as the painter turns it)
            let place = if vertical(&properties.vert) {
                (width - foot, left, width - top, right)
            } else if properties.vert == "vert270" {
                (top, height - right, foot, height - left)
            } else {
                (left, top, right, foot)
            };
            out.extend(letters_at(fit, placement, place).map(|letters| Line {
                letters,
                tall: px_to_emu(capitals),
                ink: ink.clone(),
            }));
        }
    }
    out
}

/// The members of `elements` that are a layout's or a master's, those of a group one by one.
fn leaves<'e>(elements: &'e [Element], out: &mut Vec<&'e Element>) {
    for element in elements.iter().filter(|e| e.layer != Layer::Slide) {
        match &element.kind {
            Kind::Group { children, .. } => leaves(children, out),
            _ => out.push(element),
        }
    }
}

/// Whether a fill of `colours` (`None`: a picture's or a pattern's) is over the letters under it.
fn is_over(colours: Option<&[ResolvedColour]>) -> bool {
    colours.is_none_or(|all| all.iter().any(|c| c.alpha >= VEIL))
}

fn corners_of((left, top, right, bottom): Rect) -> Vec<Point> {
    vec![(left, top), (right, top), (right, bottom), (left, bottom)]
}

/// Whether `item` is the ground of its part of a slide `size`: a picture or a filled shape nearly as
/// large as the slide, or one that takes [`PART`] of it from one edge to the opposite one.
fn is_ground(item: &Item, size: (f64, f64)) -> bool {
    let (left, top, right, bottom) = item.bounds;
    let across = (right.min(size.0) - left.max(0.0)) / size.0;
    let down = (bottom.min(size.1) - top.max(0.0)) / size.1;
    let nearly = across >= GROUND && down >= GROUND;
    let whole = 1.0 - 2.0 * EDGE;
    matches!(item.kind, ItemKind::Picture | ItemKind::Shape)
        && (nearly || across * down >= PART && (across >= whole || down >= whole))
}

/// The frames of the shapes the diagram `look` shows in `place`: of those filled, and those of text only.
fn diagram(look: &DiagramLook, (left, top, right, bottom): Rect) -> Vec<Vec<Vec<Point>>> {
    let space = &look.child;
    let scale = |own: f64, of: f64| if of == 0.0 { 1.0 } else { own / of };
    let across = scale(right - left, space.extent_width);
    let down = scale(bottom - top, space.extent_height);
    let shape = |child: &Element| {
        let Kind::Shape(look) = &child.kind else { return None };
        let mut runs = look.text.iter().flat_map(|t| &t.paragraphs).flat_map(|p| &p.runs);
        let filled = look.fill.as_ref().is_some_and(|p| is_over(colours(&p.fill).as_deref()));
        let shown = filled || runs.any(|run| !run.text.trim().is_empty());
        let t = &child.transform;
        let (x, y) = (
            left + (t.offset_x - space.offset_x) * across,
            top + (t.offset_y - space.offset_y) * down,
        );
        let own = (x, y, x + t.extent_width * across, y + t.extent_height * down);
        shown.then(|| vec![corners_of(own)])
    };
    look.children.iter().filter_map(shape).collect()
}

impl Forms<'_> {
    /// The slide's shapes over the texts its layout and master draw on a slide `size`, each shape and
    /// text once.
    pub fn over_template(&self, fitting: &Fitting<'_>, size: (f64, f64)) -> Vec<OnTemplate> {
        let mut out = Vec::new();
        let members = OnceCell::new();
        for fit in self.texts.iter().filter(|fit| fit.layer != Layer::Slide) {
            self.over_text(fit, &members, (fitting, size), &mut out);
        }
        out
    }

    fn over_text<'s>(
        &'s self,
        fit: &TextFit,
        members: &OnceCell<Members<'s>>,
        (fitting, size): (&Fitting<'_>, (f64, f64)),
        out: &mut Vec<OnTemplate>,
    ) {
        let Some(placement) = self.sheet.template_placement(fit.layer, &fit.path) else {
            return;
        };
        let mut text = lines(fit, &placement, fitting);
        text.retain(|line| meets(around(line.letters.iter()), (0.0, 0.0, size.0, size.1), 0.0));
        let place = around(text.iter().flat_map(|line| &line.letters));
        let near = self.near(place);
        if near.is_empty() || self.is_decoration(&text, place, size) {
            return;
        }
        let members = members.get_or_init(|| self.members());
        let own = members
            .iter()
            .position(|(m, _)| m.layer == fit.layer && m.path == fit.path);
        let (behind, front) = members.split_at(own.map_or(0, |own| own + 1));
        text.retain(|line| self.can_be_seen(line, behind));
        if text.is_empty() {
            return;
        }
        let front: Vec<&Form> = front.iter().filter_map(|(_, form)| form.as_ref()).collect();
        let letters: Vec<Letters> = text.iter().map(|line| line.letters).collect();
        for (n, (at, item, element)) in near.iter().enumerate() {
            let seen = |p: Point| {
                let mut before = near.iter().take(n);
                !front.iter().any(|form| form.covers(p)) && !before.any(|(at, item, _)| self.covers(*at, item, p))
            };
            let given = self.sheet.given_box(&item.path);
            let given = given.is_some_and(|(x, y, w, h)| meets((x, y, x + w, y + h), place, 0.0));
            let over = self.over((*at, item, element), given, fitting);
            let area = |on: &dyn Fn(Point) -> bool| letters.iter().map(|l| area_in(l, SQUARES, on)).sum::<f64>();
            let covered = area(&|p| over.at(p) && seen(p));
            let told = if covered > 0.0 {
                let ground = is_ground(item, size) && area(&|p| !over.at(p) && seen(p)) == 0.0;
                (!ground).then_some((Overlap::Text, covered))
            } else {
                let form = self.form(*at).filter(|form| !given && !form.strokes.is_empty());
                let length = form.map_or(0.0, |form| {
                    let seen = |p: Point, on: Point| seen(on) && self.stands_out(Some(&form.ink), LINE_SEEN, item, p);
                    let grown = (form.width / 2.0 - CROSSING).max(0.0);
                    through(&form.strokes, &letters, grown, &seen)
                });
                (length > CROSSING).then_some((Overlap::Line, length))
            };
            out.extend(told.map(|(detail, amount)| {
                OnTemplate {
                    detail,
                    shape: item.path.clone(),
                    layer: fit.layer,
                    text: fit.path.clone(),
                    amount: amount.round_ties_even() as i64,
                    at: text_rects(fit, &placement)
                        .and_then(|(_, [_, seen])| seen)
                        .unwrap_or(place),
                    letters: letters.iter().map(|line| around(line.iter())).collect(),
                }
            }));
        }
    }

    /// The slide's shapes that show and reach into `place`, back to front, each with its place among the
    /// items.
    pub(super) fn near(&self, place: Rect) -> Vec<(usize, &Item, &Element)> {
        let near = self.items.iter().enumerate().filter_map(|(at, item)| {
            // (its frame, and its text where that runs out of it)
            let own = [Some(item.bounds), item.ink];
            let within = |by: f64| own.iter().flatten().any(|b| meets(*b, place, by));
            if !within(REACH) {
                return None;
            }
            let element = shown(&self.slide.elements, &item.path)?;
            let drawn = || self.form(at).is_some_and(|form| meets(form.around, place, 0.0));
            (within(0.0) || drawn()).then_some((at, item, element))
        });
        near.collect()
    }

    fn members(&self) -> Members<'_> {
        let mut found = Vec::new();
        leaves(&self.slide.elements, &mut found);
        let drawn = |element: &Element| {
            let placement = self.sheet.template_placement(element.layer, &element.path)?;
            if matches!(element.kind, Kind::Shape(_) | Kind::Connector { .. }) {
                return Form::of(&element.kind, &placement);
            }
            let frame = placement.corners()?;
            Some(Form {
                strokes: Vec::new(),
                width: 0.0,
                ink: Vec::new(),
                around: around(frame.iter()),
                rings: vec![frame],
                fill: None,
            })
        };
        found.into_iter().map(|element| (element, drawn(element))).collect()
    }

    /// Whether `line` stands out from what is behind it: the template's member next behind it that is
    /// filled there, its own shape first, else the slide's background.
    fn can_be_seen(&self, line: &Line, behind: &[(&Element, Option<Form>)]) -> bool {
        let [a, _, c, _] = line.letters;
        let middle = along(a, c, 0.5);
        let mut forms = behind.iter().rev().filter_map(|(_, form)| form.as_ref());
        let under = forms.find(|form| form.covers(middle));
        let under = under.map_or_else(|| self.page(), |form| form.fill.clone());
        let known = line.ink.as_ref().zip(under);
        known.is_none_or(|(ink, under)| seen_on(ink, &under, EDGE_SEEN))
    }

    /// Whether `text`, at `place`, is larger than text is and its middle lies where the layout or the
    /// master has a placeholder for content.
    fn is_decoration(&self, text: &[Line], place: Rect, size: (f64, f64)) -> bool {
        let tall = text.iter().map(|line| line.tall).fold(0.0, f64::max);
        if tall <= LARGE * size.0.min(size.1) {
            return false;
        }
        let middle = ((place.0 + place.2) / 2.0, (place.1 + place.3) / 2.0);
        let content = |layer: Layer| {
            let shapes = self.sheet.template_shapes(layer).iter().enumerate();
            let bodies = shapes.filter(|(_, node)| {
                placeholder::of(node).is_some_and(|ph| BODY_TYPES.contains(&placeholder::kind(ph)))
            });
            let mut boxes = bodies.filter_map(|(at, _)| self.sheet.template_placement(layer, &[at])?.corners());
            boxes.any(|corners| holds(&[corners], middle))
        };
        content(Layer::Layout) || content(Layer::Master)
    }

    /// What the slide's shape `item`, at `at` among them and drawn as `element`, shows; only its text
    /// where the template itself puts it there (`given`).
    pub(super) fn over(
        &self,
        (at, item, element): (usize, &Item, &Element),
        given: bool,
        fitting: &Fitting<'_>,
    ) -> Over<'_> {
        let text = self.fit_of(item).filter(|_| item.kind == ItemKind::Shape);
        let text = text.map_or_else(Vec::new, |(fit, placement)| lines(fit, &placement, fitting));
        let mut areas: Vec<_> = text.iter().map(|line| vec![line.letters.to_vec()]).collect();
        if given {
            return Over { fill: None, areas };
        }
        let (left, top, right, bottom) = item.bounds;
        match &element.kind {
            Kind::Picture { .. } => {
                let corners = self.sheet.placement(&item.path).and_then(|p| p.corners());
                areas.push(corners.into_iter().collect());
            }
            Kind::Diagram(look) => areas.extend(diagram(look, item.bounds)),
            Kind::Frame(what) if what.starts_with("chart") => {
                let inner = (left + EMPTY, top + EMPTY, right - EMPTY, bottom - EMPTY);
                areas.push(vec![corners_of(inner)]);
            }
            Kind::Table(_) | Kind::Frame(_) => areas.push(vec![corners_of(item.bounds)]),
            _ => {}
        }
        Over {
            fill: self.form(at).filter(|form| is_over(form.fill.as_deref())),
            areas,
        }
    }
}
