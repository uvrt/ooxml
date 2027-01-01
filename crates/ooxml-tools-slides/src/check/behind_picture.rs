//! Owns: what a picture shows behind a text, for `check`'s `contrast` ([`super::contrast`]): the
//! picture placed on the slide ([`Placed`]: a picture, a picture fill or a picture background,
//! its frame as drawn with its rotation, flips and groups, its crop, stretch, tiling and
//! recolouring), the text's box cut in cells ([`cells`]), and each cell's mean colour and
//! opacity in the picture ([`Samples::seen`]).
//!
//! The picture is decoded small ([`ooxml_raster::small`]: a PNG or a JPEG, at most 512 pixels a
//! side) and only where text lies over it, once a call, or kept by the deck's session
//! ([`crate::SmallPictures`]). A part of a cell outside the picture's frame, its crop or its
//! stretch is see-through, as a transparent pixel is: what is beneath shows there.
//!
//! An estimate: a frame counts as its rectangle (not an ellipse cut from it), a colour profile
//! is not applied, a blur is left out, and a texture finer than a cell counts as its mean.
//!
//! Not told (`None`): a picture with no PNG or JPEG of its own (an EMF, a GIF; an SVG is read
//! by the raster picture saved with it), one that keys or thresholds its pixels
//! (`a:clrChange`, `a:biLevel`), or one [`ooxml_raster::small`] refuses.
//!
//! How opaque a picture is where it lies over a text further back ([`Opacities`]) is read from the same
//! small picture. One that is not told there, or is refused, is opaque where its header says it has no
//! see-through pixels (a JPEG, a PNG without alpha), else see-through.
//!
//! Must not: draw, or decide what a colour means for the text over it.

use super::contrast::{drawn_what, Beneath, Candidate};
use crate::call::SmallPictures;
use ooxml_base::Cancel;
use ooxml_drawingml::resolve::{ResolvedBlipEffects, ResolvedImage};
use ooxml_drawingml::source::Tile;
use ooxml_drawingml::tree::Picture;
use ooxml_raster::SmallPicture;
use ooxml_render::effect::toned;
use ooxml_render::fill::tile_origin;
use ooxml_render::image::natural_size_pt;
use ooxml_slides::{Deck, EMU_PER_POINT};
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::opacity::{Opacity, PictureOpacity};
use ooxml_slides_layout::resolve::geometry::{Placement, Point};
use ooxml_slides_layout::resolve::{Element, Kind};
use ooxml_slides_layout::{Fitting, SheetContext};
use ooxml_slides_render::lower::paint::blip_effects;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// The cells a text's box is cut in at most, across and down.
const ACROSS: usize = 6;
const DOWN: usize = 3;
/// The points looked at in a cell, each way.
const POINTS: usize = 12;

/// Where a picture lies on the slide: three corners of its frame as drawn (its top left, top
/// right and bottom left), and the frame's own size, EMU.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    corners: [Point; 3],
    size: (f64, f64),
}

impl Frame {
    /// The slide's own, `width` by `height`.
    pub fn slide((width, height): (f64, f64)) -> Frame {
        Frame {
            corners: [(0.0, 0.0), (width, 0.0), (0.0, height)],
            size: (width, height),
        }
    }

    /// A member's, turned, flipped and carried out through its groups.
    pub fn of(placement: &Placement) -> Option<Frame> {
        let own = placement.frame.as_ref()?;
        let corners = placement.corners()?;
        Some(Frame {
            corners: [*corners.first()?, *corners.get(1)?, *corners.get(3)?],
            size: (own.width, own.height),
        })
    }

    /// The point of the slide as fractions of the frame's width and height.
    fn within(&self, (x, y): Point) -> Option<Point> {
        let [o, right, down] = self.corners;
        let (ax, ay) = (right.0 - o.0, right.1 - o.1);
        let (bx, by) = (down.0 - o.0, down.1 - o.1);
        let turn = ax * by - ay * bx;
        if turn == 0.0 {
            return None;
        }
        let (dx, dy) = (x - o.0, y - o.1);
        let at = ((dx * by - dy * bx) / turn, (ax * dy - ay * dx) / turn);
        ((0.0..1.0).contains(&at.0) && (0.0..1.0).contains(&at.1)).then_some(at)
    }
}

