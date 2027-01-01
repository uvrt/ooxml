//! Owns: the face an application draws a character with when the run's face lacks it (per-glyph
//! fallback), by the character's script ([`fallback_script`]) and whether the run names a
//! face for the character's slot ([`Slot`]): one table per application ([`POWERPOINT`],
//! [`WORD`]), measured (`crates/ooxml-oracle/powerpoint/observations/glyph-fallback.json`,
//! `crates/ooxml-oracle/word/observations/glyph-fallback.json`: PowerPoint 16.106 and Word
//! 16.106 on the oracle Mac, the faces from each one's PDF).
//!
//! Also owns the script data the fallback measures with (`data/faces-scripts.bin`, written by
//! `crates/ooxml-fonts/tools/extract_font_metrics.py`): what each face PowerPoint has covers of
//! the fallback's blocks ([`covers`]) and of punctuation ([`has_sign`]), and the fallback faces'
//! advances over the blocks ([`script_advance`]), each face decoded the first time it is asked for.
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
    /// The symbols among them that PowerPoint for the Mac takes from Times New Roman: ← ↑ → ↓,
    /// squares, triangles, circles, box lines (`powerpoint/observations/symbol-fallback.json`).
    TimesSymbol,
    /// The symbols among them that PowerPoint for Windows takes from Cambria Math: ⇒ ⇔ ◆ ◇ ① ❶
    /// (`powerpoint/observations/windows/symbols.json`).
    MathSymbol,
    /// The box lines among them that PowerPoint for Windows takes from MS Gothic, one em wide:
    /// │ ┌ ┼ ━ (the same observation).
    BoxLine,
    /// What PowerPoint for Windows takes from Cambria Math outside those blocks: ℃ ℉ ⟵ ⟶, double-struck
    /// ℝ, angle brackets, maths letters (the same observation). Word's table has no row for it.
    MathSign,
    /// An emoji: a pictographic character in emoji presentation, with its variation selector,
    /// skin tone or keycap mark (measured: 😀🎉👍; Windows: ❤️ 👍🏽 1️⃣ ✅ ⭐).
    Emoji,
    /// Emoji a zero width joiner joins into one (Windows: 👨‍👩‍👧).
    EmojiSequence,
    /// A flag: two regional indicators (Windows: 🇳🇱).
    EmojiFlag,
}

impl FallbackScript {
    /// Whether its characters are letters, set in words; else each is a symbol of its own.
    #[must_use]
    pub const fn writes_words(self) -> bool {
        use FallbackScript::{BoxLine, Emoji, EmojiFlag, EmojiSequence, MathSign, MathSymbol, Symbol, TimesSymbol};
        !matches!(
            self,
            Symbol | TimesSymbol | MathSymbol | BoxLine | MathSign | Emoji | EmojiSequence | EmojiFlag
        )
    }
}

/// The symbols a text falls back to Times New Roman for, as PowerPoint for the Mac draws them
/// ([`FallbackScript::TimesSymbol`]; `powerpoint/observations/symbol-fallback.json`).
const TIMES_SYMBOLS: &str = "←↑→↓↨─═║╒╓╔╕╖╗╘╙╚╛╜╝╞╟╠╡╢╣╤╥╦╧╨╩╪╫╬▀▄█▌▐░▒▓■□▬▲►▼◄○◌●◘◙◦";

/// The symbols a text falls back to Cambria Math for, as PowerPoint for Windows draws them
/// ([`FallbackScript::MathSymbol`]), outside the blocks of arrows and operators it takes from there
/// whole, [`PICTURE_ARROWS`] aside ([`fallback_script`]; 94 of the characters measured one by one).
const MATH_SYMBOLS: &str = "⌈⌉⌊⌋⌘⌥⏎▷▸▽▾△◁◆◇◈◉◎◯";

/// The arrows PowerPoint draws in a face that is not known, as wide as none of these tables says.
const PICTURE_ARROWS: &str = "↔↕↖↗↘↙";

/// The lines a text falls back to MS Gothic for there ([`FallbackScript::BoxLine`]).
const BOX_LINES: &str = "━│┃┌┏┐┓└┗┘┛├┣┤┫┬┳┴┻┼╋";

