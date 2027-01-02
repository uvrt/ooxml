//! Owns: `look="card"` on an element: a look the deck has by that name ([`Dress`]; its caller knows
//! them, [`Looks`]), under what the element says itself and over what it has from those around it
//! ([`Dressings`], [`Around::wears`]). A shape, and the box of a `g` that places its children, has all of it; a
//! text its text; a `g` its text in every text inside that says nothing nearer, and where it
//! places nothing itself the rest on its rearmost filled shape, as its shadow falls from that; an SVG
//! `image` in it is an icon, and has the look's colour and size for one where it says none; one that
//! has a look itself, or is alone in a `g` with a look for icons, stands on its tile ([`super::tile`]). What
//! is made says which look it has and what of that is its own ([`Worn`], [`RunLook`], [`IconLook`]).
//!
//! Must not: know how a look is said or kept, or draw more of one than where texts go and what is
//! behind them needs: its caller writes the rest (a gradient, a corner, a shadow).

use super::picture::{address, is_image, Images};
use super::style::{Document, Node};
use super::tile::{Of, Tile};
use super::{flow, Around, Colour, Reader, SvgError, UNDRAWN};
use std::collections::HashMap;
use std::sync::Arc;

/// What begins a paint that is a look's colour, as a colour argument says it.
pub(super) const OF_LOOK: &str = "look:";
/// The elements a shape is made of.
const SHAPES: &str = "rect circle ellipse line polyline polygon path";
/// Those of them that are an area.
const AREAS: &str = "rect circle ellipse polygon path";
/// How wide a look's line is taken to be where it does not say.
const LINE: f64 = 0.75;

/// A look, as far as a drawing needs it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dress {
    /// Its name.
    pub name: String,
    /// Its fill, as a colour argument says it, a gradient's first colour, or `none`.
    pub fill: Option<String>,
    /// Its line's colour the same way.
    pub line: Option<String>,
    /// Its line's width, points.
    pub width: Option<f64>,
    /// Its line's dash, a preset's name.
    pub dash: Option<&'static str>,
    /// A rectangle's corner, points.
    pub corner: Option<f64>,
    /// What it says of text.
    pub text: Option<DressText>,
    /// What it says of an icon.
    pub icon: Option<DressIcon>,
}

/// What a look says of an icon.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DressIcon {
    /// Its colour, as a colour argument says it.
    pub colour: Option<String>,
    /// Its longer side, points.
    pub size: Option<f64>,
    /// The side of the tile behind it, points.
    pub tile: Option<f64>,
}

/// The look an icon has its colour and size from, and which of them it does not say itself.
#[derive(Debug, Clone, PartialEq)]
pub struct IconLook {
    /// It.
    pub dress: Arc<Dress>,
    /// Whether its colour is the look's.
    pub colour: bool,
    /// Whether its size is the look's.
    pub size: bool,
    /// Whether it says a colour itself.
    pub filled: bool,
}

/// What a look says of text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DressText {
    /// Its colour, as a colour argument says it.
    pub colour: Option<String>,
    /// Points.
    pub size: Option<f64>,
    /// Whether it is bold.
    pub bold: Option<bool>,
    /// Whether it is italic.
    pub italic: Option<bool>,
}

/// The look of a name an element (the second, as a person finds it) asks for; `None` for none.
///
/// # Errors
/// There is none of that name: the SVG is refused.
pub type Looks<'l> = &'l dyn Fn(&str, &str) -> Result<Option<Arc<Dress>>, SvgError>;

/// The pieces of a look that an element says itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(
    missing_docs,
    clippy::struct_excessive_bools,
    reason = "the pieces, each there or not"
)]
pub struct Own {
    pub fill: bool,
    pub line: bool,
    pub corner: bool,
    pub shadow: bool,
}

/// The look a shape has.
#[derive(Debug, Clone, PartialEq)]
pub struct Worn {
    /// It.
    pub dress: Arc<Dress>,
    /// What is the shape's own.
    pub own: Own,
    /// What the tile behind an icon is, where it is one.
    pub tile: Option<Backing>,
}

/// The tile behind an icon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Backing {
    /// The icon's longer side and the tile's, points, where both are as the look has them.
    pub sides: Option<(f64, f64)>,
}

