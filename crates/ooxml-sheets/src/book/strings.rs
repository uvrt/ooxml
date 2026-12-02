//! Owns: the shared-string table as xlsx-agent 0.1 reads it ([`SharedStrings`]): each item's
//! text -- its `t`, or its runs' `t` joined, phonetic runs left out, ST_Xstring escapes
//! decoded ([`item_text`], [`decode_xstring`]) -- read once, item by item.
//!
//! Must not: hold an item's tree, or read the table again for a lookup.

use crate::items::{is_main, leading_text};
use ooxml_xml::Element;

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
    if !text.contains("_x") {
        return text.to_owned();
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
    out
}

/// A string item's text (`si`, or a cell's `is`), as 0.1 reads it: each child `t`'s text,
/// and each child run's `t`, in order, joined and decoded; phonetic runs (`rPh`) left out.
#[must_use]
pub fn item_text(item: &Element) -> String {
    let mut out = String::new();
    for child in item.child_elements() {
        if is_main(child, "t") {
            out.push_str(&leading_text(child).unwrap_or_default());
        } else if is_main(child, "r") {
            for grand in child.child_elements() {
                if is_main(grand, "t") {
                    out.push_str(&leading_text(grand).unwrap_or_default());
                }
            }
        }
    }
    decode_xstring(&out)
}

#[cfg(test)]
mod tests {
    use super::decode_xstring;

    #[test]
    fn escapes_are_decoded() {
        assert_eq!(decode_xstring("a_x0041_b_x005F_x0041_"), "aAb_x0041_");
        assert_eq!(decode_xstring("_x00_ _x00G1_ _x0041"), "_x00_ _x00G1_ _x0041");
    }
}
