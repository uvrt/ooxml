//! Owns: the face an application draws a character with when the run's face lacks it (per-glyph
//! fallback), by the character's script ([`fallback_script`]) and whether the run names a
//! face for the character's slot ([`Slot`]): one table per application ([`POWERPOINT`],
//! [`WORD`]), measured (`crates/ooxml-oracle/powerpoint/observations/glyph-fallback.json`,
//! `crates/ooxml-oracle/word/observations/glyph-fallback.json`: PowerPoint 16.106 and Word
//! 16.106 on the oracle Mac, the faces from each one's PDF).
//!
//! Also owns the script data the fallback measures with (`data/faces-scripts.bin`, written by
//! `python/pptx2svg/tools/extract_font_metrics.py`): what each face PowerPoint has covers of
//! the fallback's blocks ([`covers`]), and the fallback faces' advances over them
//! ([`script_advance`]), each face decoded the first time it is asked for.
//!
//! Must not: load a font file, or know about runs.

use crate::substitutes::family_key;
use std::collections::HashMap;
use std::sync::OnceLock;

/// A script the fallback tables answer for: the blocks the probes measured, each with the
/// neighbouring blocks of the same writing system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FallbackScript {
    /// Han ideographs, kana, CJK punctuation and full-width forms (measured: 漢字永, あカの).
    Han,
    /// Hangul syllables and jamo (measured: 한글가).
    Hangul,
    /// Arabic and its presentation forms (measured: عبش).
    Arabic,
    /// Hebrew (measured: אשם).
    Hebrew,
    /// Thai (measured: กมส).
    Thai,
    /// Devanagari (measured: कमह).
    Devanagari,
    /// Greek (measured: αβΩ).
    Greek,
    /// Cyrillic (measured: жщЯ).
    Cyrillic,
    /// Arrows, technical and geometric symbols, dingbats (measured: ★ ✓).
    Symbol,
    /// Emoji (measured: 😀🎉👍).
    Emoji,
}

/// The script a character falls back by, `None` for one the tables do not cover.
#[must_use]
pub fn fallback_script(ch: char) -> Option<FallbackScript> {
    let c = u32::from(ch);
    let script = match c {
        0x0370..=0x03FF | 0x1F00..=0x1FFF => FallbackScript::Greek,
        0x0400..=0x052F | 0x1C80..=0x1C8F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F => FallbackScript::Cyrillic,
        0x0590..=0x05FF | 0xFB1D..=0xFB4F => FallbackScript::Hebrew,
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => {
            FallbackScript::Arabic
        }
        0x0900..=0x097F | 0xA8E0..=0xA8FF => FallbackScript::Devanagari,
        0x0E00..=0x0E7F => FallbackScript::Thai,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF => FallbackScript::Hangul,
        0x2190..=0x23FF | 0x2460..=0x27BF | 0x2900..=0x2BFF => FallbackScript::Symbol,
        0x2E80..=0x2FDF
        | 0x3000..=0x303F
        | 0x3040..=0x30FF
        | 0x31F0..=0x31FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xF900..=0xFAFF
        | 0xFF00..=0xFFEF
        | 0x20000..=0x2FA1F => FallbackScript::Han,
        0x1F300..=0x1FAFF => FallbackScript::Emoji,
        _ => return None,
    };
    Some(script)
}

/// Whether the run names a face for the character's slot (East Asian for Han and Hangul,
/// complex script for Arabic, Hebrew, Thai and Devanagari, Latin otherwise) that lacks it, or
/// names none there (an empty or absent slot, a theme pointer naming nothing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// The run names no face for the slot.
    Empty,
    /// The run names a face for the slot, and that face lacks the character.
    Stated,
}

/// What an application falls back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    /// This face (Office ships each one named here).
    Face(&'static str),
    /// Measured to a face only the Mac has; which face stands for it is not ruled yet (the
    /// caller does what it does for a script the table has no row for).
    Undecided,
}

