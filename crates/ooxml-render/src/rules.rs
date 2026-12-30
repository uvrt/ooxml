//! Owns: how one application draws -- Word's and PowerPoint's drawing rules as data
//! (ooxml-common's `drawingml.rules.DrawingRules`, less the colour rules, which resolution
//! applies before anything reaches the painter). Each field's measurement is documented
//! where ooxml-common keeps it.
//!
//! Must not: draw, or hold any rule as code that branches on an application's name.

use crate::bevel::Bevels;
use ooxml_drawingml::layout::{
    AnchorRoom, AutoNumbers, Autofit, BlankParagraphs, ColumnFlow, FirstLine, Justify, LayoutRules, LineHeights,
    TabAdvance, Unwrapped, WordArtVert,
};
use ooxml_drawingml::source::UnstatedPatternColours;
use ooxml_fonts::FallbackOrder;
use ooxml_fonts::KerningSource;
use ooxml_text::WordBreaks;

/// How a gradient is laid over its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gradients {
    /// PowerPoint's (observations `shape-effects-2026-12-24` and `line-gradient-2026-12-25`): Word's
    /// geometry and stops, their opacity kept, over the box around the paths that are painted;
    /// one held to the page over the upright box the turned shape takes there.
    Painted,
    /// Word's measured geometry, over the shape's own box.
    Office,
}

/// Where a line's arrowheads point, and which open paths have them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnds {
    /// Along the path's end tangent, on a path of one open piece (Word's, as docx2svg measured it;
    /// its page painter draws them). A connector of its charts keeps markers of one size, which is
    /// unmeasured.
    Tangent,
    /// Along the chord from where the path comes within the head's reach of its tip, on every open
    /// path of a shape or a connector (PowerPoint's, observation `line-gradient-2026-12-25`).
    Chord,
}

/// How a shape's shadow and soft edge are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectShapes {
    /// A shadow's blur of half its radius; a soft edge half gone at the outline; both on the
    /// shape's text too; a shadow always turning with its shape (as docx2svg draws them:
    /// unmeasured in Word).
    HalfRadius,
    /// PowerPoint's (observation `shape-effects-2026-12-24`): a shadow's blur of a third of
    /// its radius, its direction kept to the page where `rotWithShape` is off; a soft edge gone
    /// at the outline and whole two radii in; neither on the text of a filled shape.
    ThirdRadius,
}

/// What of a group's children grows with a group scaled alike both ways (one stretched is
/// always drawn as [`Self::Boxes`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupScale {
    /// Everything but the text: the group's element is scaled (Word's: unmeasured).
    Everything,
    /// Their boxes alone (observation `line-join-2026-12-25`): lines, dashes, arrowheads,
    /// shadows, soft edges and a pattern's cells keep the size they state.
    Boxes,
}

/// Where a pattern fill's cell is anchored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternPhase {
    /// The shape's corner.
    Shape,
    /// The page's corner, square to the page.
    Page,
}

/// What a custom path's parts that lie over one another are filled with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomPathOverlaps {
    /// The fill, unless they run in opposite directions (SVG's `nonzero`).
    Filled,
    /// Nothing where two of them cover, whichever way they run (SVG's `evenodd`): PowerPoint's,
    /// measured (`powerpoint/observations/freeform-paths.json`).
    Holes,
}

/// How bold text in a face with no bold cut is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntheticBold {
    /// Asked for as bold, or as the face's own weight.
    Ask,
    /// The upright outline stroked in the text's colour ([`ooxml_fonts::CutName::thickened`]).
    Stroke,
}

