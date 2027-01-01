//! Owns: a basic shape or a path of an SVG as a slide has it: the preset it is after its
//! transforms (a rectangle written as a path is one; what is slanted is a freeform), the ends
//! of a line; and a path whose parts cover each other cut into the shapes that look the same,
//! as PowerPoint leaves out what two parts of one freeform cover and SVG (by default) fills it.

use super::affine::{Affine, Turned};
use super::dash::Walk;
use super::looks::{Boxed, Own};
use super::paint::Effect;
use super::{Alt, Around, Fill, Form, Item, Made, Place, Reader, Shape, Stroke};
use crate::freeform::{Freeform, PathError, Point, Step, MAX_COORDINATE, MAX_STEPS};
use svgtypes::PointsParser;

/// The box a path takes: left, top, right, bottom.
type Extent = (f64, f64, f64, f64);
/// A subpath, twice the area it goes round, and its box.
type Part = (Freeform, f64, Extent);

/// Why what no slide has room for is not made.
pub(super) const FAR: &str = "it lies more than 10,000 points out: use a viewBox about as large as the slide";
/// Why a blur is not made.
pub(super) const UNBLURRED: &str = "blur is made on filled shapes only";
/// Why what has no size is not made.
pub(super) const FLAT: &str = "draws nothing: it has no size";

/// A basic shape in the element's own units.
enum Drawn {
    Rect([f64; 4], (f64, f64)),
    Oval([f64; 4]),
    Diamond([f64; 4]),
    Line(Point, Point),
    Path(Freeform),
}

impl Reader<'_, '_> {
    /// What the basic shape or path `at` makes: nothing where it has no size, or nothing of it
    /// is painted.
    pub(super) fn shape(&mut self, at: usize, tag: &str, own: &Around, label: &str) -> Vec<Item> {
        let data = if tag == "path" { "d" } else { "points" };
        self.outlines += self.said(at, data).map_or(0, str::len);
        let placed = self.drawn(at, tag, own).and_then(|drawn| match drawn {
            Some(drawn) => Ok(Some((self.placed_at(at, &drawn, own)?, drawn))),
            None => Ok(None),
        });
        match placed {
            Ok(Some((forms, drawn))) => {
                let effect = self.effect(at, own, label);
                self.painted(at, (forms, &drawn), effect, own, label)
            }
            other => {
                self.note(label, other.err().map_or(FLAT, |e| wrong(&e)), true);
                Vec::new()
            }
        }
    }

    /// The rectangle `frame`, its corners `round`, behind what is in the group `at`; what the
    /// group's shadow falls from is found with all that is in it.
    pub(super) fn back(&mut self, at: usize, frame: [f64; 4], round: f64, own: &Around, label: &str) -> Vec<Item> {
        let round = round.min(frame[2] / 2.0).min(frame[3] / 2.0);
        let drawn = Drawn::Rect(frame, (round, round));
        match self.placed_at(at, &drawn, own) {
            Ok(forms) if frame[2] > 0.0 && frame[3] > 0.0 => self.painted(at, (forms, &drawn), None, own, label),
            _ => Vec::new(),
        }
    }

