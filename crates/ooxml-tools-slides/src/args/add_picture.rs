//! Owns: `ppt_add_picture`'s definition (pptx-agent 0.1.27's, byte-equal).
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

/// `ppt_add_picture`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_add_picture",
    description = include_str!("add_picture.md"),
    group = "ppt_objects",
    mutates,
    exactly_one("slide", "target"),
    exactly_one("image", "asset")
)]
pub struct AddPicture {
    /// Document id.
    pub doc: String,
    /// Image blob handle, e.g. b2.
    pub image: Option<String>,
    /// Or an asset id from ppt_find_asset.
    pub asset: Option<String>,
    /// Slide to insert on, s:256 or $ref.
    #[arg(refs)]
    pub slide: Option<String>,
    /// Or the picture to replace or placeholder to fill.
    #[arg(refs)]
    pub target: Option<String>,
    /// Default: native size at the content area's top left.
    #[arg(rename = "box")]
    pub box_: Option<Bounds>,
    /// Replacing: what of the frame stays. Default frame.
    pub keep: Option<AddPictureKeep>,
    /// Replacing: the point that stays put. Default top_left.
    pub anchor: Option<AddPictureAnchor>,
    /// Alt text.
    pub alt_text: Option<String>,
    /// Ref name (a-z, 0-9, _): later arguments write $name.
    #[arg(rename = "ref")]
    pub ref_: Option<String>,
    /// Retry key: a repeat with the same key makes nothing new.
    pub key: Option<String>,
}
