//! Owns: Office's arrowheads (ooxml-common's `fill.render_arrowheads`): each head drawn as a
//! shape of its own at an open path's end, sized by the line's width, in the outline's
//! paint, and how far the line is cut back under it so the shaft stops behind the tip --
//! measured on Word and on PowerPoint (observation `line-gradient-2026-12-25`). The two
//! differ in a stealth head's notch, a chevron's arms and where a head points
//! ([`crate::rules::LineEnds`]): Word's are given their ends ([`render_arrowheads`]),
//! PowerPoint's are found on the geometry they are drawn on ([`with_heads`]).
//!
//! Must not: hold a path's shape or cut it back (that is [`crate::paths`] and
//! [`crate::curves`]), or draw the markers of Word's charts (that is [`crate::fill::markers`]).

use crate::curves::{path_data, subpaths, without, Cut, Subpath};
use crate::paths::PathEnd;
use crate::rules::LineEnds;
use crate::units::emu_to_px_at;
use ooxml_drawingml::drawable::{ArrowEnd, Fill, Outline};
use ooxml_scene::markup::{Attr, Child, Command, Element, Op, Sep, Tag, Value};

/// A head's width or length as a multiple of the line's width.
fn size_factor(size: &str) -> f64 {
    match size {
        "sm" => 2.0,
        "lg" => 5.0,
        _ => 3.0,
    }
}

/// The width a thinner line's head is sized by, pt (measured at 1 pt: an `sm` head is 4 pt
/// long, `lg` 10).
const MINIMUM_UNIT_PT: f64 = 2.0;

/// Where a stealth head's notch is, as a fraction of its length from the tip: PowerPoint's is
/// one, two or three units from it.
fn stealth_notch(length: &str, ends: LineEnds) -> f64 {
    match (ends, length) {
        (LineEnds::Tangent, _) | (LineEnds::Chord, "lg") => 0.6,
        (LineEnds::Chord, "sm") => 0.5,
        (LineEnds::Chord, _) => 2.0 / 3.0,
    }
}

/// How far a chevron's arms reach back from its corner and to a side, in units: PowerPoint's are
/// a little shorter at `lg` and wider at `sm` and `med` than the head's stated size.
fn chevron_arms(end: &ArrowEnd, ends: LineEnds) -> (f64, f64) {
    let (length, half) = (size_factor(&end.length), size_factor(&end.width) / 2.0);
    if ends == LineEnds::Tangent {
        return (length, half);
    }
    let half = if half < 2.5 { half + 0.25 } else { half };
    (length.min(4.5), half)
}

/// The unit of the heads of a line `width` px thick: its width, a thin one's 2 pt.
pub fn head_unit(width: f64, dpi: f64) -> f64 {
    width.max(MINIMUM_UNIT_PT * dpi / 72.0)
}

/// The heads of an open path, and how far to cut the path back at its start and its end.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Arrowheads {
    /// The heads, painted in the outline's colour.
    pub elements: Vec<Element>,
    /// How far to cut the path back at its first point.
    pub start: f64,
    /// Likewise at its last point.
    pub end: f64,
}

/// What a head is painted with.
struct Paint {
    value: Value,
    alpha: f64,
}

/// The paint every head of Word's shares: the outline's colour (a gradient's first stop) and alpha.
fn paint(outline: &Outline) -> Paint {
    let (hex, alpha) = match &outline.fill {
        Some(Fill::Solid(c)) => (c.hex.as_str(), c.alpha),
        Some(Fill::Gradient(g)) => g
            .stops
            .first()
            .map_or(("#000000", 1.0), |s| (s.colour.hex.as_str(), s.colour.alpha)),
        _ => ("#000000", 1.0),
    };
    Paint {
        value: Value::Word(hex.to_owned()),
        alpha,
    }
}

/// A head's kind.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Triangle,
    Stealth,
    Diamond,
    Oval,
    Arrow,
}