    /// `forms`, which are `drawn` on the slide, with their paint and `effect`.
    fn painted(
        &mut self,
        at: usize,
        (forms, drawn): (Vec<Form>, &Drawn),
        effect: Option<Effect>,
        own: &Around,
        label: &str,
    ) -> Vec<Item> {
        let filled = !matches!(drawn, Drawn::Line(..)) && own.get("fill") != Some("none");
        let (shadow, blur) = match effect {
            Some(Effect::Shadow(shadow)) => (Some(shadow), None),
            Some(Effect::Blur(deviation)) if filled => {
                self.note(
                    label,
                    "its blur is a soft edge: the shape is larger, its edge fades",
                    false,
                );
                (None, Some(deviation))
            }
            Some(Effect::Blur(_)) => {
                self.note(label, UNBLURRED, true);
                (None, None)
            }
            None => (None, None),
        };
        // (a dash is measured along the shape as the SVG draws it)
        let dashed = own.get("stroke-dasharray").is_some_and(|d| d != "none");
        let walk = dashed.then(|| drawn.walk()).flatten();
        let mut items = Vec::new();
        for form in forms {
            let form = blur.map_or(form.clone(), |deviation| blurred(&form, deviation));
            let area = !matches!(form, Form::Line(..));
            let open = matches!(&form, Form::Path(path) if !path.closed());
            let area = area && !(open && own.boxed.as_ref().is_some_and(Boxed::unfilled));
            let fill = area.then(|| self.fill(&drawn.extent(), &form, own, label)).flatten();
            let outline = (&form, &drawn.extent(), walk.as_ref());
            let (stroke, arc) = self.stroke(at, outline, own, label);
            if fill.is_none() && stroke.is_none() {
                if own.boxed.is_some() {
                    self.note(
                        label,
                        "neither it nor its look says a fill or a line: nothing shows",
                        true,
                    );
                }
                continue;
            }
            let form = match (form, &stroke) {
                (Form::Line(p, q), Some(stroke)) => reaching(p, q, stroke),
                (form, _) => form,
            };
            // one shadow, from the rearmost part
            let shadow = shadow.clone().filter(|_| items.is_empty());
            let mut push = |form, fill: Option<Fill>, stroke: Option<Stroke>, shadow, split: Own| {
                let worn = own.boxed.as_ref().map(|boxed| {
                    let mut worn = boxed.worn.clone();
                    worn.own.fill |= split.fill;
                    worn.own.line |= split.line;
                    worn.own.shadow |= !items.is_empty();
                    worn
                });
                items.push(Item {
                    ids: Vec::new(),
                    label: label.to_owned(),
                    alt: Alt::default(),
                    made: Made::Shape(Box::new(Shape {
                        form,
                        fill,
                        stroke,
                        shadow,
                        soft_edge: blur.map(|deviation| deviation * SOFT_EDGE),
                        worn,
                    })),
                    place: Place::default(),
                });
            };
            let split = Own::default();
            match arc {
                // an arc is no area to fill
                Some(arc) if fill.is_some() => {
                    push(form, fill, None, shadow, Own { line: true, ..split });
                    push(arc, None, stroke, None, Own { fill: true, ..split });
                }
                Some(arc) => push(arc, None, stroke, shadow, split),
                None => push(form, fill, stroke, shadow, split),
            }
        }
        items
    }

