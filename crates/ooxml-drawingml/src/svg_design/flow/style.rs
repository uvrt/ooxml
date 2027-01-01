//! Owns: what CSS says of a group that places its children (`display: flex` or `grid`: its
//! direction, gaps, padding, tracks, alignment) and of a child in one (its size, share and
//! margins), in points of the slide; and which of those properties are read, with what to write
//! in place of one that is not.
//!
//! Must not: place anything (`solve`), or know what an element draws.

use super::super::looks::Boxed;
use super::super::style::Node;
use super::super::unread::Said;
use super::super::Around;
use crate::freeform::MAX_COORDINATE;
use std::str::FromStr;
use svgtypes::{Length, LengthUnit};

/// The most columns or rows a grid states.
const TRACKS: usize = 100;

/// A size as it is stated.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) enum Size {
    #[default]
    Auto,
    Points(f64),
    /// Of the room its group has inside its padding.
    Share(f64),
}

impl Size {
    /// It in `room`; `None` where it states none.
    pub(super) fn of(self, room: f64) -> Option<f64> {
        match self {
            Size::Auto => None,
            Size::Points(points) => Some(points.max(0.0)),
            Size::Share(share) => Some((share * room).max(0.0)),
        }
    }

    /// It where no room is known yet.
    pub(super) fn points(self) -> Option<f64> {
        match self {
            Size::Points(points) => Some(points.max(0.0)),
            _ => None,
        }
    }
}

/// A grid's column or row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Track {
    Size(Size),
    /// `fr`.
    Parts(f64),
}

/// Where what is smaller than its room stands in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Align {
    Start,
    Center,
    End,
    Stretch,
    Baseline,
    Between,
    Around,
    Evenly,
}

/// Which way a group places its children.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Way {
    Row,
    Column,
    Grid { columns: Vec<Track>, rows: Vec<Track> },
}

impl Way {
    /// Whether a column, and whether a row, has a stated size.
    pub(super) fn sized(&self) -> [bool; 2] {
        let Way::Grid { columns, rows } = self else {
            return [false; 2];
        };
        let stated = |t: &Track| matches!(t, Track::Size(Size::Points(_) | Size::Share(_)));
        [columns, rows].map(|tracks| tracks.iter().any(stated))
    }
}

/// What a group that places its children says of how.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Placing {
    pub way: Way,
    /// Between columns, between rows.
    pub gaps: (f64, f64),
    /// Top, right, bottom, left, the border's width in it.
    pub padding: [f64; 4],
    pub align: Align,
    pub justify: Align,
    /// Across its column, of a grid.
    pub items: Align,
}

/// What a child says of its place.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Child {
    pub width: Size,
    pub height: Size,
    /// Top, right, bottom, left; `None` takes the room that is left.
    pub margins: [Option<f64>; 4],
    pub grow: f64,
    pub shrink: f64,
    pub basis: Size,
    pub align: Option<Align>,
    /// How many columns of a grid it takes.
    pub span: usize,
}

/// The border of a group: its width in the group's own units, its colour and its line.
pub(super) struct Border {
    pub width: f64,
    pub colour: String,
    pub style: String,
}

/// Whether `node` is a group (or an `svg`) that places its children.
pub(super) fn places(node: &Node<'_>) -> bool {
    matches!(node.tag(), "g" | "svg")
        && matches!(
            node.get("display"),
            Some("flex" | "inline-flex" | "grid" | "inline-grid")
        )
}

/// Whether a `g` in such a group is a box as HTML has one, which stacks what is in it.
pub(super) fn boxed(node: &Node<'_>) -> bool {
    let says = "flex flex-grow flex-basis width height padding background background-color border look";
    node.tag() == "g" && says.split(' ').any(|name| node.get(name).is_some())
}

/// `text` cut at the spaces outside its brackets.
fn words(text: &str) -> Vec<&str> {
    let mut depth = 0;
    let cut = move |c: char| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        c.is_whitespace() && depth == 0
    };
    text.split(cut).filter(|w| !w.is_empty()).collect()
}

