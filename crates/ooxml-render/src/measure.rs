//! Owns: the default text measure text is laid out with ([`TableMeasurer`], adapting the
//! fonts layer to the text engine's [`DrawingMeasure`] port: ooxml-common's
//! `text.measure.DefaultTextMeasurer`), which
//! measures from the tables a document's faces give in the application's lookup order
//! ([`FaceTables`], `ooxml_fonts::layered_tables`), else the Office tables `ooxml-fonts`
//! holds, East Asian characters from the
//! run's East Asian face, kerned from the table the application's [`KerningSource`] names.
//!
//! Must not: read a font file, or break lines (the text layout does).

use ooxml_fonts::substitutes::family_key;
use ooxml_fonts::{
    covers, fallback_script, office_metrics_for, office_own_face, script_advance, FallbackOrder, FallbackScript,
    KerningSource, OfficeFace, ScriptAdvance, Slot,
};
use ooxml_text::script::is_cjk;
use ooxml_text::{DrawingMeasure, Faces};
use std::collections::HashMap;
use std::sync::Arc;

use crate::rules::{DrawingRules, MissingFace};
use ooxml_drawingml::units::PX_PER_PT;
/// A face's line box, in ems, whatever the face (`DEFAULT_LINE_HEIGHT_RATIO`).
pub const DEFAULT_LINE_HEIGHT_RATIO: f64 = 1.2;
/// The first baseline's depth, in ems, with no measured face.
pub const DEFAULT_ASCENDER_RATIO: f64 = 1.0;
const BOLD_FACTOR: f64 = 1.05;
const EAST_ASIAN_SYNTHETIC_BOLD_PT: f64 = 0.125;
const EAST_ASIAN_SYNTHETIC_BOLD_FROM_PT: f64 = 16.0;
const NARROW_CHARS: &str = " !,.:;ijl1|'()[]{}";

/// Measure tables by family key, ahead of the Office tables: what a document's faces give
/// (`ooxml_fonts::layered_tables`).
pub type FaceTables = Arc<HashMap<String, Arc<OfficeFace>>>;

/// The measure from the Office tables, kerning from the table `kerning` names.
#[derive(Debug, Clone)]
pub struct TableMeasurer {
    /// Which kern pairs are charged.
    pub kerning: KerningSource,
    /// The tables a document's faces give, ahead of the Office tables (`None`: none).
    pub tables: Option<FaceTables>,
    /// How a family no table is found for is measured.
    pub missing_face: MissingFace,
    /// The application's per-glyph fallback (`None`: a character the face lacks is measured at
    /// the face's default width).
    pub glyph_fallback: Option<FallbackOrder>,
}

impl TableMeasurer {
    /// The measure for an application's kern pairs, from the Office tables alone; a family
    /// with no table measured by [`MissingFace::Heuristic`].
    pub const fn new(kerning: KerningSource) -> Self {
        TableMeasurer {
            kerning,
            tables: None,
            missing_face: MissingFace::Heuristic,
            glyph_fallback: None,
        }
    }

    /// The measure an application's `rules` give: their kern pairs and how they measure a
    /// family with no table, from the Office tables alone.
    pub const fn for_rules(rules: &DrawingRules) -> Self {
        TableMeasurer {
            kerning: rules.kerning,
            tables: None,
            missing_face: rules.missing_face,
            glyph_fallback: rules.glyph_fallback,
        }
    }

    /// The same measure, a family with no table measured as `missing_face` says.
    #[must_use]
    pub fn with_missing_face(self, missing_face: MissingFace) -> Self {
        TableMeasurer { missing_face, ..self }
    }

    /// The same measure, `tables` ahead of the Office tables.
    #[must_use]
    pub fn with_tables(self, tables: FaceTables) -> Self {
        TableMeasurer {
            tables: Some(tables),
            ..self
        }
    }

    fn metrics(&self, family: Option<&str>) -> Option<&OfficeFace> {
        let family = family?;
        self.table(family).or_else(|| match self.missing_face {
            MissingFace::Heuristic => None,
            MissingFace::StandIn(stand_in) => office_own_face(family).or_else(|| self.table(stand_in)),
        })
    }

    /// `family`'s table: the document's, else the Office tables'.
    fn table(&self, family: &str) -> Option<&OfficeFace> {
        if let Some(found) = self.tables.as_ref().and_then(|t| t.get(&family_key(family))) {
            return Some(found);
        }
        office_metrics_for(family)
    }
}

/// A run's measured faces: its Latin and East Asian tables.
#[derive(Clone, Copy)]
struct RunTables<'m> {
    latin: Option<&'m OfficeFace>,
    east_asian: Option<&'m OfficeFace>,
}

