//! Owns: the drawable elements -- shapes, connectors, pictures, tables and groups with their
//! transforms, geometry, concrete fills, outlines and effects, resolved text bodies, and
//! what addresses them (alternative text, hyperlinks, ids) -- that a chart, a slide's or a
//! document's drawing is lowered to, equal to ooxml-common's
//! `drawingml/scene.py` elements. Every colour is a concrete `#rrggbb` string as its producer
//! wrote it (the case is kept: it is written into the SVG as it stands), every face a real
//! name, every inherited property merged down; lengths stay in EMU.
//!
//! Must not: lay text out, write SVG or paint (the render crates lower these to a scene),
//! or know where an element came from.

use crate::text::{Capitals, Spacing, TabStop};
use std::sync::Arc;

/// A concrete colour: `#rrggbb` as written, and an opacity 0-1.
#[derive(Debug, Clone, PartialEq)]
pub struct Colour {
    /// `#rrggbb`, in the case its producer wrote it.
    pub hex: String,
    /// The opacity.
    pub alpha: f64,
}

impl Colour {
    /// An opaque colour.
    pub fn opaque(hex: &str) -> Colour {
        Colour {
            hex: hex.to_owned(),
            alpha: 1.0,
        }
    }
}

impl From<ooxml_colour::ResolvedColour> for Colour {
    fn from(c: ooxml_colour::ResolvedColour) -> Colour {
        Colour {
            hex: c.hex(),
            alpha: c.alpha,
        }
    }
}

/// A gradient stop.
#[derive(Debug, Clone, PartialEq)]
pub struct GradientStop {
    /// The position, 0-1.
    pub position: f64,
    /// The colour.
    pub colour: Colour,
}

/// A gradient fill.
#[derive(Debug, Clone, PartialEq)]
pub struct GradientFill {
    /// The stops.
    pub stops: Vec<GradientStop>,
    /// The angle, degrees.
    pub angle: f64,
    /// `linear` or `radial`.
    pub gradient_type: String,
    /// A path gradient's centre.
    pub center_x: Option<f64>,
    /// Likewise.
    pub center_y: Option<f64>,
    /// `a:path@path`.
    pub path: Option<String>,
    /// `a:fillToRect`, 0-1 insets.
    pub focus: Option<[f64; 4]>,
    /// `a:tileRect` of a path gradient, 0-1 insets, where it is not the shape's own box.
    pub reach: Option<[f64; 4]>,
    /// `a:lin@scaled`.
    pub scaled: Option<bool>,
    /// `rotWithShape`.
    pub rotate_with_shape: Option<bool>,
}

/// An image fill's tiling.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageTile {
    /// Offsets, EMU.
    pub tx: f64,
    /// Likewise.
    pub ty: f64,
    /// Scales.
    pub sx: f64,
    /// Likewise.
    pub sy: f64,
    /// `none`, `x`, `y` or `xy`.
    pub flip: String,
    /// The alignment.
    pub align: String,
}

/// A concrete fill.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    /// One colour.
    Solid(Colour),
    /// A gradient.
    Gradient(GradientFill),
    /// A picture's data and media type, with its tiling and its blip's effects.
    Image {
        /// The encoded picture, as its part holds it.
        data: Arc<[u8]>,
        /// The media type.
        mime: String,
        /// The tiling.
        tile: Option<ImageTile>,
        /// Its colour effects and opacity, as a picture's ([`Image::blip_effects`]).
        effects: Option<BlipEffects>,
    },
    /// A pattern in two colours.
    Pattern {
        /// The preset.
        preset: String,
        /// The foreground.
        foreground: Colour,
        /// The background.
        background: Colour,
    },
    /// No fill.
    None,
}

impl Fill {
    /// A solid fill of `hex`, opaque.
    pub fn solid(hex: &str) -> Fill {
        Fill::Solid(Colour::opaque(hex))
    }
}

/// An arrowhead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrowEnd {
    /// Its type.
    pub kind: String,
    /// `sm`, `med` or `lg`.
    pub width: String,
    /// Likewise.
    pub length: String,
}

