//! Owns: an `image` read as a picture ([`Picture`]): which image it names ([`addresses`]), whose size and
//! kind its caller says ([`Images`]); its frame, turned and mirrored as its transforms say, the image
//! fitted in it or cut to it as `preserveAspectRatio` says; its corners and its colour, which
//! `border-radius` and `fill` give it though SVG has neither on an `image`; and its words.
//!
//! In a group that places it, it is as large as it says, a side it does not say by its proportions. No
//! row or column stretches it. With a share of the room (`flex`, `%`) it may get narrower than its own
//! size, where CSS lets no image: a picture in a card is as wide as the card.
//!
//! Must not: know what an address may be, or open one: an image its caller has not is told, in the
//! caller's words.

use super::affine::{fitted, Affine};
use super::geometry::{turned_box, FAR, FLAT};
use super::looks::{paint, IconLook, Worn};
use super::paint::share;
use super::style::Node;
use super::tile::Of;
use super::unread::Said;
use super::{Alt, Around, Colour, Item, Made, Place, Reader, SvgError, MAX_SHAPES};
use crate::freeform::MAX_COORDINATE;
use crate::svg_picture::SVG_NS;
use ooxml_xml::Element;
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;
use svgtypes::ViewBox;

/// Why an image without a size is not made.
pub(super) const SIZELESS: &str = "it states no size of its own: give it a width and a height";

/// What is known of an image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Known {
    /// Its own size in pixels at 96 to the inch, which are an SVG's own units; `None`: it states none.
    pub size: Option<(f64, f64)>,
    /// Whether it is an SVG, whose shapes can be given a colour.
    pub vector: bool,
}

/// What the caller knows of the image at an address, `""` for an element without one; or why it is not
/// made, in words that hold for every element with the same.
pub type Images<'i> = &'i dyn Fn(&str) -> Result<Known, Cow<'static, str>>;

/// A picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The address the SVG names its image by.
    pub image: String,
    /// Whether that is an SVG.
    pub vector: bool,
    /// Its frame before it is turned: left, top, width, height.
    pub frame: [f64; 4],
    /// Its turn, degrees clockwise.
    pub degrees: f64,
    /// Whether it is mirrored, before it is turned: left to right, top to bottom.
    pub flips: [bool; 2],
    /// The shares of the image outside its frame: at its left, top, right and bottom.
    pub cut: [f64; 4],
    /// The preset it is cut out by (`rect`, `roundRect`, `ellipse`).
    pub outline: &'static str,
    /// A rounded rectangle's corner, 100,000ths of its shorter side.
    pub corner: Option<i64>,
    /// The colour of all that an SVG draws, where the element states one.
    pub fill: Option<Colour>,
    /// How much of it covers, 0 to 1.
    pub alpha: f64,
    /// The look it has as an icon.
    pub look: Option<IconLook>,
    /// The look of its own a bitmap has.
    pub worn: Option<Worn>,
}

impl Picture {
    /// The box it takes on the slide: left, top, right, bottom.
    #[must_use]
    pub fn extent(&self) -> [f64; 4] {
        turned_box(self.frame, self.degrees)
    }
}

/// Whether `tag` is a picture's: SVG's, or HTML's, which says the same.
pub(super) fn is_image(tag: &str) -> bool {
    matches!(tag, "image" | "img")
}

/// The address the `image` `element` names: its `href`, else the `xlink:href` or the `src` that says it.
pub(super) fn address(element: &Element) -> &str {
    let linked = || element.attributes().iter().find(|a| a.name.local() == "href");
    let href = element.attribute(None, "href").or_else(|| linked().map(|a| &*a.value));
    href.or_else(|| element.attribute(None, "src"))
        .unwrap_or_default()
        .trim()
}

/// The addresses the images of the SVG `root` name, each once, as they are written: what the caller
/// finds before it has the SVG [`read`](super::read).
///
/// # Errors
/// More of them than a drawing may have shapes.
pub fn addresses(root: &Element) -> Result<Vec<&str>, SvgError> {
    fn all<'e>(element: &'e Element, seen: &mut HashSet<&'e str>, out: &mut Vec<&'e str>) {
        let name = element.name();
        let own = name.namespace() == Some(SVG_NS) && is_image(name.local());
        if own && seen.insert(address(element)) {
            out.push(address(element));
        }
        element.child_elements().for_each(|child| all(child, seen, out));
    }
    let mut out = Vec::new();
    all(root, &mut HashSet::new(), &mut out);
    if out.len() > MAX_SHAPES {
        return Err(SvgError(format!("the SVG names more than {MAX_SHAPES} images")));
    }
    Ok(out)
}

/// What an `image` says it shows where it has no `title`: its `aria-label`, or HTML's `alt`.
pub(super) fn words(node: &Node<'_>) -> Option<String> {
    let said = node
        .get("aria-label")
        .or(node.get("alt"))
        .filter(|_| is_image(node.tag()))?;
    Some(said.split_whitespace().collect::<Vec<_>>().join(" "))
}