/// One head: its kind, its length and half its width (a chevron's are its arms'), a stealth head's
/// notch, the unit and the line's width.
struct Head {
    ends: LineEnds,
    notch: f64,
    kind: Kind,
    length: f64,
    half: f64,
    unit: f64,
    width: f64,
}

impl Head {
    /// The head `end` states on a line `width` px thick; `None` for a kind that draws none.
    fn of(end: Option<&ArrowEnd>, width: f64, dpi: f64, ends: LineEnds) -> Option<Head> {
        let end = end?;
        let kind = match end.kind.as_str() {
            "triangle" => Kind::Triangle,
            "stealth" => Kind::Stealth,
            "diamond" => Kind::Diamond,
            "oval" => Kind::Oval,
            "arrow" => Kind::Arrow,
            _ => return None,
        };
        let unit = head_unit(width, dpi);
        let (length, half) = if kind == Kind::Arrow {
            chevron_arms(end, ends)
        } else {
            (size_factor(&end.length), size_factor(&end.width) / 2.0)
        };
        Some(Head {
            ends,
            notch: stealth_notch(&end.length, ends),
            kind,
            length: length * unit,
            half: half * unit,
            unit,
            width,
        })
    }

    /// How far behind the tip a chevron's stroke has its corner: its outer edge is on the tip.
    fn inset(&self) -> f64 {
        let angle = self.half.atan2(self.length);
        let spread = if angle == 0.0 { 1e-9 } else { angle };
        (self.width / 2.0) / spread.sin()
    }

    /// How far before the tip the line stops.
    fn setback(&self) -> f64 {
        match self.kind {
            Kind::Triangle => (self.length - self.unit / 2.0).max(0.0),
            Kind::Stealth => self.length / 2.0,
            Kind::Diamond | Kind::Oval => 0.0,
            Kind::Arrow if self.ends == LineEnds::Chord => self.inset(),
            Kind::Arrow => self.inset() + self.width / 2.0,
        }
    }

    /// How far from the tip PowerPoint looks for where the head points from: a triangle's back, a
    /// stealth head's notch, half a diamond or an oval, a chevron's corner.
    fn chord(&self) -> f64 {
        match self.kind {
            Kind::Triangle => self.length,
            Kind::Stealth => self.length * self.notch,
            Kind::Diamond | Kind::Oval => self.length / 2.0,
            Kind::Arrow => self.setback(),
        }
    }

    /// The head drawn at `at`.
    fn draw(&self, at: &PathEnd, paint: &Paint) -> Element {
        let (length, half) = (self.length, self.half);
        match self.kind {
            Kind::Triangle => polygon(at, paint, &[(0.0, 0.0), (-length, half), (-length, -half)]),
            Kind::Stealth => polygon(
                at,
                paint,
                &[
                    (0.0, 0.0),
                    (-length, half),
                    (-length * self.notch, 0.0),
                    (-length, -half),
                ],
            ),
            Kind::Diamond => polygon(
                at,
                paint,
                &[(length / 2.0, 0.0), (0.0, half), (-length / 2.0, 0.0), (0.0, -half)],
            ),
            Kind::Oval => self.oval(at, paint),
            Kind::Arrow => self.chevron(at, paint),
        }
    }

    fn oval(&self, at: &PathEnd, paint: &Paint) -> Element {
        let PathEnd { x, y, dx, dy } = *at;
        let angle = dy.atan2(dx).to_degrees();
        filled(
            Element::empty(Tag::Ellipse)
                .num("cx", x)
                .num("cy", y)
                .num("rx", self.length / 2.0)
                .num("ry", self.half)
                .with(
                    "transform",
                    Value::Transform(vec![Op::RotateAbout(angle, x, y, Sep::Space)]),
                ),
            paint,
        )
    }

