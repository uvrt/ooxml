//! Owns: the argument types several deck tools share (a text run, a paragraph, a frame, a
//! line, a box...), each as pptx-agent 0.1.27 defines it for every tool that takes it; a run's
//! symbol font character (`symbol`: decision symbol-write-2026-12-15), its `repeat`, and formats
//! named once a call (`style`, [`Format`]: decision named-formats-2026-12-29) are new.
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, NameOr, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Auto,
    Top,
    Right,
    Bottom,
    Left,
}

/// A connector's end: a shape (and side) or a point.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct End {
    /// Shape to attach to, or $ref; of a group, its member facing the other end.
    #[arg(refs)]
    pub shape: Option<String>,
    /// Default auto: facing the other end.
    pub side: Option<Side>,
    /// Or a point: x, y.
    #[arg(minimum = -10000, maximum = 10000)]
    pub x: Option<f64>,
    #[arg(minimum = -10000, maximum = 10000)]
    pub y: Option<f64>,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dash {
    Solid,
    Dash,
    Dot,
    #[arg(rename = "dashDot")]
    DashDot,
    #[arg(rename = "lgDash")]
    LgDash,
    #[arg(rename = "sysDash")]
    SysDash,
    #[arg(rename = "sysDot")]
    SysDot,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrowhead {
    Arrow,
    Diamond,
    None,
    Oval,
    Stealth,
    Triangle,
}

/// A shape's or connector's line.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct Line {
    /// none hides it. Two or more fade along the line (an outline: downwards), e.g. accent1 >
    /// accent1 alpha=0%.
    pub color: Option<String>,
    #[arg(minimum = 0, maximum = 1000)]
    pub width: Option<f64>,
    pub dash: Option<Dash>,
    /// Arrowhead.
    pub start: Option<Arrowhead>,
    /// Arrowhead.
    pub end: Option<Arrowhead>,
}

/// A box on the slide, in points.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct Bounds {
    #[arg(minimum = -10000, maximum = 10000)]
    pub x: f64,
    #[arg(minimum = -10000, maximum = 10000)]
    pub y: f64,
    #[arg(minimum = 0, maximum = 10000)]
    pub w: f64,
    #[arg(minimum = 0, maximum = 10000)]
    pub h: f64,
}

/// A format a call names once (`styles`): what a run and a paragraph may say of theirs. A word
/// for the call alone: nothing of it is written into the deck as a style.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, Default, PartialEq)]
pub struct Format {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    #[arg(minimum = 1, maximum = 400, numeric_text)]
    pub size: Option<f64>,
    pub font: Option<String>,
    pub color: Option<String>,
    pub hyperlink: Option<String>,
    pub symbol: Option<String>,
    pub align: Option<Align>,
    pub bullet: Option<Bullet>,
    #[arg(minimum = 0, maximum = 8, numeric_text)]
    pub level: Option<i64>,
    #[arg(minimum = 0, maximum = 1000, numeric_text)]
    pub space_before: Option<f64>,
    #[arg(minimum = 0, maximum = 1000, numeric_text)]
    pub space_after: Option<f64>,
    #[arg(minimum = 0.1, maximum = 10, numeric_text)]
    pub line_spacing: Option<f64>,
}

/// A run of text and its formatting.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, Default, PartialEq)]
pub struct Run {
    /// \v breaks the line.
    #[arg(facts)]
    pub text: Option<String>,
    pub style: Option<NameOr<Format>>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    #[arg(minimum = 1, maximum = 400, numeric_text)]
    pub size: Option<f64>,
    pub font: Option<String>,
    pub color: Option<String>,
    /// URL.
    pub hyperlink: Option<String>,
    /// Symbol-font character as font and hex code, e.g. Wingdings 2 F098, instead of text.
    pub symbol: Option<String>,
    /// Times to write it, 0-200.
    #[arg(minimum = 0, maximum = 200, numeric_text)]
    pub repeat: Option<i64>,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bullet {
    None,
    Bullet,
    Number,
}

/// A paragraph: its runs and formatting (the text spec).
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, Default, PartialEq)]
pub struct Paragraph {
    pub runs: Option<Vec<Run>>,
    /// One run, instead of runs.
    #[arg(facts)]
    pub text: Option<String>,
    /// Also for its runs.
    pub style: Option<NameOr<Format>>,
    pub align: Option<Align>,
    pub bullet: Option<Bullet>,
    /// 0-8.
    #[arg(minimum = 0, maximum = 8, numeric_text)]
    pub level: Option<i64>,
    #[arg(minimum = 0, maximum = 1000, numeric_text)]
    pub space_before: Option<f64>,
    #[arg(minimum = 0, maximum = 1000, numeric_text)]
    pub space_after: Option<f64>,
    /// Times single.
    #[arg(minimum = 0.1, maximum = 10, numeric_text)]
    pub line_spacing: Option<f64>,
    // a run's formats given here, beside `text` above all, are its runs'
    #[arg(not_sent)]
    pub bold: Option<bool>,
    #[arg(not_sent)]
    pub italic: Option<bool>,
    #[arg(not_sent)]
    pub underline: Option<bool>,
    #[arg(not_sent, minimum = 1, maximum = 400, numeric_text)]
    pub size: Option<f64>,
    #[arg(not_sent)]
    pub font: Option<String>,
    #[arg(not_sent)]
    pub color: Option<String>,
    #[arg(not_sent)]
    pub hyperlink: Option<String>,
}

/// A text frame's insets, in points.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct Insets {
    #[arg(minimum = 0, maximum = 1000)]
    pub left: f64,
    #[arg(minimum = 0, maximum = 1000)]
    pub top: f64,
    #[arg(minimum = 0, maximum = 1000)]
    pub right: f64,
    #[arg(minimum = 0, maximum = 1000)]
    pub bottom: f64,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Top,
    Middle,
    Bottom,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autofit {
    None,
    Normal,
    Shape,
}

/// A shape's text frame.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct TextFrame {
    /// Default 7.2, 3.6, 7.2, 3.6.
    pub insets: Option<Insets>,
    pub anchor: Option<Anchor>,
    /// Default true.
    pub wrap: Option<bool>,
    /// Default none.
    #[arg(value_alias("shrink", "normal"), value_alias("resize", "shape"))]
    pub autofit: Option<Autofit>,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdjustmentUnit {
    Raw,
    Degrees,
}

/// One adjustment of a shape's preset geometry.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct Adjustment {
    /// adj, adj1... Arcs, pie, chord: adj1 start, adj2 end.
    pub name: String,
    pub value: f64,
    /// degrees: an angle, clockwise, 0 right. raw: 1/100000 of a side, mostly the shorter.
    #[arg(sent_required)]
    pub unit: Option<AdjustmentUnit>,
}
