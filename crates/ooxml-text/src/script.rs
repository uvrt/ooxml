//! Owns: the classes of characters both rule sets break by, as data: the East Asian ranges
//! that are full width and break between any two characters ([`is_cjk`]), and the Japanese
//! characters a line may not start or end with ([`NOT_LINE_START`], [`NOT_LINE_END`]:
//! kinsoku shori, as PowerPoint applies it; ooxml-common's `drawingml.wrap`), and the
//! punctuation a line may hang past its edge, by language ([`HangingMarks`]).
//!
//! Must not: measure, or break lines.

/// Characters a line may not start with.
pub const NOT_LINE_START: &str =
    "、。，．・：；？！゛゜ゝゞヽヾ々ー゠ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ）］｝〕〉》」』】〗〙〟｠";
/// Characters a line may not end with.
pub const NOT_LINE_END: &str = "（［｛〔〈《「『【〖〘〝｟";

/// The punctuation PowerPoint lets hang past a line's right edge in a paragraph whose
/// `hangingPunct` is on (`powerpoint/observations/hanging-punct.json`): it goes by the run's
/// language, not its script -- a Latin line tagged `ko-KR` hangs its `)`, one tagged `en-US`
/// nothing -- and the mark's own run's: its `lang`, or its `altLang` where `lang` is not
/// Japanese, Korean or Chinese (an `en-US` run with `altLang="ko-KR"` hangs as Korean).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HangingMarks {
    /// Nothing hangs (`en-US`, any language but those below, or `hangingPunct` off).
    #[default]
    None,
    /// Japanese (`ja`): commas and full stops only.
    Japanese,
    /// Korean and Chinese (`ko`, `zh`): closing punctuation, ASCII and full width.
    Closing,
}

/// [`HangingMarks::Japanese`]'s marks.
const HANGING_JAPANESE: &str = ",.，、。";
/// [`HangingMarks::Closing`]'s marks.
const HANGING_CLOSING: &str = "),.:;!?），、。」』！？";

impl HangingMarks {
    /// The marks of a run whose `lang` and `altLang` are these (BCP 47 tags; the primary
    /// subtag decides).
    #[must_use]
    pub fn of_language(lang: Option<&str>, alt_lang: Option<&str>) -> Self {
        let of = |tag: Option<&str>| {
            let primary = tag.unwrap_or("").split('-').next().unwrap_or("").to_ascii_lowercase();
            match primary.as_str() {
                "ja" => Self::Japanese,
                "ko" | "zh" => Self::Closing,
                _ => Self::None,
            }
        };
        match of(lang) {
            Self::None => of(alt_lang),
            marks => marks,
        }
    }

    /// Whether `ch` may hang past the line's edge.
    #[must_use]
    pub fn hangs(self, ch: char) -> bool {
        match self {
            Self::None => false,
            Self::Japanese => HANGING_JAPANESE.contains(ch),
            Self::Closing => HANGING_CLOSING.contains(ch),
        }
    }
}

/// Whether a code point is in the East Asian ranges that are full width.
pub fn is_cjk(ch: char) -> bool {
    let c = u32::from(ch);
    (0x3000..=0x9FFF).contains(&c)
        || (0xF900..=0xFAFF).contains(&c)
        || (0xFF01..=0xFF60).contains(&c)
        || (0x20000..=0x2A6DF).contains(&c)
}

/// Whether kinsoku lets a line end between text ending in `last` and text starting with
/// `first`.
pub fn kinsoku_allows(last: Option<char>, first: Option<char>) -> bool {
    !(first.is_some_and(|c| NOT_LINE_START.contains(c)) || last.is_some_and(|c| NOT_LINE_END.contains(c)))
}