fn aligned(word: &str) -> Option<Align> {
    Some(match word {
        "start" | "flex-start" | "left" | "top" | "self-start" => Align::Start,
        "center" => Align::Center,
        "end" | "flex-end" | "right" | "bottom" | "self-end" => Align::End,
        "stretch" | "normal" => Align::Stretch,
        "baseline" => Align::Baseline,
        "space-between" => Align::Between,
        "space-around" => Align::Around,
        "space-evenly" => Align::Evenly,
        _ => return None,
    })
}

/// An element's own properties, its lengths in points of the slide.
pub(super) struct Look<'r, 'a> {
    pub node: &'r Node<'a>,
    pub own: &'r Around,
}

impl Look<'_, '_> {
    fn size(&self, text: &str) -> Size {
        match Length::from_str(text.trim()) {
            Ok(length) if length.unit == LengthUnit::Percent => Size::Share((length.number / 100.0).clamp(0.0, 100.0)),
            Ok(_) => match self.own.length(text, 0.0) {
                Some(length) => {
                    let most = MAX_COORDINATE;
                    Size::Points((length * self.own.matrix.scale()).clamp(-most, most))
                }
                None => Size::Auto,
            },
            Err(_) => Size::Auto,
        }
    }

    fn named(&self, name: &str) -> Size {
        self.node.get(name).map_or(Size::Auto, |v| self.size(v))
    }

    /// `name`, its four sides: from its one to four values, then those named by a side.
    fn sides(&self, name: &str) -> [Size; 4] {
        let all: Vec<Size> = self
            .node
            .get(name)
            .map_or(Vec::new(), |v| words(v).into_iter().map(|w| self.size(w)).collect());
        let mut sides = match *all.as_slice() {
            [] => [Size::Points(0.0); 4],
            [one] => [one; 4],
            [ends, across] => [ends, across, ends, across],
            [top, across, bottom] => [top, across, bottom, across],
            [top, right, bottom, left, ..] => [top, right, bottom, left],
        };
        for (side, of) in sides.iter_mut().zip(["top", "right", "bottom", "left"]) {
            if let Some(own) = self.node.get(&format!("{name}-{of}")) {
                *side = self.size(own);
            }
        }
        sides
    }

    fn padding(&self) -> [f64; 4] {
        let border = self.border().map_or(0.0, |b| b.width * self.own.matrix.scale());
        self.sides("padding").map(|s| s.points().unwrap_or(0.0) + border)
    }

    fn align(&self, name: &str) -> Option<Align> {
        aligned(self.node.get(name)?.split(' ').next_back()?)
    }

    fn tracks(&self, name: &str) -> Vec<Track> {
        let mut out = Vec::new();
        for word in self.node.get(name).map(words).unwrap_or_default() {
            let repeated = word.strip_prefix("repeat(").and_then(|r| r.strip_suffix(')'));
            let (times, each) = match repeated.and_then(|r| r.split_once(',')) {
                Some((times, each)) => (times.trim().parse().unwrap_or(1), words(each)),
                None => (1, vec![word]),
            };
            for each in (0..times.min(TRACKS)).flat_map(|_| &each) {
                // (minmax(0, 1fr) is written for 1fr)
                let most = each.strip_prefix("minmax(").and_then(|m| m.strip_suffix(')'));
                let each = most
                    .and_then(|m| m.split_once(','))
                    .map_or(*each, |(_, most)| most.trim());
                out.push(match each.strip_suffix("fr").and_then(|n| n.parse().ok()) {
                    Some(parts) => Track::Parts(f64::clamp(parts, 0.0, 1e6)),
                    None => Track::Size(self.size(each)),
                });
            }
        }
        out.truncate(TRACKS);
        out
    }