/// The script a character falls back by, `None` for one the tables do not cover.
#[must_use]
pub fn fallback_script(ch: char) -> Option<FallbackScript> {
    let c = u32::from(ch);
    let script = match c {
        0x0370..=0x03FF | 0x1F00..=0x1FFF => FallbackScript::Greek,
        0x0400..=0x052F | 0x1C80..=0x1C8F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F => FallbackScript::Cyrillic,
        0x0590..=0x05FF | 0xFB1D..=0xFB4F => FallbackScript::Hebrew,
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFE => {
            FallbackScript::Arabic
        }
        0x0900..=0x097F | 0xA8E0..=0xA8FF => FallbackScript::Devanagari,
        0x0E00..=0x0E7F => FallbackScript::Thai,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF => FallbackScript::Hangul,
        0x2190..=0x25FF if TIMES_SYMBOLS.contains(ch) => FallbackScript::TimesSymbol,
        0x2190..=0x25FF if BOX_LINES.contains(ch) => FallbackScript::BoxLine,
        0x2190..=0x25FF if MATH_SYMBOLS.contains(ch) => FallbackScript::MathSymbol,
        0x2190..=0x22FF if !PICTURE_ARROWS.contains(ch) => FallbackScript::MathSymbol,
        0x2460..=0x2473 | 0x2776..=0x277F | 0x2900..=0x297F => FallbackScript::MathSymbol,
        0x2102 | 0x2103 | 0x2109 | 0x2115 | 0x211A | 0x211D | 0x2124 => FallbackScript::MathSign,
        0x27E6..=0x27EE | 0x27F0..=0x27FF | 0x1D400..=0x1D7FF => FallbackScript::MathSign,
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

/// The characters below U+1F000 whose default presentation is emoji (Unicode's
/// `Emoji_Presentation`): measured as emoji with no variation selector (Windows: ✅ ❌ ⭐ ⏰
/// ⌚), where another symbol (☀) is text unless U+FE0F follows it.
const EMOJI_PRESENTATION: &[(u32, u32)] = &[
    (0x231A, 0x231B),
    (0x23E9, 0x23EC),
    (0x23F0, 0x23F0),
    (0x23F3, 0x23F3),
    (0x25FD, 0x25FE),
    (0x2614, 0x2615),
    (0x2648, 0x2653),
    (0x267F, 0x267F),
    (0x2693, 0x2693),
    (0x26A1, 0x26A1),
    (0x26AA, 0x26AB),
    (0x26BD, 0x26BE),
    (0x26C4, 0x26C5),
    (0x26CE, 0x26CE),
    (0x26D4, 0x26D4),
    (0x26EA, 0x26EA),
    (0x26F2, 0x26F3),
    (0x26F5, 0x26F5),
    (0x26FA, 0x26FA),
    (0x26FD, 0x26FD),
    (0x2705, 0x2705),
    (0x270A, 0x270B),
    (0x2728, 0x2728),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2795, 0x2797),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
];

/// The script a cluster (`ooxml_text::script::clusters`: one character, or an emoji sequence)
/// falls back by: an emoji sequence joined by U+200D, a flag, a character with U+FE0F, a skin
/// tone or a keycap mark, or one whose default presentation is emoji, by the emoji rows; a
/// character with U+FE0E, or any other, by its own script ([`fallback_script`]).
#[must_use]
pub fn fallback_cluster(cluster: &str) -> Option<FallbackScript> {
    let mut chars = cluster.chars();
    let first = chars.next()?;
    let rest = chars.as_str();
    let c = u32::from(first);
    if rest.is_empty() && c < 0x2190 {
        // (no emoji below the arrows but by what follows it)
        return fallback_script(first);
    }
    if rest.contains('\u{FE0E}') {
        return fallback_script(first);
    }
    if rest.contains('\u{200D}') {
        return Some(FallbackScript::EmojiSequence);
    }
    if (0x1F1E6..=0x1F1FF).contains(&c) && !rest.is_empty() {
        return Some(FallbackScript::EmojiFlag);
    }
    let modified = rest
        .chars()
        .any(|m| matches!(u32::from(m), 0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF));
    if modified || EMOJI_PRESENTATION.iter().any(|&(lo, hi)| (lo..=hi).contains(&c)) {
        return Some(FallbackScript::Emoji);
    }
    fallback_script(first)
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
    /// This face (Office ships each one named here; its advances are the script pack's).
    Face(&'static str),
    /// A face Office for the Mac does not ship, with the advance the application gives each
    /// cluster of the script, measured on Windows: `advance / units_per_em` em.
    Measured {
        /// The face.
        face: &'static str,
        /// The advance, in `units_per_em`.
        advance: u32,
        /// The units the advance is in, per em.
        units_per_em: u32,
    },
    /// A Windows face Office does not ship, so no widths of it are measured: the caller
    /// measures it as it does a missing face (missing-face-calibri-2026-12-02). Emoji's
    /// Segoe UI Emoji, by decision emoji-follows-windows-2026-12-03: the fallback follows
    /// Windows Office, not the Mac's Apple Color Emoji.
    Unmeasured(&'static str),
}

impl Fallback {
    /// The face.
    #[must_use]
    pub const fn family(self) -> &'static str {
        match self {
            Fallback::Face(face) | Fallback::Measured { face, .. } | Fallback::Unmeasured(face) => face,
        }
    }
}

/// Where a row was measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// Office on Windows (`powerpoint/observations/windows/emoji-probe.json`); followed where
    /// it and the Mac differ (decision fallback-follows-windows-2026-12-03).
    Windows,
    /// Office on the Mac (`observations/glyph-fallback.json`), where Windows agrees or is not
    /// measured.
    Mac,
}

/// One row of a table: a script, the slot state it holds for (`None`: either), its fallback,
/// and the probe it was measured by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FallbackRow {
    /// The script.
    pub script: FallbackScript,
    /// The slot state the row holds for; `None` for both.
    pub slot: Option<Slot>,
    /// The fallback.
    pub fallback: Fallback,
    /// The probe that measured it.
    pub source: Probe,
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
        self.for_script(fallback_script(ch)?, slot)
    }

    /// What the application falls back to for a cluster ([`fallback_cluster`]).
    #[must_use]
    pub fn for_cluster(&self, cluster: &str, slot: Slot) -> Option<Fallback> {
        self.for_script(fallback_cluster(cluster)?, slot)
    }

    /// What the application falls back to for `script` with the slot `slot`.
    #[must_use]
    pub fn for_script(&self, script: FallbackScript, slot: Slot) -> Option<Fallback> {
        self.rows
            .iter()
            .find(|r| r.script == script && r.slot.is_none_or(|s| s == slot))
            .map(|r| r.fallback)
    }

    /// The face the application falls back to for `ch`, `None` where the table has no row.
    #[must_use]
    pub fn face(&self, ch: char, slot: Slot) -> Option<&'static str> {
        self.fallback(ch, slot).map(Fallback::family)
    }

    /// The families a rasteriser draws `ch` in, best first, in a text whose face lacks it: the
    /// face the application falls back to, whether the run names one for the character's slot or
    /// not, each followed by its substitute. Empty where the table has no row.
    #[must_use]
    pub fn drawn_families(&self, ch: char) -> Vec<&'static str> {
        let Some(script) = fallback_cluster(ch.encode_utf8(&mut [0; 4])) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for slot in [Slot::Empty, Slot::Stated] {
            let Some(face) = self.for_script(script, slot).map(Fallback::family) else {
                continue;
            };
            let substitute = crate::substitutes::substitution_for(face).map(|row| row.substitute.as_str());
            for name in [Some(face), substitute].into_iter().flatten() {
                if !out.contains(&name) {
                    out.push(name);
                }
            }
        }
        out
    }

    /// The face `ch` is drawn in where the run names `named` for the character's slot (`None`:
    /// it names none): that face where it has `ch` ([`covers`]), else the face the application
    /// falls back to -- the face the measurer measures `ch` in, so a drawing names it.
    /// `None` where `named`'s coverage is unknown or the table has no row for the script.
    #[must_use]
    pub fn drawn_face<'a>(&self, ch: char, named: Option<&'a str>) -> Option<&'a str> {
        let slot = match named {
            None => Slot::Empty,
            Some(face) => match covers(face, ch)? {
                true => return Some(face),
                false => Slot::Stated,
            },
        };
        self.face(ch, slot)
    }
}