/// A picture placed on the slide.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Placed {
    /// The part its relationship is read in, and the relationship.
    part: String,
    blip: String,
    frame: Frame,
    crop: [f64; 4],
    stretch: [f64; 4],
    tile: Option<Tile>,
    effects: Option<ResolvedBlipEffects>,
}

impl Placed {
    /// The picture `picture` of `part`; `None` where it names no picture.
    pub fn picture(
        picture: &Picture,
        effects: Option<&ResolvedBlipEffects>,
        part: &str,
        frame: Frame,
    ) -> Option<Placed> {
        Some(Placed {
            part: part.to_owned(),
            blip: picture.blip.clone()?,
            frame,
            crop: picture.src_rect.unwrap_or_default(),
            stretch: picture.stretch.unwrap_or_default(),
            tile: picture.tile.clone(),
            effects: effects.cloned(),
        })
    }

    /// The picture fill `image`, its relationship read in `part`, over `frame`.
    pub fn fill(image: &ResolvedImage, part: &str, frame: Frame) -> Placed {
        Placed {
            part: part.to_owned(),
            blip: image.stated.blip.clone(),
            frame,
            crop: image.stated.src_rect.unwrap_or_default(),
            stretch: image.stated.stretch.unwrap_or_default(),
            tile: image.stated.tile.clone(),
            effects: image.effects.as_deref().cloned(),
        }
    }

    /// Where the point of the slide lies in the picture, as fractions of its width and height;
    /// `None` beside it. `natural`: the picture's own size, points.
    fn in_picture(&self, point: Point, natural: Option<(f64, f64)>) -> Option<Point> {
        let (a, b) = self.frame.within(point)?;
        if let (Some(tile), Some((width, height))) = (&self.tile, natural) {
            let (w, h) = self.frame.size;
            let (tw, th) = (width * EMU_PER_POINT * tile.sx, height * EMU_PER_POINT * tile.sy);
            if tw <= 0.0 || th <= 0.0 {
                return None;
            }
            let (ox, oy) = tile_origin(&tile.align, Some((0.0, 0.0, w, h)), tw, th);
            let along = |at: f64, mirrored: bool| {
                let turn = at.rem_euclid(2.0);
                let part = turn % 1.0;
                if mirrored && turn >= 1.0 {
                    1.0 - f64::EPSILON - part
                } else {
                    part
                }
            };
            return Some((
                along((a * w - ox - tile.tx) / tw, tile.flip.contains('x')),
                along((b * h - oy - tile.ty) / th, tile.flip.contains('y')),
            ));
        }
        self.stretched((a, b))
    }

    /// Where the point of the frame lies in the picture stretched over it, by its stretch and
    /// its crop; `None` beside either.
    fn stretched(&self, (a, b): Point) -> Option<Point> {
        let [left, top, right, bottom] = self.stretch;
        let (u, v) = ((a - left) / (1.0 - left - right), (b - top) / (1.0 - top - bottom));
        if !((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)) {
            return None;
        }
        let [left, top, right, bottom] = self.crop;
        let at = (left + u * (1.0 - left - right), top + v * (1.0 - top - bottom));
        ((0.0..1.0).contains(&at.0) && (0.0..1.0).contains(&at.1)).then_some(at)
    }

    /// Whether a point of `cell` lies over the picture, told without reading it: a tiled one
    /// covers its frame.
    fn lies_under(&self, cell: Rect) -> bool {
        points(cell).any(|point| {
            let within = self.frame.within(point);
            within.is_some_and(|at| self.tile.is_some() || self.stretched(at).is_some())
        })
    }
}

/// What a picture shows of a text's cells.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Seen {
    /// It cannot be told.
    Untold,
    /// Nothing: every cell is beside it, or over see-through pixels alone.
    Nothing,
    /// Each cell's mean colour, and how much of what is beneath it hides.
    Cells(Vec<Candidate>),
}

/// A picture part read: its small picture, and its own size, points.
#[derive(Clone)]
struct Read {
    small: Arc<SmallPicture>,
    natural: Option<(f64, f64)>,
}

