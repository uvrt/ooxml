//! Owns: what a `use` draws ([`Reader::copy`]): an element of the SVG again; or, where its `href` names a
//! shape the slide has already, that shape in a new place: a table, a chart, a picture
//! ([`Object`]; its caller knows which there are, [`Objects`]). It is moved and sized, not drawn: what is
//! read is its new frame ([`Moved`]), by the group that places it (`flow`) or by its own `x` and `y`. A table is
//! as tall as its text at the width it gets, or taller; a picture keeps its proportions.
//!
//! Must not: know what an address may be, or change the shape (its caller does).

use super::affine::Affine;
use super::{Alt, Around, Item, Reader, SvgError};
use crate::freeform::MAX_COORDINATE;
use crate::svg_picture::SVG_NS;
use ooxml_xml::Element;

/// What a shape of the slide has of its own when a drawing places it.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    /// Its address: one shape has one, however the SVG names it.
    pub id: String,
    /// How large it is now, points on the slide.
    pub size: (f64, f64),
    /// What its new size is by.
    pub sizing: Sizing,
}

/// How a shape of the slide takes a new size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sizing {
    /// As tall as its text at its width, or taller: a table.
    Rows,
    /// Any width and height.
    Free,
    /// In its proportions: a picture.
    Kept,
}

/// What the caller knows of the slide's shapes.
#[derive(Clone, Copy)]
pub struct Objects<'o> {
    /// The shape an `href` names; `None`: that is no shape's address.
    pub known: &'o dyn Fn(&str) -> Option<Object>,
    /// How tall the text of the table with this address makes it at a width, points; `None` where it cannot be
    /// laid out.
    pub tall: &'o dyn Fn(&str, f64) -> Option<f64>,
}

impl Objects<'_> {
    /// None: a drawing on nothing.
    pub const NONE: Objects<'static> = Objects {
        known: &|_| None,
        tall: &|_, _| None,
    };
}

/// A shape of the slide in its new place.
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    /// Its address ([`Object::id`]).
    pub id: String,
    /// Left, top, width, height, points.
    pub frame: [f64; 4],
    /// The group too small that places it: which of [`Design::overflow`](super::Design::overflow).
    pub short: Option<usize>,
}

/// What the `use` elements of the SVG `root` name outside it, each once, as it is written.
#[must_use]
pub fn outside(root: &Element) -> Vec<&str> {
    fn all<'e>(element: &'e Element, out: &mut std::collections::BTreeSet<&'e str>) {
        let name = element.name();
        if name.namespace() == Some(SVG_NS) && name.local() == "use" {
            let hrefs = element.attributes().iter().filter(|a| a.name.local() == "href");
            out.extend(hrefs.map(|a| a.value.trim()).filter(|v| !v.starts_with('#')));
        }
        element.child_elements().for_each(|child| all(child, out));
    }
    let mut out = std::collections::BTreeSet::new();
    all(root, &mut out);
    out.into_iter().collect()
}

impl Object {
    /// Its frame in the room `[x, y, w, h]`: all of it, or as much as its proportions fill, in the middle.
    fn within(&self, [x, y, w, h]: [f64; 4]) -> [f64; 4] {
        let (long, tall) = self.size;
        if self.sizing != Sizing::Kept || long <= 0.0 || tall <= 0.0 {
            return [x, y, w, h];
        }
        let scale = (w / long).min(h / tall);
        let (wide, high) = (long * scale, tall * scale);
        [x + (w - wide) / 2.0, y + (h - high) / 2.0, wide, high]
    }
}

