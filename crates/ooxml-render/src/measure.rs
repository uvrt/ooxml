//! Owns: the default text measure text is laid out with ([`TableMeasurer`], adapting the
//! fonts layer to the text engine's [`DrawingMeasure`] port: ooxml-common's
//! `text.measure.DefaultTextMeasurer`), which measures each face name with the table a deck's
//! faces answer it with ([`FaceResolver`]), else the Office tables `ooxml-fonts` holds (the
//! [`OfficeTables`] it is handed), East Asian characters from the
//! run's East Asian face, kerned from the table the application's [`KerningSource`] names; a
//! slide's text with each advance a whole number of eighths of a point.
//!
//! A character that shows nothing has PowerPoint's room, not its face's ([`unseen`]); which
//! characters a text's face lacks is [`lacking`]'s.
//!
//! Must not: read a font file, or break lines (the text layout does).

use ooxml_fonts::invisible::{unseen, NO_BREAK_HYPHEN};
use ooxml_fonts::symbols::{code_of, symbol_face};
use ooxml_fonts::{
    covers, fallback_cluster, script_advance, FaceResolver, Fallback, FallbackOrder, FallbackScript, KerningSource,
    NamedFace, OfficeFace, OfficeTables, ScriptAdvance, Slot,
};
use ooxml_text::script::{clusters, is_cjk, is_private_use, last_cluster};
use ooxml_text::{whole_eighths, DrawingMeasure, Faces, Places, Style};
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::rules::{BoldWithoutCut, DrawingRules, FaceNames};
use ooxml_drawingml::units::PX_PER_PT;

mod lacking;
pub use lacking::Lacked;

/// A face's line box, in ems, whatever the face (`DEFAULT_LINE_HEIGHT_RATIO`).
pub const DEFAULT_LINE_HEIGHT_RATIO: f64 = 1.2;
/// The first baseline's depth, in ems, with no measured face.
pub const DEFAULT_ASCENDER_RATIO: f64 = 1.0;
const NARROW_CHARS: &str = " !,.:;ijl1|'()[]{}";

/// The measure from the Office tables, kerning from the table `kerning` names.
#[derive(Debug, Clone)]
pub struct TableMeasurer {
    /// Which kern pairs are charged.
    pub kerning: KerningSource,
    /// What answers a face name (`None`: its substitution row's table).
    pub faces: Option<Arc<FaceResolver>>,
    /// The Office tables, the font bundle's.
    pub office: Arc<OfficeTables>,
    /// How much wider bold text is in a face with no bold cut.
    pub bold_without_cut: BoldWithoutCut,
    /// The application's per-glyph fallback (`None`: a character the face lacks is measured at
    /// the face's default width).
    pub glyph_fallback: Option<FallbackOrder>,
}

impl TableMeasurer {
    /// The measure for an application's kern pairs, from the Office tables `office` alone; a
    /// family with no row measured at a fixed share of the em.
    #[must_use]
    pub fn new(kerning: KerningSource, office: Arc<OfficeTables>) -> Self {
        TableMeasurer {
            kerning,
            faces: None,
            office,
            bold_without_cut: BoldWithoutCut::Legacy,
            glyph_fallback: None,
        }
    }

    /// The measure an application's `rules` give: their kern pairs and how they answer a face
    /// name, from the Office tables `office` alone: a slide's as slides are set by them
    /// ([`OfficeTables::for_slides`]).
    #[must_use]
    pub fn for_rules(rules: &DrawingRules, office: Arc<OfficeTables>) -> Self {
        let office = match rules.face_names {
            FaceNames::Resolved => office.for_slides(),
            FaceNames::Rows => office,
        };
        TableMeasurer {
            kerning: rules.kerning,
            faces: (rules.face_names == FaceNames::Resolved)
                .then(|| Arc::new(FaceResolver::new(BTreeMap::new(), Arc::clone(&office)))),
            office,
            bold_without_cut: rules.bold_without_cut,
            glyph_fallback: rules.glyph_fallback,
        }
    }

    /// The same measure, face names answered by `faces`.
    #[must_use]
    pub fn with_faces(self, faces: Arc<FaceResolver>) -> Self {
        TableMeasurer {
            faces: Some(faces),
            ..self
        }
    }

    /// Whether `family` is measured by a table of its own (or its substitution row's), not by
    /// a stand-in's.
    #[must_use]
    pub fn measures(&self, family: &str) -> bool {
        match &self.faces {
            Some(faces) => faces.face(family).known(),
            None => self.office.metrics_for(family).is_some(),
        }
    }