    /// The basic shape `at` in its own units; `None` where it has no size.
    fn drawn(&self, at: usize, tag: &str, own: &Around) -> Result<Option<Drawn>, PathError> {
        let number = |name: &str, whole: f64| self.said(at, name).and_then(|v| own.length(v, whole));
        let (across, down) = own.view;
        let (x, y) = (
            |name| number(name, across).unwrap_or(0.0),
            |name| number(name, down).unwrap_or(0.0),
        );
        let sized = |frame: [f64; 4]| (frame[2] > 0.0 && frame[3] > 0.0).then_some(frame);
        Ok(match tag {
            "rect" => {
                let (rx, ry) = (number("rx", across), number("ry", down));
                let stated = [x("x"), y("y"), x("width"), y("height")];
                sized(own.spot.map_or(stated, |spot| spot.frame(own))).map(|frame| {
                    let round = (rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0));
                    Drawn::Rect(
                        frame,
                        (round.0.clamp(0.0, frame[2] / 2.0), round.1.clamp(0.0, frame[3] / 2.0)),
                    )
                })
            }
            "circle" | "ellipse" => {
                let (rx, ry) = if tag == "circle" {
                    let r = self.said(at, "r").and_then(|v| own.along(v)).unwrap_or(0.0);
                    (r, r)
                } else {
                    let (rx, ry) = (number("rx", across), number("ry", down));
                    (rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0))
                };
                sized([x("cx") - rx, y("cy") - ry, 2.0 * rx, 2.0 * ry]).map(Drawn::Oval)
            }
            "line" => {
                let (mut from, mut to) = ((x("x1"), y("y1")), (x("x2"), y("y2")));
                if let Some([_, _, w, h]) = own.spot.map(|spot| spot.frame(own)) {
                    let back = to.0 < from.0 || to.1 < from.1;
                    (from, to) = if back {
                        ((w, h), (0.0, 0.0))
                    } else {
                        ((0.0, 0.0), (w, h))
                    };
                }
                (from != to).then_some(Drawn::Line(from, to))
            }
            "path" => self.said(at, "d").map(Freeform::parse).transpose()?.map(recognised),
            _ => {
                let points: Vec<Point> = PointsParser::from(self.said(at, "points").unwrap_or_default())
                    .take(MAX_STEPS + 1)
                    .collect();
                if points.len() < 2 {
                    return Ok(None);
                }
                let places: Vec<String> = points.iter().map(|(x, y)| format!("{x} {y}")).collect();
                let end = if tag == "polygon" { " Z" } else { "" };
                Some(recognised(Freeform::parse(&format!("M {}{end}", places.join(" L ")))?))
            }
        })
    }

    /// `drawn` where `own` puts it on the slide: one shape, or several that look like it.
    fn placed_at(&self, at: usize, drawn: &Drawn, own: &Around) -> Result<Vec<Form>, PathError> {
        let map = |p: Point| own.matrix.at(p);
        if let Drawn::Line(from, to) = drawn {
            // (as a path too, for its limits)
            drawn.path()?.transformed(map)?;
            return Ok(vec![Form::Line(map(*from), map(*to))]);
        }
        if let Some(form) = own
            .matrix
            .turned()
            .and_then(|turned| drawn.preset(&own.matrix, &turned))
        {
            return Ok(vec![form]);
        }
        let path = drawn.path()?.transformed(map)?;
        let filled = own.get("fill") != Some("none") && self.said(at, "fill-rule") != Some("evenodd");
        if filled && own.get("fill-rule") != Some("evenodd") {
            return Ok(apart(&path).into_iter().map(Form::Path).collect());
        }
        Ok(vec![Form::Path(path)])
    }
}

/// How wide a soft edge is that fades as a blur does, times its deviation: PowerPoint blurs the
/// outline by a third of it (powerpoint/observations/shape-effects.json).
const SOFT_EDGE: f64 = 3.0;

/// `form` so much larger that it looks as large with a soft edge as blurred by `deviation`:
/// PowerPoint's soft edge first moves the outline in, by about its width, and more off an ellipse
/// that is no circle (measured: powerpoint/observations/svg-paint.json).
fn blurred(form: &Form, deviation: f64) -> Form {
    let mut form = form.clone();
    match &mut form {
        Form::Preset {
            name,
            frame: [x, y, w, h],
            corner,
            ..
        } => {
            let long = *name == "ellipse" && (*w - *h).abs() > 0.1 * w.max(*h);
            let more = deviation * SOFT_EDGE * if long { 1.0 } else { 0.94 };
            let shorter = w.min(*h);
            (*x, *y, *w, *h) = (*x - more, *y - more, *w + 2.0 * more, *h + 2.0 * more);
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_precision_loss,
                reason = "at most half of 100,000"
            )]
            if let Some(corner) = corner {
                let round = *corner as f64 / 100_000.0 * shorter + more;
                *corner = ((round / w.min(*h) * 100_000.0).round() as i64).min(50_000);
            }
        }
        Form::Path(path) => {
            let (x0, y0, x1, y1) = path.extent();
            let more = deviation * SOFT_EDGE * 0.94;
            if let Some(grown) = path.grown(more) {
                *path = grown;
                return form;
            }
            let times = |side: f64| if side > 0.0 { (side + 2.0 * more) / side } else { 1.0 };
            let middle = (x0.midpoint(x1), y0.midpoint(y1));
            let grown = path.mapped(middle, middle, (times(x1 - x0), times(y1 - y0)));
            let (x0, y0, x1, y1) = grown.extent();
            if [x0, y0, x1, y1].iter().all(|v| v.abs() <= MAX_COORDINATE) {
                *path = grown;
            }
        }
        Form::Line(..) => {}
    }
    form
}

