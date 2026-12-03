//! Owns: the classes of characters both rule sets break by, as data: the East Asian ranges
//! that are full width and break between any two characters ([`is_cjk`]), and the Japanese
//! characters a line may not start or end with ([`NOT_LINE_START`], [`NOT_LINE_END`]:
//! kinsoku shori, as PowerPoint applies it; ooxml-common's `drawingml.wrap`), and the
//! clusters a text is measured by ([`clusters`]: an emoji sequence is one).
//!
//! Must not: measure, or break lines.

/// Characters a line may not start with.
pub const NOT_LINE_START: &str =
    "、。，．・：；？！゛゜ゝゞヽヾ々ー゠ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ）］｝〕〉》」』】〗〙〟｠";
/// Characters a line may not end with.
pub const NOT_LINE_END: &str = "（［｛〔〈《「『【〖〘〝｟";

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