    fn metrics(&self, family: Option<&str>) -> Option<Answer<'_>> {
        let family = family?;
        match &self.faces {
            Some(faces) => Some(Answer::Named(faces.face(family))),
            None => self.office.metrics_for(family).map(Answer::Table),
        }
    }
}

/// What a face name is measured with.
#[derive(Clone)]
enum Answer<'m> {
    Table(&'m OfficeFace),
    Named(Arc<NamedFace>),
}

impl Answer<'_> {
    fn table(&self) -> Option<&OfficeFace> {
        match self {
            Answer::Table(table) => Some(table),
            Answer::Named(face) => face.table(),
        }
    }
}

/// A run's measured faces: its Latin table, and its East Asian and symbol ones, each answered when
/// a character first asks for it (most text asks for neither).
struct RunTables<'m> {
    measure: &'m TableMeasurer,
    faces: Faces<'m>,
    latin: Option<Answer<'m>>,
    east_asian: OnceCell<Option<Answer<'m>>>,
    symbol: OnceCell<Option<Answer<'m>>>,
}

impl<'m> RunTables<'m> {
    fn east_asian(&self) -> Option<&Answer<'m>> {
        let answer = || self.measure.metrics(self.faces.east_asian);
        self.east_asian.get_or_init(answer).as_ref()
    }

    fn symbol(&self) -> Option<&Answer<'m>> {
        let answer = || self.measure.metrics(self.faces.symbol);
        self.symbol.get_or_init(answer).as_ref()
    }
}

impl TableMeasurer {
    fn run_tables<'m>(&'m self, faces: Faces<'m>) -> RunTables<'m> {
        RunTables {
            measure: self,
            faces,
            latin: self.metrics(faces.latin),
            east_asian: OnceCell::new(),
            symbol: OnceCell::new(),
        }
    }

    /// The table `ch` is measured from where the fallback does not take it: the symbol
    /// face's for a private-use character where the run names one (none where it has no
    /// table: PowerPoint draws it in that face alone, symbol-font-sym-2026-12-15), the East
    /// Asian face's for an East Asian character where the run has one, else the Latin face's.
    fn table_for<'r>(ch: char, run: &'r RunTables<'_>) -> Option<&'r OfficeFace> {
        let answer = if run.faces.symbol.is_some() && is_private_use(ch) {
            run.symbol()
        } else if let Some(east_asian) = is_cjk(ch).then(|| run.east_asian()).flatten() {
            Some(east_asian)
        } else {
            run.latin.as_ref()
        };
        answer.and_then(Answer::table)
    }

    /// A cluster's advance (`ooxml_text::script::clusters`: a character, or an emoji
    /// sequence) where the application's fallback (`ooxml_fonts::fallback`) answers for it:
    /// - a character that shows nothing at the room PowerPoint gives it, nearly always none
    ///   ([`unseen`]), whether the face has it or not;
    /// - an emoji, whatever the run's faces, at the advance the fallback gives it (Segoe UI
    ///   Emoji's, measured on Windows);
    /// - a character of the other scripts at the advance of the face of its slot (East Asian
    ///   for Han and Hangul, complex script for Arabic, Hebrew, Thai and Devanagari, else
    ///   Latin) where that face has it (`ooxml_fonts::covers`), its own; where the slot names
    ///   no face, or one that lacks it, the face the application falls back to (the script
    ///   pack's advance). A Latin face nothing is known of has the characters of the face that
    ///   stands in for it (`powerpoint/observations/symbol-widths.json`, `unknown_font`).
    ///
    /// `None` (measured from the tables as without a fallback, character by character) where
    /// the slot's face's coverage is unknown, the fallback has no row for the script or no
    /// measured advance, or the pack holds no advance for it.
    fn fallback(&self, cluster: &str, bold: bool, faces: Faces<'_>) -> Option<ScriptAdvance> {
        self.answered(cluster, bold, faces).map(|(_, advance)| advance)
    }