    /// An open chevron stroked at the line's width, its outer tip on the point.
    fn chevron(&self, at: &PathEnd, paint: &Paint) -> Element {
        let (length, half, inset) = (self.length, self.half, self.inset());
        let d = vec![
            Command::new('M', point(at, -inset - length, half)),
            Command::new('L', point(at, -inset, 0.0)),
            Command::new('L', point(at, -inset - length, -half)),
        ];
        let path = Element::empty(Tag::Path)
            .with("d", Value::Path(d))
            .word("fill", "none")
            .with("stroke", paint.value.clone())
            .num("stroke-width", self.width)
            .word("stroke-linecap", "round")
            .word("stroke-linejoin", "miter");
        if paint.alpha < 1.0 {
            path.num("stroke-opacity", paint.alpha)
        } else {
            path
        }
    }
}

/// The point `along` the line out of the path and `across` it (to the left of out).
fn point(at: &PathEnd, along: f64, across: f64) -> Vec<f64> {
    let PathEnd { x, y, dx, dy } = *at;
    let (nx, ny) = (-dy, dx);
    vec![x + dx * along + nx * across, y + dy * along + ny * across]
}

fn polygon(at: &PathEnd, paint: &Paint, corners: &[(f64, f64)]) -> Element {
    let mut commands: Vec<Command> = corners
        .iter()
        .enumerate()
        .map(|(i, (along, across))| Command::new(if i == 0 { 'M' } else { 'L' }, point(at, *along, *across)))
        .collect();
    commands.push(Command::new('Z', Vec::new()));
    filled(Element::empty(Tag::Path).with("d", Value::Path(commands)), paint)
}

fn filled(element: Element, paint: &Paint) -> Element {
    let element = element.with("fill", paint.value.clone());
    if paint.alpha < 1.0 {
        element.num("fill-opacity", paint.alpha)
    } else {
        element
    }
}

/// Word's arrowheads for an open path whose ends are `ends` (its first point, then its last,
/// each with the unit direction out of the path), at `dpi`. A head not stated, or of a kind
/// that draws nothing, sets nothing back.
pub fn render_arrowheads(outline: Option<&Outline>, ends: &[PathEnd; 2], dpi: f64) -> Arrowheads {
    let Some(outline) = outline else {
        return Arrowheads::default();
    };
    let paint = paint(outline);
    let width = emu_to_px_at(outline.width, dpi);
    let mut out = Arrowheads::default();
    let [first, last] = ends;
    for (end, at, setback) in [
        (&outline.head_end, first, &mut out.start),
        (&outline.tail_end, last, &mut out.end),
    ] {
        if let Some(head) = Head::of(end.as_ref(), width, dpi, LineEnds::Tangent) {
            out.elements.push(head.draw(at, &paint));
            *setback = head.setback();
        }
    }
    out
}