/// The line from `p` to `q` as long as its arrowheads reach.
fn reaching(p: Point, q: Point, stroke: &Stroke) -> Form {
    let long = (q.0 - p.0).hypot(q.1 - p.1);
    let [start, end] = stroke
        .heads
        .map(|h| h.map_or(0.0, |h| h.beyond).clamp(-long / 3.0, long) / long);
    let along =
        |from: Point, share: f64, way: f64| (from.0 + (q.0 - p.0) * share * way, from.1 + (q.1 - p.1) * share * way);
    if long <= 0.0 {
        return Form::Line(p, q);
    }
    Form::Line(along(p, start, -1.0), along(q, end, 1.0))
}

/// Why a path was not made, in the words of a note.
fn wrong(error: &PathError) -> &'static str {
    if error.message.contains("more than") || error.message.contains("longer") {
        "a path of more than 1,000 steps or 10,000 characters is not made: simplify it"
    } else if error.message.contains("reaches") {
        FAR
    } else if error.position.is_some() {
        "its path data cannot be read"
    } else {
        FLAT
    }
}

/// The box a frame (left, top, width, height) turned by `degrees` takes: left, top, right, bottom.
#[must_use]
pub fn turned_box([x, y, w, h]: [f64; 4], degrees: f64) -> [f64; 4] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let across = (w * cos.abs() + h * sin.abs()) / 2.0;
    let down = (w * sin.abs() + h * cos.abs()) / 2.0;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    [x - across, y - down, x + across, y + down]
}

/// How much of the slide `item` takes, square points, about: its box, a text's by its letters.
pub(super) fn taken(item: &Item) -> f64 {
    match &item.made {
        Made::Group(members) => members.iter().map(taken).sum(),
        Made::Picture(picture) => picture.frame[2] * picture.frame[3],
        Made::Text(block) => {
            let runs = block.lines.iter().flatten();
            runs.map(|r| r.text.chars().map(|_| 0.6).sum::<f64>() * r.size * r.size)
                .sum()
        }
        Made::Shape(shape) => match &shape.form {
            Form::Preset {
                frame: [_, _, w, h], ..
            } => w * h,
            Form::Path(path) => {
                let (x0, y0, x1, y1) = path.extent();
                (x1 - x0) * (y1 - y0)
            }
            Form::Line(p, q) => (p.0 - q.0).hypot(p.1 - q.1) * shape.stroke.as_ref().map_or(1.0, |s| s.width),
        },
    }
}

impl Form {
    /// The box it takes on the slide: left, top, right, bottom.
    #[must_use]
    pub fn extent(&self) -> [f64; 4] {
        match self {
            Form::Preset { frame, degrees, .. } => turned_box(*frame, *degrees),
            Form::Path(path) => path.extent().into(),
            Form::Line(p, q) => [p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)],
        }
    }
}

impl Drawn {
    /// The box it takes in its own units.
    fn extent(&self) -> [f64; 4] {
        match self {
            Drawn::Rect(frame, _) | Drawn::Oval(frame) | Drawn::Diamond(frame) => *frame,
            Drawn::Line(p, q) => [p.0.min(q.0), p.1.min(q.1), (p.0 - q.0).abs(), (p.1 - q.1).abs()],
            Drawn::Path(path) => {
                let (x0, y0, x1, y1) = path.extent();
                [x0, y0, x1 - x0, y1 - y0]
            }
        }
    }