impl Reader<'_, '_> {
    /// The address the `image` `at` names, and what is known of what is there, which is as large as its look
    /// says an icon is where it says no size, drawn `scale` times as large; or why it is not made.
    fn known(&self, at: usize, scale: f64) -> Result<(String, Known), Said> {
        let (address, mut known) = self.found(at)?;
        let says = |side: &str| self.says_side(at, side);
        if let Some(longer) = self.icon_size(at, known.vector) {
            let (w, h) = known.size.filter(|(w, h)| *w > 0.0 && *h > 0.0).unwrap_or((1.0, 1.0));
            let times = longer / scale.max(1e-9) / w.max(h);
            known.size = Some((w * times, h * times));
        }
        if known.size.is_none() && !(says("width") && says("height")) {
            return Err(SIZELESS.into());
        }
        Ok((address, known))
    }

    /// The address the `image` `at` names, and what is known of what is there.
    pub(super) fn found(&self, at: usize) -> Result<(String, Known), Said> {
        let address = self.document.node(at).map_or("", |n| address(n.element));
        Ok((address.to_owned(), (self.images)(address)?))
    }

    pub(super) fn says_side(&self, at: usize, side: &str) -> bool {
        self.said(at, side).is_some_and(|v| v != "auto")
    }

    /// The longer side, points, that the look around the `image` `at`, an SVG where `vector`, gives an icon,
    /// where it says neither side.
    fn icon_size(&self, at: usize, vector: bool) -> Option<f64> {
        if !vector || self.says_side(at, "width") || self.says_side(at, "height") {
            return None;
        }
        let icon = self.dressings.icon(&self.document, at)?.icon.as_ref()?;
        let on_tile = self.dressings.tile(at);
        icon.size.or_else(|| on_tile.and_then(|tile| tile.icon()))
    }

    /// How large the image of the `image` `at` is by itself, in the element's units, drawn with `own`
    /// (nothing where it does not say, but the element does); `None` where it is not made.
    pub(super) fn own_size(&self, at: usize, own: &Around) -> Option<(f64, f64)> {
        if let Some(tile) = self.dressings.tile(at).filter(|tile| tile.of == Of::Image) {
            return self.tile_size(at, tile, own);
        }
        Some(self.known(at, own.matrix.scale()).ok()?.1.size.unwrap_or_default())
    }

    /// What the `image` `at` makes: a picture, or nothing where there is no such image, which is told.
    pub(super) fn picture(&mut self, at: usize, own: &Around, label: &str) -> Vec<Item> {
        let plain = self.dressings.tile(at).filter(|tile| !matches!(tile.of, Of::Group(_)));
        if let Some(tile) = plain.cloned() {
            return self.on_tile(at, own, label, &tile);
        }
        let known = self.known(at, own.matrix.scale());
        match known.and_then(|known| self.pictured(at, own, label, (known, None))) {
            Ok(picture) => vec![Item {
                ids: Vec::new(),
                label: label.to_owned(),
                alt: Alt::default(),
                made: Made::Picture(Box::new(picture)),
                place: Place::default(),
            }],
            Err(why) => {
                self.note(label, why, true);
                Vec::new()
            }
        }
    }

    /// The picture of the `image` `at`, which is `known`: where it says, or in the frame `inside`, in its units.
    pub(super) fn pictured(
        &mut self,
        at: usize,
        own: &Around,
        label: &str,
        ((image, Known { size, vector }), inside): ((String, Known), Option<[f64; 4]>),
    ) -> Result<Picture, Said> {
        let ([x, y, w, h], cut) = match inside {
            Some(frame) => (frame, [0.0; 4]),
            None => self.framed(at, own, size),
        };
        let Affine([a, b, c, d, ..]) = own.matrix;
        let (wide, tall) = (w * a.hypot(b), h * c.hypot(d));
        if ![w, wide, h, tall].iter().all(|side| *side > 0.0) {
            return Err(FLAT.into());
        }
        let middle = own.matrix.at((x + w / 2.0, y + h / 2.0));
        let near = |v: &f64| v.abs() <= MAX_COORDINATE;
        if ![wide, tall, middle.0, middle.1].iter().all(near) {
            return Err(FAR.into());
        }
        if own.matrix.turned().is_none() {
            self.note(label, "a slanted picture is made upright", false);
        }
        // (mirrored top to bottom and turned is mirrored left to right and turned by a half more: the
        // lesser turn is what a person sees)
        let turn = b.atan2(a).to_degrees();
        let (degrees, flips) = match own.matrix.mirrors() {
            false => (turn, [false, false]),
            true if turn.abs() > 90.0 => (turn - 180.0_f64.copysign(turn), [true, false]),
            true => (turn, [false, true]),
        };
        if self.shadow(at, own, label).is_some() {
            self.note(label, "a picture is made without a shadow", true);
        }
        // (on a tile the corner is the tile's)
        let (outline, corner) = match inside {
            Some(_) => ("rect", None),
            None => self.cut_out(at, own, (w, h)),
        };
        let (fill, look) = (self.coloured(at, own, vector, label), self.icon_look(at, vector));
        Ok(Picture {
            image,
            vector,
            frame: [middle.0 - wide / 2.0, middle.1 - tall / 2.0, wide, tall],
            degrees: if degrees.abs() < 0.005 { 0.0 } else { degrees },
            flips,
            cut,
            outline,
            corner,
            fill,
            alpha: own.opacity,
            look,
            worn: self.dressings.photo(at).cloned(),
        })
    }

