//! Owns: `ppt_set_theme`'s definition (pptx-agent 0.1.27's, with `default_text`: decision
//! default-text-2026-12-27).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetThemeSlot {
    Dk1,
    Lt1,
    Dk2,
    Lt2,
    Accent1,
    Accent2,
    Accent3,
    Accent4,
    Accent5,
    Accent6,
    Hlink,
    #[arg(rename = "folHlink")]
    FolHlink,
    Bg1,
    Tx1,
    Bg2,
    Tx2,
}

/// Part of `ppt_set_theme`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetThemeColors {
    pub slot: SetThemeSlot,
    /// #RRGGBB.
    pub hex: String,
}

/// Theme fonts.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetThemeFonts {
    /// Headings.
    pub major: Option<String>,
    /// Body.
    pub minor: Option<String>,
}

/// New text boxes and shapes get it where a call or a person states none; those there keep theirs.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetThemeDefaultText {
    /// theme, a typeface, or none to remove it.
    #[arg(empty_is_absent)]
    pub font: Option<String>,
    /// Points; 0 removes it.
    #[arg(minimum = 0, maximum = 400)]
    pub size: Option<f64>,
}

/// `ppt_set_theme`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_set_theme",
    description = include_str!("set_theme.md"),
    group = "ppt_slides",
    mutates
)]
pub struct SetTheme {
    /// Document id.
    pub doc: String,
    /// Theme colour slots to set.
    pub colors: Option<Vec<SetThemeColors>>,
    /// Theme fonts.
    pub fonts: Option<SetThemeFonts>,
    /// New text boxes and shapes get it where a call or a person states none; those there keep theirs.
    pub default_text: Option<SetThemeDefaultText>,
}