/// A deck's pictures as a call looks at them, each part read once.
pub(crate) struct Samples<'c> {
    deck: &'c Deck,
    kept: Option<&'c dyn SmallPictures>,
    cancel: &'c dyn Cancel,
    read: RefCell<HashMap<String, Option<Read>>>,
}

impl<'c> Samples<'c> {
    /// `deck`'s pictures, those decoded kept by `kept`; none more is read once `cancel` asks to
    /// stop (the caller asks it too, and answers nothing).
    pub fn new(deck: &'c Deck, kept: Option<&'c dyn SmallPictures>, cancel: &'c dyn Cancel) -> Samples<'c> {
        Samples {
            deck,
            kept,
            cancel,
            read: RefCell::default(),
        }
    }

    /// The part the picture relationship `rel` of `part` names.
    fn target(&self, part: &str, rel: &str) -> Option<String> {
        let relationships = self.deck.package().relationships(part).ok()?;
        relationships.get(rel)?.target_part.clone()
    }

    /// Its bytes.
    fn data(&self, part: &str, rel: &str) -> Option<Arc<[u8]>> {
        self.deck.package().read(&self.target(part, rel)?).ok().flatten()
    }

    /// The picture relationship `rel` of `part` names, decoded small.
    fn read(&self, part: &str, rel: &str) -> Option<Read> {
        let package = self.deck.package();
        let target = self.target(part, rel)?;
        if let Some(read) = self.read.borrow().get(&target) {
            return read.clone();
        }
        if self.cancel.is_cancelled() {
            return None;
        }
        let read = package.read(&target).ok().flatten().and_then(|data| {
            let small = match self.kept {
                Some(kept) => kept.small(&data),
                None => ooxml_raster::small(&data).map(Arc::new),
            }?;
            Some(Read {
                small,
                natural: natural_size_pt(&data),
            })
        });
        self.read.borrow_mut().insert(target, read.clone());
        read
    }

    /// What `placed` shows of each of `cells`; a picture beside them all is not read.
    pub fn seen(&self, placed: &Placed, cells: &[Rect]) -> Seen {
        if !cells.iter().any(|cell| placed.lies_under(*cell)) {
            return Seen::Nothing;
        }
        let effects = placed.effects.as_ref().map(blip_effects);
        // told before the picture is read: an effect no mean colour shows
        if effects.as_ref().is_some_and(|e| toned(e, [0.0; 3]).is_none()) {
            return Seen::Untold;
        }
        let Some(read) = self.read(&placed.part, &placed.blip) else {
            return Seen::Untold;
        };
        if placed.tile.is_some() && read.natural.is_none() {
            return Seen::Untold;
        }
        let opacity = effects.as_ref().and_then(|e| e.alpha).unwrap_or(1.0).clamp(0.0, 1.0);
        let colour = |point: Point| -> Option<[f64; 4]> {
            let (u, v) = placed.in_picture(point, read.natural)?;
            let [r, g, b, a] = read.small.at(u, v)?.map(f64::from);
            if a == 0.0 {
                return None;
            }
            let straight = [r / a, g / a, b / a].map(|c| c.min(1.0));
            let [r, g, b] = match &effects {
                Some(effects) => toned(effects, straight)?,
                None => straight,
            };
            Some([r, g, b, a / 255.0])
        };
        let means: Vec<Candidate> = cells.iter().map(|cell| mean(*cell, opacity, colour)).collect();
        if means.iter().all(|(_, alpha)| *alpha == 0.0) {
            Seen::Nothing
        } else {
            Seen::Cells(means)
        }
    }
}

/// Reads how opaque a deck's pictures are, the small ones kept by the deck's session, where it has one.
#[derive(Clone, Copy)]
pub struct Opacities<'a>(pub Option<&'a dyn SmallPictures>);

impl std::fmt::Debug for Opacities<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Opacities").field(&self.0.is_some()).finish()
    }
}

/// A call that looks at one picture finishes.
struct Finishes;

impl Cancel for Finishes {
    fn is_cancelled(&self) -> bool {
        false
    }
}

