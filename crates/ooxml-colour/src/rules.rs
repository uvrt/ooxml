//! Owns: how one application applies a colour's transforms and turns the result into levels
//! ([`ColourRules`]): PowerPoint's ([`POWERPOINT`], the default) and Word's ([`WORD`]), each
//! measured against its own application (ooxml-common's `drawingml/color.py` holds the
//! measurements: pptx2svg's 3,108-swatch colour probe and docx2svg's 54-swatch DrawingML
//! probe).
//!
//! Must not: hold the arithmetic (`crate::transform`) or anything an application was not
//! measured to do.

use crate::source::TransformKind;

/// How a channel computed on 0-255 becomes the level drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// The nearest level, a tie to the even one (PowerPoint's).
    HalfEven,
    /// The nearest level, a tie to the lower one, with a 1e-9 tolerance either side of an
    /// exact half (Word's, measured: 127.5 is 127).
    HalfDown,
}

impl Rounding {
    /// `value` (a channel on 0-255) as a level, before clamping.
    pub fn level(self, value: f64) -> f64 {
        match self {
            Rounding::HalfEven => value.round_ties_even(),
            Rounding::HalfDown => (value - 0.5 - 1e-9).ceil(),
        }
    }
}

/// Luma weights of the sRGB channels for `gray`.
pub type Luma = [f64; 3];

/// Rec. 601's weights.
pub const REC_601: Luma = [0.299, 0.587, 0.114];
/// Rec. 709's weights.
pub const REC_709: Luma = [0.2126, 0.7152, 0.0722];

/// How one application applies a colour's transforms (in document order, on channels
/// clamped to 0-1 between steps) and rounds the result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColourRules {
    /// The application's name (`powerpoint`, `word`).
    pub name: &'static str,
    /// How a channel becomes a level.
    pub rounding: Rounding,
    /// The quantum the channels are kept in between steps, as linear-light fractions
    /// (100000: an `a:scrgbClr`'s percentages), or `None` to keep them unrounded.
    pub precision: Option<u32>,
    /// The transform kinds applied; any other is passed over.
    pub transforms: &'static [TransformKind],
    /// The luma weights for `gray`.
    pub luma: Luma,
    /// Whether `satMod` and `satOff` may take the saturation below 0.
    pub negative_saturation: bool,
    /// Whether a grey given a saturation is drawn as PowerPoint draws it (red at hue 0, its
    /// blue channel extrapolated).
    pub achromatic_extrapolates: bool,
    /// What a theme style's `phClr` transforms start from.
    pub style_base: StyleBase,
}

/// What a theme style's `phClr` transforms start from: the style reference's own colour
/// (`a:fillRef`'s `808080 lumMod 50%`), rounded to levels or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleBase {
    /// The reference's colour as levels (ooxml-common 0.3.10's, kept for Word, unmeasured).
    Levels,
    /// The reference's colour unrounded, its transforms and the style's one sequence on
    /// channels (PowerPoint's, measured: `808080 lumMod 50% lumOff 10%` under a background
    /// style's `phClr lumMod 25% lumOff 20%` is 73,73,73, not the 74 its levels give;
    /// crates/ooxml-oracle/powerpoint/observations/resolver-gaps-fills.json, decision
    /// fill-ref-1001-rounding-2026-12-02).
    Unrounded,
}

impl ColourRules {
    /// Whether these rules apply transforms of `kind`.
    pub fn applies(&self, kind: TransformKind) -> bool {
        self.transforms.contains(&kind)
    }
}

/// The transforms Word's probe measured, and so the ones [`WORD`] applies.
pub const WORD_TRANSFORMS: &[TransformKind] = &[
    TransformKind::LumMod,
    TransformKind::LumOff,
    TransformKind::SatMod,
    TransformKind::SatOff,
    TransformKind::HueMod,
    TransformKind::HueOff,
    TransformKind::Comp,
    TransformKind::Tint,
    TransformKind::Shade,
    TransformKind::Inv,
    TransformKind::Gray,
    TransformKind::Alpha,
];

/// PowerPoint's, measured: Word's and `gamma`, `invGamma`, `alphaMod`, `alphaOff`.
pub const POWERPOINT_TRANSFORMS: &[TransformKind] = &[
    TransformKind::LumMod,
    TransformKind::LumOff,
    TransformKind::SatMod,
    TransformKind::SatOff,
    TransformKind::HueMod,
    TransformKind::HueOff,
    TransformKind::Comp,
    TransformKind::Tint,
    TransformKind::Shade,
    TransformKind::Inv,
    TransformKind::Gray,
    TransformKind::Alpha,
    TransformKind::Gamma,
    TransformKind::InvGamma,
    TransformKind::AlphaMod,
    TransformKind::AlphaOff,
];

/// PowerPoint, as pptx2svg's colour probe measured it. The default.
pub const POWERPOINT: ColourRules = ColourRules {
    name: "powerpoint",
    rounding: Rounding::HalfEven,
    precision: Some(100_000),
    transforms: POWERPOINT_TRANSFORMS,
    luma: REC_709,
    negative_saturation: true,
    achromatic_extrapolates: true,
    style_base: StyleBase::Unrounded,
};

/// Word, as docx2svg measured it: every transform in document order on unrounded channels,
/// the result rounded a half down.
pub const WORD: ColourRules = ColourRules {
    name: "word",
    rounding: Rounding::HalfDown,
    precision: None,
    transforms: WORD_TRANSFORMS,
    luma: REC_601,
    negative_saturation: false,
    achromatic_extrapolates: false,
    style_base: StyleBase::Levels,
};

impl Default for ColourRules {
    fn default() -> ColourRules {
        POWERPOINT
    }
}
