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

/// Whether PowerPoint may end a line inside what `ch`'s script writes without a space: Hangul
/// (between any two syllables) and Thai (between words), measured
/// (`powerpoint/observations/text-word-across-runs.json`: `ko`, `ko-latin`, `th`), and Lao,
/// Burmese and Khmer, written as Thai is.
#[must_use]
pub fn breaks_inside_words(ch: char) -> bool {
    matches!(u32::from(ch),
        0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1100..=0x11FF | 0x1780..=0x17FF | 0xA960..=0xA97F | 0xAC00..=0xD7FF)
}

/// Whether `ch` is in the Basic Multilingual Plane's private-use area (U+E000-U+F8FF): the
/// characters PowerPoint draws in a run's symbol face (`a:sym`) and only there, its own
/// missing glyph where the face lacks one (`powerpoint/observations/symbol-font.json`,
/// symbol-font-sym-2026-12-15).
pub fn is_private_use(ch: char) -> bool {
    ('\u{E000}'..='\u{F8FF}').contains(&ch)
}

/// Whether `ch` is drawn on the letter before it: a combining mark, a Thai or Lao vowel or tone
/// above or below, an Indic sign, a variation selector or a zero width (non-)joiner.
#[must_use]
pub fn takes_no_space(ch: char) -> bool {
    let c = u32::from(ch);
    matches!(c,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF | 0x05C1 | 0x05C2 | 0x05C4 | 0x05C5 | 0x05C7
        | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7 | 0x06E8
        | 0x06EA..=0x06ED | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x0EB1 | 0x0EB4..=0x0EBC | 0x0EC8..=0x0ECE
        | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x200C | 0x200D | 0x20D0..=0x20FF | 0x302A..=0x302F | 0x3099 | 0x309A
        | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F)
        || (0x0900..=0x0D7F).contains(&c)
            && matches!(c % 0x80, 0x00..=0x03 | 0x3A..=0x3C | 0x3E..=0x4F | 0x51..=0x57 | 0x62 | 0x63)
}

/// Whether `ch` joins the letter after it to the one before (an Indic virama).
#[must_use]
pub fn joins_next(ch: char) -> bool {
    let c = u32::from(ch);
    (0x0900..=0x0D7F).contains(&c) && c % 0x80 == 0x4D
}

/// Whether a letter of `ch`'s script joins its neighbours, and so is drawn without letter
/// spacing (resvg's rule, CSS Text's cursive tracking): Arabic and its kin, Mongolian, Devanagari,
/// Bengali and Gurmukhi.
#[must_use]
pub fn kept_joined(ch: char) -> bool {
    matches!(u32::from(ch),
        0x0600..=0x074F | 0x0750..=0x077F | 0x07C0..=0x07FF | 0x0840..=0x085F | 0x0860..=0x08FF
        | 0x0900..=0x0A7F | 0x1800..=0x18AF | 0xA840..=0xA87F | 0xA8E0..=0xA8FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFE)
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

/// The last of `text`'s [`clusters`], found from its end where that is plain.
#[must_use]
pub fn last_cluster(text: &str) -> Option<&str> {
    let plain = |byte: &u8| matches!(byte, b' '..=b'~');
    match text.as_bytes() {
        [.., before, last] if plain(before) && plain(last) => text.get(text.len() - 1..),
        _ => clusters(text).last(),
    }
}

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
