//! Owns: `ppt_set_theme`'s definition (pptx-agent 0.1.27's, with `default_text`: decision
//! default-text-2026-12-27; with `table_style`: table-style-made-2026-12-31; and with
//! `looks`: shape-looks-2026-12-31; its shapes following: looks-followed-2027-01-01; with
//! `default_shape`: default-shape-2027-01-01).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, NameOr, ToolArgs};
use serde_json::{Map, Value};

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

/// New text boxes, shapes and tables (size only) get it where a call or a person states none; those there keep theirs.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetThemeDefaultText {
    /// theme, a typeface, or none to remove it.
    #[arg(empty_is_absent)]
    pub font: Option<String>,
    /// Points; 0 removes it.
    #[arg(minimum = 0, maximum = 400)]
    pub size: Option<f64>,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetThemeRegion {
    Whole,
    Header,
    Total,
    FirstColumn,
    LastColumn,
    Band,
    BandColumns,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetThemeSide {
    Top,
    Bottom,
    Left,
    Right,
    InsideH,
    InsideV,
    All,
}

/// Part of `ppt_set_theme`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetThemeBorder {
    pub side: SetThemeSide,
    /// Points; 0 none.
    #[arg(minimum = 0, maximum = 100)]
    pub width: f64,
    pub color: Option<String>,
}

/// Part of `ppt_set_theme`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetThemeRegionLook {
    pub region: SetThemeRegion,
    /// Colour, none (see-through) or inherit (whole's).
    #[arg(empty_is_absent)]
    pub fill: Option<String>,
    /// Colour or inherit.
    #[arg(empty_is_absent)]
    pub text: Option<String>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub borders: Option<Vec<SetThemeBorder>>,
}

/// Make a table style, or change one: its tables follow, what you leave out stays.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetThemeTableStyle {
    /// New, or the name or id of one of the deck's own.
    pub name: String,
    /// true: new tables get it. Without regions any style, PowerPoint's too.
    pub default: Option<bool>,
    #[allow(missing_docs)]
    pub regions: Option<Vec<SetThemeRegionLook>>,
}

/// Part of `ppt_set_theme`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetThemeLook {
    /// E.g. card.
    pub name: String,
    /// E.g. fill bg1; line #DDE5DF 0.75; corner 6; shadow #000000 alpha=16% blur 10 distance 3 angle 90; text tx1 32 bold. An icon on a tile: fill accent2; corner 4; icon bg1 20 tile 30 (longer side, tile's side). A gradient: fill accent1 > accent2 90. none: not there; inherit: the template's default; remove: drops it, its shapes stay as they are.
    // (an object is taken to be refused in this look's own words)
    pub look: NameOr<Map<String, Value>>,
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
    /// New text boxes, shapes and tables (size only) get it where a call or a person states none; those there keep theirs.
    pub default_text: Option<SetThemeDefaultText>,
    /// Make a table style, or change one: its tables follow, what you leave out stays.
    pub table_style: Option<SetThemeTableStyle>,
    /// Named looks for shapes, made or changed: what you leave out stays; shapes that have one follow.
    #[arg(map_as_pairs)]
    pub looks: Option<Vec<SetThemeLook>>,
    /// The look new shapes get, a person's too; none removes it.
    #[arg(empty_is_absent)]
    pub default_shape: Option<String>,
}