/// One application's drawing rules.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawingRules {
    /// The application's name.
    pub name: &'static str,
    /// Gradients.
    pub gradients: Gradients,
    /// Shadows and soft edges.
    pub effects: EffectShapes,
    /// What grows with a scaled group.
    pub group_scale: GroupScale,
    /// Arrowheads.
    pub line_ends: LineEnds,
    /// How far a mitred corner that states no limit reaches, in line widths, before it is cut
    /// off; a stated limit is followed too (`None`: neither is, SVG's own 4).
    pub miter_limit: Option<f64>,
    /// The preset shapes whose corners are mitred where the line says round, or says nothing.
    pub mitred_presets: &'static [&'static str],
    /// A pattern's cell registration.
    pub pattern_phase: PatternPhase,
    /// What a pattern fill that states no foreground or background colour is.
    pub unstated_pattern_colours: UnstatedPatternColours,
    /// How far inside its text rectangle a shape lays its text, as a fraction of its
    /// outline's width.
    pub text_outline_inset: f64,
    /// Custom paths' overlapping parts.
    pub custom_path_overlaps: CustomPathOverlaps,
    /// The resolution a run's glyphs are drawn on, dots an inch.
    pub text_size_grid: Option<u32>,
    /// Autofit.
    pub autofit: Autofit,
    /// Which kern pairs a line is laid out with.
    pub kerning: KerningSource,
    /// Synthetic bold.
    pub synthetic_bold: SyntheticBold,
    /// Blank paragraphs.
    pub blank_paragraphs: BlankParagraphs,
    /// How a body of more than one column fills them.
    pub columns: ColumnFlow,
    /// How a `wordArtVert` body stands.
    pub word_art_vert: WordArtVert,
    /// How automatic numbers are counted and written.
    pub auto_numbers: AutoNumbers,
    /// How a face name is answered: what its text is measured with and drawn in.
    pub face_names: FaceNames,
    /// How much wider bold text is laid out in a face with no bold cut.
    pub bold_without_cut: BoldWithoutCut,
    /// Where a character the run's face lacks is measured from: the application's measured
    /// per-glyph fallback, its complex-script characters from the run's complex-script face
    /// (`None`: the face's default width, complex-script characters from the Latin face).
    pub glyph_fallback: Option<FallbackOrder>,
    /// Where a paragraph's first line starts.
    pub first_line: FirstLine,
    /// Where a line may end inside a word.
    pub word_breaks: WordBreaks,
    /// Where a line of text that does not wrap ends.
    pub unwrapped: Unwrapped,
    /// How high a paragraph's lines are, and where their baselines stand.
    pub line_heights: LineHeights,
    /// How far a tab advances in wrapping.
    pub tabs: TabAdvance,
    /// Whether punctuation may hang past a line's edge (`hangingPunct`, by the run's language).
    pub hanging_punctuation: bool,
    /// Whether `anchorCtr` centres the text across the box as a block.
    pub anchor_centre: bool,
    /// The room a body anchored `ctr` is centred in.
    pub anchor_room: AnchorRoom,
    /// Whether justified paragraphs are spread, and where a justified body stands.
    pub justify: Justify,
    /// How a shape's 3-D is drawn from the front (`None`: drawn flat).
    pub bevels: Option<&'static Bevels>,
    /// Which spans are drawn with each glyph at the layout's advance.
    pub glyph_positions: GlyphPositions,
    /// Whether text says it takes no ligatures (`text::ligatures`).
    pub no_ligatures: bool,
}

/// Which text spans are drawn with each glyph at the advance the layout measured (an `x` for
/// every character), not at the drawn face's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphPositions {
    /// None: each span flows in the face it is drawn in.
    Never,
    /// Plain Latin text in a face the drawing holds no copy of, laid out with that face's own
    /// measured table and drawn in another face with other advances: not underlined or struck
    /// through (a decoration is drawn per positioned glyph), not a face whose substitute is
    /// measured to its very advances (Calibri, Arial), and not a face measured by a stand-in's
    /// table. And every symbol another face draws than the one it was measured in, centred on
    /// its advance (`text::symbols`, decision symbol-widths-2026-12-29).
    AbsentFaces,
}

/// How a face name is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceNames {
    /// ooxml-common's rule: a weight peels to its family's substitution row, a family with
    /// none is measured at a fixed share of the em a character, and drawn as its stack falls.
    Rows,
    /// PowerPoint's: one answer for the measure and the drawing ([`ooxml_fonts::FaceResolver`]).
    Resolved,
}