/// A concrete outline.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    /// Its width, EMU.
    pub width: f64,
    /// A solid or gradient fill.
    pub fill: Option<Fill>,
    /// The preset dash.
    pub dash_style: String,
    /// A custom dash.
    pub custom_dash: Option<Vec<f64>>,
    /// The cap.
    pub line_cap: Option<String>,
    /// The join.
    pub line_join: Option<String>,
    /// How far a mitred corner may reach, in line widths, where stated.
    pub miter_limit: Option<f64>,
    /// The head's arrowhead.
    pub head_end: Option<ArrowEnd>,
    /// The tail's arrowhead.
    pub tail_end: Option<ArrowEnd>,
    /// `cmpd`.
    pub compound: Option<String>,
}

impl Outline {
    /// A solid outline of `width` EMU in `colour`.
    pub fn solid(width: f64, colour: Colour) -> Outline {
        Outline {
            width,
            fill: Some(Fill::Solid(colour)),
            dash_style: "solid".into(),
            custom_dash: None,
            line_cap: None,
            line_join: None,
            miter_limit: None,
            head_end: None,
            tail_end: None,
            compound: None,
        }
    }
}

/// Where an element stands: its offset and extent (EMU), rotation (degrees) and flips.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Transform {
    /// Left.
    pub offset_x: f64,
    /// Top.
    pub offset_y: f64,
    /// Width.
    pub extent_width: f64,
    /// Height.
    pub extent_height: f64,
    /// Rotation, degrees clockwise.
    pub rotation: f64,
    /// Mirrored left to right.
    pub flip_h: bool,
    /// Mirrored top to bottom.
    pub flip_v: bool,
}

impl Transform {
    /// A box at `(x, y)` of `width` by `height`, EMU, unrotated.
    pub fn of(x: f64, y: f64, width: f64, height: f64) -> Transform {
        Transform {
            offset_x: x,
            offset_y: y,
            extent_width: width,
            extent_height: height,
            ..Transform::default()
        }
    }
}

/// One path of a custom geometry: its own coordinate space and its commands.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CustomPath {
    /// The path space's width.
    pub width: f64,
    /// Its height.
    pub height: f64,
    /// SVG-like commands (`M x y L x y C ... Z`).
    pub commands: String,
    /// Whether it says it is not filled (`@fill="none"`).
    pub no_fill: bool,
    /// Whether it says it is not stroked (`@stroke="0"`).
    pub no_stroke: bool,
}

/// A shape's outline (a `rect` preset by default, as an unknown one draws).
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    /// A preset by name, with its adjust values in order.
    Preset {
        /// The preset's name.
        name: String,
        /// Adjust values stated.
        adjust: Vec<(String, f64)>,
    },
    /// Custom paths.
    Custom(Vec<CustomPath>),
}

impl From<&crate::source::Geometry> for Geometry {
    fn from(stated: &crate::source::Geometry) -> Geometry {
        match stated {
            crate::source::Geometry::Preset { name, adjust } => Geometry::Preset {
                name: name.clone(),
                adjust: adjust.clone(),
            },
            crate::source::Geometry::Custom(paths) => Geometry::Custom(
                paths
                    .iter()
                    .map(|p| CustomPath {
                        width: p.width,
                        height: p.height,
                        commands: p.commands.clone(),
                        no_fill: p.no_fill,
                        no_stroke: p.no_stroke,
                    })
                    .collect(),
            ),
        }
    }
}

impl Default for Geometry {
    fn default() -> Self {
        Geometry::preset("rect")
    }
}

impl Geometry {
    /// A preset with no adjust values.
    pub fn preset(name: &str) -> Geometry {
        Geometry::Preset {
            name: name.to_owned(),
            adjust: Vec::new(),
        }
    }
}

/// A run's resolved text outline.
#[derive(Debug, Clone, PartialEq)]
pub struct TextOutline {
    /// Its width, EMU.
    pub width: f64,
    /// Its colour.
    pub colour: Colour,
}

/// A hyperlink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hyperlink {
    /// The target.
    pub url: String,
    /// The tooltip.
    pub tooltip: Option<String>,
}