    /// The preset it is after `matrix`, which turns it as `turned` says; `None` where a preset
    /// has no such shape.
    fn preset(&self, matrix: &Affine, turned: &Turned) -> Option<Form> {
        let quarter = turned.degrees == 90.0;
        let ([.., w, h], name, round) = match self {
            Drawn::Rect(frame, (0.0, _) | (_, 0.0)) => (*frame, "rect", None),
            Drawn::Rect(frame, (rx, ry)) => (*frame, "roundRect", Some((*rx, *ry))),
            Drawn::Oval(frame) => (*frame, "ellipse", None),
            Drawn::Diamond(frame) => (*frame, "diamond", None),
            Drawn::Line(..) | Drawn::Path(_) => return None,
        };
        let turn = |(across, down): (f64, f64)| if quarter { (down, across) } else { (across, down) };
        // its sides on the slide, across and down once a quarter turn is taken up by its frame
        let (across, down) = (turned.across, turned.down);
        let (w, h) = turn((w, h));
        let (w, h) = (w * across, h * down);
        let corner = match round.map(turn) {
            None => None,
            Some((rx, ry)) => {
                let (rx, ry) = (rx * across, ry * down);
                if (rx - ry).abs() > 0.02 * rx.max(ry) {
                    return None;
                }
                #[allow(clippy::cast_possible_truncation, reason = "at most half")]
                let share = (rx.midpoint(ry) / w.min(h) * 100_000.0).round() as i64;
                Some(share.min(50_000))
            }
        };
        let [ox, oy, ow, oh] = self.extent();
        let middle = matrix.at((ox + ow / 2.0, oy + oh / 2.0));
        let far = [w, h, middle.0, middle.1]
            .iter()
            .any(|v| !v.is_finite() || v.abs() > MAX_COORDINATE);
        (!far).then_some(Form::Preset {
            name,
            frame: [middle.0 - w / 2.0, middle.1 - h / 2.0, w, h],
            degrees: if quarter { 0.0 } else { turned.degrees },
            corner,
            sweep: None,
        })
    }

    /// It as it is walked round, from where SVG begins to draw it.
    fn walk(&self) -> Option<Walk> {
        let Drawn::Oval([x, y, w, h]) = self else {
            return Some(Walk::of(&self.path().ok()?, false));
        };
        let (rx, ry, right) = (w / 2.0, h / 2.0, x + w);
        let (across, down) = (x + rx, y + ry);
        let arc = format!("A {rx} {ry} 0 0 1");
        let path = format!(
            "M {right} {down} {arc} {across} {} {arc} {x} {down} {arc} {across} {y} {arc} {right} {down} Z",
            y + h
        );
        Some(Walk::of(&Freeform::parse(&path).ok()?, true))
    }

    /// It as path data draws it.
    fn path(&self) -> Result<Freeform, PathError> {
        let ([x, y, w, h], (rx, ry)) = match self {
            Drawn::Path(path) => return Ok(path.clone()),
            Drawn::Line(p, q) => return Freeform::parse(&format!("M {} {} L {} {}", p.0, p.1, q.0, q.1)),
            Drawn::Diamond([x, y, w, h]) => {
                let (mx, my) = (x + w / 2.0, y + h / 2.0);
                return Freeform::parse(&format!("M {mx} {y} L {} {my} L {mx} {} L {x} {my} Z", x + w, y + h));
            }
            Drawn::Rect(frame, round) => (*frame, *round),
            Drawn::Oval(frame) => (*frame, (frame[2] / 2.0, frame[3] / 2.0)),
        };
        if rx == 0.0 || ry == 0.0 {
            return Freeform::parse(&format!("M {x} {y} h {w} v {h} h {} Z", -w));
        }
        let (a, b) = (w - 2.0 * rx, h - 2.0 * ry);
        Freeform::parse(&format!(
            "M {} {y} h {a} a {rx} {ry} 0 0 1 {rx} {ry} v {b} a {rx} {ry} 0 0 1 {} {ry} h {} a {rx} {ry} 0 0 1 {} {} v \
             {} a {rx} {ry} 0 0 1 {rx} {} Z",
            x + rx,
            -rx,
            -a,
            -rx,
            -ry,
            -b,
            -ry
        ))
    }
}

