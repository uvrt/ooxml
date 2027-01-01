//! Owns: `ppt_add_picture`'s definition: pictures in `items`, each with its place and its look
//! (decision cell-icons-2026-12-29). One picture's arguments beside them, as pptx-agent 0.1.27's
//! definition had them, are still taken and no longer shown.
//!
//! Must not: hold a handler.

use super::common::Bounds;
use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddPictureKeep {
    Frame,
    Height,
    Width,
    None,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddPictureAnchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

/// Across, as text in a cell is aligned: with `anchor` it says one of its points.
#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddPictureAlign {
    Left,
    Center,
    Right,
}

/// A shape behind a picture.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct AddPictureTile {
    /// As in ppt_add_shape. Default roundRect.
    pub preset: Option<String>,
    /// Colour. Default accent1.
    pub fill: Option<String>,
    /// Its side, points. Default 1.5 times the icon; a box is filled.
    #[arg(minimum = 1, maximum = 4000)]
    pub size: Option<f64>,
}

/// Part of `ppt_add_picture`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct AddPictureItem {
    /// Image blob handle, e.g. b2.
    pub image: Option<String>,
    /// Or an asset id from ppt_find_asset.
    pub asset: Option<String>,
    /// The table cell it stands in and moves with, e.g. $t/cell2,0; or the picture to replace or placeholder to fill.
    #[arg(refs)]
    pub target: Option<String>,
    /// Or its place on slide. Default native size at the content area's top left.
    #[arg(rename = "box")]
    pub box_: Option<Bounds>,
    /// Longer side in the cell or box, points. Default the table's text size, or the box.
    #[arg(minimum = 1, maximum = 4000)]
    pub size: Option<f64>,
    /// Where in the cell or box. Default center. Replacing: the point that stays put, default top_left.
    #[arg(value_alias("middle", "center"))]
    pub anchor: Option<AddPictureAnchor>,
    /// With `anchor` `top`, `middle` or `bottom`, as models write a place in a cell.
    #[arg(not_sent)]
    pub align: Option<AddPictureAlign>,
    /// Replacing: what of the frame stays. Default frame.
    pub keep: Option<AddPictureKeep>,
    /// An SVG's colour, e.g. bg1.
    pub fill: Option<String>,
    /// A shape behind it, one group with it.
    pub tile: Option<AddPictureTile>,
    /// One of the deck's looks (describe): an icon's colour and size, on a tile if it has a fill or line; a photo's line, corner and shadow. What you state goes over it.
    #[arg(empty_is_absent)]
    pub look: Option<String>,
    #[arg(facts)]
    pub alt_text: Option<String>,
    /// Ref name: later arguments write $name; with a tile also $name_icon and $name_tile.
    #[arg(rename = "ref")]
    pub ref_: Option<String>,
}

/// `ppt_add_picture`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_add_picture",
    description = include_str!("add_picture.md"),
    group = "ppt_objects",
    mutates
)]
pub struct AddPicture {
    /// Document id.
    pub doc: String,
    /// One picture's image blob, as calls before `items` gave it; so the others not sent.
    #[arg(not_sent)]
    pub image: Option<String>,
    /// Its asset id.
    #[arg(not_sent)]
    pub asset: Option<String>,
    /// Slide of the boxes, s:256 or $ref.
    #[arg(refs)]
    pub slide: Option<String>,
    /// The pictures.
    #[arg(sent_required)]
    pub items: Option<Vec<AddPictureItem>>,
    /// The picture it replaces or the placeholder it fills.
    #[arg(refs, not_sent)]
    pub target: Option<String>,
    /// Its place on the slide.
    #[arg(rename = "box", not_sent)]
    pub box_: Option<Bounds>,
    /// What of a replaced picture's frame stays.
    #[arg(not_sent)]
    pub keep: Option<AddPictureKeep>,
    /// The point of it that stays put.
    #[arg(not_sent)]
    pub anchor: Option<AddPictureAnchor>,
    /// Its alt text.
    #[arg(not_sent, facts)]
    pub alt_text: Option<String>,
    /// Its ref name.
    #[arg(rename = "ref", not_sent)]
    pub ref_: Option<String>,
    /// Retry key: a repeat with the same key makes nothing new.
    pub key: Option<String>,
}
