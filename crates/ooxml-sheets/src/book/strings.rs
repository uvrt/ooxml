//! Owns: the shared-string table as xlsx-agent 0.1 reads it ([`SharedStrings`]): each item's
//! text -- its `t`, or its runs' `t` joined, phonetic runs left out (read as a stream,
//! `read::stream::item`), ST_Xstring escapes decoded ([`decode_xstring`]) -- read once, item
//! by item.
//!
//! Must not: hold an item's tree, or read the table again for a lookup.

use std::borrow::Cow;

/// The table's items' texts, in its order.
#[derive(Debug, Default)]
pub struct SharedStrings {
    items: Vec<String>,
}

impl SharedStrings {
    pub(crate) fn from_items(items: Vec<String>) -> SharedStrings {
        SharedStrings { items }
    }

    /// Item `index`'s text; `None` past the end.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&str> {
        self.items.get(index).map(String::as_str)
    }

    /// The items' texts, in order.
    pub(crate) fn items(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(String::as_str)
    }

    /// How many items.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the table has none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// An ST_Xstring's text (ECMA-376 Part 1, §22.9.2.19) with its `_xHHHH_` escapes decoded.
/// An escape naming a surrogate, which no Rust string holds, is read as U+FFFD (Python keeps
/// the lone surrogate).
#[must_use]
pub fn decode_xstring(text: &str) -> String {
    read_xstring(text).into_owned()
}

/// [`decode_xstring`], a text that holds no escape as it is.
pub(crate) fn read_xstring(text: &str) -> Cow<'_, str> {
    if !text.contains("_x") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("_x") {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let hex = from.get(2..6).filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
        match hex {
            Some(hex) if from.get(6..7) == Some("_") => {
                let code = u32::from_str_radix(hex, 16).unwrap_or(0xFFFD);
                out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                rest = from.get(7..).unwrap_or_default();
            }
            _ => {
                out.push_str("_x");
                rest = from.get(2..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Whether `c` is a character an ST_Xstring writes as an escape: one XML 1.0 cannot carry,
/// and the carriage return (0.1's `_UNCARRIED`; Rust strings hold no surrogate).
fn uncarried(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{d}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}')
}

/// Whether the `_` at byte `at` of `text` would be read as the start of an escape
/// (`_x0041_` as text: 0.1's `_LOOKS_ESCAPED`).
fn looks_escaped(text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    bytes.get(at + 1) == Some(&b'x')
        && bytes
            .get(at + 2..at + 6)
            .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit))
        && bytes.get(at + 6) == Some(&b'_')
}

/// Whether `text` is written otherwise than as it is ([`encode_xstring`]).
#[must_use]
pub fn needs_xstring(text: &str) -> bool {
    text.chars().any(uncarried) || text.match_indices('_').any(|(at, _)| looks_escaped(text, at))
}

/// `text` as an ST_Xstring holds it, as Excel writes it (0.1's `encode_xstring`, measured
/// in Excel for Mac 16.106): each character XML 1.0 cannot carry, and the carriage return,
/// as `_xHHHH_` with upper-case hex; the underscore of text that would read as an escape as
/// `_x005F_`. Tab and line feed are written as they are. [`decode_xstring`] gives `text`
/// back.
#[must_use]
pub fn encode_xstring(text: &str) -> String {
    if !needs_xstring(text) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 8);
    for (at, c) in text.char_indices() {
        if c == '_' && looks_escaped(text, at) {
            out.push_str("_x005F_");
        } else if uncarried(c) {
            out.push_str(&format!("_x{:04X}_", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::decode_xstring;

    #[test]
    fn text_is_encoded_as_excel_writes_it_and_decoded_back() {
        use super::{encode_xstring, needs_xstring};
        for (text, written) in [
            ("a\u{1}b", "a_x0001_b"),
            ("e\rf", "e_x000D_f"),
            ("_x0041_", "_x005F_x0041_"),
            ("_xabcd_", "_x005F_xabcd_"),
            ("_X0041_ _x00 a\tb\nc", "_X0041_ _x00 a\tb\nc"),
        ] {
            assert_eq!(encode_xstring(text), written);
            assert_eq!(needs_xstring(text), text != written);
            assert_eq!(decode_xstring(written), text);
        }
    }

    #[test]
    fn escapes_are_decoded() {
        assert_eq!(decode_xstring("a_x0041_b_x005F_x0041_"), "aAb_x0041_");
        assert_eq!(decode_xstring("_x00_ _x00G1_ _x0041"), "_x00_ _x00G1_ _x0041");
    }
}