/// A run's resolved properties.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunProperties {
    /// The size, points.
    pub font_size: Option<f64>,
    /// The Latin face.
    pub font_family: Option<String>,
    /// The East Asian face.
    pub font_family_ea: Option<String>,
    /// The complex-script face.
    pub font_family_cs: Option<String>,
    /// The symbol face (`a:sym`): the face its private-use characters are drawn in
    /// ([`ooxml_text::script::is_private_use`]), and only there.
    pub font_family_sym: Option<String>,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// The underline's style where not single.
    pub underline_style: Option<String>,
    /// Struck through.
    pub strikethrough: bool,
    /// The colour.
    pub colour: Option<Colour>,
    /// The baseline shift, percent of the size; [`Self::raised`] is what is drawn.
    pub baseline: f64,
    /// What each letter gains (`spc`), points; [`Self::letter_spacing`] is what is drawn.
    pub spacing: f64,
    /// Whether it is shown in capitals (`cap`): [`crate::layout::capitals`] makes the letters
    /// drawn of the text typed.
    pub capitals: Capitals,
    /// The run holds the small capitals of a run in them: only the drawn body's do.
    pub small: bool,
    /// The hyperlink.
    pub hyperlink: Option<Hyperlink>,
    /// The text outline.
    pub outline: Option<TextOutline>,
    /// The highlight.
    pub highlight: Option<Colour>,
    /// The language (`lang`): which punctuation may hang past a line's edge.
    pub lang: Option<String>,
    /// The alternative language (`altLang`).
    pub alt_lang: Option<String>,
}

/// A small capital's size, as a share of its run's.
const SMALL_CAPITALS: f64 = 0.8;

impl RunProperties {
    /// The style it asks its face in: bold and italic.
    #[must_use]
    pub fn style(&self) -> ooxml_text::Style {
        ooxml_text::Style::new(self.bold, self.italic)
    }

    /// How far superscript stands above its line's baseline (subscript below: negative), as a
    /// share of the run's size; `None` for a run on it. PowerPoint counts whole percents: 0.4 is
    /// none (`powerpoint/observations/text-superscript.json`: `shift-400`, `shift-600`; decision
    /// text-superscript-2026-12-25).
    #[must_use]
    pub fn raised(&self) -> Option<f64> {
        let percent = self.baseline.round();
        (percent != 0.0).then_some(percent / 100.0)
    }

    /// What `size`, the run's, is set at: of superscript and subscript two thirds, whatever the
    /// shift, not rounded (`text-superscript.json`: `size-10`, `scaled-24@92.5`); of small
    /// capitals four fifths, but not of raised ones as well (`text-caps.json`: `alone-small`,
    /// `raised-30000-36-small`).
    #[must_use]
    pub fn set_size(&self, size: f64) -> f64 {
        match self.raised() {
            None if self.small => size * SMALL_CAPITALS,
            _ => self.line_size(size),
        }
    }

    /// The size, of `size`, its line and its highlight are as high as: what it is set at, but of
    /// small capitals the full size (`text-caps.json`: `alone-small`, `mark-highlight-small`).
    #[must_use]
    pub fn line_size(&self, size: f64) -> f64 {
        match self.raised() {
            Some(_) => size * 2.0 / 3.0,
            None => size,
        }
    }

    /// What each letter gains, px: the spacing as stated, whatever scale an autofit stores, but
    /// of superscript and subscript two thirds and of small capitals four fifths, as of its letters
    /// (`powerpoint/observations/text-spacing.json`: `autofit-50@600`, `baseline-30000@600`).
    #[must_use]
    pub fn letter_spacing(&self) -> f64 {
        self.set_size(self.spacing) * crate::units::PX_PER_PT
    }
}

/// A run of text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextRun {
    /// The text.
    pub text: String,
    /// Its properties.
    pub properties: RunProperties,
}

/// A resolved bullet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bullet {
    /// None.
    None,
    /// A character.
    Char(String),
    /// An automatic number: its scheme and first number.
    AutoNumber {
        /// The scheme.
        scheme: String,
        /// The first number.
        start: i64,
    },
    /// A picture: its data and media type.
    Picture {
        /// The encoded picture, as its part holds it (empty until it is read).
        data: Arc<[u8]>,
        /// Its media type.
        mime: String,
    },
}

