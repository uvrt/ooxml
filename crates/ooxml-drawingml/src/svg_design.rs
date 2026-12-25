//! Owns: a drawing written as SVG read as the shapes a person would have drawn, in points on
//! the slide ([`read`]): a `rect` a rectangle (rounded where it says so), a `circle` or an
//! `ellipse` an ellipse, a `line` a line, a `polyline`, `polygon` or `path` a freeform -- a
//! rectangle, a diamond or a line where that is what it draws --, a `text` its lines
//! ([`text`]), a `g` with an id a group; with the fill, outline and shadow each has
//! ([`paint`]) after its transforms, its styles ([`style`]) and `use`; and what of the SVG
//! was not made, or not exactly, said by element ([`Note`]).
//!
//! The SVG is untrusted: limits on elements, depth and shapes, `use` counted as often as it is
//! drawn; nothing outside the SVG is read.
//!
//! Must not: know a slide's theme (its caller says what a theme colour looks like), write a
//! document, or lay text out.

mod affine;
mod geometry;
mod paint;
mod style;
mod text;

use crate::freeform::{Freeform, Point};
use crate::svg_picture::{native_size, SvgError};
use affine::Affine;
use ooxml_colour::spec::{scheme_colour, DECK_SCHEMES};
use ooxml_xml::Element;
use std::collections::HashMap;
use std::str::FromStr;
use style::Document;
use svgtypes::{Align, AspectRatio, Length, LengthUnit, ViewBox};

/// The most elements read, one drawn by `use` counted each time.
pub const MAX_ELEMENTS: usize = 2_000;
/// The most shapes, lines and text boxes made.
pub const MAX_SHAPES: usize = 400;
/// The most text read, in bytes, what a `use` draws counted each time.
pub const MAX_TEXT: usize = 100_000;
/// The most bytes of path data and points, each time a `use` draws them counted.
pub const MAX_OUTLINES: usize = 1 << 20;
/// How deep elements may be nested, `use` included.
pub const MAX_DEPTH: usize = 32;

/// What each element has from the one that holds it, where it says nothing itself.
const INHERITED: &str = "color dominant-baseline fill fill-opacity fill-rule font-family font-size font-style \
                         font-weight letter-spacing marker-end marker-mid marker-start paint-order space stroke \
                         stroke-dasharray stroke-linecap stroke-linejoin stroke-opacity stroke-width text-anchor \
                         text-decoration text-transform visibility white-space writing-mode";

/// The elements that draw nothing where they stand.
const UNDRAWN: &str =
    "title desc metadata defs style symbol linearGradient radialGradient filter clipPath mask marker \
                       pattern view";

/// A drawing read.
#[derive(Debug, Clone, PartialEq)]
pub struct Design {
    /// What it draws, back to front.
    pub items: Vec<Item>,
    /// What was not made, or not exactly.
    pub notes: Vec<Note>,
}

/// One thing the drawing has.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// The ids of the elements it is, the outermost first; none where the SVG gives none.
    pub ids: Vec<String>,
    /// How a person finds it in the SVG: its id, or its element and which one of those it is
    /// (`rect 3`).
    pub label: String,
    /// What it is.
    pub made: Made,
}

/// What an element is made as.
#[derive(Debug, Clone, PartialEq)]
pub enum Made {
    /// A shape or a line.
    Shape(Box<Shape>),
    /// Lines of text.
    Text(TextBlock),
    /// Several, together.
    Group(Vec<Item>),
}

/// A shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Its geometry and place.
    pub form: Form,
    /// Its fill; `None`: none.
    pub fill: Option<Fill>,
    /// Its outline; `None`: none.
    pub stroke: Option<Stroke>,
    /// Its shadow.
    pub shadow: Option<Shadow>,
}