/// One row of a table: a script, the slot state it holds for (`None`: either), its fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FallbackRow {
    /// The script.
    pub script: FallbackScript,
    /// The slot state the row holds for; `None` for both.
    pub slot: Option<Slot>,
    /// The fallback.
    pub fallback: Fallback,
}

/// An application's per-glyph fallback: rows in order, the first matching one answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FallbackOrder {
    /// The rows.
    pub rows: &'static [FallbackRow],
}

impl FallbackOrder {
    /// What the application falls back to for `ch` with the slot `slot`; `None` where the table
    /// has no row for the character's script.
    #[must_use]
    pub fn fallback(&self, ch: char, slot: Slot) -> Option<Fallback> {
        let script = fallback_script(ch)?;
        self.rows
            .iter()
            .find(|r| r.script == script && r.slot.is_none_or(|s| s == slot))
            .map(|r| r.fallback)
    }

    /// The face the application falls back to for `ch`, `None` where it is undecided or the
    /// table has no row.
    #[must_use]
    pub fn face(&self, ch: char, slot: Slot) -> Option<&'static str> {
        match self.fallback(ch, slot)? {
            Fallback::Face(face) => Some(face),
            Fallback::Undecided => None,
        }
    }
}

const fn row(script: FallbackScript, slot: Option<Slot>, face: &'static str) -> FallbackRow {
    FallbackRow {
        script,
        slot,
        fallback: Fallback::Face(face),
    }
}

const EMOJI_UNDECIDED: FallbackRow = FallbackRow {
    script: FallbackScript::Emoji,
    slot: None,
    fallback: Fallback::Undecided,
};

/// PowerPoint's (`powerpoint/observations/glyph-fallback.json`). Where PowerPoint and Word
/// differ: Arabic and Hebrew (Arial with no complex-script face, Times New Roman under a stated
/// one; Word: Times New Roman) and Thai (Angsana New with no complex-script face; Word:
/// Browallia New). Emoji: Apple Color Emoji on the Mac, undecided.
pub const POWERPOINT: FallbackOrder = FallbackOrder {
    rows: &[
        row(FallbackScript::Han, None, "MS Gothic"),
        row(FallbackScript::Hangul, None, "Malgun Gothic"),
        row(FallbackScript::Arabic, Some(Slot::Empty), "Arial"),
        row(FallbackScript::Arabic, Some(Slot::Stated), "Times New Roman"),
        row(FallbackScript::Hebrew, Some(Slot::Empty), "Arial"),
        row(FallbackScript::Hebrew, Some(Slot::Stated), "Times New Roman"),
        row(FallbackScript::Thai, Some(Slot::Empty), "Angsana New"),
        row(FallbackScript::Thai, Some(Slot::Stated), "Browallia New"),
        row(FallbackScript::Devanagari, None, "Mangal"),
        row(FallbackScript::Greek, None, "Cambria"),
        row(FallbackScript::Cyrillic, None, "Cambria"),
        row(FallbackScript::Symbol, None, "Segoe UI Symbol"),
        EMOJI_UNDECIDED,
    ],
};

/// Word's (`word/observations/glyph-fallback.json`). Where Word and PowerPoint differ: Han
/// under a stated East Asian face (MS Mincho; PowerPoint: MS Gothic). Emoji: Apple Color Emoji
/// on the Mac, undecided.
pub const WORD: FallbackOrder = FallbackOrder {
    rows: &[
        row(FallbackScript::Han, Some(Slot::Empty), "MS Gothic"),
        row(FallbackScript::Han, Some(Slot::Stated), "MS Mincho"),
        row(FallbackScript::Hangul, None, "Malgun Gothic"),
        row(FallbackScript::Arabic, None, "Times New Roman"),
        row(FallbackScript::Hebrew, None, "Times New Roman"),
        row(FallbackScript::Thai, None, "Browallia New"),
        row(FallbackScript::Devanagari, None, "Mangal"),
        row(FallbackScript::Greek, None, "Cambria"),
        row(FallbackScript::Cyrillic, None, "Cambria"),
        row(FallbackScript::Symbol, None, "Segoe UI Symbol"),
        EMOJI_UNDECIDED,
    ],
};