impl TableMeasurer {
    fn run_tables(&self, faces: Faces<'_>) -> RunTables<'_> {
        RunTables {
            latin: self.metrics(faces.latin),
            east_asian: self.metrics(faces.east_asian),
        }
    }

    /// The table `ch` is measured from where the fallback does not take it: the East Asian
    /// face's for an East Asian character where the run has one, else the Latin face's.
    fn table_for<'m>(ch: char, run: RunTables<'m>) -> Option<&'m OfficeFace> {
        if is_cjk(ch) && run.east_asian.is_some() {
            run.east_asian
        } else {
            run.latin
        }
    }

    /// `ch`'s advance from the script pack, for a character of the fallback's blocks
    /// (`ooxml_fonts::fallback`): the face of the character's slot (East Asian for Han and
    /// Hangul, complex script for Arabic, Hebrew, Thai and Devanagari, else Latin) where it
    /// has the character (`ooxml_fonts::covers`), its own advance; where the slot names no
    /// face, or one that lacks the character, the advance in the face the application falls
    /// back to. `None` (measured from the tables as without a fallback) where the slot's
    /// face's coverage is unknown, the fallback is undecided or has no row for the script, or
    /// the pack holds no advance for it.
    fn fallback(&self, ch: char, bold: bool, faces: Faces<'_>) -> Option<ScriptAdvance> {
        let order = self.glyph_fallback?;
        let named = match fallback_script(ch)? {
            FallbackScript::Han | FallbackScript::Hangul => faces.east_asian,
            FallbackScript::Arabic | FallbackScript::Hebrew | FallbackScript::Thai | FallbackScript::Devanagari => {
                faces.complex
            }
            _ => Some(faces.latin?),
        };
        let slot = match named {
            None => Slot::Empty,
            Some(face) => match covers(face, ch)? {
                // the face has it: its own advance (faces-scripts.bin), not its table's default
                true => return script_advance(face, ch, bold),
                false => Slot::Stated,
            },
        };
        script_advance(order.face(ch, slot)?, ch, bold)
    }
}

fn same(a: Option<&OfficeFace>, b: Option<&OfficeFace>) -> bool {
    matches!((a, b), (Some(x), Some(y)) if std::ptr::eq(x, y))
}

impl TableMeasurer {
    fn kern_px(&self, first: char, second: char, base: f64, face: &OfficeFace, bold: bool) -> f64 {
        if !face.kerns_from(self.kerning) {
            return 0.0;
        }
        let units = face.kern_from(self.kerning, first, second, bold && face.has_bold_widths());
        if units == 0 {
            return 0.0;
        }
        f64::from(units) / f64::from(face.units_per_em) * base
    }
}

fn advance(ch: char, base: f64, face: &OfficeFace, bold: bool) -> f64 {
    let width = face.advance(ch, bold).unwrap_or(match (is_cjk(ch), bold) {
        (true, true) => face.bold_cjk_width,
        (true, false) => face.cjk_width,
        (false, true) => face.bold_default_width,
        (false, false) => face.default_width,
    });
    f64::from(width) / f64::from(face.units_per_em) * base
}

fn heuristic(ch: char) -> f64 {
    if is_cjk(ch) {
        1.0
    } else if NARROW_CHARS.contains(ch) {
        0.3
    } else {
        0.6
    }
}

impl DrawingMeasure for TableMeasurer {
    fn width(&self, text: &str, size_pt: f64, bold: bool, faces: Faces<'_>) -> f64 {
        let base = size_pt * PX_PER_PT;
        let run = self.run_tables(faces);
        let synthetic = if bold && size_pt >= EAST_ASIAN_SYNTHETIC_BOLD_FROM_PT {
            EAST_ASIAN_SYNTHETIC_BOLD_PT * PX_PER_PT
        } else {
            0.0
        };
        let mut total = 0.0;
        let mut previous: Option<(char, Option<&OfficeFace>)> = None;
        for ch in text.chars() {
            let cjk = is_cjk(ch);
            if let Some(found) = self.fallback(ch, bold, faces) {
                let w = f64::from(found.advance) / f64::from(found.units_per_em) * base;
                total += match (bold && !found.bold_cut, cjk) {
                    (true, false) => w * BOLD_FACTOR,
                    (true, true) => w + synthetic,
                    (false, _) => w,
                };
                previous = None;
                continue;
            }
            let face = Self::table_for(ch, run);
            if let (Some(f), Some((prev, prev_face))) = (face, previous) {
                if same(Some(f), prev_face) {
                    total += self.kern_px(prev, ch, base, f, bold);
                }
            }
            previous = Some((ch, face));
            let width = match face {
                None => {
                    let w = base * heuristic(ch);
                    if bold && !cjk {
                        w * BOLD_FACTOR
                    } else {
                        w
                    }
                }
                Some(f) if bold && f.has_bold_widths() => {
                    let w = advance(ch, base, f, true);
                    if cjk && f.bold_is_indistinguishable() {
                        w + synthetic
                    } else {
                        w
                    }
                }
                Some(f) => {
                    let w = advance(ch, base, f, false);
                    if bold && !cjk {
                        w * BOLD_FACTOR
                    } else if bold {
                        w + synthetic
                    } else {
                        w
                    }
                }
            };
            total += width;
        }
        total
    }