/// How much wider bold text is laid out in a face with no bold cut (its advances are the
/// upright's).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoldWithoutCut {
    /// ooxml-common's rule: a Latin character with no table, or from a fallback face with no
    /// bold cut, 5 % wider (a Latin character of a measured face with no bold cut at its
    /// upright advance); an East Asian character 0.125 pt wider from 16 pt.
    Legacy,
    /// Measured: where [`Legacy`](Self::Legacy) widens a Latin character 5 %, `latin_ratio`
    /// times its upright advance (a measured face with no bold cut stays at its upright
    /// advance, as measured); an East Asian character `east_asian_pt` wider from
    /// `east_asian_from_pt`.
    Measured {
        /// A Latin character's advance over its upright's.
        latin_ratio: f64,
        /// Points an East Asian character widens.
        east_asian_pt: f64,
        /// The size, points, an East Asian character widens from.
        east_asian_from_pt: f64,
    },
}

impl BoldWithoutCut {
    /// A Latin character's advance over its upright's, the points an East Asian character
    /// widens, and the size it widens from.
    pub const fn widening(self) -> (f64, f64, f64) {
        match self {
            BoldWithoutCut::Legacy => (1.05, 0.125, 16.0),
            BoldWithoutCut::Measured {
                latin_ratio,
                east_asian_pt,
                east_asian_from_pt,
            } => (latin_ratio, east_asian_pt, east_asian_from_pt),
        }
    }
}

impl DrawingRules {
    /// The rules text is laid out by.
    pub fn layout(&self) -> LayoutRules {
        LayoutRules {
            autofit: self.autofit,
            blank_paragraphs: self.blank_paragraphs,
            columns: self.columns,
            word_art_vert: self.word_art_vert,
            auto_numbers: self.auto_numbers,
            first_line: self.first_line,
            word_breaks: self.word_breaks,
            unwrapped: self.unwrapped,
            line_heights: self.line_heights,
            tabs: self.tabs,
            hanging_punctuation: self.hanging_punctuation,
            anchor_centre: self.anchor_centre,
            anchor_room: self.anchor_room,
            justify: self.justify,
        }
    }
}

/// The presets PowerPoint mitres whatever their line states but a bevel.
const MITRED_PRESETS: &[&str] = &[
    "bentUpArrow",
    "chevron",
    "cube",
    "downArrow",
    "ellipseRibbon",
    "ellipseRibbon2",
    "leftArrowCallout",
    "leftRightArrowCallout",
    "leftUpArrow",
    "mathEqual",
    "mathMinus",
    "mathMultiply",
    "mathNotEqual",
    "mathPlus",
    "moon",
    "notchedRightArrow",
    "plus",
    "quadArrowCallout",
    "rightArrow",
    "star10",
    "star12",
    "star16",
    "star24",
    "star32",
    "star4",
    "star5",
    "star8",
    "stripedRightArrow",
    "upArrow",
    "upDownArrow",
    "upDownArrowCallout",
];

