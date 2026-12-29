//! Owns: an icon made for a place on a sheet ([`Icon`]), without a tool's arguments: a picture
//! filling a box, an SVG in a colour of the sheet's, alone or before a tile ([`Tile`]), the two one
//! group. What `ppt_add_picture` puts in a table's cell or a box.
//!
//! Its alternative text is the picture's, as any picture's is. A group has it too: PowerPoint's
//! reading order lists a group as one object, and says that object's text. The tile has none.
//!
//! Must not: choose the place or the size (the tool does), or put it in the sheet.

use super::add_picture::{pictured, Image, Placing};
use super::fill_of;
use super::glued::drawingml_like;
use super::set_shape::nv_tag;
use crate::edit::Working;
use crate::read::sheet::Frame;
use ooxml_drawingml::shape_props::{set_fill, set_outline, Fill, Outline, OutlineColour, Transform};
use ooxml_slides::new_shapes::{autoshape, default_name, group, shape_name, NewShape};
use ooxml_tools::ToolError;
use ooxml_tools_pictures::PictureInputs;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::local;
use ooxml_xml::{Element, Name};

/// Where its internal errors say they came from.
const WHERE: &str = "tools-slides:icon";
/// The name PowerPoint gives a group.
const GROUP_NAME: &str = "Group";

/// The shape behind an icon.
pub(crate) struct Tile<'a> {
    /// Its preset geometry.
    pub preset: &'a str,
    pub fill: Fill,
    /// Left, top, width and height, EMU.
    pub frame: Frame,
    /// The language of text typed in it.
    pub language: &'a str,
}

/// An icon, to be made.
pub(crate) struct Icon<'a> {
    pub image: &'a Image,
    /// Its colour, as `ppt_set_shape`'s `fill` gives a picture one: an SVG's own, or behind a bitmap.
    pub colour: Option<&'a str>,
    /// Left, top, width and height, EMU.
    pub frame: Frame,
    pub tile: Option<Tile<'a>>,
    /// Its alternative text.
    pub alt: Option<&'a str>,
    /// What an SVG's fallback is drawn with.
    pub pictures: PictureInputs<'a>,
}

impl Icon<'_> {
    /// How many shapes it is: the ids [`Icon::element`] takes.
    pub(crate) fn shapes(&self) -> usize {
        if self.tile.is_some() {
            3
        } else {
            1
        }
    }

    /// The box it takes with its tile.
    pub(crate) fn around(&self) -> Frame {
        self.tile
            .as_ref()
            .map_or(self.frame, |tile| around(tile.frame, self.frame))
    }

    /// The icon for the sheet `part`, its image stored and related from there: the picture with the
    /// one id of `ids`, or the group, the tile and the picture with the three.
    ///
    /// # Errors
    /// As [`Image::coloured`] and [`Placing::related`]; other ids, as an internal error.
    pub(crate) fn element(&self, working: &mut Working, part: &str, ids: &[u64]) -> Result<Element, ToolError> {
        let coloured = match self.colour {
            Some(colour) => self.image.coloured(working, part, colour).map_err(|e| e.at("fill"))?,
            None => None,
        };
        // (what colours no shape of the image is the fill of the picture around it)
        let behind = self.colour.filter(|_| coloured.is_none()).map(fill_of);
        let behind = behind.transpose().map_err(|e| e.at("fill"))?;
        let placing = Placing {
            image: coloured.as_ref().unwrap_or(self.image),
            pictures: self.pictures,
        };
        let (_, _, cx, cy) = self.frame;
        let related = placing.related(working, part, (cx, cy))?;
        let picture = |id: u64| {
            let made = with_properties(&pictured(id, self.frame, &related), |properties, a| {
                if let Some(fill) = &behind {
                    set_fill(properties, a, fill);
                }
            });
            described(&made, self.alt)
        };
        match (&self.tile, ids) {
            (None, [id]) => Ok(picture(*id)),
            (Some(tile), [whole, behind, icon]) => {
                let members = vec![tile.element(*behind), picture(*icon)];
                let made = group(*whole, &default_name(GROUP_NAME, *whole), self.around(), members);
                Ok(described(&made, self.alt))
            }
            _ => Err(ToolError::internal(format!("an icon of {} ids", ids.len()), WHERE)),
        }
    }
}

impl Tile<'_> {
    /// The tile with the id `id`: its preset filled, without an outline.
    fn element(&self, id: u64) -> Element {
        let (x, y, cx, cy) = self.frame;
        let shape = NewShape {
            id,
            name: &default_name(shape_name(self.preset), id),
            frame: Transform {
                x,
                y,
                cx,
                cy,
                ..Transform::default()
            },
            language: self.language,
        };
        let hidden = Outline {
            colour: Some(OutlineColour::Hidden),
            ..Outline::default()
        };
        with_properties(&autoshape(&shape, self.preset, &[]), |properties, a| {
            set_fill(properties, a, &self.fill);
            set_outline(properties, a, &hidden);
        })
    }
}

/// `shape` with its `p:spPr` changed by `change`, handed a name in DrawingML's namespace.
fn with_properties(shape: &Element, change: impl FnOnce(&mut Owned, &Name)) -> Element {
    let a = drawingml_like(shape);
    let mut owned = Owned::open(shape);
    if let Some(properties) = owned.child("spPr") {
        change(properties, &a);
    }
    owned.close()
}

/// `shape` with the alternative text `alt`, where there is any.
fn described(shape: &Element, alt: Option<&str>) -> Element {
    let mut owned = Owned::open(shape);
    let named = owned.child(nv_tag(local(shape))).and_then(|nv| nv.child("cNvPr"));
    if let (Some(named), Some(alt)) = (named, alt.filter(|alt| !alt.is_empty())) {
        named.set_attr("descr", alt);
    }
    owned.close()
}

/// The box around `a` and `b`.
fn around(a: Frame, b: Frame) -> Frame {
    let (x, y) = (a.0.min(b.0), a.1.min(b.1));
    let (right, bottom) = ((a.0 + a.2).max(b.0 + b.2), (a.1 + a.3).max(b.1 + b.3));
    (x, y, right - x, bottom - y)
}
