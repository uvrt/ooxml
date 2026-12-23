//! Owns: the default text measure text is laid out with ([`TableMeasurer`], adapting the
//! fonts layer to the text engine's [`DrawingMeasure`] port: ooxml-common's
//! `text.measure.DefaultTextMeasurer`), which
//! measures from the tables a document's faces give in the application's lookup order
//! ([`FaceTables`], `ooxml_fonts::layered_tables`), else the Office tables `ooxml-fonts`
//! holds (the [`OfficeTables`] it is handed), East Asian characters from the
//! run's East Asian face, kerned from the table the application's [`KerningSource`] names.
//!
//! Must not: read a font file, or break lines (the text layout does).

use ooxml_fonts::substitutes::family_key;
use ooxml_fonts::symbols::{code_of, symbol_face};
use ooxml_fonts::{
    covers, fallback_cluster, script_advance, Fallback, FallbackOrder, FallbackScript, KerningSource, OfficeFace,
    OfficeTables, ScriptAdvance, Slot,
};
use ooxml_text::script::{clusters, is_cjk, is_private_use};
use ooxml_text::{DrawingMeasure, Faces, Style};
use std::collections::HashMap;
use std::sync::Arc;

use crate::rules::{BoldWithoutCut, DrawingRules, MissingFace, NamedCuts};
use ooxml_drawingml::units::PX_PER_PT;
/// A face's line box, in ems, whatever the face (`DEFAULT_LINE_HEIGHT_RATIO`).
pub const DEFAULT_LINE_HEIGHT_RATIO: f64 = 1.2;
/// The first baseline's depth, in ems, with no measured face.
pub const DEFAULT_ASCENDER_RATIO: f64 = 1.0;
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
    /// The Office tables, the font bundle's.
    pub office: Arc<OfficeTables>,
    /// How a family no table is found for is measured.
    pub missing_face: MissingFace,
    /// How a family name that names a cut of its own is measured.
    pub named_cuts: NamedCuts,
    /// How much wider bold text is in a face with no bold cut.
    pub bold_without_cut: BoldWithoutCut,
    /// The application's per-glyph fallback (`None`: a character the face lacks is measured at
    /// the face's default width).
    pub glyph_fallback: Option<FallbackOrder>,
}

impl TableMeasurer {
    /// The measure for an application's kern pairs, from the Office tables `office` alone; a
    /// family with no table measured by [`MissingFace::Heuristic`].
    #[must_use]
    pub fn new(kerning: KerningSource, office: Arc<OfficeTables>) -> Self {
        TableMeasurer {
            kerning,
            tables: None,
            office,
            missing_face: MissingFace::Heuristic,
            named_cuts: NamedCuts::Peeled,
            bold_without_cut: BoldWithoutCut::Legacy,
            glyph_fallback: None,
        }
    }