/// A shape's geometry, in points.
#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    /// A preset.
    Preset {
        /// Its name (`rect`, `roundRect`, `ellipse`, `diamond`).
        name: &'static str,
        /// Its frame before it is turned: left, top, width, height.
        frame: [f64; 4],
        /// Its turn, degrees clockwise.
        degrees: f64,
        /// A rounded rectangle's corner, 100,000ths of its shorter side.
        corner: Option<i64>,
    },
    /// A freeform.
    Path(Freeform),
    /// A straight line, from where it starts to where it ends.
    Line(Point, Point),
}

/// A colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Colour {
    /// The theme colour named, as a colour argument takes it (`accent1 lumMod=75%`).
    pub theme: Option<String>,
    /// How it looks.
    pub rgb: [u8; 3],
    /// How much covers, 0 to 1.
    pub alpha: f64,
    /// Whether the SVG says it (a shape without a `fill` is black).
    pub stated: bool,
}

/// A fill.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    /// One colour.
    Solid(Colour),
    /// A gradient as a slide has one.
    Gradient {
        /// Each stop: its position (0 to 1) and colour.
        stops: Vec<(f64, Colour)>,
        /// Its direction in the shape's own frame, degrees clockwise; `None`: circles around the
        /// shape's middle.
        degrees: Option<f64>,
    },
}

/// An outline.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    /// Its colour.
    pub colour: Colour,
    /// Its width, points.
    pub width: f64,
    /// Its preset dash.
    pub dash: Option<&'static str>,
    /// Its ends, where they are not flat.
    pub cap: Option<&'static str>,
    /// Its corners.
    pub join: &'static str,
    /// The arrowheads where it starts and ends.
    pub heads: [Option<Head>; 2],
}

/// An arrowhead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Head {
    /// Its preset (`triangle`, `arrow`, `oval`, `diamond`).
    pub kind: &'static str,
    /// Its size: `sm`, `med` or `lg`.
    pub size: &'static str,
    /// How far its tip lies past the line's end, points: a slide's lies on it.
    beyond: f64,
}

/// A shadow behind a shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Shadow {
    /// Its colour.
    pub colour: Colour,
    /// How far it is moved, points.
    pub offset: Point,
    /// The blur's standard deviation, points.
    pub deviation: f64,
}

/// Lines of text under each other.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBlock {
    /// Each line's runs.
    pub lines: Vec<Vec<Run>>,
    /// Which side of `at` the text stands: -1 it begins there, 0 its middle is there, 1 it ends
    /// there.
    pub side: i8,
    /// The first line's place on its baseline.
    pub at: Point,
    /// From one baseline to the next, points, where it has several.
    pub pitch: Option<f64>,
    /// Its turn, degrees clockwise.
    pub degrees: f64,
}

/// Text in one format.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The text.
    pub text: String,
    /// The families it asks for, the first first; a generic one as SVG names it.
    pub families: Vec<String>,
    /// Points.
    pub size: f64,
    /// Its format.
    pub bold: bool,
    /// Whether it is italic.
    pub italic: bool,
    /// Whether it is underlined.
    pub underline: bool,
    /// Whether it is struck through.
    pub strike: bool,
    /// Its colour.
    pub colour: Colour,
}

/// What of an element was not made, or not exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The element ([`Item::label`]).
    pub label: String,
    /// What, in words that hold for every element with the same.
    pub what: &'static str,
    /// Whether it is missing from what was made; else it is there, not exactly.
    pub missing: bool,
}

/// What a theme colour looks like: the colour a specification (`accent1 lumMod=75%`) comes to.
pub type Theme<'t> = &'t dyn Fn(&str) -> Option<[u8; 3]>;

/// The theme colour `name` is, by the name a file gives it.
fn theme_name(name: &str) -> Option<&'static str> {
    scheme_colour(name, DECK_SCHEMES).filter(|n| *n != "phClr")
}