    fn kern_between(&self, left: &str, right: &str, size_pt: f64, bold: bool, faces: Faces<'_>) -> f64 {
        let (Some(first), Some(second)) = (left.chars().last(), right.chars().next()) else {
            return 0.0;
        };
        if self.fallback(first, bold, faces).is_some() || self.fallback(second, bold, faces).is_some() {
            return 0.0;
        }
        let run = self.run_tables(faces);
        let table = |ch: char| Self::table_for(ch, run);
        let face = table(first);
        match face {
            Some(f) if same(face, table(second)) => self.kern_px(first, second, size_pt * PX_PER_PT, f, bold),
            _ => 0.0,
        }
    }

    fn line_height_ratio(&self, _faces: Faces<'_>) -> f64 {
        DEFAULT_LINE_HEIGHT_RATIO
    }

    fn em_box(&self, faces: Faces<'_>) -> Option<(f64, f64)> {
        let f = self.metrics(faces.latin).or_else(|| self.metrics(faces.east_asian))?;
        let upm = f64::from(f.units_per_em);
        Some((f64::from(f.ascender) / upm, f64::from(f.descender.unsigned_abs()) / upm))
    }

    fn ascender_ratio(&self, faces: Faces<'_>) -> f64 {
        match self.metrics(faces.latin).or_else(|| self.metrics(faces.east_asian)) {
            None => DEFAULT_ASCENDER_RATIO,
            Some(f) => {
                let descender = f64::from(f.descender.unsigned_abs()) / f64::from(f.units_per_em);
                (DEFAULT_LINE_HEIGHT_RATIO - descender).max(0.0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{POWERPOINT, WORD};

    fn em(measure: &TableMeasurer, text: &str, faces: Faces<'_>) -> f64 {
        measure.width(text, 1.0 / PX_PER_PT, false, faces) / f64::from(u32::try_from(text.chars().count()).unwrap())
    }

    /// `powerpoint/observations/glyph-fallback.json`: a character the run's face lacks is
    /// measured in the face PowerPoint falls back to (`hmtx` from `faces-scripts.bin`): Thai
    /// in Angsana New with no complex-script face, Browallia New under one that lacks it; Han
    /// in MS Gothic, one em. Cyrillic in Calibri, which has it, in Calibri's own advances (not
    /// Carlito's default width); Word's DrawingML text keeps no fallback.
    #[test]
    fn powerpoint_measures_a_missing_character_in_the_face_it_falls_back_to() {
        let powerpoint = TableMeasurer::for_rules(&POWERPOINT);
        let calibri = Faces {
            latin: Some("Calibri"),
            ..Faces::default()
        };
        let stated = Faces {
            complex: Some("Calibri"),
            east_asian: Some("Calibri"),
            ..calibri
        };
        assert_eq!(em(&powerpoint, "ก", calibri), 1622.0 / 4096.0);
        let browallia = script_advance("Browallia New", 'ก', false).unwrap();
        assert_eq!(
            em(&powerpoint, "ก", stated),
            f64::from(browallia.advance) / f64::from(browallia.units_per_em)
        );
        assert_eq!(em(&powerpoint, "漢字", calibri), 1.0);
        let without = TableMeasurer {
            glyph_fallback: None,
            ..powerpoint.clone()
        };
        // Calibri has Cyrillic: its own advances (1411, 1534, 1137 / 2048), not Carlito's default
        assert_eq!(
            em(&powerpoint, "жщЯ", calibri),
            (1411.0 + 1534.0 + 1137.0) / 3.0 / 2048.0
        );
        assert_eq!(em(&without, "жщЯ", calibri), 934.0 / 2048.0);
        assert_eq!(TableMeasurer::for_rules(&WORD).glyph_fallback, None);
    }
}