    /// How it places its children.
    pub(super) fn placing(&self) -> Placing {
        let grid = self.node.get("display").is_some_and(|d| d.ends_with("grid"));
        let row = places(self.node) && !self.node.get("flex-direction").is_some_and(|d| d.starts_with("column"));
        let gaps: Vec<f64> = self.node.get("gap").map_or(Vec::new(), |v| {
            words(v).into_iter().filter_map(|w| self.size(w).points()).collect()
        });
        let gap = |name: &str, or: Option<&f64>| self.named(name).points().or(or.copied()).unwrap_or(0.0);
        let both = |name: &str| self.align(name).or_else(|| self.align("place-items"));
        Placing {
            way: match (grid, row) {
                (true, _) => Way::Grid {
                    columns: self.tracks("grid-template-columns"),
                    rows: self.tracks("grid-template-rows"),
                },
                (_, true) => Way::Row,
                _ => Way::Column,
            },
            gaps: (gap("column-gap", gaps.last()), gap("row-gap", gaps.first())),
            padding: self.padding(),
            align: both("align-items").unwrap_or(Align::Stretch),
            justify: self.align("justify-content").unwrap_or(Align::Start),
            items: both("justify-items").unwrap_or(Align::Stretch),
        }
    }

    /// What it says of its place in the group that holds it.
    pub(super) fn child(&self) -> Child {
        let number = |text: &str| text.parse::<f64>().ok().map(|n| n.clamp(0.0, 1e6));
        let (mut grow, mut shrink, mut basis) = (0.0, 1.0, Size::Auto);
        match self.node.get("flex").map(words).unwrap_or_default().as_slice() {
            ["none"] => shrink = 0.0,
            ["auto"] => grow = 1.0,
            parts => {
                let mut numbers = parts.iter().filter_map(|p| number(p));
                if let Some(share) = numbers.next() {
                    (grow, basis) = (share, Size::Points(0.0));
                    shrink = numbers.next().unwrap_or(1.0);
                }
                if let Some(size) = parts.last().filter(|p| number(p).is_none()) {
                    basis = self.size(size);
                }
            }
        }
        let own = |name: &str| self.node.get(name).and_then(number);
        // (a size is of the whole box, as its row in the reply is, unless it says otherwise)
        let inner = self.node.get("box-sizing") == Some("content-box");
        let [top, right, bottom, left] = if inner { self.padding() } else { [0.0; 4] };
        let size = |name: &str, more: f64| match self.named(name) {
            Size::Points(size) => Size::Points(size + more),
            other => other,
        };
        let width = match self.node.tag() {
            "text" if self.node.get("width").is_none() => "inline-size",
            _ => "width",
        };
        let span = self
            .node
            .get("grid-column")
            .and_then(|c| c.rsplit_once("span ")?.1.trim().parse().ok());
        Child {
            width: size(width, left + right),
            height: size("height", top + bottom),
            margins: self.sides("margin").map(Size::points_signed),
            grow: own("flex-grow").unwrap_or(grow),
            shrink: own("flex-shrink").unwrap_or(shrink),
            basis: match self.named("flex-basis") {
                Size::Auto => basis,
                stated => stated,
            },
            align: self.align("align-self"),
            span: span.unwrap_or(1).clamp(1, TRACKS),
        }
    }

    pub(super) fn border(&self) -> Option<Border> {
        let mut border = Border {
            width: 3.0,
            colour: "currentColor".to_owned(),
            style: "none".to_owned(),
        };
        let mut rest = Vec::new();
        let sides = ["border", "border-width", "border-style", "border-color"];
        for word in sides.iter().filter_map(|n| self.node.get(n)).flat_map(words) {
            match word {
                "none" | "hidden" | "solid" | "dashed" | "dotted" | "double" => word.clone_into(&mut border.style),
                "thin" => border.width = 1.0,
                "medium" => border.width = 3.0,
                "thick" => border.width = 5.0,
                _ => match self.own.length(word, 0.0) {
                    Some(width) => border.width = width.clamp(0.0, MAX_COORDINATE),
                    None => rest.push(word),
                },
            }
        }
        if !rest.is_empty() {
            border.colour = rest.join(" ");
        }
        if let Some((colour, width)) = self.own.boxed.as_ref().and_then(Boxed::edge) {
            border = Border {
                width: width / self.own.matrix.scale().max(1e-9),
                colour,
                style: "solid".to_owned(),
            };
        }
        let shows = !matches!(border.style.as_str(), "none" | "hidden") && border.width > 0.0;
        shows.then_some(border)
    }
}

