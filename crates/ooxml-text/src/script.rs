//! Owns: the classes of characters both rule sets break by, as data: the East Asian ranges
//! that are full width and break between any two characters ([`is_cjk`]), and the Japanese
//! characters a line may not start or end with ([`NOT_LINE_START`], [`NOT_LINE_END`]:
//! kinsoku shori, as PowerPoint applies it; ooxml-common's `drawingml.wrap`), and the
//! punctuation a line may hang past its edge, by language ([`HangingMarks`]), and the
//! clusters a text is measured by ([`clusters`]: an emoji sequence is one).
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

/// Whether `ch` is in the Basic Multilingual Plane's private-use area (U+E000-U+F8FF): the
/// characters PowerPoint draws in a run's symbol face (`a:sym`) and only there, its own
/// missing glyph where the face lacks one (`powerpoint/observations/symbol-font.json`,
/// symbol-font-sym-2026-12-15).
pub fn is_private_use(ch: char) -> bool {
    ('\u{E000}'..='\u{F8FF}').contains(&ch)
}

/// Whether kinsoku lets a line end between text ending in `last` and text starting with
/// `first`.
pub fn kinsoku_allows(last: Option<char>, first: Option<char>) -> bool {
    !(first.is_some_and(|c| NOT_LINE_START.contains(c)) || last.is_some_and(|c| NOT_LINE_END.contains(c)))
}

/// Whether `ch` is pictographic: what an emoji sequence is made of (Unicode's
/// `Extended_Pictographic`, by block).
#[must_use]
pub fn is_pictographic(ch: char) -> bool {
    matches!(u32::from(ch),
        0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x2139
        | 0x2194..=0x21AA | 0x231A..=0x23FF | 0x24C2 | 0x25AA..=0x25FE
        | 0x2600..=0x27BF | 0x2934 | 0x2935 | 0x2B05..=0x2B55 | 0x3030 | 0x303D | 0x3297 | 0x3299
        | 0x1F000..=0x1FAFF)
}

/// A regional indicator (half of a flag).
fn is_regional_indicator(ch: char) -> bool {
    matches!(u32::from(ch), 0x1F1E6..=0x1F1FF)
}

/// A keycap's base: a digit, `#` or `*`.
fn is_keycap_base(ch: char) -> bool {
    ch.is_ascii_digit() || ch == '#' || ch == '*'
}

/// What follows an emoji's base within it: a variation selector, a skin tone, the keycap mark
/// or a tag.
fn is_emoji_modifier(ch: char) -> bool {
    matches!(u32::from(ch), 0xFE0E | 0xFE0F | 0x1F3FB..=0x1F3FF | 0x20E3 | 0xE0020..=0xE007F)
}

/// The zero width joiner.
pub const ZWJ: char = '\u{200D}';

/// `text`'s clusters, in order: an emoji sequence -- a pictographic character (or a keycap's
/// base) with its variation selectors, skin tones, keycap mark and tags, and the pictographic
/// characters a zero width joiner joins to it -- or a flag's two regional indicators, is one;
/// every other character is its own.
#[must_use]
pub fn clusters(text: &str) -> Clusters<'_> {
    Clusters {
        text,
        chars: text.char_indices().peekable(),
    }
}

/// [`clusters`]' iterator.
#[derive(Debug, Clone)]
pub struct Clusters<'a> {
    text: &'a str,
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
}

impl<'a> Iterator for Clusters<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let (start, ch) = self.chars.next()?;
        let mut end = start + ch.len_utf8();
        let chars = &mut self.chars;
        if is_regional_indicator(ch) {
            if let Some(&(at, next)) = chars.peek().filter(|(_, c)| is_regional_indicator(*c)) {
                chars.next();
                end = at + next.len_utf8();
            }
        } else if is_pictographic(ch)
            || (is_keycap_base(ch) && chars.peek().is_some_and(|(_, c)| is_emoji_modifier(*c)))
        {
            loop {
                match chars.peek().copied() {
                    Some((at, next)) if is_emoji_modifier(next) => {
                        chars.next();
                        end = at + next.len_utf8();
                    }
                    Some((_, ZWJ)) => {
                        let mut ahead = chars.clone();
                        ahead.next();
                        match ahead.next() {
                            Some((at, joined)) if is_pictographic(joined) => {
                                chars.next();
                                chars.next();
                                end = at + joined.len_utf8();
                            }
                            _ => break,
                        }
                    }
                    _ => break,
                }
            }
        }
        self.text.get(start..end)
    }
}
