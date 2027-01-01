//! Owns: how the checks ask how opaque a picture is ([`PictureOpacity`]).
//!
//! Must not: read a picture; who measures a slide hands in what does.

use crate::fit::Fitting;
use crate::resolve::geometry::Point;
use crate::resolve::{Element, SheetContext};

/// How opaque a picture is at a point of the slide, 0 to 1.
pub type Opacity = Box<dyn Fn(Point) -> f64>;

/// Reads how opaque a slide's pictures are, which takes a decoder: the caller's.
pub trait PictureOpacity: Sync {
    /// That of the picture, or the picture fill, of `element`, one of the slide's own in `sheet`; `None`
    /// where it has none.
    fn opacity(&self, fitting: &Fitting<'_>, sheet: &SheetContext<'_>, element: &Element) -> Option<Opacity>;
}