const fn row(script: FallbackScript, slot: Option<Slot>, face: &'static str, source: Probe) -> FallbackRow {
    FallbackRow {
        script,
        slot,
        fallback: Fallback::Face(face),
        source,
    }
}

/// A cluster of `script` in Segoe UI Emoji at `advance / 1600` em, as Windows PowerPoint
/// measures it in every face (`windows/emoji-probe.json`, 20 pt): Office for the Mac does not
/// ship the face (emoji-follows-windows-2026-12-03).
const fn emoji(script: FallbackScript, advance: u32) -> FallbackRow {
    FallbackRow {
        script,
        slot: None,
        fallback: Fallback::Measured {
            face: "Segoe UI Emoji",
            advance,
            units_per_em: 1600,
        },
        source: Probe::Windows,
    }
}

/// An emoji in Segoe UI Emoji with no advance measured (Word's, until Word is probed on
/// Windows): measured as a missing face is.
const fn emoji_unmeasured(script: FallbackScript) -> FallbackRow {
    FallbackRow {
        script,
        slot: None,
        fallback: Fallback::Unmeasured("Segoe UI Emoji"),
        source: Probe::Windows,
    }
}

/// PowerPoint's, Windows' where Windows and the Mac differ (fallback-follows-windows-2026-12-03):
/// Han and kana with no East Asian face in Yu Gothic (the Mac: MS Gothic), Greek and Cyrillic in Aptos (the Mac:
/// Cambria), emoji in Segoe UI Emoji (the Mac: Apple Color Emoji). Where PowerPoint and Word
/// differ: Arabic and Hebrew (Arial with no complex-script face, Times New Roman under a stated
/// one; Word: Times New Roman) and Thai (Angsana New with no complex-script face; Word:
/// Browallia New).
pub const POWERPOINT: FallbackOrder = FallbackOrder {
    rows: &[
        row(FallbackScript::Han, Some(Slot::Empty), "Yu Gothic", Probe::Windows),
        // Windows measured no stated East Asian face: the Mac's, until it does
        row(FallbackScript::Han, Some(Slot::Stated), "MS Gothic", Probe::Mac),
        row(FallbackScript::Hangul, None, "Malgun Gothic", Probe::Windows),
        row(FallbackScript::Arabic, Some(Slot::Empty), "Arial", Probe::Windows),
        row(
            FallbackScript::Arabic,
            Some(Slot::Stated),
            "Times New Roman",
            Probe::Mac,
        ),
        row(FallbackScript::Hebrew, Some(Slot::Empty), "Arial", Probe::Windows),
        row(
            FallbackScript::Hebrew,
            Some(Slot::Stated),
            "Times New Roman",
            Probe::Mac,
        ),
        row(FallbackScript::Thai, Some(Slot::Empty), "Angsana New", Probe::Windows),
        row(FallbackScript::Thai, Some(Slot::Stated), "Browallia New", Probe::Mac),
        row(FallbackScript::Devanagari, None, "Mangal", Probe::Windows),
        row(FallbackScript::Greek, None, "Aptos", Probe::Windows),
        row(FallbackScript::Cyrillic, None, "Aptos", Probe::Windows),
        row(FallbackScript::Symbol, None, "Segoe UI Symbol", Probe::Windows),
        // measured on the Mac only (PowerPoint 16.106, `symbol-fallback.json`), in the run's
        // weight and slant; what Windows PowerPoint draws them in is open
        row(FallbackScript::TimesSymbol, None, "Times New Roman", Probe::Mac),
        row(FallbackScript::MathSymbol, None, "Cambria Math", Probe::Windows),
        row(FallbackScript::MathSign, None, "Cambria Math", Probe::Windows),
        // Yu Gothic for some text faces, as wide: which is open (`windows/symbols.json`)
        row(FallbackScript::BoxLine, None, "MS Gothic", Probe::Windows),
        emoji(FallbackScript::Emoji, 2200),
        emoji(FallbackScript::EmojiSequence, 2010),
        emoji(FallbackScript::EmojiFlag, 1560),
    ],
};