/// The look a run has its format from, and what of that it does not say itself.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the parts of a format, each the look's or not"
)]
pub struct RunLook {
    /// It.
    pub dress: Arc<Dress>,
    /// Whether its size is the look's.
    pub size: bool,
    /// Whether bold, or not, is the look's.
    pub bold: bool,
    /// Whether italic, or not, is the look's.
    pub italic: bool,
    /// Whether its colour is the look's.
    pub colour: bool,
    /// Whether what gives it the look has a fill of its own.
    pub filled: bool,
}

/// The look of a shape or a box, and which of its paint is said nearer.
#[derive(Clone)]
pub(super) struct Boxed {
    pub worn: Worn,
    fill: bool,
    line: bool,
    width: bool,
    dash: bool,
}

/// The looks a drawing's elements have, by element; what is said of them.
#[derive(Default)]
pub(super) struct Dressings {
    boxes: HashMap<usize, Boxed>,
    texts: HashMap<usize, RunLook>,
    icons: HashMap<usize, Arc<Dress>>,
    /// The icons on a tile.
    tiles: HashMap<usize, Tile>,
    /// The bitmaps with a look of their own.
    photos: HashMap<usize, Worn>,
    notes: HashMap<usize, String>,
}

fn among(names: &str, name: &str) -> bool {
    names.split(' ').any(|n| n == name)
}

/// Whether an element `tag` may have a look.
pub(super) fn takes(tag: &str) -> bool {
    among(SHAPES, tag) || matches!(tag, "text" | "g" | "svg" | "a") || is_image(tag)
}

/// What `node` says of `name` itself.
fn says<'n>(node: &'n Node<'_>, name: &str) -> Option<&'n str> {
    node.get(name).filter(|v| *v != "inherit")
}

impl Dressings {
    /// Those `document` asks `looks` for.
    ///
    /// # Errors
    /// As [`Looks`].
    pub(super) fn of(document: &Document<'_>, looks: Looks<'_>, images: Images<'_>) -> Result<Dressings, SvgError> {
        let mut all = Dressings::default();
        for at in 0..document.len() {
            let Some(node) = document.node(at).filter(|n| takes(n.tag())) else {
                continue;
            };
            let Some(name) = node.get("look") else { continue };
            if let Some(dress) = looks(name, &label(document, at))? {
                all.give(document, at, &dress, images);
            }
        }
        Ok(all)
    }

    fn give(&mut self, document: &Document<'_>, at: usize, dress: &Arc<Dress>, images: Images<'_>) {
        let Some(node) = document.node(at) else { return };
        let tag = node.tag();
        let mut filled = false;
        if among(SHAPES, tag) {
            self.boxes.insert(at, boxed(document, at, at, dress));
            return;
        }
        if is_image(tag) {
            self.give_image(document, at, dress, images);
            return;
        }
        let icon = lone_icon(document, at, images).filter(|_| dress.icon.is_some() && dress.has_tile());
        if tag == "text" {
            if dress.text.is_none() {
                self.notes
                    .insert(at, "a text takes a look's text, and its look says none".to_owned());
            }
        } else if flow::holds(document, at) {
            let given = papered(document, at, dress);
            filled = given.worn.own.fill;
            self.boxes.insert(at, given);
            // (room it says around the image is its own: a card like another)
            let padded = node.names().any(|name| name.starts_with("padding"));
            if let Some(icon) = icon.filter(|_| !padded) {
                self.tiles.insert(icon, Tile::new(dress, Of::Group(at)));
            }
        } else if let Some(icon) = icon {
            self.boxes.insert(icon, papered(document, icon, dress));
            self.tiles.insert(icon, Tile::new(dress, Of::Plain));
        } else {
            let mut shapes = Vec::new();
            areas(document, at, &mut shapes);
            match shapes.as_slice() {
                [] if dress.fill.is_some() || dress.line.is_some() => {
                    let what = "its look has no filled shape to be on: display:flex gives a g a box of its own";
                    self.notes.insert(at, what.to_owned());
                }
                [] => {}
                [first, rest @ ..] => {
                    let given = boxed(document, *first, at, dress);
                    filled = given.worn.own.fill;
                    self.boxes.insert(*first, given);
                    if !rest.is_empty() {
                        let what = format!(
                            "its look is on its rearmost filled shape alone, {}, and on its texts",
                            label(document, *first)
                        );
                        self.notes.insert(at, what);
                    }
                }
            }
        }
        if dress.icon.is_some() && tag != "text" {
            self.icons.insert(at, Arc::clone(dress));
        }
        if let Some(text) = &dress.text {
            let look = RunLook {
                dress: Arc::clone(dress),
                size: text.size.is_some(),
                bold: text.bold.is_some(),
                italic: text.italic.is_some(),
                colour: text.colour.is_some(),
                filled,
            };
            self.texts.insert(at, look);
        }
    }