/// PowerPoint, as pptx2svg reproduces it.
pub const POWERPOINT: DrawingRules = DrawingRules {
    name: "powerpoint",
    gradients: Gradients::Painted,
    effects: EffectShapes::ThirdRadius,
    group_scale: GroupScale::Boxes,
    line_ends: LineEnds::Chord,
    // Measured (line-join-2026-12-25; observations/line-join.json): 7.6 is mitred, 9 is not.
    miter_limit: Some(8.0),
    // Measured likewise over all 187 presets: these are drawn alike with a round join, none and a
    // mitred one (rightArrow is, leftArrow is not); the same outline as a freeform is not one.
    mitred_presets: MITRED_PRESETS,
    pattern_phase: PatternPhase::Shape,
    unstated_pattern_colours: UnstatedPatternColours::BlackOnWhite,
    text_outline_inset: 0.0,
    custom_path_overlaps: CustomPathOverlaps::Holes,
    text_size_grid: None,
    autofit: Autofit::Stored,
    kerning: KerningSource::POWERPOINT,
    synthetic_bold: SyntheticBold::Stroke,
    blank_paragraphs: BlankParagraphs::Text,
    columns: ColumnFlow::Balanced,
    word_art_vert: WordArtVert::Stacked,
    auto_numbers: AutoNumbers::PowerPoint,
    // Measured (missing-face-calibri-2026-12-02; crates/ooxml-oracle/powerpoint/observations/
    // text-pitch.json, text-pitch-arial-theme.json): PowerPoint draws a family it does not have
    // (Inter, Inter SemiBold, "Nosuchface Probe") in Calibri, under a Calibri or an Arial theme;
    // a face it downloads from Office's cloud catalog it draws in that face (DM Sans, Poppins in
    // its PDF export), measured with the table probes/cloud_fonts_probe.py's faces give.
    // Measured (named-weights-2026-12-03; observations/named-weights.json): PowerPoint draws a
    // weight's GDI family in that cut (Calibri Light 317.88 pt, not Calibri's 323.19), and a full
    // name that is no GDI family ("DM Sans Bold") in the family's upright.
    face_names: FaceNames::Resolved,
    // Measured (synthetic-bold-2026-12-03; observations/synthetic-bold.json): bold in a Latin
    // face with no bold cut (Calibri Light, Anton, Lobster... at 10 to 44 pt) lays out 1.0013
    // times as wide as upright on the mean (1.000 to 1.0057), not 5 % wider. A Japanese or
    // Simplified Chinese face with no bold cut (MS Gothic, SimSun, SimHei...) 0.125 pt a
    // character wider from 16 pt, none at 15 pt; a Korean or Traditional Chinese one (Batang,
    // Gulim, PMingLiU) not at all, which this rule does not tell apart yet (the tables carry
    // no code pages).
    bold_without_cut: BoldWithoutCut::Measured {
        latin_ratio: 1.0013,
        east_asian_pt: 0.125,
        east_asian_from_pt: 16.0,
    },
    // powerpoint/observations/glyph-fallback.json
    glyph_fallback: Some(ooxml_fonts::fallback::POWERPOINT),
    // Measured (crates/ooxml-oracle/powerpoint/observations/paragraph-indents.json): with no
    // bullet the first line starts at marL + indent (not left of the box); with one at marL.
    first_line: FirstLine::Indented,
    // Measured (observations/line-breaks.json): a line may end after - U+00AD U+2013 U+2014
    // inside a word.
    word_breaks: WordBreaks::PowerPoint,
    // Measured (observations/windows/breaks.json, `unwrapped`): a line a break.
    unwrapped: Unwrapped::AtBreaks,
    // Measured (observations/text-line-count.json, `heights`; text-baselines.json): each line by
    // its largest text, its baseline by the faces on it.
    line_heights: LineHeights::Own,
    // Measured (observations/paragraph-indents.json): a tab advances to the next stop, and
    // on a first line in the hang to the margin first.
    tabs: TabAdvance::Stops,
    // Measured (observations/hanging-punct.json): with `hangingPunct` on (its default), closing
    // punctuation hangs past the edge by the run's language (Korean, Chinese, Japanese).
    hanging_punctuation: true,
    // Measured (observations/text-anchorctr-horizontal.json, text-wordartvert-anchors.json):
    // with `anchorCtr` the lines are laid out as without it, then moved as a block as wide as
    // the widest line to the middle of the inset box across the lines (along them for
    // vertical text: the box is turned); a stacked body's columns to its middle top to bottom.
    anchor_centre: true,
    // Measured (observations/text-anchor-insets.json): `ctr` centres between the insets.
    anchor_room: AnchorRoom::Insets,
    // Measured (justify-just-2026-12-09, justify-dist-2026-12-09, justify-anchor-2026-12-09;
    // observations/text-justify.json): `just` spreads a line's spaces (else an East Asian
    // line's gaps), `dist` its spaces up to half an em and then every gap, after the line's
    // last tab; `bodyPr@anchor` `just` and `dist` stand at the bottom.
    justify: Justify::Measured,
    // Measured (bevel-front-2026-12-08; powerpoint/observations/bevel-front.json): see
    // `crate::bevel::POWERPOINT`.
    bevels: Some(&crate::bevel::POWERPOINT),
    // Decision glyph-positions-absent-faces-2026-12-15 (no measurement of its own: the
    // advances are PowerPoint's measured widths, the tables the layout used): a face the
    // drawing lacks is drawn where PowerPoint draws it, not at its substitute's advances.
    glyph_positions: GlyphPositions::AbsentFaces,
    // Measured (observations/text-ligatures.json): letters are drawn apart in every face.
    no_ligatures: true,
};

