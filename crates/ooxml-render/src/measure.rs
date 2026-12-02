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
use ooxml_fonts::{office_metrics_for, office_own_face, KerningSource, OfficeFace};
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
}

impl TableMeasurer {
    /// The measure for an application's kern pairs, from the Office tables alone; a family
    /// with no table measured by [`MissingFace::Heuristic`].
    pub const fn new(kerning: KerningSource) -> Self {
        TableMeasurer {
            kerning,
            tables: None,
            missing_face: MissingFace::Heuristic,
        }
    }

    /// The measure an application's `rules` give: their kern pairs and how they measure a
    /// family with no table, from the Office tables alone.
    pub const fn for_rules(rules: &DrawingRules) -> Self {
        TableMeasurer {
            kerning: rules.kerning,
            tables: None,
            missing_face: rules.missing_face,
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
        let latin = self.metrics(faces.latin);
        let east_asian = self.metrics(faces.east_asian);
        let synthetic = if bold && size_pt >= EAST_ASIAN_SYNTHETIC_BOLD_FROM_PT {
            EAST_ASIAN_SYNTHETIC_BOLD_PT * PX_PER_PT
        } else {
            0.0
        };
        let mut total = 0.0;
        let mut previous: Option<(char, Option<&OfficeFace>)> = None;
        for ch in text.chars() {
            let cjk = is_cjk(ch);
            let face = if cjk && east_asian.is_some() { east_asian } else { latin };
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
        let latin = self.metrics(faces.latin);
        let east_asian = self.metrics(faces.east_asian);
        let table = |ch: char| {
            if is_cjk(ch) && east_asian.is_some() {
                east_asian
            } else {
                latin
            }
        };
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