    /// Gives the `image` `at` the look it asks for: an SVG is an icon, on a tile where the look has one.
    fn give_image(&mut self, document: &Document<'_>, at: usize, dress: &Arc<Dress>, images: Images<'_>) {
        let Some(known) = document.node(at).and_then(|node| images(address(node.element)).ok()) else {
            return;
        };
        let given = papered(document, at, dress);
        if !known.vector {
            self.photos.insert(at, given.worn);
            return;
        }
        self.icons.insert(at, Arc::clone(dress));
        if dress.has_tile() {
            self.boxes.insert(at, given);
            self.tiles.insert(at, Tile::new(dress, Of::Image));
        }
    }

    /// The tile the `image` `at` stands on.
    pub(super) fn tile(&self, at: usize) -> Option<&Tile> {
        self.tiles.get(&at)
    }

    /// The image on the tile that the `g` `at`, which places it, is, and that tile.
    pub(super) fn tile_of(&self, at: usize) -> Option<(usize, &Tile)> {
        let mut tiles = self.tiles.iter();
        tiles
            .find(|(_, tile)| tile.of == Of::Group(at))
            .map(|(image, tile)| (*image, tile))
    }

    /// The look of its own that the `image` `at`, a bitmap, has.
    pub(super) fn photo(&self, at: usize) -> Option<&Worn> {
        self.photos.get(&at)
    }

    /// The look whose icon the `image` `at` is: its own, or of the nearest around it that says one.
    pub(super) fn icon(&self, document: &Document<'_>, at: usize) -> Option<&Arc<Dress>> {
        if self.icons.is_empty() {
            return None;
        }
        let mut at = at;
        loop {
            if let Some(dress) = self.icons.get(&at) {
                return Some(dress);
            }
            at = document.node(at)?.parent?;
        }
    }

    /// What is said of the look of the element `at`.
    pub(super) fn note(&self, at: usize) -> Option<String> {
        self.notes.get(&at).cloned()
    }
}

/// How a person finds the element `at`: its id, or which of its tag it is.
fn label(document: &Document<'_>, at: usize) -> String {
    let Some(node) = document.node(at) else {
        return String::new();
    };
    if let Some(id) = node.get("id") {
        return id.chars().take(60).collect();
    }
    let same = (0..=at).filter(|n| document.node(*n).is_some_and(|n| n.tag() == node.tag()));
    format!("{} {}", node.tag(), same.count())
}

/// The nearest of `at` and those around it, up to `top`, that says `name`, and what.
fn nearest<'d>(document: &'d Document<'_>, mut at: usize, top: Option<usize>, name: &str) -> Option<&'d str> {
    loop {
        let node = document.node(at)?;
        if let Some(value) = says(node, name) {
            return Some(value);
        }
        if Some(at) == top {
            return None;
        }
        at = node.parent?;
    }
}

/// Whether `at` or what it is in is seen through by `name`.
fn fades(document: &Document<'_>, mut at: usize, name: &str) -> bool {
    loop {
        let Some(node) = document.node(at) else { return false };
        if node
            .get(name)
            .and_then(super::paint::share)
            .is_some_and(|share| share < 1.0)
        {
            return true;
        }
        let Some(parent) = node.parent else { return false };
        at = parent;
    }
}