/// `geometry` painted with `fill` and `line` (the attributes of `outline`), with PowerPoint's
/// heads on its open paths (measured, observation `line-gradient-2026-12-25`):
///
/// - a path with a closed subpath has none; the first other path has the head at the start of each
///   of its open subpaths, the last the one at their ends;
/// - a head points along the chord from where the path comes within reach of its tip, and the line
///   is drawn straight on from there;
/// - line and heads are one paint: a gradient runs on, a see-through one shows no overlap.
///
/// `Err` gives the geometry and the attributes back where there is no head to draw.
#[allow(clippy::type_complexity, clippy::result_large_err)]
pub fn with_heads(
    geometry: Element,
    outline: Option<&Outline>,
    fill: Vec<Attr>,
    line: Vec<Attr>,
    dpi: f64,
) -> Result<Element, (Element, Vec<Attr>, Vec<Attr>)> {
    let Some(outline) = outline.filter(|o| matches!(o.fill, Some(Fill::Solid(_) | Fill::Gradient(_)))) else {
        return Err((geometry, fill, line));
    };
    let width = emu_to_px_at(outline.width, dpi);
    let head = Head::of(outline.head_end.as_ref(), width, dpi, LineEnds::Chord);
    let tail = Head::of(outline.tail_end.as_ref(), width, dpi, LineEnds::Chord);
    let parts: Vec<&Element> = match &geometry.children {
        Some(children) => children
            .iter()
            .filter_map(|c| match c {
                Child::Element(e) => Some(e),
                Child::Text(_) => None,
            })
            .collect(),
        None => vec![&geometry],
    };
    let open: Vec<Option<Vec<Subpath>>> = parts.iter().map(|p| open_paths(p)).collect();
    let (Some(first), Some(last)) = (
        open.iter().position(Option::is_some),
        open.iter().rposition(Option::is_some),
    ) else {
        return Err((geometry, fill, line));
    };
    if head.is_none() && tail.is_none() {
        return Err((geometry, fill, line));
    }
    let paint = Paint {
        value: line
            .iter()
            .find(|a| a.name == "stroke")
            .map_or_else(|| Value::Word("#000000".to_owned()), |a| a.value.clone()),
        alpha: 1.0,
    };
    let mut out = Vec::new();
    for (n, (part, paths)) in parts.into_iter().zip(open).enumerate() {
        let ends = [
            head.as_ref().filter(|_| n == first),
            tail.as_ref().filter(|_| n == last),
        ];
        let Some(paths) = paths.filter(|_| ends.iter().any(Option::is_some)) else {
            let mut held = Element::open(Tag::G);
            held.attrs.extend(fill.iter().chain(&line).cloned());
            out.push(held.holding(vec![part.clone()]));
            continue;
        };
        if !without(part, "fill") && !fill.iter().any(|a| a.value == Value::Word("none".to_owned())) {
            let mut inside = part.clone();
            inside.prepend(fill.clone());
            out.push(inside);
        }
        out.push(headed(&paths, ends, &line, &paint));
    }
    Ok(Element::open(Tag::G).holding(out))
}

/// The subpaths of a stroked path that may have heads; `None` for a part that has none.
fn open_paths(part: &Element) -> Option<Vec<Subpath>> {
    let paths = subpaths(&path_data(part).filter(|_| !without(part, "stroke"))?);
    (paths.iter().any(Subpath::open) && !paths.iter().any(|p| p.closed)).then_some(paths)
}

/// `paths` cut back under their heads and stroked with `line`, and the heads.
fn headed(paths: &[Subpath], ends: [Option<&Head>; 2], line: &[Attr], paint: &Paint) -> Element {
    let [head, tail] = ends;
    let mut commands = Vec::new();
    let mut heads = Vec::new();
    for path in paths {
        let mut drawn = path.clone();
        if path.open() {
            // each head points from the whole path; the line is cut at one end and then the other
            let place = |whole: &Subpath, left: &Subpath, head: &Head| {
                let cut = Cut::of(whole, head.chord())?;
                let at = PathEnd {
                    x: cut.tip.0,
                    y: cut.tip.1,
                    dx: cut.direction.0,
                    dy: cut.direction.1,
                };
                let left = Cut::of(left, head.chord()).map(|cut| cut.drawn_to(head.setback()));
                Some((head.draw(&at, paint), left.unwrap_or_default()))
            };
            if let Some((element, left)) = head.and_then(|h| place(&path.reversed(), &drawn.reversed(), h)) {
                heads.push(element);
                drawn = left.reversed();
            }
            if let Some((element, left)) = tail.and_then(|h| place(path, &drawn, h)) {
                heads.push(element);
                drawn = left;
            }
        }
        commands.extend(drawn.commands());
    }
    let mut out = Element::open(Tag::G);
    let mut stroke = Element::empty(Tag::Path)
        .with("d", Value::Path(commands))
        .word("fill", "none");
    for attr in line {
        // over the line and its heads together
        let opacity = attr.name == "stroke-opacity";
        let (to, name) = if opacity {
            (&mut out, "opacity")
        } else {
            (&mut stroke, attr.name)
        };
        to.set(name, attr.value.clone());
    }
    if path_data(&stroke).is_some_and(|d| !d.is_empty()) {
        out.push(stroke);
    }
    out.holding(heads)
}