    /// [`TableMeasurer::fallback`]'s advance, with the face the application falls back to
    /// (`None`: the slot's own face has the cluster).
    fn answered(&self, cluster: &str, bold: bool, faces: Faces<'_>) -> Option<(Option<&'static str>, ScriptAdvance)> {
        let order = self.glyph_fallback?;
        let ch = cluster.chars().next()?;
        if let Some(nothing) = unseen(ch, faces.latin) {
            return Some(nothing);
        }
        let script = fallback_cluster(cluster)?;
        if faces.symbol.is_some() && is_private_use(ch) {
            // the run's symbol face draws it, or its missing glyph: no fallback
            return None;
        }
        let named = match script {
            FallbackScript::Emoji | FallbackScript::EmojiSequence | FallbackScript::EmojiFlag => {
                // Windows draws emoji in Segoe UI Emoji in every face (emoji-probe.json)
                return fallen(order.for_script(script, Slot::Stated)?, ch, bold);
            }
            FallbackScript::Han | FallbackScript::Hangul => faces.east_asian,
            FallbackScript::Arabic | FallbackScript::Hebrew | FallbackScript::Thai | FallbackScript::Devanagari => {
                faces.complex
            }
            _ => {
                let latin = faces.latin?;
                Some(self.stand_in(latin).unwrap_or(latin))
            }
        };
        let slot = match named {
            None => Slot::Empty,
            Some(face) => match self.supplied_has(face, ch).or_else(|| covers(face, ch)) {
                // the application's own file of the face has it, or a table read from it
                Some(true) if self.supplied(face) => return None,
                // the face has it: its own advance (faces-scripts.bin), not its table's default
                Some(true) => return script_advance(face, ch, bold).map(|advance| (None, advance)),
                Some(false) => Slot::Stated,
                // a face the pack has no row for, laid out from its file: the table read from it
                None => match self.file_has(face, ch)? {
                    true => return None,
                    false => Slot::Stated,
                },
            },
        };
        fallen(order.for_script(script, slot)?, ch, bold)
    }

    /// The character `ch` is set as: PowerPoint sets the no-break hyphen as the face's hyphen.
    fn set_as(&self, ch: char) -> char {
        if ch == NO_BREAK_HYPHEN && self.glyph_fallback.is_some() {
            '-'
        } else {
            ch
        }
    }

    /// The face text in `family` is drawn in where nothing is known of it.
    fn stand_in(&self, family: &str) -> Option<&'static str> {
        self.faces.as_ref()?.face(family).stand_in()
    }

    /// Whether `family` is answered from the application's own file of it.
    fn supplied(&self, family: &str) -> bool {
        self.faces.as_ref().is_some_and(|faces| faces.face(family).supplied)
    }

    /// Whether the application's own file of `family` has `ch`, whatever is known of the family;
    /// `None` where it supplies none.
    fn supplied_has(&self, family: &str, ch: char) -> Option<bool> {
        let face = self.faces.as_ref()?.face(family);
        face.supplied.then(|| face.file_has(ch)).flatten()
    }

    /// Whether the face laid out from a file for `family` (the bundle's, a deck's, an
    /// application folder's) has `ch`, by the table read from the file once; `None` where the
    /// name is not answered from a file.
    fn file_has(&self, family: &str, ch: char) -> Option<bool> {
        self.faces.as_ref()?.face(family).file_has(ch)
    }
}