/// Word's, measured on the Mac (`word/observations/glyph-fallback.json`; Word on Windows is
/// not probed yet). Where Word and PowerPoint differ: Han under a stated East Asian face (MS
/// Mincho; PowerPoint: Yu Gothic). Emoji: Segoe UI Emoji (emoji-follows-windows-2026-12-03),
/// its advances unmeasured.
pub const WORD: FallbackOrder = FallbackOrder {
    rows: &[
        row(FallbackScript::Han, Some(Slot::Empty), "MS Gothic", Probe::Mac),
        row(FallbackScript::Han, Some(Slot::Stated), "MS Mincho", Probe::Mac),
        row(FallbackScript::Hangul, None, "Malgun Gothic", Probe::Mac),
        row(FallbackScript::Arabic, None, "Times New Roman", Probe::Mac),
        row(FallbackScript::Hebrew, None, "Times New Roman", Probe::Mac),
        row(FallbackScript::Thai, None, "Browallia New", Probe::Mac),
        row(FallbackScript::Devanagari, None, "Mangal", Probe::Mac),
        row(FallbackScript::Greek, None, "Cambria", Probe::Mac),
        row(FallbackScript::Cyrillic, None, "Cambria", Probe::Mac),
        row(FallbackScript::Symbol, None, "Segoe UI Symbol", Probe::Mac),
        // not measured in Word: as its other symbols
        row(FallbackScript::TimesSymbol, None, "Segoe UI Symbol", Probe::Mac),
        row(FallbackScript::MathSymbol, None, "Segoe UI Symbol", Probe::Mac),
        row(FallbackScript::BoxLine, None, "Segoe UI Symbol", Probe::Mac),
        emoji_unmeasured(FallbackScript::Emoji),
        emoji_unmeasured(FallbackScript::EmojiSequence),
        emoji_unmeasured(FallbackScript::EmojiFlag),
    ],
};