    /// The measure an application's `rules` give: their kern pairs and how they measure a
    /// family with no table, from the Office tables `office` alone.
    #[must_use]
    pub fn for_rules(rules: &DrawingRules, office: Arc<OfficeTables>) -> Self {
        TableMeasurer {
            kerning: rules.kerning,
            tables: None,
            office,
            missing_face: rules.missing_face,
            named_cuts: rules.named_cuts,
            bold_without_cut: rules.bold_without_cut,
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

    /// Whether `family` is measured by a table of its own (or its substitution row's), not by
    /// what a missing family is measured as.
    #[must_use]
    pub fn measures(&self, family: &str) -> bool {
        self.table(family).is_some()
            || (matches!(self.missing_face, MissingFace::StandIn(_)) && self.office.own_face(family).is_some())
    }

    fn metrics(&self, family: Option<&str>) -> Option<&OfficeFace> {
        let family = family?;
        self.table(family).or_else(|| match self.missing_face {
            MissingFace::Heuristic => None,
            MissingFace::StandIn(stand_in) => self.office.own_face(family).or_else(|| self.table(stand_in)),
        })
    }

    /// `family`'s table: the document's, else the Office tables': the cut it names where the
    /// rules measure a named cut as its own, else its substitution row's.
    fn table(&self, family: &str) -> Option<&OfficeFace> {
        if let Some(found) = self.tables.as_ref().and_then(|t| t.get(&family_key(family))) {
            return Some(found);
        }
        if self.named_cuts == NamedCuts::Own {
            if let Some(cut) = self.office.cut(family) {
                return Some(cut);
            }
        }
        self.office.metrics_for(family)
    }
}

/// A run's measured faces: its Latin, East Asian and symbol tables, and whether it names a
/// symbol face.
#[derive(Clone, Copy)]
struct RunTables<'m> {
    latin: Option<&'m OfficeFace>,
    east_asian: Option<&'m OfficeFace>,
    symbol: Option<Option<&'m OfficeFace>>,
}

impl TableMeasurer {
    fn run_tables(&self, faces: Faces<'_>) -> RunTables<'_> {
        RunTables {
            latin: self.metrics(faces.latin),
            east_asian: self.metrics(faces.east_asian),
            symbol: faces.symbol.map(|f| self.metrics(Some(f))),
        }
    }

    /// The table `ch` is measured from where the fallback does not take it: the symbol
    /// face's for a private-use character where the run names one (none where it has no
    /// table: PowerPoint draws it in that face alone, symbol-font-sym-2026-12-15), the East
    /// Asian face's for an East Asian character where the run has one, else the Latin face's.
    fn table_for<'m>(ch: char, run: RunTables<'m>) -> Option<&'m OfficeFace> {
        if let Some(symbol) = run.symbol.filter(|_| is_private_use(ch)) {
            symbol
        } else if is_cjk(ch) && run.east_asian.is_some() {
            run.east_asian
        } else {
            run.latin
        }
    }