/// `path` as the line, rectangle or diamond it draws, else as it is.
fn recognised(path: Freeform) -> Drawn {
    if let [Step::Move(from), Step::Line(to)] = *path.steps() {
        return Drawn::Line(from, to);
    }
    let mut corners = Vec::new();
    for step in path.steps() {
        match (*step, corners.len()) {
            (Step::Move(p), 0) | (Step::Line(p), 1..) => corners.push(p),
            (Step::Close, _) => {}
            _ => return Drawn::Path(path),
        }
    }
    // (a fifth corner that is the first again is none)
    if corners.len() == 5 && corners.first() == corners.last() {
        corners.pop();
    }
    let (true, &[p, q, r, s]) = (path.closed(), corners.as_slice()) else {
        return Drawn::Path(path);
    };
    let (x0, y0, x1, y1) = path.extent();
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * (x1 - x0 + y1 - y0);
    let frame = [x0, y0, x1 - x0, y1 - y0];
    let sides =
        |a: Point, b: Point, c: Point, d: Point| near(a.1, b.1) && near(b.0, c.0) && near(c.1, d.1) && near(d.0, a.0);
    if sides(p, q, r, s) || sides(q, r, s, p) {
        return Drawn::Rect(frame, (0.0, 0.0));
    }
    let (mx, my) = (x0.midpoint(x1), y0.midpoint(y1));
    let points =
        |a: Point, b: Point, c: Point, d: Point| near(a.0, mx) && near(c.0, mx) && near(b.1, my) && near(d.1, my);
    if points(p, q, r, s) || points(q, r, s, p) {
        return Drawn::Diamond(frame);
    }
    Drawn::Path(path)
}

/// `path` as the freeforms that look as SVG fills it: one, unless two of its subpaths drawn the
/// same way round may cover each other; then each of those with the holes in it.
fn apart(path: &Freeform) -> Vec<Freeform> {
    let parts: Vec<Part> = path
        .subpaths()
        .into_iter()
        .map(|p| (p.clone(), way_round(&p), p.extent()))
        .collect();
    let meet = |a: &Extent, b: &Extent| a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
    let covered = parts.iter().enumerate().any(|(n, (_, way, a))| {
        parts
            .iter()
            .skip(n + 1)
            .any(|(_, other, b)| way * other > 0.0 && meet(a, b))
    });
    // the way round of the largest is an area's, the other a hole's
    let largest = parts
        .iter()
        .map(|(_, way, _)| *way)
        .max_by(|a, b| a.abs().total_cmp(&b.abs()));
    let (true, Some(largest)) = (covered, largest) else {
        return vec![path.clone()];
    };
    let (areas, holes): (Vec<_>, Vec<_>) = parts.into_iter().partition(|(_, way, _)| way * largest >= 0.0);
    let mut out: Vec<(Vec<Freeform>, Extent)> = areas.into_iter().map(|(p, _, e)| (vec![p], e)).collect();
    for (hole, _, e) in holes {
        let around = |a: &Extent| a.0 <= e.0 && a.1 <= e.1 && a.2 >= e.2 && a.3 >= e.3;
        if let Some((area, _)) = out.iter_mut().find(|(_, a)| around(a)) {
            area.push(hole);
        }
    }
    out.iter().map(|(p, _)| Freeform::joined(p)).collect()
}

/// Twice the area `path` goes round, its curves taken as their control points: positive one
/// way round, negative the other.
fn way_round(path: &Freeform) -> f64 {
    let mut points = Vec::new();
    for step in path.steps() {
        match *step {
            Step::Move(p) | Step::Line(p) => points.push(p),
            Step::Quad(c, p) => points.extend([c, p]),
            Step::Cubic(c, d, p) => points.extend([c, d, p]),
            Step::Close => {}
        }
    }
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).map(|(p, q)| p.0 * q.1 - q.0 * p.1).sum()
}