/// What an element is drawn with: what it has from those around it.
#[derive(Clone)]
struct Around {
    /// The inherited properties said so far.
    said: HashMap<&'static str, String>,
    matrix: Affine,
    opacity: f64,
    /// The size percentages are of.
    view: (f64, f64),
    depth: usize,
    /// Drawn by a `use`: the ids inside are of the element it draws.
    copied: bool,
}

impl Around {
    fn get(&self, property: &str) -> Option<&str> {
        self.said.get(property).map(String::as_str)
    }

    /// The font size, in the element's own units.
    fn font_size(&self) -> f64 {
        self.get("font-size").and_then(|v| v.parse().ok()).unwrap_or(16.0)
    }

    /// `text` as a length; a percentage of `whole`.
    fn length(&self, text: &str, whole: f64) -> Option<f64> {
        let Length { number, unit } = Length::from_str(text.trim()).ok()?;
        let of = match unit {
            LengthUnit::None | LengthUnit::Px => 1.0,
            LengthUnit::Em => self.font_size(),
            LengthUnit::Ex => self.font_size() / 2.0,
            LengthUnit::In => 96.0,
            LengthUnit::Cm => 96.0 / 2.54,
            LengthUnit::Mm => 96.0 / 25.4,
            LengthUnit::Pt => 96.0 / 72.0,
            LengthUnit::Pc => 16.0,
            LengthUnit::Percent => whole / 100.0,
        };
        Some(number * of).filter(|v| v.is_finite())
    }

    /// The length `text` is of what lies neither across nor down.
    fn along(&self, text: &str) -> Option<f64> {
        self.length(text, self.view.0.hypot(self.view.1) / std::f64::consts::SQRT_2)
    }
}

/// Whether a property's value is one to say something of.
type Stated = fn(&str) -> bool;

/// Reads the elements in the order they are drawn.
struct Reader<'a, 't> {
    document: Document<'a>,
    theme: Theme<'t>,
    notes: Vec<Note>,
    seen: usize,
    /// How much text was read.
    letters: usize,
    /// The bytes of path data and points read so far.
    outlines: usize,
    made: usize,
    counts: HashMap<String, usize>,
}

/// The drawing `root` (an `svg` element) in the box `(x, y, w, h)` of a slide, in points: its
/// view box as large as fits there, where its `preserveAspectRatio` puts it.
///
/// # Errors
/// More than the limits allow, no size, or nothing in it a slide can show.
pub fn read(root: &Element, area: (f64, f64, f64, f64), theme: Theme<'_>) -> Result<Design, SvgError> {
    let document = Document::read(root, MAX_ELEMENTS)?;
    let size = native_size(root);
    let (x, y, w, h) = area;
    let own = root.attribute(None, "viewBox").and_then(|v| ViewBox::from_str(v).ok());
    let Some(view) = own.or_else(|| size.and_then(|(w, h)| ViewBox::from_str(&format!("0 0 {w} {h}")).ok())) else {
        return Err(SvgError(
            "the SVG states no size: give its svg element a viewBox, as large as the slide in points".to_owned(),
        ));
    };
    let mut reader = Reader {
        document,
        theme,
        notes: Vec::new(),
        seen: 0,
        letters: 0,
        outlines: 0,
        made: 0,
        counts: HashMap::new(),
    };
    let around = Around {
        said: HashMap::new(),
        matrix: Affine::moved(x, y).after(&fitted(view, root.attribute(None, "preserveAspectRatio"), (w, h))),
        opacity: 1.0,
        view: (view.w, view.h),
        depth: 0,
        copied: false,
    };
    let around = reader.within(0, &around);
    let items = reader.children(0, &around)?;
    if items.is_empty() && reader.notes.is_empty() {
        return Err(SvgError("the SVG draws nothing".to_owned()));
    }
    Ok(Design {
        items,
        notes: reader.notes,
    })
}