/// One face's script data: the code point ranges its `cmap` covers of the fallback's blocks,
/// and for a fallback face its units per em and advance runs (every covered code point from
/// the first to the last of a run has its advance), upright and bold.
#[derive(Debug, Default)]
struct ScriptFace {
    covers: Vec<(u32, u32)>,
    /// What it covers of [`has_sign`]'s characters; `None` where the pack does not say.
    signs: Option<Vec<(u32, u32)>>,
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
            "signs" => face.signs = Some(field.split(' ').filter_map(range).collect()),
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

/// Whether the face `family` names has `ch`, a soft hyphen, a character of general punctuation
/// (spaces, dashes, joiners), a minus sign or a zero width no-break space; `None` for any other, and
/// where the pack does not say. Apart from [`covers`], by which text is measured: these are
/// measured from a face's table ([`crate::invisible`]).
#[must_use]
pub fn has_sign(family: &str, ch: char) -> Option<bool> {
    let c = u32::from(ch);
    matches!(c, 0x00AD | 0x2000..=0x206F | 0x2212 | 0xFEFF)
        .then(|| Some(in_ranges(script_face(family)?.signs.as_ref()?, c)))
        .flatten()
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

    /// The face a character is drawn in: the named face where it has the character, else the
    /// fallback by whether a face was named.
    #[test]
    fn a_character_is_drawn_in_the_face_that_has_it() {
        assert_eq!(POWERPOINT.drawn_face('あ', None), Some("Yu Gothic"));
        assert_eq!(POWERPOINT.drawn_face('あ', Some("Calibri")), Some("MS Gothic"));
        assert_eq!(POWERPOINT.drawn_face('あ', Some("MS Mincho")), Some("MS Mincho"));
        assert_eq!(POWERPOINT.drawn_face('あ', Some("No Such Face")), None);
    }

    /// What PowerPoint for Windows takes from Cambria Math and MS Gothic; Word's answers stay.
    #[test]
    fn symbols_of_cambria_math_and_ms_gothic_are_powerpoints_alone() {
        for ch in "⇒⇔↻◆▸①⑮⑳❶❿≡⇕↩⊆⌈⤷".chars() {
            assert_eq!(POWERPOINT.face(ch, Slot::Stated), Some("Cambria Math"), "{ch}");
            assert_eq!(WORD.face(ch, Slot::Stated), Some("Segoe UI Symbol"), "{ch}");
        }
        for ch in "℃℉⟵⟶⟷⟲⟨ℝ𝑥".chars() {
            assert_eq!(POWERPOINT.face(ch, Slot::Stated), Some("Cambria Math"), "{ch}");
            assert_eq!(
                (WORD.face(ch, Slot::Stated), WORD.drawn_families(ch)),
                (None, vec![]),
                "{ch}"
            );
        }
        for ch in "│┌┼━".chars() {
            assert_eq!(POWERPOINT.face(ch, Slot::Stated), Some("MS Gothic"), "{ch}");
            assert_eq!(WORD.face(ch, Slot::Stated), Some("Segoe UI Symbol"), "{ch}");
        }
        for ch in "➀↔↘⬏".chars() {
            assert_eq!(POWERPOINT.face(ch, Slot::Stated), Some("Segoe UI Symbol"), "{ch}");
        }
    }

    /// PowerPoint: Windows' faces where Windows and the Mac differ (Yu Gothic, Aptos, Segoe UI
    /// Emoji; fallback-follows-windows-2026-12-03); Word: the Mac's.
    #[test]
    fn each_measured_character_falls_back_as_measured() {
        for ch in "漢字永あカの".chars() {
            assert_eq!(POWERPOINT.face(ch, Slot::Empty), Some("Yu Gothic"));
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
            assert_eq!(POWERPOINT.face(ch, Slot::Stated), Some("Aptos"));
            assert_eq!(WORD.face(ch, Slot::Stated), Some("Cambria"));
        }
        assert_eq!(POWERPOINT.face('★', Slot::Empty), Some("Segoe UI Symbol"));
        for ch in "→●▲■".chars() {
            assert_eq!(POWERPOINT.face(ch, Slot::Stated), Some("Times New Roman"));
            assert_eq!(WORD.face(ch, Slot::Stated), Some("Segoe UI Symbol"));
        }
        assert_eq!(POWERPOINT.drawn_families('→'), ["Times New Roman", "Tinos"]);
        assert_eq!(
            POWERPOINT.drawn_families('漢'),
            ["Yu Gothic", "Noto Sans JP", "MS Gothic"]
        );
        assert!(POWERPOINT.drawn_families('a').is_empty());
    }

    /// An emoji is a cluster of Segoe UI Emoji, as wide as Windows draws it; one shown as text is a symbol.
    #[test]
    fn emoji_fall_back_by_the_cluster() {
        let segoe = |advance| {
            Some(Fallback::Measured {
                face: "Segoe UI Emoji",
                advance,
                units_per_em: 1600,
            })
        };
        assert_eq!(POWERPOINT.for_cluster("😀", Slot::Stated), segoe(2200));
        assert_eq!(POWERPOINT.for_cluster("✅", Slot::Stated), segoe(2200));
        assert_eq!(POWERPOINT.for_cluster("❤\u{FE0F}", Slot::Stated), segoe(2200));
        assert_eq!(POWERPOINT.for_cluster("1\u{FE0F}\u{20E3}", Slot::Stated), segoe(2200));
        assert_eq!(
            POWERPOINT.for_cluster("👨\u{200D}👩\u{200D}👧", Slot::Stated),
            segoe(2010)
        );
        assert_eq!(POWERPOINT.for_cluster("🇳🇱", Slot::Stated), segoe(1560));
        // text presentation: the symbol row
        assert_eq!(
            POWERPOINT.for_cluster("☀", Slot::Stated),
            Some(Fallback::Face("Segoe UI Symbol"))
        );
        assert_eq!(
            WORD.for_cluster("😀", Slot::Empty),
            Some(Fallback::Unmeasured("Segoe UI Emoji"))
        );
        assert_eq!(WORD.fallback('a', Slot::Empty), None);
    }

    /// The Windows probe's pins (`windows/emoji-probe.json`): Yu Gothic 中 and あ one em, Aptos
    /// ж 0.725 em and α 0.5625 em, Segoe UI Symbol ☀ 0.84375 em -- PowerPoint's bounds, to its
    /// 1/1600 em grid, against the Mac's faces' `hmtx`.
    #[test]
    fn the_windows_faces_measure_as_windows_powerpoint_draws_them() {
        let em = |family: &str, ch: char| {
            script_advance(family, ch, false).map(|a| f64::from(a.advance) / f64::from(a.units_per_em))
        };
        assert_eq!(em("Yu Gothic", '中'), Some(1.0));
        assert_eq!(em("Yu Gothic", 'あ'), Some(1.0));
        for (ch, windows) in [('ж', 0.725), ('α', 0.5625)] {
            assert!(
                (em("Aptos", ch).unwrap() - windows).abs() < 0.002,
                "{ch}: {:?}",
                em("Aptos", ch)
            );
        }
        assert!((em("Segoe UI Symbol", '☀').unwrap() - 0.84375).abs() < 0.002);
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