/// The shape `at` in the look `dress`, which it or the `g` `from` around it asks for: what is said
/// from there inwards is its own.
fn boxed(document: &Document<'_>, at: usize, from: usize, dress: &Arc<Dress>) -> Boxed {
    let said = |name: &str| nearest(document, at, Some(from), name).is_some();
    // (what the look does not say may be said further out)
    let about = |name: &str, looks: bool| said(name) || !looks && nearest(document, at, None, name).is_some();
    let faded = |name: &str| fades(document, at, "opacity") || fades(document, at, name);
    let (fill, line, width, dash) = (
        about("fill", dress.fill.is_some()),
        about("stroke", dress.line.is_some()),
        about("stroke-width", dress.width.is_some()),
        about("stroke-dasharray", dress.dash.is_some()),
    );
    let tag = document.node(at).map_or("", |n| n.tag());
    let own = Own {
        fill: fill || faded("fill-opacity"),
        line: line || said("stroke-width") || said("stroke-dasharray") || faded("stroke-opacity"),
        corner: tag == "rect" && (said("rx") || said("ry")),
        shadow: said("filter"),
    };
    Boxed {
        worn: Worn {
            dress: Arc::clone(dress),
            own,
            tile: None,
        },
        fill,
        line,
        width,
        dash,
    }
}

/// The box behind what is in the element `at`, a `g` that places it or an icon on its tile, in the look
/// `dress`: what CSS says of a box there is its own.
fn papered(document: &Document<'_>, at: usize, dress: &Arc<Dress>) -> Boxed {
    let node = document.node(at);
    let says = |names: &[&str]| {
        names
            .iter()
            .any(|name| node.and_then(|node| says(node, name)).is_some())
    };
    let faded = fades(document, at, "opacity");
    let own = Own {
        fill: says(&["background", "background-color"]) || faded,
        line: says(&["border", "border-width", "border-style", "border-color"]) || faded,
        corner: says(&["border-radius"]),
        shadow: says(&["filter"]),
    };
    let (fill, line) = (own.fill && !faded, own.line && !faded);
    Boxed {
        worn: Worn {
            dress: Arc::clone(dress),
            own,
            tile: None,
        },
        fill,
        line,
        width: line,
        dash: line,
    }
}

/// The one thing drawn in the `g` `at`, where that is an SVG image without a look of its own.
fn lone_icon(document: &Document<'_>, at: usize, images: Images<'_>) -> Option<usize> {
    let drawn = |child: &usize| {
        let node = document.node(*child);
        node.is_some_and(|n| !n.tag().is_empty() && !among(UNDRAWN, n.tag()) && n.get("display") != Some("none"))
    };
    let mut inside = document.node(at)?.children.iter().copied().filter(drawn);
    let (one, None) = (inside.next()?, inside.next()) else {
        return None;
    };
    let node = document.node(one)?;
    let icon = is_image(node.tag()) && node.get("look").is_none() && images(address(node.element)).ok()?.vector;
    icon.then_some(one)
}

/// The filled shapes in the `g` `at` that have no look of their own, back to front.
fn areas(document: &Document<'_>, at: usize, out: &mut Vec<usize>) {
    for child in document.node(at).into_iter().flat_map(|n| n.children.iter().copied()) {
        let Some(node) = document.node(child) else { continue };
        let tag = node.tag();
        if node.get("look").is_some() || node.get("display") == Some("none") || among(UNDRAWN, tag) {
            continue;
        }
        if among(AREAS, tag) {
            if !matches!(nearest(document, child, None, "fill"), Some("none" | "transparent")) {
                out.push(child);
            }
        } else if matches!(tag, "g" | "a" | "svg") {
            areas(document, child, out);
        }
    }
}

impl Boxed {
    /// What the look fills with, where nothing nearer says it.
    pub(super) fn filling(&self) -> Option<String> {
        self.worn.dress.fill.as_deref().filter(|_| !self.fill).map(paint)
    }

    /// The look's line behind a box, its colour and its width in points, where nothing nearer says it.
    pub(super) fn edge(&self) -> Option<(String, f64)> {
        let line = self
            .worn
            .dress
            .line
            .as_deref()
            .filter(|line| !self.line && *line != "none")?;
        Some((paint(line), self.worn.dress.width.unwrap_or(LINE)))
    }

    /// Whether nothing says how it is filled: an open path is not, then.
    pub(super) fn unfilled(&self) -> bool {
        !self.fill
    }
}