impl PictureOpacity for Opacities<'_> {
    fn opacity(&self, fitting: &Fitting<'_>, sheet: &SheetContext<'_>, element: &Element) -> Option<Opacity> {
        let Beneath::Picture(placed) = drawn_what(element, sheet, fitting.parts.slide?) else {
            // (a picture that names none draws nothing)
            return matches!(element.kind, Kind::Picture { .. }).then(|| -> Opacity { Box::new(|_| 0.0) });
        };
        let samples = Samples::new(fitting.deck, self.0, &Finishes);
        let effects = placed.effects.as_ref();
        let keyed = effects.is_some_and(|e| e.colour_change.is_some());
        let opacity = effects.and_then(|e| e.alpha).unwrap_or(1.0);
        let read = samples.read(&placed.part, &placed.blip).filter(|_| !keyed);
        let Some(Read { small, natural }) = read else {
            let plain = !keyed
                && samples
                    .data(&placed.part, &placed.blip)
                    .is_some_and(|data| is_plain(&data));
            let opacity = if plain { opacity } else { 0.0 };
            return Some(Box::new(move |p| placed.in_picture(p, None).map_or(0.0, |_| opacity)));
        };
        Some(Box::new(move |p| {
            let pixel = placed.in_picture(p, natural).and_then(|(u, v)| small.at(u, v));
            pixel.map_or(0.0, |[.., alpha]| f64::from(alpha) / 255.0 * opacity)
        }))
    }
}

/// Whether `data` is a picture that has no see-through pixels by its header: a JPEG, or a PNG without
/// alpha.
fn is_plain(data: &[u8]) -> bool {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return data.starts_with(&[0xff, 0xd8]);
    }
    // (its colour type, and no colour named see-through before its pixels)
    let pixels = data.windows(4).position(|tag| tag == b"IDAT").unwrap_or(data.len());
    let head = data.get(..pixels).unwrap_or_default();
    matches!(data.get(25), Some(0 | 2 | 3)) && !head.windows(4).any(|tag| tag == b"tRNS")
}

/// The points looked at in `cell`.
fn points((left, top, right, bottom): Rect) -> impl Iterator<Item = Point> {
    #[allow(clippy::cast_precision_loss, reason = "a few points a cell")]
    let along = |k: usize, from: f64, to: f64| from + (to - from) * (k as f64 + 0.5) / POINTS as f64;
    (0..POINTS * POINTS).map(move |k| (along(k % POINTS, left, right), along(k / POINTS, top, bottom)))
}

/// The mean of `colour` (straight, 0-1, with its opacity; `None` see-through) over `cell`, at
/// `opacity`.
fn mean(cell: Rect, opacity: f64, colour: impl Fn(Point) -> Option<[f64; 4]>) -> Candidate {
    let (mut sums, mut hidden) = ([0.0; 3], 0.0);
    for point in points(cell) {
        if let Some([r, g, b, a]) = colour(point) {
            for (sum, value) in sums.iter_mut().zip([r, g, b]) {
                *sum += value * a;
            }
            hidden += a;
        }
    }
    let [r, g, b] = sums.map(|sum| {
        let value = if hidden > 0.0 { sum / hidden } else { 0.0 };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "held to a byte")]
        let byte = (value * 255.0).round().clamp(0.0, 255.0) as u8;
        byte
    });
    #[allow(clippy::cast_precision_loss, reason = "a few points a cell")]
    let alpha = hidden / (POINTS * POINTS) as f64 * opacity;
    (format!("#{r:02X}{g:02X}{b:02X}"), alpha)
}

/// `area` cut in cells of one size, at most six across and three down, none smaller than `line`
/// (EMU, a line of the text's height) where the area is not.
pub(crate) fn cells(area: Rect, line: f64) -> Vec<Rect> {
    let (left, top, right, bottom) = area;
    let count = |length: f64, most: usize| (1..=most).rev().find(|n| length >= line * *n as f64).unwrap_or(1);
    let (across, down) = (count(right - left, ACROSS), count(bottom - top, DOWN));
    #[allow(clippy::cast_precision_loss, reason = "a few cells")]
    let (width, height) = ((right - left) / across as f64, (bottom - top) / down as f64);
    (0..across * down)
        .map(|k| {
            #[allow(clippy::cast_precision_loss, reason = "a few cells")]
            let (x, y) = (left + width * (k % across) as f64, top + height * (k / across) as f64);
            (x, y, x + width, y + height)
        })
        .collect()
}

#[cfg(test)]
mod tests;