/// The face of `fallback` and its advance for `ch`, a cluster's first character; `None` where
/// none is known.
fn fallen(fallback: Fallback, ch: char, bold: bool) -> Option<(Option<&'static str>, ScriptAdvance)> {
    let advance = match fallback {
        Fallback::Face(face) => script_advance(face, ch, bold),
        other => measured(other),
    };
    Some((Some(fallback.family()), advance?))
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

/// What `source`'s table of `face` takes off the join of two characters set at `base` px an em.
fn kern_px(source: KerningSource, (first, second): (char, char), base: f64, face: &OfficeFace, style: Style) -> f64 {
    if !face.kerns_from(source) {
        return 0.0;
    }
    let style = Style::new(style.bold && face.has_bold_widths(), style.italic);
    let units = face.kern_from(source, first, second, style);
    if units == 0 {
        return 0.0;
    }
    f64::from(units) / f64::from(face.units_per_em) * base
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

/// The advance of the letter `ch` is drawn with, px, where it is set by `laid`: another only in a face a
/// slide sets by Windows' version of it ([`OfficeFace::on_slides`]).
fn drawn_advance(ch: char, base: f64, face: &OfficeFace, style: Style, laid: f64) -> f64 {
    let units = face.drawn_advance(ch, style);
    units.map_or(laid, |units| f64::from(units) / f64::from(face.units_per_em) * base)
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

/// A character, or a cluster the fallback answers for, as [`TableMeasurer::walk`] meets it.
struct Step<'t> {
    /// Whether a cluster starts with it.
    starts: bool,
    /// The character before it and it, and the face both are measured in.
    join: Option<(char, char, &'t OfficeFace)>,
    /// Its advance in the face it is drawn in, px.
    own: f64,
    /// Its advance as it is laid out, not rounded: with what bold adds in a face with no bold cut.
    laid: f64,
}

impl TableMeasurer {
    /// Tells `step` each character of `text` in turn.
    fn walk(&self, text: &str, size_pt: f64, style: Style, faces: Faces<'_>, mut step: impl FnMut(&Step<'_>)) {
        let bold = style.bold;
        let base = size_pt * PX_PER_PT;
        let run = self.run_tables(faces);
        let (bold_factor, east_asian_pt, east_asian_from_pt) = self.bold_without_cut.widening();
        let synthetic = if bold && size_pt >= east_asian_from_pt {
            east_asian_pt * PX_PER_PT
        } else {
            0.0
        };
        let mut previous: Option<(char, Option<&OfficeFace>)> = None;
        for cluster in clusters(text) {
            if let Some(found) = self.fallback(cluster, bold, faces) {
                let cjk = cluster.chars().next().is_some_and(is_cjk);
                let own = f64::from(found.advance) / f64::from(found.units_per_em) * base;
                let laid = match (bold && !found.bold_cut, cjk) {
                    (true, false) => own * bold_factor,
                    (true, true) => own + synthetic,
                    (false, _) => own,
                };
                step(&Step {
                    starts: true,
                    join: None,
                    own,
                    laid,
                });
                previous = None;
                continue;
            }
            // without a fallback: character by character, from the tables
            for (nth, ch) in cluster.chars().enumerate() {
                let cjk = is_cjk(ch);
                let ch = self.set_as(ch);
                let face = Self::table_for(ch, &run);
                let join = match (face, previous) {
                    (Some(f), Some((prev, prev_face))) if same(Some(f), prev_face) => Some((prev, ch, f)),
                    _ => None,
                };
                previous = Some((ch, face));
                let (own, laid) = match face {
                    None => {
                        let w = base * heuristic(ch);
                        (w, if bold && !cjk { w * bold_factor } else { w })
                    }
                    Some(f) if bold && f.has_bold_widths() => {
                        let w = advance(ch, base, f, style);
                        let widened = cjk && f.bold_is_indistinguishable();
                        let own = drawn_advance(ch, base, f, style, w);
                        (own, if widened { w + synthetic } else { w })
                    }
                    Some(f) => {
                        let upright = Style::new(false, style.italic);
                        let w = advance(ch, base, f, upright);
                        let laid = match (bold, cjk) {
                            (true, false) => w * bold_factor,
                            (true, true) => w + synthetic,
                            (false, _) => w,
                        };
                        (drawn_advance(ch, base, f, upright, w), laid)
                    }
                };
                step(&Step {
                    starts: nth == 0,
                    join,
                    own,
                    laid,
                });
            }
        }
    }
}

impl DrawingMeasure for TableMeasurer {
    fn width(&self, text: &str, size_pt: f64, style: Style, faces: Faces<'_>) -> f64 {
        let (mut total, base) = (0.0, size_pt * PX_PER_PT);
        self.walk(text, size_pt, style, faces, |step| {
            if let Some((left, right, face)) = step.join {
                total += kern_px(self.kerning, (left, right), base, face, style);
            }
            total += step.laid;
        });
        total
    }

    fn width_in_eighths(&self, text: &str, size_pt: f64, style: Style, faces: Faces<'_>, kerned: bool) -> f64 {
        let (mut total, base) = (0.0, size_pt * PX_PER_PT);
        self.walk(text, size_pt, style, faces, |step| {
            if let Some((left, right, face)) = step.join.filter(|_| kerned) {
                total += kern_px(self.kerning, (left, right), base, face, style);
            }
            total += whole_eighths(step.laid);
        });
        total
    }

    fn places(&self, text: &str, size_pt: f64, style: Style, faces: Faces<'_>, kerned: bool) -> Places {
        let base = size_pt * PX_PER_PT;
        let with_room = || Vec::with_capacity(text.len() + 1);
        let mut out = Places {
            laid: with_room(),
            flowing: with_room(),
            kerned: false,
        };
        // (as a viewer has it with its own kerning, wanted only where the layout kerns)
        let mut own_kerning = if kerned { with_room() } else { Vec::new() };
        let (mut laid, mut flowing, mut viewer) = (0.0, 0.0, 0.0);
        self.walk(text, size_pt, style, faces, |step| {
            if let Some((left, right, face)) = step.join.filter(|_| kerned) {
                let kern = kern_px(self.kerning, (left, right), base, face, style);
                out.kerned |= kern != 0.0;
                laid += kern;
                viewer += kern_px(KerningSource::FEATURE, (left, right), base, face, style);
            }
            if step.starts {
                out.laid.push(laid);
                out.flowing.push(flowing);
                if kerned {
                    own_kerning.push(viewer);
                }
            }
            laid += whole_eighths(step.laid);
            flowing += step.own;
            viewer += step.own;
        });
        out.laid.push(laid);
        out.flowing.push(flowing);
        if out.kerned {
            own_kerning.push(viewer);
            out.flowing = own_kerning;
        }
        out
    }

    fn kern_between(&self, left: &str, right: &str, size_pt: f64, style: Style, faces: Faces<'_>) -> f64 {
        let bold = style.bold;
        let (Some(first), Some(second)) = (left.chars().next_back(), right.chars().next()) else {
            return 0.0;
        };
        let (Some(before), Some(after)) = (last_cluster(left), clusters(right).next()) else {
            return 0.0;
        };
        if self.fallback(before, bold, faces).is_some() || self.fallback(after, bold, faces).is_some() {
            return 0.0;
        }
        let run = self.run_tables(faces);
        let (first, second) = (self.set_as(first), self.set_as(second));
        let table = |ch: char| Self::table_for(ch, &run);
        let face = table(first);
        match face {
            Some(f) if same(face, table(second)) => {
                kern_px(self.kerning, (first, second), size_pt * PX_PER_PT, f, style)
            }
            _ => 0.0,
        }
    }

    fn fallback_face(&self, cluster: &str, faces: Faces<'_>) -> Option<&'static str> {
        self.answered(cluster, false, faces)?.0
    }

    fn line_height_ratio(&self, _faces: Faces<'_>) -> f64 {
        DEFAULT_LINE_HEIGHT_RATIO
    }

    fn em_box(&self, faces: Faces<'_>) -> Option<(f64, f64)> {
        let answer = self.metrics(faces.latin).or_else(|| self.metrics(faces.east_asian))?;
        let f = answer.table()?;
        let upm = f64::from(f.units_per_em);
        Some((f64::from(f.ascender) / upm, f64::from(f.descender.unsigned_abs()) / upm))
    }

    fn reach(&self, faces: Faces<'_>, style: Style) -> Option<(f64, f64)> {
        let known = faces.latin.and_then(|family| self.office.reach(family, style));
        known.or_else(|| {
            let answer = self.metrics(faces.latin).or_else(|| self.metrics(faces.east_asian))?;
            Some(answer.table()?.reaches(style))
        })
    }

    fn line_box(&self, text: &str, faces: Faces<'_>) -> Option<f64> {
        let slot = clusters(text).find_map(|cluster| match fallback_cluster(cluster)? {
            FallbackScript::Han | FallbackScript::Hangul => Some(faces.east_asian),
            FallbackScript::Arabic | FallbackScript::Hebrew | FallbackScript::Thai | FallbackScript::Devanagari => {
                Some(faces.complex)
            }
            _ => None,
        });
        let answer = self.metrics(slot.flatten().or(faces.latin))?;
        let f = answer.table()?;
        let units = f64::from(f.ascender) + f64::from(f.descender.unsigned_abs()) + f64::from(f.line_gap.unwrap_or(0));
        Some(units / f64::from(f.units_per_em))
    }

    fn ascender_ratio(&self, faces: Faces<'_>) -> f64 {
        let answer = self.metrics(faces.latin).or_else(|| self.metrics(faces.east_asian));
        match answer.as_ref().and_then(Answer::table) {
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

    /// The tables' sum in eighths is the one the port defines, letter by letter.
    #[test]
    fn eighths_are_added_as_the_port_says() {
        struct Port<'m>(&'m TableMeasurer);
        impl DrawingMeasure for Port<'_> {
            fn width(&self, text: &str, size_pt: f64, style: Style, faces: Faces<'_>) -> f64 {
                self.0.width(text, size_pt, style, faces)
            }
            fn kern_between(&self, left: &str, right: &str, size_pt: f64, style: Style, faces: Faces<'_>) -> f64 {
                self.0.kern_between(left, right, size_pt, style, faces)
            }
            fn line_height_ratio(&self, faces: Faces<'_>) -> f64 {
                self.0.line_height_ratio(faces)
            }
            fn ascender_ratio(&self, faces: Faces<'_>) -> f64 {
                self.0.ascender_ratio(faces)
            }
        }
        let powerpoint = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
        for family in ["Calibri", "Open Sans", "Calibri Light", "No Such Face"] {
            let faces = Faces {
                latin: Some(family),
                ..Faces::default()
            };
            for text in ["AVATo Wavy, 14.7%", "жук 漢字 😀 ✓ ก"] {
                for style in [Style::REGULAR, Style::BOLD, Style::ITALIC] {
                    for (size, kerned) in [(9.0, false), (10.5, true), (18.0, true), (20.0 / 3.0, false)] {
                        let own = powerpoint.width_in_eighths(text, size, style, faces, kerned);
                        let port = Port(&powerpoint).width_in_eighths(text, size, style, faces, kerned);
                        assert!(
                            (own - port).abs() < 1e-9,
                            "{family} {text} {size} {kerned}: {own} {port}"
                        );
                    }
                }
            }
        }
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

    /// `powerpoint/observations/symbol-fallback.json` (the Mac's): a line with an arrow its face
    /// lacks is as wide as its own letters, kerned, and Times New Roman's arrow, one em, in every
    /// style; a check mark is Segoe UI Symbol's. The face named is the one measured in, and none
    /// where the run's face, laid out from its file, has the character.
    #[test]
    fn a_line_with_a_missing_character_is_its_own_width_and_the_fallback_glyphs() {
        let powerpoint = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
        let face = |latin| Faces {
            latin: Some(latin),
            ..Faces::default()
        };
        let em = 20.0 * PX_PER_PT;
        for style in [Style::REGULAR, Style::BOLD, Style::ITALIC, Style::BOLD_ITALIC] {
            for latin in ["Open Sans", "Raleway"] {
                let width = |text: &str| powerpoint.width(text, 20.0, style, face(latin));
                let own = width("Plan AV ") + width(" Two");
                assert!((width("Plan AV → Two") - own - em).abs() < 1e-9, "{latin} {style:?}");
                assert_eq!(powerpoint.fallback_face("→", face(latin)), Some("Times New Roman"));
            }
        }
        let sans = face("Open Sans");
        assert!((em * 0.75 - powerpoint.width("✓", 20.0, Style::REGULAR, sans)).abs() < em * 0.002);
        assert_eq!(powerpoint.fallback_face("✓", sans), Some("Segoe UI Symbol"));
        assert_eq!(powerpoint.fallback_face("😀", sans), Some("Segoe UI Emoji"));
        // Yu Gothic is drawn from another face's file and measured by its own widths, bold too
        let gothic = Faces {
            east_asian: Some("Yu Gothic"),
            ..sans
        };
        assert!((powerpoint.width("字", 20.0, Style::BOLD, gothic) - em).abs() < 1e-9);
        for own in ["≤", "ж", "a"] {
            assert_eq!(powerpoint.fallback_face(own, sans), None);
        }
        assert_eq!(powerpoint.fallback_face("→", face("Lato")), None);
        assert_eq!(powerpoint.fallback_face("→", face("Calibri")), None);
    }

    /// `powerpoint/observations/symbol-widths.json`, `unknown_font`: PowerPoint draws a run in a font
    /// it does not have as wide as one in Calibri, in Cyrillic, in Greek and in symbols as in Latin;
    /// the widths, in ems, are its own, off its window, where a pixel is a 48th of an em. A symbol
    /// falls back to the face it does in Calibri.
    #[test]
    fn a_font_nothing_is_known_of_is_measured_as_its_stand_in_in_every_script() {
        let powerpoint = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
        let face = |latin| Faces {
            latin: Some(latin),
            ..Faces::default()
        };
        let em = 24.0 * PX_PER_PT;
        let drawn = [
            ("ж", 0.689),
            ("Жаба и щит", 4.939),
            ("λόγος αβδ", 4.21),
            ("⇒★✓■●→", 4.564),
            ("5 ★ из 5", 3.481),
            ("naïve", 2.169),
        ];
        for latin in ["Inter", "Nosuch Sans", "Calibri"] {
            for (text, ems) in drawn {
                let width = powerpoint.width(text, 24.0, Style::REGULAR, face(latin)) / em;
                assert!((width - ems).abs() < 0.03, "{latin}: {text} {width}, PowerPoint {ems}");
            }
            for symbol in ["★", "■", "ж", "→"] {
                let fallback = |latin| powerpoint.fallback_face(symbol, face(latin));
                assert_eq!(fallback(latin), fallback("Calibri"), "{latin}: {symbol}");
            }
        }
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
