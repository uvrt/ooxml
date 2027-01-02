//! Owns: `ppt_format_text`'s definition (pptx-agent 0.1.27's, with `font: "theme"`: decision
//! typed-face-fact-2026-12-15; `symbol_font`: latin-symbols-2026-12-16;
//! `targets`: one-change-many-shapes-2026-12-23).
//!
//! Must not: hold a handler.

use super::common::{Align, Anchor, Autofit, Bullet, Insets};
use ooxml_tools::ToolArgs;

/// Part of `ppt_format_text`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, Default, PartialEq)]
pub struct FormatTextItem {
    /// Shape, table (all cells; /row0, /col1), cell, notes, paragraph (/p1), run (/p1/r0) or $ref.
    #[arg(refs)]
    pub target: Option<String>,
    /// Instead of target: several, each formatted so.
    #[arg(refs)]
    pub targets: Option<Vec<String>>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    /// 0 removes it: the layout's applies.
    #[arg(minimum = 0, maximum = 400)]
    pub size: Option<f64>,
    /// theme removes typed faces: the theme's apply.
    #[arg(empty_is_absent)]
    pub font: Option<String>,
    /// Symbol font: the text becomes its symbols (a:sym), as Insert Symbol writes them.
    #[arg(empty_is_absent)]
    pub symbol_font: Option<String>,
    /// inherit: its style's.
    pub color: Option<String>,
    /// URL; empty removes it.
    pub hyperlink: Option<String>,
    pub align: Option<Align>,
    /// 0-8.
    #[arg(minimum = 0, maximum = 8)]
    pub level: Option<i64>,
    pub bullet: Option<Bullet>,
    #[arg(minimum = 0, maximum = 1000, alias = "top")]
    pub space_before: Option<f64>,
    #[arg(minimum = 0, maximum = 1000, alias = "bottom")]
    pub space_after: Option<f64>,
    /// Times single.
    #[arg(minimum = 0.1, maximum = 10)]
    pub line_spacing: Option<f64>,
    #[arg(value_alias("shrink", "normal"), value_alias("resize", "shape"))]
    pub autofit: Option<Autofit>,
    /// Stored shrink, 0.25-1, as PowerPoint draws it.
    #[arg(minimum = 0.25, maximum = 1)]
    pub font_scale: Option<f64>,
    pub insets: Option<Insets>,
    pub anchor: Option<Anchor>,
    pub wrap: Option<bool>,
}

/// `ppt_format_text`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_format_text",
    description = include_str!("format_text.md"),
    group = "ppt_text",
    mutates
)]
pub struct FormatText {
    /// Document id.
    pub doc: String,
    /// Targets and their formatting.
    pub items: Vec<FormatTextItem>,
}