/// A paragraph's resolved properties.
#[derive(Debug, Clone, PartialEq)]
pub struct ParagraphProperties {
    /// `l`, `ctr`, `r` or `just`.
    pub alignment: Option<String>,
    /// The line spacing.
    pub line_spacing: Option<Spacing>,
    /// Space before.
    pub space_before: Spacing,
    /// Space after.
    pub space_after: Spacing,
    /// The level.
    pub level: i64,
    /// The bullet.
    pub bullet: Option<Bullet>,
    /// The bullet's face.
    pub bullet_font: Option<String>,
    /// The bullet's colour.
    pub bullet_colour: Option<Colour>,
    /// The bullet's size, 1/1000 percent.
    pub bullet_size_percent: Option<f64>,
    /// The bullet's size, points.
    pub bullet_size_points: Option<f64>,
    /// The left margin, EMU.
    pub margin_left: Option<f64>,
    /// The first line's indent, EMU.
    pub indent: Option<f64>,
    /// Tab stops.
    pub tab_stops: Vec<TabStop>,
    /// `hangingPunct`: punctuation may hang past a line's edge (on where no level states it).
    pub hanging_punct: bool,
}

impl Default for ParagraphProperties {
    fn default() -> Self {
        ParagraphProperties {
            alignment: None,
            line_spacing: None,
            space_before: Spacing::Percent(0.0),
            space_after: Spacing::Percent(0.0),
            level: 0,
            bullet: None,
            bullet_font: None,
            bullet_colour: None,
            bullet_size_percent: None,
            bullet_size_points: None,
            margin_left: None,
            indent: None,
            tab_stops: Vec::new(),
            hanging_punct: true,
        }
    }
}

impl ParagraphProperties {
    /// Properties stating only an alignment.
    pub fn aligned(alignment: &str) -> ParagraphProperties {
        ParagraphProperties {
            alignment: Some(alignment.to_owned()),
            ..ParagraphProperties::default()
        }
    }
}

/// A paragraph.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Paragraph {
    /// Its runs.
    pub runs: Vec<TextRun>,
    /// Its properties.
    pub properties: ParagraphProperties,
    /// The end-of-paragraph run's properties.
    pub end_properties: Option<RunProperties>,
}

/// A body's resolved properties.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyProperties {
    /// `t`, `ctr` or `b`.
    pub anchor: String,
    /// `anchorCtr`: the text centred across the box as a block (where the rules honour it).
    pub anchor_centre: bool,
    /// Left inset, EMU.
    pub margin_left: f64,
    /// Right inset.
    pub margin_right: f64,
    /// Top inset.
    pub margin_top: f64,
    /// Bottom inset.
    pub margin_bottom: f64,
    /// `square` or `none`.
    pub wrap: String,
    /// `noAutofit`, `normAutofit` or `spAutofit`.
    pub auto_fit: String,
    /// The font scale.
    pub font_scale: f64,
    /// The line-spacing reduction.
    pub line_reduction: f64,
    /// Columns.
    pub columns: i64,
    /// The gap between columns, EMU.
    pub column_spacing: f64,
    /// The text direction.
    pub vert: String,
    /// Rotation, degrees.
    pub rotation: f64,
    /// The default tab size, EMU.
    pub default_tab_size: f64,
}

impl Default for BodyProperties {
    fn default() -> Self {
        BodyProperties {
            anchor: "t".into(),
            anchor_centre: false,
            margin_left: 91_440.0,
            margin_right: 91_440.0,
            margin_top: 45_720.0,
            margin_bottom: 45_720.0,
            wrap: "square".into(),
            auto_fit: "noAutofit".into(),
            font_scale: 1.0,
            line_reduction: 0.0,
            columns: 1,
            column_spacing: 0.0,
            vert: "horz".into(),
            rotation: 0.0,
            default_tab_size: 914_400.0,
        }
    }
}

/// A resolved text body.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextBody {
    /// Its paragraphs.
    pub paragraphs: Vec<Paragraph>,
    /// Its body properties.
    pub properties: BodyProperties,
}

/// A shadow cast outside the shape.
#[derive(Debug, Clone, PartialEq)]
pub struct OuterShadow {
    /// The blur radius, EMU.
    pub blur_radius: f64,
    /// The distance, EMU.
    pub distance: f64,
    /// The direction, degrees.
    pub direction: f64,
    /// The colour.
    pub colour: Colour,
    /// The alignment.
    pub alignment: String,
    /// Whether it turns with the shape.
    pub rotate_with_shape: bool,
}

/// A shadow cast inside the shape.
#[derive(Debug, Clone, PartialEq)]
pub struct InnerShadow {
    /// The blur radius, EMU.
    pub blur_radius: f64,
    /// The distance, EMU.
    pub distance: f64,
    /// The direction, degrees.
    pub direction: f64,
    /// The colour.
    pub colour: Colour,
}