/// `colour` of a look as a property says it.
pub(super) fn paint(colour: &str) -> String {
    match colour {
        "none" => colour.to_owned(),
        _ => format!("{OF_LOOK}{colour}"),
    }
}

/// The lengths `dash` is drawn with, times the line's width.
fn lengths(dash: &str) -> &'static [f64] {
    match dash {
        "dash" => &[4.0, 3.0],
        "dot" => &[1.0, 3.0],
        "dashDot" => &[4.0, 3.0, 1.0, 3.0],
        "lgDash" => &[8.0, 3.0],
        "sysDash" => &[3.0, 1.0],
        "sysDot" => &[1.0, 1.0],
        "lgDashDot" => &[8.0, 3.0, 1.0, 3.0],
        "lgDashDotDot" => &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
        "sysDashDot" => &[3.0, 1.0, 1.0, 1.0],
        "sysDashDotDot" => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        _ => &[],
    }
}

impl Around {
    /// It with the look the element `at` has among `all`, and less of one from further out where
    /// `node`, that element, says something itself.
    pub(super) fn wears(&mut self, at: usize, node: &Node<'_>, all: &Dressings) {
        self.boxed = all.boxes.get(&at).cloned();
        let own = |name: &str| says(node, name).is_some();
        let keeps = |look: &mut RunLook| {
            look.size &= !own("font-size");
            look.bold &= !own("font-weight");
            look.italic &= !own("font-style");
            look.colour &= !own("fill");
        };
        if let Some(look) = &mut self.words {
            keeps(look);
        }
        let scale = self.matrix.scale().max(1e-9);
        if let Some(mut look) = all.texts.get(&at).cloned() {
            keeps(&mut look);
            let text = look.dress.text.clone().unwrap_or_default();
            let on = |on: bool, is: &str| if on { is } else { "normal" }.to_owned();
            if let Some(size) = text.size.filter(|_| look.size) {
                self.said.insert("font-size", (size / scale).to_string());
            }
            if let Some(bold) = text.bold.filter(|_| look.bold) {
                self.said.insert("font-weight", on(bold, "bold"));
            }
            if let Some(italic) = text.italic.filter(|_| look.italic) {
                self.said.insert("font-style", on(italic, "italic"));
            }
            self.words = Some(look);
        }
        let Some(boxed) = self.boxed.clone().filter(|_| among(SHAPES, node.tag())) else {
            return;
        };
        let dress = &boxed.worn.dress;
        if let Some(fill) = boxed.filling() {
            self.said.insert("fill", fill);
        }
        if let Some(line) = dress.line.as_deref().filter(|_| !boxed.line) {
            self.said.insert("stroke", paint(line));
        }
        if let Some(width) = dress.width.filter(|_| !boxed.width) {
            self.said.insert("stroke-width", (width / scale).to_string());
        }
        if let Some(dash) = dress.dash.filter(|_| !boxed.dash) {
            let width = self.get("stroke-width").and_then(|w| self.along(w)).unwrap_or(1.0);
            let all: Vec<String> = lengths(dash).iter().map(|n| (n * width).to_string()).collect();
            let all = if all.is_empty() {
                "none".to_owned()
            } else {
                all.join(" ")
            };
            self.said.insert("stroke-dasharray", all);
        }
    }

    /// The colour a text has from a look, as a property says it.
    pub(super) fn word_colour(&self) -> Option<String> {
        let look = self.words.as_ref().filter(|look| look.colour)?;
        look.dress.text.as_ref()?.colour.as_deref().map(paint)
    }
}

impl Reader<'_, '_> {
    /// The colour a look says as `words`: its name as it is, but for its opacity.
    pub(super) fn look_colour(&self, words: &str) -> Option<Colour> {
        let (alpha, rest): (Vec<&str>, Vec<&str>) = words.split_whitespace().partition(|w| w.starts_with("alpha="));
        let share = alpha
            .first()
            .and_then(|word| super::paint::share(word.strip_prefix("alpha=")?));
        let words = rest.join(" ");
        Some(Colour {
            rgb: (self.theme)(&words)?,
            theme: Some(words),
            alpha: share.unwrap_or(1.0),
            stated: true,
        })
    }
}

#[cfg(test)]
pub(super) mod tests;