/// One face's script data: the code point ranges its `cmap` covers of the fallback's blocks,
/// and for a fallback face its units per em and advance runs (every covered code point from
/// the first to the last of a run has its advance), upright and bold.
#[derive(Debug, Default)]
struct ScriptFace {
    covers: Vec<(u32, u32)>,
    units_per_em: Option<u32>,
    widths: Vec<(u32, u32, u32)>,
    bold_widths: Vec<(u32, u32, u32)>,
}

struct Packed {
    blob: &'static [u8],
    face: OnceLock<Option<ScriptFace>>,
}

fn packed() -> &'static HashMap<String, Packed> {
    static PACKED: OnceLock<HashMap<String, Packed>> = OnceLock::new();
    PACKED.get_or_init(|| {
        crate::pack::index(include_bytes!("../data/faces-scripts.bin"))
            .into_iter()
            .map(|(name, blob)| {
                (
                    family_key(&name),
                    Packed {
                        blob,
                        face: OnceLock::new(),
                    },
                )
            })
            .collect()
    })
}

fn script_face(family: &str) -> Option<&'static ScriptFace> {
    let packed = packed()
        .get(&family_key(family))
        .or_else(|| packed().get(&family_key(crate::office::english_family(family)?)))?;
    packed
        .face
        .get_or_init(|| crate::pack::rows(packed.blob).map(|rows| parse(&rows)))
        .as_ref()
}

fn hex(text: &str) -> Option<u32> {
    u32::from_str_radix(text, 16).ok()
}

fn range(text: &str) -> Option<(u32, u32)> {
    let (a, b) = text.split_once('-')?;
    Some((hex(a)?, hex(b)?))
}

fn runs(field: &str) -> Vec<(u32, u32, u32)> {
    field
        .split(' ')
        .filter_map(|run| {
            let (span, advance) = run.split_once(':')?;
            let (a, b) = range(span)?;
            Some((a, b, advance.parse().ok()?))
        })
        .collect()
}

fn parse(rows: &str) -> ScriptFace {
    let mut face = ScriptFace::default();
    for line in rows.lines() {
        let Some((kind, field)) = line.split_once('\t') else {
            continue;
        };
        match kind {
            "covers" => face.covers = field.split(' ').filter_map(range).collect(),
            "upem" => face.units_per_em = field.parse().ok(),
            "widths" => face.widths = runs(field),
            "bold-widths" => face.bold_widths = runs(field),
            _ => {}
        }
    }
    face
}

fn in_ranges(ranges: &[(u32, u32)], c: u32) -> bool {
    let at = ranges.partition_point(|(_, last)| *last < c);
    ranges.get(at).is_some_and(|(first, _)| *first <= c)
}

fn run_advance(runs: &[(u32, u32, u32)], c: u32) -> Option<u32> {
    let at = runs.partition_point(|(_, last, _)| *last < c);
    runs.get(at)
        .filter(|(first, _, _)| *first <= c)
        .map(|(_, _, advance)| *advance)
}

/// Whether the face `family` names has `ch`, for a character of the fallback's blocks
/// ([`fallback_script`]); `None` where the pack has no row for the face or the character is
/// outside the blocks (the caller then keeps what it does without a fallback).
#[must_use]
pub fn covers(family: &str, ch: char) -> Option<bool> {
    fallback_script(ch)?;
    let face = script_face(family)?;
    Some(in_ranges(&face.covers, u32::from(ch)))
}