/// A glow.
#[derive(Debug, Clone, PartialEq)]
pub struct Glow {
    /// The radius, EMU.
    pub radius: f64,
    /// The colour.
    pub colour: Colour,
}

/// A shape's effects.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Effects {
    /// `a:outerShdw`.
    pub outer_shadow: Option<OuterShadow>,
    /// `a:innerShdw`.
    pub inner_shadow: Option<InnerShadow>,
    /// `a:glow`.
    pub glow: Option<Glow>,
    /// `a:softEdge`'s radius, EMU.
    pub soft_edge: Option<f64>,
}

/// A shape's 3-D as a front view draws it: its top bevel lit by its scene.
#[derive(Debug, Clone, PartialEq)]
pub struct ThreeD {
    /// `a:camera@prst`.
    pub camera: String,
    /// `a:lightRig@rig`.
    pub rig: String,
    /// The rig's turn about the view, degrees.
    pub revolution: f64,
    /// `prstMaterial`.
    pub material: String,
    /// The top bevel: width and height in EMU, and its preset profile.
    pub bevel: Option<(f64, f64, String)>,
    /// The contour: its width in EMU and colour.
    pub contour: Option<(f64, Colour)>,
}

/// A picture's colour effects (`a:blip`'s children).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlipEffects {
    /// `a:grayscl`.
    pub grayscale: bool,
    /// `a:biLevel`'s threshold, 0-1.
    pub bi_level: Option<f64>,
    /// `a:blur`: its radius (EMU) and whether it grows the bounds.
    pub blur: Option<(f64, bool)>,
    /// `a:lum`: brightness and contrast, 0-1.
    pub lum: Option<(f64, f64)>,
    /// `a:duotone`'s two colours.
    pub duotone: Option<(Colour, Colour)>,
    /// `a:clrChange`: the colour from and the colour to.
    pub clr_change: Option<(Colour, Colour)>,
    /// `a:alphaModFix`, 0-1.
    pub alpha: Option<f64>,
}

impl BlipEffects {
    /// Whether the effects let what is beneath show through: `a:alphaModFix` below 1.
    pub fn see_through(&self) -> bool {
        self.alpha.is_some_and(|alpha| alpha < 1.0)
    }
}

/// Insets as fractions of a box: `a:srcRect`, `a:fillRect`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Insets {
    /// From the left.
    pub left: f64,
    /// From the top.
    pub top: f64,
    /// From the right.
    pub right: f64,
    /// From the bottom.
    pub bottom: f64,
}

impl Insets {
    /// Whether any side is inset.
    pub fn any(&self) -> bool {
        self.left != 0.0 || self.top != 0.0 || self.right != 0.0 || self.bottom != 0.0
    }
}

/// A custom geometry's text rectangle as written, with what evaluates it: its adjustments
/// and guides, and `a:rect`'s four guide names or literals.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextRect {
    /// `a:avLst` as `(name, formula)`.
    pub adjustments: Vec<(String, String)>,
    /// `a:gdLst` as `(name, formula)`.
    pub guides: Vec<(String, String)>,
    /// `l`, `t`, `r`, `b`.
    pub rect: [String; 4],
}

/// What addresses an element and what it says about itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meta {
    /// Its alternative text.
    pub alt_text: Option<String>,
    /// Its hyperlink.
    pub hyperlink: Option<Hyperlink>,
    /// Its id, for an editor.
    pub element_id: Option<String>,
    /// Its position in its tree, for an editor.
    pub element_path: Option<String>,
}

/// A shape.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shape {
    /// Where it stands.
    pub transform: Transform,
    /// Its outline geometry.
    pub geometry: Geometry,
    /// Its fill.
    pub fill: Option<Fill>,
    /// Its outline.
    pub outline: Option<Outline>,
    /// Its text.
    pub text: Option<TextBody>,
    /// The box its text is laid out in where not its own (SmartArt's `dsp:txXfrm`).
    pub text_transform: Option<Transform>,
    /// A custom geometry's text rectangle.
    pub text_rect: Option<TextRect>,
    /// Its effects.
    pub effects: Option<Effects>,
    /// Its 3-D.
    pub three_d: Option<ThreeD>,
    /// What addresses it.
    pub meta: Meta,
}