impl Reader<'_, '_> {
    /// What the `use` at `at` draws.
    pub(super) fn copy(&mut self, at: usize, own: &Around, label: &str) -> Result<Vec<Item>, SvgError> {
        let target = self.document.node(at).and_then(|n| n.href());
        let Some(target) = target.and_then(|id| self.document.named(id)) else {
            if let Some(object) = self.object(at) {
                self.moves(at, own, label, &object)?;
                return Ok(Vec::new());
            }
            self.note(label, "a use names an id that is not in this SVG", true);
            return Ok(Vec::new());
        };
        let length = |name: &str, whole: f64| self.said(at, name).and_then(|v| own.length(v, whole));
        let (x, y) = (length("x", own.view.0), length("y", own.view.1));
        let mut inner = own.clone();
        inner.copied = true;
        inner.spot = None;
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

    /// The shape of the slide the `use` `at` names.
    pub(super) fn object(&self, at: usize) -> Option<Object> {
        let node = self.document.node(at).filter(|n| n.tag() == "use")?;
        let href = node.get("href").filter(|h| !h.starts_with('#'))?;
        (self.objects.known)(href)
    }

    /// `object`, which the `use` `at` names, given its place: its group's, or the one it states.
    ///
    /// # Errors
    /// One placed already, turned, without a place or with none a slide has.
    pub(super) fn moves(&mut self, at: usize, own: &Around, label: &str, object: &Object) -> Result<(), SvgError> {
        let id = &object.id;
        let refused = |what: &str| Err(SvgError(format!("{label}: {id} {what}")));
        if self.moved.iter().any(|m| m.id == *id) {
            return refused(
                "is placed twice: a use moves a shape of the slide, it makes no copy (ppt_arrange duplicate)",
            );
        }
        let Affine([a, b, c, d, ..]) = own.matrix;
        if b != 0.0 || c != 0.0 || a <= 0.0 || d <= 0.0 {
            return refused("cannot be turned or mirrored here: take it out of the g with that transform");
        }
        let room = match own.spot {
            Some(spot) => spot.on_slide(own),
            None => match self.stated(at, own, object) {
                Some(room) => room,
                None => {
                    return refused(
                        "has no place: put the use in a g with display:flex, or give it x, y and width (points of \
                         the viewBox)",
                    )
                }
            },
        };
        let frame = object.within(room);
        if !frame.iter().all(|v| v.abs() <= MAX_COORDINATE) || frame[2] <= 0.0 || frame[3] <= 0.0 {
            return refused(
                "gets no room, or lies more than 10,000 points out: give the g around it a width and a height",
            );
        }
        let look = ["fill", "stroke", "opacity", "filter"];
        if self.alt(at) != Alt::default() || look.iter().any(|name| self.said(at, name).is_some()) {
            self.note(
                label,
                "a shape of the slide keeps its look and its alt text: ppt_set_shape changes them",
                false,
            );
        }
        self.moved.push(Moved {
            id: id.clone(),
            frame,
            short: None,
        });
        Ok(())
    }

    /// The room the `use` `at` states for `object`, a side it leaves out the shape's own; `None` where it
    /// states no `x` and `y`.
    fn stated(&self, at: usize, own: &Around, object: &Object) -> Option<[f64; 4]> {
        let number = |name: &str, whole: f64| self.said(at, name).and_then(|v| own.length(v, whole));
        let Affine([across, _, _, down, ..]) = own.matrix;
        let (x, y) = own.matrix.at((number("x", own.view.0)?, number("y", own.view.1)?));
        let side = |v: Option<f64>, scale: f64| v.map(|v| v * scale);
        let (w, h) = (
            side(number("width", own.view.0), across),
            side(number("height", own.view.1), down),
        );
        let (long, tall) = object.size;
        let (w, h) = match object.sizing {
            Sizing::Rows => {
                let w = w.unwrap_or(long);
                (w, (self.objects.tall)(&object.id, w)?.max(h.unwrap_or(0.0)))
            }
            Sizing::Kept if long > 0.0 && tall > 0.0 => match (w, h) {
                (Some(w), None) => (w, w * tall / long),
                (None, Some(h)) => (h * long / tall, h),
                (w, h) => (w.unwrap_or(long), h.unwrap_or(tall)),
            },
            _ => (w.unwrap_or(long), h.unwrap_or(tall)),
        };
        Some([x, y, w, h])
    }
}

#[cfg(test)]
pub(super) mod tests;
