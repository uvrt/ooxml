//! Owns: the classes of characters both rule sets break by, as data: the East Asian ranges
//! that are full width and break between any two characters ([`is_cjk`]), and the Japanese
//! characters a line may not start or end with ([`NOT_LINE_START`], [`NOT_LINE_END`]:
//! kinsoku shori, as PowerPoint applies it; ooxml-common's `drawingml.wrap`).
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
