//! Owns: `ppt_read_slides`'s definition (pptx-agent 0.1.27's, with geometry's `symbols`: decision
//! symbol-write-2026-12-15; `room`: text-room-2026-12-26; `write`: texts-as-written-2026-12-29).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, IntOrStr, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadSlidesDetail {
    Outline,
    Geometry,
    Compact,
    Svg,
    Room,
    Write,
}

/// `ppt_read_slides`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_read_slides",
    description = include_str!("read_slides.md")
)]
pub struct ReadSlides {
    /// Document id.
    pub doc: String,
    /// What to show.
    pub detail: ReadSlidesDetail,
    /// Slide numbers from 1, or ids (s:256, $ref); layouts L2, masters M0. Default all.
    #[arg(refs)]
    pub slides: Option<Vec<IntOrStr<1>>>,
    /// room, write: shapes (256.5), cells (256.7/cell1,1) or columns (256.7/col2); write: notes (256/notes).
    #[arg(refs)]
    pub targets: Option<Vec<String>>,
    /// room: at this text size, points. Default the place's own.
    #[arg(minimum = 1, maximum = 400)]
    pub size: Option<f64>,
    /// next_cursor of the previous page.
    pub cursor: Option<String>,
}