/// `ch`'s advance in the fallback face `family` and its units per em, bold from its bold cut
/// where it has one (`bold_cut` says which); `None` where the pack holds no advances for the
/// face or the face lacks the character.
#[must_use]
pub fn script_advance(family: &str, ch: char, bold: bool) -> Option<ScriptAdvance> {
    let face = script_face(family)?;
    let c = u32::from(ch);
    if !in_ranges(&face.covers, c) {
        return None;
    }
    let units_per_em = face.units_per_em?;
    let bold_advance = if bold { run_advance(&face.bold_widths, c) } else { None };
    Some(ScriptAdvance {
        advance: bold_advance.or_else(|| run_advance(&face.widths, c))?,
        units_per_em,
        bold_cut: bold_advance.is_some(),
    })
}

/// A fallback face's advance for a character ([`script_advance`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptAdvance {
    /// The advance, font units.
    pub advance: u32,
    /// The face's units per em.
    pub units_per_em: u32,
    /// Whether the advance is the bold cut's (a bold run of a face with no bold cut is the
    /// upright's, which the caller emboldens as it does a face's).
    pub bold_cut: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_measured_character_falls_back_as_measured() {
        for ch in "漢字永あカの".chars() {
            assert_eq!(POWERPOINT.face(ch, Slot::Stated), Some("MS Gothic"));
            assert_eq!(WORD.face(ch, Slot::Empty), Some("MS Gothic"));
            assert_eq!(WORD.face(ch, Slot::Stated), Some("MS Mincho"));
        }
        assert_eq!(POWERPOINT.face('ก', Slot::Empty), Some("Angsana New"));
        assert_eq!(POWERPOINT.face('ก', Slot::Stated), Some("Browallia New"));
        assert_eq!(WORD.face('ก', Slot::Empty), Some("Browallia New"));
        assert_eq!(POWERPOINT.face('ע', Slot::Empty), Some("Arial"));
        assert_eq!(WORD.face('ע', Slot::Empty), Some("Times New Roman"));
        for ch in "αβΩжщЯ".chars() {
            assert_eq!(POWERPOINT.face(ch, Slot::Empty), Some("Cambria"));
            assert_eq!(WORD.face(ch, Slot::Empty), Some("Cambria"));
        }
        assert_eq!(POWERPOINT.face('★', Slot::Empty), Some("Segoe UI Symbol"));
        assert_eq!(POWERPOINT.fallback('😀', Slot::Empty), Some(Fallback::Undecided));
        assert_eq!(POWERPOINT.face('😀', Slot::Empty), None);
        assert_eq!(WORD.fallback('a', Slot::Empty), None);
    }

    /// `faces-scripts.bin` against the faces' `hmtx` (`glyph-fallback.json`'s advances):
    /// MS Gothic 漢 one em, Angsana New ก 1622/4096 em (PowerPoint's bounds: 0.3937), Mangal क 0.7813 em; Calibri covers Cyrillic,
    /// not Thai; Bauhaus 93 neither.
    #[test]
    fn the_script_pack_holds_what_the_faces_cover_and_their_advances() {
        let em = |family: &str, ch: char| {
            script_advance(family, ch, false).map(|a| f64::from(a.advance) / f64::from(a.units_per_em))
        };
        assert_eq!(em("MS Gothic", '漢'), Some(1.0));
        assert_eq!(em("MS Gothic", 'カ'), Some(1.0));
        assert_eq!(em("Angsana New", 'ก'), Some(1622.0 / 4096.0));
        assert!((em("Mangal", 'क').unwrap() - 0.7813).abs() < 0.001);
        assert_eq!(covers("Calibri", 'ж'), Some(true));
        assert_eq!(covers("Calibri", 'ก'), Some(false));
        assert_eq!(covers("Bauhaus 93", 'ж'), Some(false));
        assert_eq!(covers("Calibri", 'a'), None);
        assert!(script_advance("Malgun Gothic", '한', true).is_some_and(|a| a.bold_cut));
        assert!(script_advance("MS Gothic", '漢', true).is_some_and(|a| !a.bold_cut));
    }
}