/// Word, as docx2svg measured it.
pub const WORD: DrawingRules = DrawingRules {
    name: "word",
    gradients: Gradients::Office,
    effects: EffectShapes::HalfRadius,
    group_scale: GroupScale::Everything,
    line_ends: LineEnds::Tangent,
    // Unmeasured in Word: as today.
    miter_limit: None,
    mitred_presets: &[],
    pattern_phase: PatternPhase::Page,
    unstated_pattern_colours: UnstatedPatternColours::NotStated,
    text_outline_inset: 0.5,
    custom_path_overlaps: CustomPathOverlaps::Filled,
    text_size_grid: Some(300),
    autofit: Autofit::Fit,
    kerning: KerningSource::WORD,
    synthetic_bold: SyntheticBold::Ask,
    blank_paragraphs: BlankParagraphs::Empty,
    columns: ColumnFlow::Paragraphs,
    word_art_vert: WordArtVert::Turned,
    auto_numbers: AutoNumbers::Legacy,
    // Unmeasured: what Word draws a missing family's text in is not measured here; this keeps
    // ooxml-common's heuristic (an open item for the Word fidelity lane).
    // A weight's name peels to its family's table, as before (unmeasured too).
    face_names: FaceNames::Rows,
    // Unmeasured in Word: kept as today.
    bold_without_cut: BoldWithoutCut::Legacy,
    // Unmeasured for Word's DrawingML text (text boxes, shapes): kept as today for
    // byte-equality; Word's body text falls back by `ooxml_fonts::fallback::WORD`.
    glyph_fallback: None,
    // Unmeasured: Word's DrawingML text (text boxes, shapes) is kept as today for
    // byte-equality -- every line at the margin, words whole -- not as Word's behaviour (its
    // own text engine breaks after hyphens). Open item: measure through the Word oracle.
    first_line: FirstLine::Margin,
    word_breaks: WordBreaks::Nowhere,
    // Unmeasured in Word: kept as today (byte-equality).
    unwrapped: Unwrapped::OneLine,
    // Unmeasured in Word: kept as today (byte-equality).
    line_heights: LineHeights::Paragraph,
    tabs: TabAdvance::Glyph,
    // Unmeasured for Word's DrawingML text: kept as today (nothing hangs).
    hanging_punctuation: false,
    // Unmeasured in Word: `anchorCtr` read but not honoured, as today (byte-equality).
    anchor_centre: false,
    // Unmeasured in Word (SmartArt's text is all that reaches this layout): kept as today.
    anchor_room: AnchorRoom::Box,
    // Word's DrawingML text is kept ragged, as today (byte-equality); Word's body text is
    // justified by ooxml-word-layout.
    justify: Justify::Ragged,
    // Unmeasured in Word: its reader skips `a:scene3d` and `a:sp3d`; drawn flat, as today.
    bevels: None,
    // Word's DrawingML text flows as today (byte-equality); the defect is not shown there.
    glyph_positions: GlyphPositions::Never,
    // Unmeasured for Word's charts and SmartArt: as today.
    no_ligatures: false,
};