/// A connector.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Connector {
    /// Where it stands.
    pub transform: Transform,
    /// Its geometry.
    pub geometry: Geometry,
    /// Its outline.
    pub outline: Option<Outline>,
    /// Its effects.
    pub effects: Option<Effects>,
    /// What addresses it.
    pub meta: Meta,
}

/// A picture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Image {
    /// Where it stands.
    pub transform: Transform,
    /// The encoded picture, as its part holds it.
    pub data: Arc<[u8]>,
    /// Its media type.
    pub mime: String,
    /// Its effects.
    pub effects: Option<Effects>,
    /// Its colour effects.
    pub blip_effects: Option<BlipEffects>,
    /// Its 3-D.
    pub three_d: Option<ThreeD>,
    /// `a:srcRect`.
    pub src_rect: Option<Insets>,
    /// `a:stretch/a:fillRect`.
    pub stretch: Option<Insets>,
    /// `a:tile`.
    pub tile: Option<ImageTile>,
    /// The frame's geometry.
    pub geometry: Option<Geometry>,
    /// The frame's outline.
    pub outline: Option<Outline>,
    /// What addresses it.
    pub meta: Meta,
}

/// A side of a table cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellSide {
    /// Top.
    Top,
    /// Bottom.
    Bottom,
    /// Left.
    Left,
    /// Right.
    Right,
}

/// A line along a part of a merged cell's side.
#[derive(Debug, Clone, PartialEq)]
pub struct PartBorder {
    /// The side.
    pub side: CellSide,
    /// The grid column it lies along (of a left or right side the row).
    pub at: usize,
    /// The line.
    pub line: Outline,
}

/// A table cell's borders.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CellBorders {
    /// Top.
    pub top: Option<Outline>,
    /// Bottom.
    pub bottom: Option<Outline>,
    /// Left.
    pub left: Option<Outline>,
    /// Right.
    pub right: Option<Outline>,
    /// The sides that have a line for each part of their length instead.
    pub parts: Vec<PartBorder>,
}

/// A table cell.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCell {
    /// Its text.
    pub text: Option<TextBody>,
    /// Its fill.
    pub fill: Option<Fill>,
    /// Its borders.
    pub borders: Option<CellBorders>,
    /// Columns spanned.
    pub grid_span: i64,
    /// Rows spanned.
    pub row_span: i64,
    /// Covered by a cell to its left.
    pub h_merge: bool,
    /// Covered by a cell above.
    pub v_merge: bool,
}

impl Default for TableCell {
    fn default() -> Self {
        TableCell {
            text: None,
            fill: None,
            borders: None,
            grid_span: 1,
            row_span: 1,
            h_merge: false,
            v_merge: false,
        }
    }
}

/// A table row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableRow {
    /// Its height, EMU (a minimum).
    pub height: f64,
    /// Its cells.
    pub cells: Vec<TableCell>,
}

/// A table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    /// Where it stands.
    pub transform: Transform,
    /// Its rows.
    pub rows: Vec<TableRow>,
    /// Its columns' widths, EMU.
    pub columns: Vec<f64>,
    /// The style's background under the cells.
    pub background: Option<Fill>,
    /// The table's effects.
    pub effects: Option<Effects>,
    /// What addresses it.
    pub meta: Meta,
}

impl Table {
    /// The width, EMU, of a cell at `column` (from 0) spanning `span` columns: theirs added up,
    /// however unequal (`powerpoint/observations/table-row-heights.json`: `merged-*`).
    #[must_use]
    pub fn cell_width(&self, column: usize, span: i64) -> f64 {
        let span = usize::try_from(span).unwrap_or(1).max(1);
        self.columns.iter().skip(column).take(span).sum()
    }
}

/// A group: children mapped from its child space onto its box.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Group {
    /// Its box.
    pub transform: Transform,
    /// Its children's space.
    pub child_transform: Transform,
    /// Its children.
    pub children: Vec<Element>,
    /// Effects of its members together (`a:grpSpPr`'s).
    pub effects: Option<Effects>,
    /// What addresses it.
    pub meta: Meta,
}

/// A drawable element.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    /// A shape (boxed: its text body makes it much the largest).
    Shape(Box<Shape>),
    /// A connector (boxed likewise).
    Connector(Box<Connector>),
    /// A picture.
    Image(Box<Image>),
    /// A table.
    Table(Box<Table>),
    /// A group (boxed likewise).
    Group(Box<Group>),
}