impl Size {
    /// A margin: one below nothing pulls.
    fn points_signed(self) -> Option<f64> {
        match self {
            Size::Points(points) => Some(points),
            Size::Share(_) => Some(0.0),
            Size::Auto => None,
        }
    }
}

/// What a group that places its children states and this reads.
const PLACING: &str = "display flex-direction gap row-gap column-gap padding padding-top padding-right padding-bottom \
                       padding-left align-items justify-content justify-items place-items background background-color \
                       border border-width border-color border-style border-radius grid-template-columns \
                       grid-template-rows text-align width height";
/// What a child of one states and this reads.
const PLACED: &str = "flex flex-grow flex-shrink flex-basis margin margin-top margin-right margin-bottom margin-left \
                      align-self width height grid-column position text-align";
/// Those that are lengths, or several.
const LENGTHS: &str = "gap row-gap column-gap padding padding-top padding-right padding-bottom padding-left margin \
                       margin-top margin-right margin-bottom margin-left width height flex-basis border-radius";

/// What is not read there, the values that change nothing, and what to write for it.
const INSTEAD: [(&str, &str, &str); 8] = [
    (
        "flex-wrap flex-flow",
        "nowrap row column",
        "children do not wrap to a next row: use display:grid with grid-template-columns",
    ),
    (
        "order",
        "0",
        "order is not read: write the children in the order they show in",
    ),
    (
        "min-width min-height max-width max-height",
        "0 0px none auto 100%",
        "a least or greatest size is not read: give width, height or flex",
    ),
    (
        "border-left border-right border-top border-bottom",
        "none 0",
        "a border on one side is not made: put a thin rect beside the content",
    ),
    (
        "box-shadow",
        "none",
        "box-shadow is not read: use filter:drop-shadow(0 2px 4px #888)",
    ),
    (
        "grid-row grid-area grid-template-areas grid-auto-flow grid-column-start",
        "auto row",
        "a cell's own place in a grid is not read: they fill it row by row",
    ),
    (
        "top right bottom left inset",
        "auto 0 0px",
        "an offset is not read: give x and y",
    ),
    (
        "align-content justify-self",
        "normal stretch start auto",
        "it is not read: use align-items, justify-items or justify-content",
    ),
];

/// What is said of `name`, `value` on an element that places its children (`placing`), is placed by
/// a group (`placed`), or both: `None` where that changes nothing of what is said of it elsewhere.
pub(in super::super) fn said_of(
    (placing, placed): (bool, bool),
    name: &str,
    value: &str,
) -> Option<Option<(Said, bool)>> {
    let among = |names: &str, name: &str| names.split(' ').any(|n| n == name);
    let said = |words: String| Some(Some((words.into(), false)));
    if !placing && !placed {
        return None;
    }
    if let Some((_, plain, instead)) = INSTEAD.iter().find(|(names, ..)| among(names, name)) {
        return Some((!among(plain, value)).then(|| ((*instead).into(), false)));
    }
    if name == "flex-direction" && value.ends_with("-reverse") {
        return said("a reversed direction is made in order: write the children in the order they show in".to_owned());
    }
    if !(placing && among(PLACING, name) || placed && among(PLACED, name)) {
        return None;
    }
    let plain = [
        "auto",
        "max-content",
        "min-content",
        "fit-content",
        "inherit",
        "content",
    ];
    let unlike = |v: &&str| !plain.contains(v) && Length::from_str(v).is_err();
    if among(LENGTHS, name) && words(value).iter().any(unlike) {
        return said(format!(
            "{name} cannot be read: write numbers, in no unit or px, em, pt or %"
        ));
    }
    Some(None)
}