/// The map of `view` into a box `(w, h)` at the corner.
fn fitted(view: ViewBox, ratio: Option<&str>, (w, h): (f64, f64)) -> Affine {
    let ratio = ratio.and_then(|r| AspectRatio::from_str(r).ok()).unwrap_or_default();
    let (sx, sy) = (w / view.w, h / view.h);
    let (sx, sy) = match (ratio.align, ratio.slice) {
        (Align::None, _) => (sx, sy),
        (_, true) => (sx.max(sy), sx.max(sy)),
        (_, false) => (sx.min(sy), sx.min(sy)),
    };
    let left = match ratio.align {
        Align::None | Align::XMinYMin | Align::XMinYMid | Align::XMinYMax => 0.0,
        Align::XMidYMin | Align::XMidYMid | Align::XMidYMax => 0.5,
        Align::XMaxYMin | Align::XMaxYMid | Align::XMaxYMax => 1.0,
    };
    let top = match ratio.align {
        Align::None | Align::XMinYMin | Align::XMidYMin | Align::XMaxYMin => 0.0,
        Align::XMinYMid | Align::XMidYMid | Align::XMaxYMid => 0.5,
        Align::XMinYMax | Align::XMidYMax | Align::XMaxYMax => 1.0,
    };
    let corner = (
        (w - view.w * sx) * left - view.x * sx,
        (h - view.h * sy) * top - view.y * sy,
    );
    Affine::scaled((sx, sy), corner)
}