    /// A cluster's advance (`ooxml_text::script::clusters`: a character, or an emoji
    /// sequence) where the application's fallback (`ooxml_fonts::fallback`) answers for it:
    /// - an emoji, whatever the run's faces, at the advance the fallback gives it (Segoe UI
    ///   Emoji's, measured on Windows);
    /// - a character of the other scripts at the advance of the face of its slot (East Asian
    ///   for Han and Hangul, complex script for Arabic, Hebrew, Thai and Devanagari, else
    ///   Latin) where that face has it (`ooxml_fonts::covers`), its own; where the slot names
    ///   no face, or one that lacks it, the face the application falls back to (the script
    ///   pack's advance).
    ///
    /// `None` (measured from the tables as without a fallback, character by character) where
    /// the slot's face's coverage is unknown, the fallback has no row for the script or no
    /// measured advance, or the pack holds no advance for it.
    fn fallback(&self, cluster: &str, bold: bool, faces: Faces<'_>) -> Option<ScriptAdvance> {
        let order = self.glyph_fallback?;
        let script = fallback_cluster(cluster)?;
        let ch = cluster.chars().next()?;
        if faces.symbol.is_some() && is_private_use(ch) {
            // the run's symbol face draws it, or its missing glyph: no fallback
            return None;
        }
        let named = match script {
            FallbackScript::Emoji | FallbackScript::EmojiSequence | FallbackScript::EmojiFlag => {
                // Windows draws emoji in Segoe UI Emoji in every face (emoji-probe.json)
                return measured(order.for_script(script, Slot::Stated)?);
            }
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
        match order.for_script(script, slot)? {
            Fallback::Face(face) => script_advance(face, ch, bold),
            other => measured(other),
        }
    }
}

/// The advance a fallback gives a cluster outright ([`Fallback::Measured`]); bold unmeasured,
/// so as the upright's (the caller does not embolden it).
fn measured(fallback: Fallback) -> Option<ScriptAdvance> {
    match fallback {
        Fallback::Measured {
            advance, units_per_em, ..
        } => Some(ScriptAdvance {
            advance,
            units_per_em,
            bold_cut: true,
        }),
        Fallback::Face(_) | Fallback::Unmeasured(_) => None,
    }
}

fn same(a: Option<&OfficeFace>, b: Option<&OfficeFace>) -> bool {
    matches!((a, b), (Some(x), Some(y)) if std::ptr::eq(x, y))
}

impl TableMeasurer {
    fn kern_px(&self, first: char, second: char, base: f64, face: &OfficeFace, style: Style) -> f64 {
        if !face.kerns_from(self.kerning) {
            return 0.0;
        }
        let style = Style::new(style.bold && face.has_bold_widths(), style.italic);
        let units = face.kern_from(self.kerning, first, second, style);
        if units == 0 {
            return 0.0;
        }
        f64::from(units) / f64::from(face.units_per_em) * base
    }
}

/// `ch`'s advance in `face`'s table in `style`: a symbol face's private-use alias
/// (U+F020-U+F0FF) at its code's, the code the table is measured under.
fn table_advance(ch: char, face: &OfficeFace, style: Style) -> Option<u32> {
    face.advance(ch, style).or_else(|| {
        let code = char::from_u32(code_of(ch)?)?;
        (code != ch && symbol_face(&face.name).is_some())
            .then(|| face.advance(code, style))
            .flatten()
    })
}

fn advance(ch: char, base: f64, face: &OfficeFace, style: Style) -> f64 {
    let width = table_advance(ch, face, style).unwrap_or_else(|| {
        if is_cjk(ch) {
            face.cjk_width(style)
        } else {
            face.default_width(style)
        }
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
    fn width(&self, text: &str, size_pt: f64, style: Style, faces: Faces<'_>) -> f64 {
        let bold = style.bold;
        let base = size_pt * PX_PER_PT;
        let run = self.run_tables(faces);
        let (bold_factor, east_asian_pt, east_asian_from_pt) = self.bold_without_cut.widening();
        let synthetic = if bold && size_pt >= east_asian_from_pt {
            east_asian_pt * PX_PER_PT
        } else {
            0.0
        };
        let mut total = 0.0;
        let mut previous: Option<(char, Option<&OfficeFace>)> = None;
        for cluster in clusters(text) {
            if let Some(found) = self.fallback(cluster, bold, faces) {
                let cjk = cluster.chars().next().is_some_and(is_cjk);
                let w = f64::from(found.advance) / f64::from(found.units_per_em) * base;
                total += match (bold && !found.bold_cut, cjk) {
                    (true, false) => w * bold_factor,
                    (true, true) => w + synthetic,
                    (false, _) => w,
                };
                previous = None;
                continue;
            }
            // without a fallback: character by character, from the tables
            for ch in cluster.chars() {
                let cjk = is_cjk(ch);
                let face = Self::table_for(ch, run);
                if let (Some(f), Some((prev, prev_face))) = (face, previous) {
                    if same(Some(f), prev_face) {
                        total += self.kern_px(prev, ch, base, f, style);
                    }
                }
                previous = Some((ch, face));
                let width = match face {
                    None => {
                        let w = base * heuristic(ch);
                        if bold && !cjk {
                            w * bold_factor
                        } else {
                            w
                        }
                    }
                    Some(f) if bold && f.has_bold_widths() => {
                        let w = advance(ch, base, f, style);
                        if cjk && f.bold_is_indistinguishable() {
                            w + synthetic
                        } else {
                            w
                        }
                    }
                    Some(f) => {
                        let w = advance(ch, base, f, Style::new(false, style.italic));
                        if bold && !cjk {
                            w * bold_factor
                        } else if bold {
                            w + synthetic
                        } else {
                            w
                        }
                    }
                };
                total += width;
            }
        }
        total
    }

    fn kern_between(&self, left: &str, right: &str, size_pt: f64, style: Style, faces: Faces<'_>) -> f64 {
        let bold = style.bold;
        let (Some(first), Some(second)) = (left.chars().last(), right.chars().next()) else {
            return 0.0;
        };
        let (Some(last_cluster), Some(first_cluster)) = (clusters(left).last(), clusters(right).next()) else {
            return 0.0;
        };
        if self.fallback(last_cluster, bold, faces).is_some() || self.fallback(first_cluster, bold, faces).is_some() {
            return 0.0;
        }
        let run = self.run_tables(faces);
        let table = |ch: char| Self::table_for(ch, run);
        let face = table(first);
        match face {
            Some(f) if same(face, table(second)) => self.kern_px(first, second, size_pt * PX_PER_PT, f, style),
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

    fn line_box(&self, text: &str, faces: Faces<'_>) -> Option<f64> {
        let slot = clusters(text).find_map(|cluster| match fallback_cluster(cluster)? {
            FallbackScript::Han | FallbackScript::Hangul => Some(faces.east_asian),
            FallbackScript::Arabic | FallbackScript::Hebrew | FallbackScript::Thai | FallbackScript::Devanagari => {
                Some(faces.complex)
            }
            _ => None,
        });
        let f = self.metrics(slot.flatten().or(faces.latin))?;
        let units = f64::from(f.ascender) + f64::from(f.descender.unsigned_abs()) + f64::from(f.line_gap.unwrap_or(0));
        Some(units / f64::from(f.units_per_em))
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
    use ooxml_fonts::testing::repo_office_tables;

    fn em(measure: &TableMeasurer, text: &str, faces: Faces<'_>) -> f64 {
        measure.width(text, 1.0 / PX_PER_PT, Style::REGULAR, faces)
            / f64::from(u32::try_from(text.chars().count()).unwrap())
    }

    /// `powerpoint/observations/glyph-fallback.json`: a character the run's face lacks is
    /// measured in the face PowerPoint falls back to (`hmtx` from `faces-scripts.bin`): Thai
    /// in Angsana New with no complex-script face, Browallia New under one that lacks it; Han
    /// in Yu Gothic, one em. Cyrillic in Calibri, which has it, in Calibri's own advances (not
    /// Carlito's default width); Word's DrawingML text keeps no fallback.
    #[test]
    fn powerpoint_measures_a_missing_character_in_the_face_it_falls_back_to() {
        let powerpoint = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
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
        assert_eq!(
            TableMeasurer::for_rules(&WORD, repo_office_tables()).glyph_fallback,
            None
        );
    }

    /// `powerpoint/observations/windows/emoji-probe.json` (fallback-follows-windows-2026-12-03):
    /// an emoji in any face at Segoe UI Emoji's 1.375 em, a family joined by U+200D at
    /// 1.25625 em, a flag at 0.975 em; ☀ with no U+FE0F as text, in Segoe UI Symbol; ж in a
    /// face without Cyrillic in Aptos.
    #[test]
    fn powerpoint_measures_emoji_and_the_windows_faces_as_windows_draws_them() {
        let powerpoint = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
        // one cluster's width, ems
        let em =
            |measure: &TableMeasurer, text: &str, faces| measure.width(text, 1.0 / PX_PER_PT, Style::REGULAR, faces);
        let face = |latin| Faces {
            latin: Some(latin),
            ..Faces::default()
        };
        for latin in ["Calibri", "Arial", "Bauhaus 93"] {
            assert_eq!(em(&powerpoint, "😀", face(latin)), 1.375);
            assert_eq!(em(&powerpoint, "❤\u{FE0F}", face(latin)), 1.375);
            assert_eq!(em(&powerpoint, "1\u{FE0F}\u{20E3}", face(latin)), 1.375);
        }
        assert_eq!(em(&powerpoint, "👨\u{200D}👩\u{200D}👧", face("Calibri")), 1.25625);
        assert_eq!(em(&powerpoint, "🇳🇱", face("Calibri")), 0.975);
        assert!((em(&powerpoint, "☀", face("Calibri")) - 0.84375).abs() < 0.002);
        assert!((em(&powerpoint, "ж", face("Bauhaus 93")) - 0.725).abs() < 0.002);
    }

    /// `powerpoint/observations/symbol-font.json`: a private-use character is measured in the
    /// run's symbol face (`a:sym`) -- as the face would measure it as the run's Latin face --
    /// and the run's other characters in its Latin face.
    #[test]
    fn a_private_use_character_is_measured_in_the_symbol_face() {
        let powerpoint = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
        let face = |latin, symbol| Faces {
            latin: Some(latin),
            symbol,
            ..Faces::default()
        };
        let sym = face("Calibri", Some("Wingdings 2"));
        let width = |text: &str, faces| powerpoint.width(text, 18.0, Style::REGULAR, faces);
        let alone = width("\u{f098}", face("Wingdings 2", None));
        // Wingdings 2's circle7 (code 0x98), 1825 of 2048 units in Office's copy
        assert!((alone - 18.0 * PX_PER_PT * 1825.0 / 2048.0).abs() < 1e-9, "{alone}");
        assert!((width("\u{f098}", sym) - alone).abs() < 1e-9);
        assert!((width("\u{f098}", face("Calibri", None)) - alone).abs() > 0.5);
        assert!((width("Ab", sym) - width("Ab", face("Calibri", None))).abs() < 1e-9);
    }

    /// A family whose table has no italic cut measures an italic run as the upright one of its
    /// weight, kerning included; one that has them -- Lato and Open Sans from
    /// the bundle's files, the Office faces and the clones from their italic files -- with the
    /// italic cut's advances, in every application's rules (decisions
    /// italic-advances-2026-12-16, italic-office-cuts-2026-12-17).
    #[test]
    fn italic_is_measured_with_the_italic_cut_where_the_table_has_one() {
        let text = "Wavy kites, jolly owls & 2,816 fizzy yaks.";
        for rules in [&POWERPOINT, &WORD] {
            let measure = TableMeasurer::for_rules(rules, repo_office_tables());
            // Garamond's table is a face PowerPoint has (faces-office.bin): PowerPoint's rules
            // reach it by its own name
            let garamond = std::ptr::eq(rules, &POWERPOINT).then_some("Garamond");
            let families = ["Lato", "Open Sans", "Calibri", "Cambria", "Times New Roman", "Aptos"];
            for family in families.into_iter().chain(garamond) {
                let faces = Faces {
                    latin: Some(family),
                    ..Faces::default()
                };
                let width = |style| measure.width(text, 18.0, style, faces);
                // the italic cut's own advances: Calibri's italic runs a little wider than its
                // upright over this text, the others narrower
                assert!((width(Style::ITALIC) - width(Style::REGULAR)).abs() > 0.1, "{family}");
                assert!((width(Style::BOLD_ITALIC) - width(Style::BOLD)).abs() > 0.1, "{family}");
            }
            // a face with no italic cut (Segoe UI: its italic was not on the measuring Mac) is
            // measured upright, kerning included
            let face = |family| Faces {
                latin: Some(family),
                ..Faces::default()
            };
            let width = |style| measure.width(text, 18.0, style, face("Segoe UI"));
            assert_eq!(width(Style::ITALIC), width(Style::REGULAR));
            assert_eq!(width(Style::BOLD_ITALIC), width(Style::BOLD));
            let kern = |style| measure.kern_between("Wa", "vy", 18.0, style, face("Segoe UI"));
            assert_eq!(kern(Style::ITALIC), kern(Style::REGULAR));
            assert_eq!(kern(Style::BOLD_ITALIC), kern(Style::BOLD));
            // a missing face: PowerPoint's rules measure it as Calibri, its italic cuts included;
            // Word's with no table, its italic as its upright
            for style in [Style::REGULAR, Style::BOLD, Style::ITALIC, Style::BOLD_ITALIC] {
                let missing = measure.width(text, 18.0, style, face("No Such Face"));
                if std::ptr::eq(rules, &POWERPOINT) {
                    assert_eq!(missing, measure.width(text, 18.0, style, face("Calibri")), "{style:?}");
                } else {
                    let upright = Style::new(style.bold, false);
                    assert_eq!(
                        missing,
                        measure.width(text, 18.0, upright, face("No Such Face")),
                        "{style:?}"
                    );
                }
            }
        }
    }
}