    /// Where an image `size` large by itself lies in the `image` `at` (left, top, width, height), in the
    /// element's units, and which shares of it lie outside.
    pub(super) fn framed(&self, at: usize, own: &Around, size: Option<(f64, f64)>) -> ([f64; 4], [f64; 4]) {
        let number = |name: &str, whole: f64| self.said(at, name).and_then(|v| own.length(v, whole));
        let (across, down) = own.view;
        let stated = || {
            let (w, h) = match (number("width", across), number("height", down), size) {
                (Some(w), Some(h), _) => (w, h),
                (Some(w), None, Some((long, tall))) => (w, w * tall / long),
                (None, Some(h), Some((long, tall))) => (h * long / tall, h),
                (None, None, Some(own)) => own,
                _ => (0.0, 0.0),
            };
            let (x, y) = (number("x", across), number("y", down));
            [x.unwrap_or(0.0), y.unwrap_or(0.0), w, h]
        };
        let [x, y, w, h] = own.spot.map_or_else(stated, |spot| spot.frame(own));
        let Some((long, tall)) = size.filter(|_| w > 0.0 && h > 0.0) else {
            return ([x, y, w, h], [0.0; 4]);
        };
        // (or as CSS says it)
        let ratio = self
            .said(at, "preserveAspectRatio")
            .or(match self.said(at, "object-fit") {
                Some("cover") => Some("xMidYMid slice"),
                Some("fill") => Some("none"),
                _ => None,
            });
        let Affine([sx, _, _, sy, left, top]) = fitted(ViewBox::new(0.0, 0.0, long, tall), ratio, (w, h));
        // the image runs from `from`, `long`, over a side of the element that is `room`: what of it shows
        let side = |from: f64, long: f64, room: f64| {
            let (before, after) = ((-from).max(0.0), (from + long - room).max(0.0));
            let part = |v: f64| if v > 1e-6 * long { v / long } else { 0.0 };
            (from + before, long - before - after, [part(before), part(after)])
        };
        let (dx, w, [cut_left, cut_right]) = side(left, long * sx, w);
        let (dy, h, [cut_top, cut_bottom]) = side(top, tall * sy, h);
        ([x + dx, y + dy, w, h], [cut_left, cut_top, cut_right, cut_bottom])
    }

    /// The preset the picture `at`, `(w, h)` large in its own units, is cut out by, and its corner.
    fn cut_out(&self, at: usize, own: &Around, (w, h): (f64, f64)) -> (&'static str, Option<i64>) {
        let shorter = w.min(h);
        let said = self.said(at, "border-radius").and_then(|r| r.split([' ', '/']).next());
        let round = said.and_then(|r| own.length(r, shorter)).unwrap_or(0.0) / shorter;
        let half = said.is_some_and(|r| r.ends_with('%')) || (w - h).abs() < 0.01 * shorter;
        if round >= 0.5 && half {
            return ("ellipse", None);
        }
        #[allow(clippy::cast_possible_truncation, reason = "at most half of 100,000")]
        let corner = (round.clamp(0.0, 0.5) * 100_000.0).round() as i64;
        if corner > 0 {
            ("roundRect", Some(corner))
        } else {
            ("rect", None)
        }
    }

    /// What the `image` `at`, an SVG where `vector`, has of the look around it.
    fn icon_look(&self, at: usize, vector: bool) -> Option<IconLook> {
        let dress = self.dressings.icon(&self.document, at).filter(|_| vector)?;
        let filled = self.said(at, "fill").is_some_and(|fill| fill != "inherit");
        Some(IconLook {
            dress: Arc::clone(dress),
            colour: !filled && dress.icon.as_ref().is_some_and(|icon| icon.colour.is_some()),
            size: self.icon_size(at, vector).is_some(),
            filled,
        })
    }

    /// The colour the `image` `at` states for all it draws, else its look's for an icon. It counts only on the
    /// element itself: what a group says of its shapes would paint over a logo in it. `none` is its own.
    fn coloured(&mut self, at: usize, own: &Around, vector: bool, label: &str) -> Option<Colour> {
        let none = ["none", "transparent", "inherit"];
        let look = self.icon_look(at, vector).filter(|look| look.colour);
        let look = look.and_then(|look| Some(paint(look.dress.icon.as_ref()?.colour.as_ref()?)));
        let stated = self.said(at, "fill").filter(|f| !none.contains(f)).map(str::to_owned);
        let said = look.or(stated)?;
        if !vector {
            self.note(label, "fill colours an SVG alone: a bitmap keeps its colours", false);
            return None;
        }
        let shown = self.said(at, "fill-opacity").and_then(share).unwrap_or(1.0);
        match self.colour(&said, own) {
            Some(colour) => Some(Colour {
                alpha: colour.alpha * shown,
                ..colour
            }),
            None => {
                self.note(label, "its fill is not one colour: the picture keeps its own", false);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests;