impl<'a> Reader<'a, '_> {
    /// What `at` says of `property`.
    fn said(&self, at: usize, property: &str) -> Option<&str> {
        self.document.node(at)?.get(property)
    }

    fn note(&mut self, label: &str, what: &'static str, missing: bool) {
        let note = Note {
            label: label.to_owned(),
            what,
            missing,
        };
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    /// Element `at` counted, and how a person finds it.
    fn label(&mut self, at: usize) -> String {
        let tag: String = self
            .document
            .node(at)
            .map_or("", |n| n.tag())
            .chars()
            .take(60)
            .collect();
        let count = self.counts.entry(tag.clone()).or_default();
        *count += 1;
        let count = *count;
        match self.said(at, "id") {
            Some(id) => id.chars().take(60).collect(),
            None => format!("{tag} {count}"),
        }
    }

    /// What `at` is drawn with: its own properties over `around`'s, its transform, its opacity.
    fn within(&self, at: usize, around: &Around) -> Around {
        let mut own = around.clone();
        let Some(node) = self.document.node(at) else {
            return own;
        };
        for name in INHERITED.split(' ') {
            if let Some(value) = node.get(name).filter(|v| *v != "inherit") {
                own.said.insert(name, value.to_owned());
                if name == "font-size" {
                    own.sized(around, value);
                }
            }
        }
        if let Some(opacity) = node.get("opacity").and_then(paint::share) {
            own.opacity *= opacity;
        }
        if let Some(turn) = node.get("transform").and_then(Affine::read) {
            own.matrix = own.matrix.after(&turn);
        }
        own.depth += 1;
        own
    }

    /// What the elements in `at` make.
    fn children(&mut self, at: usize, around: &Around) -> Result<Vec<Item>, SvgError> {
        let children = self.document.node(at).map(|n| n.children.clone()).unwrap_or_default();
        let mut items = Vec::new();
        for child in children {
            items.extend(self.element(child, around)?);
        }
        Ok(items)
    }

    /// Whether what was read, `depth` deep, is within the limits.
    fn limited(&self, depth: usize) -> Result<(), SvgError> {
        let counted = "each one a use draws counted";
        let past = if self.seen > MAX_ELEMENTS {
            format!("the SVG draws more than {MAX_ELEMENTS} elements, {counted}")
        } else if self.letters > MAX_TEXT {
            format!("the SVG has more than {MAX_TEXT} bytes of text, {counted}")
        } else if self.outlines > MAX_OUTLINES {
            format!("the SVG draws more than {MAX_OUTLINES} bytes of path data and points, {counted}")
        } else if depth >= MAX_DEPTH {
            format!("the SVG's elements are nested more than {MAX_DEPTH} deep (or a use draws itself)")
        } else if self.made > MAX_SHAPES {
            format!("the SVG makes more than {MAX_SHAPES} shapes: split it over slides, or use ppt_add_picture")
        } else {
            return Ok(());
        };
        Err(SvgError(past))
    }

    /// What the element `at` makes.
    fn element(&mut self, at: usize, around: &Around) -> Result<Vec<Item>, SvgError> {
        self.seen += 1;
        self.limited(around.depth)?;
        let tag = self.document.node(at).map_or("", |n| n.tag()).to_owned();
        let undrawn = tag.is_empty() || UNDRAWN.split(' ').any(|t| t == tag);
        if undrawn || self.said(at, "display") == Some("none") {
            return Ok(Vec::new());
        }
        let label = self.label(at);
        let own = self.within(at, around);
        self.unmade(at, &label);
        let hidden = matches!(own.get("visibility"), Some("hidden" | "collapse")) || own.opacity <= 0.0;
        let mut items = match tag.as_str() {
            "g" | "a" => {
                if tag == "a" {
                    self.note(&label, "a link is not made: ppt_format_text links text", true);
                }
                self.children(at, &own)?
            }
            "svg" => {
                let inner = self.view(at, &own, None);
                self.children(at, &inner)?
            }
            "use" => self.copy(at, &own, &label)?,
            _ if hidden => return Ok(Vec::new()),
            "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" | "path" => {
                self.shape(at, &tag, &own, &label)
            }
            "text" => self.text(at, &own, &label),
            other => {
                self.note(&label, foreign(other), true);
                return Ok(Vec::new());
            }
        };
        if matches!(tag.as_str(), "g" | "a" | "svg" | "use") {
            self.around_several(at, &own, &label, &mut items);
        }
        self.made += items.iter().filter(|i| i.label == label).count();
        self.limited(around.depth)?;
        Ok(self.identified(at, around, label, items))
    }

    /// `items`, what the element `at` made, under its id: the one it made, or a group of them.
    fn identified(&self, at: usize, around: &Around, label: String, mut items: Vec<Item>) -> Vec<Item> {
        let id = self.said(at, "id").filter(|_| !around.copied).map(str::to_owned);
        let Some(id) = id else {
            return items;
        };
        if let [item] = items.as_mut_slice() {
            item.ids.insert(0, id);
            return items;
        }
        if items.is_empty() {
            return items;
        }
        vec![Item {
            ids: vec![id],
            label,
            made: Made::Group(items),
        }]
    }

    /// What `at` states that no shape has, noted.
    fn unmade(&mut self, at: usize, label: &str) {
        let stated: Stated = |v| !matches!(v, "none" | "normal");
        let table = [
            ("clip-path", stated, "clip-path is not made: the shape is whole"),
            ("mask", stated, "mask is not made: the shape is whole"),
            (
                "transform-origin",
                stated,
                "transform-origin is not read: use rotate(angle x y)",
            ),
            ("mix-blend-mode", stated, "mix-blend-mode is not made"),
        ];
        self.note_stated(at, label, &table, true);
    }

    /// Notes each of `table` whose property `at` states so that its test holds.
    fn note_stated(&mut self, at: usize, label: &str, table: &[(&str, Stated, &'static str)], missing: bool) {
        for (name, holds, what) in table {
            if self.said(at, name).is_some_and(holds) {
                self.note(label, what, missing);
            }
        }
    }

    /// What is said of a `g` itself, as its members can have it: a shadow falls from the
    /// rearmost filled shape in it, its opacity is each member's.
    fn around_several(&mut self, at: usize, own: &Around, label: &str, items: &mut [Item]) {
        if self.said(at, "opacity").and_then(paint::share).is_some_and(|o| o < 1.0) && items.len() > 1 {
            self.note(
                label,
                "a group's opacity is each member's: where they overlap, both show",
                false,
            );
        }
        let Some(shadow) = self.shadow(at, own, label) else {
            return;
        };
        let count = items.len();
        match rearmost(items) {
            Some(shape) => shape.shadow = Some(shadow),
            None => return self.note(label, "a shadow needs a filled shape", true),
        }
        if count > 1 {
            self.note(label, "a group's shadow falls from its rearmost filled shape", false);
        }
    }

    /// `own` in the viewport the element `at` (an `svg`, or a `symbol` drawn `size` large)
    /// makes.
    fn view(&self, at: usize, own: &Around, size: Option<(f64, f64)>) -> Around {
        let mut inner = own.clone();
        let number = |name: &str, whole: f64| self.said(at, name).and_then(|v| own.length(v, whole));
        let (w, h) = own.view;
        inner.view = size.unwrap_or_else(|| (number("width", w).unwrap_or(w), number("height", h).unwrap_or(h)));
        if size.is_none() {
            let corner = Affine::moved(number("x", w).unwrap_or(0.0), number("y", h).unwrap_or(0.0));
            inner.matrix = inner.matrix.after(&corner);
        }
        if let Some(view) = self.said(at, "viewBox").and_then(|v| ViewBox::from_str(v).ok()) {
            inner.matrix = inner
                .matrix
                .after(&fitted(view, self.said(at, "preserveAspectRatio"), inner.view));
            inner.view = (view.w, view.h);
        }
        inner
    }

    /// What the `use` at `at` draws.
    fn copy(&mut self, at: usize, own: &Around, label: &str) -> Result<Vec<Item>, SvgError> {
        let target = self.document.node(at).and_then(|n| n.href());
        let Some(target) = target.and_then(|id| self.document.named(id)) else {
            self.note(label, "a use names an id that is not in this SVG", true);
            return Ok(Vec::new());
        };
        let length = |name: &str, whole: f64| self.said(at, name).and_then(|v| own.length(v, whole));
        let (x, y) = (length("x", own.view.0), length("y", own.view.1));
        let mut inner = own.clone();
        inner.copied = true;
        inner.matrix = inner.matrix.after(&Affine::moved(x.unwrap_or(0.0), y.unwrap_or(0.0)));
        if self.document.node(target).is_some_and(|n| n.tag() == "symbol") {
            let size = (
                length("width", own.view.0).unwrap_or(own.view.0),
                length("height", own.view.1).unwrap_or(own.view.1),
            );
            let inner = self.within(target, &inner);
            let inner = self.view(target, &inner, Some(size));
            return self.children(target, &inner);
        }
        self.element(target, &inner)
    }
}

impl Around {
    /// The font size `value`, of the size `outside`.
    fn sized(&mut self, outside: &Around, value: &str) {
        let size = match value {
            "smaller" => Some(outside.font_size() / 1.2),
            "larger" => Some(outside.font_size() * 1.2),
            _ => outside.length(value, outside.font_size()),
        };
        self.said
            .insert("font-size", size.unwrap_or_else(|| outside.font_size()).to_string());
    }
}

/// Why an element `tag`, which no shape is like, is not made.
fn foreign(tag: &str) -> &'static str {
    match tag {
        "image" => "pictures are not made: ppt_add_picture places one",
        "foreignObject" => "HTML is not made: use text and shapes",
        "script" | "set" | "animate" | "animateMotion" | "animateTransform" => {
            "scripts and animations are not made: the drawing stands still"
        }
        _ => "not an element made into a shape",
    }
}

/// The rearmost shape with a fill among `items`, in their groups too.
fn rearmost(items: &mut [Item]) -> Option<&mut Shape> {
    items.iter_mut().find_map(|item| match &mut item.made {
        Made::Shape(shape) => (shape.fill.is_some() && shape.shadow.is_none()).then_some(&mut **shape),
        Made::Group(members) => rearmost(members),
        Made::Text(_) => None,
    })
}

#[cfg(test)]
mod tests;
