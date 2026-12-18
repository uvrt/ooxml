//! Owns: the embedded pictures of a drawing's SVG as the passes on its way in find them --
//! each `data:image/<type>;base64,<text>` of the types a pass asks for, rewritten where the
//! pass gives a replacement ([`rewrite`]) -- and the pictures a pass has already rewritten,
//! the last [`KEPT`] kept ([`Kept`]: a deck repeats its pictures across slides).
//!
//! Must not: change anything but the `data:` values a pass replaces.

use ooxml_base::held::{Charge, DECK_PICTURE_PASSES};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Mutex;

/// How many rewritten pictures a pass keeps.
pub(crate) const KEPT: usize = 64;

/// `svg` with each `data:image/<kind>base64,<text>` whose kind is one of `kinds` (each written
/// as it follows `data:image/`, `png;base64,` say) replaced by `pass(text)`, the whole
/// `data:` value, where it gives one; `svg` itself where it gives none.
pub(crate) fn rewrite<'s>(svg: &'s str, kinds: &[&str], mut pass: impl FnMut(&str) -> Option<String>) -> Cow<'s, str> {
    if !svg.contains("base64,") {
        return Cow::Borrowed(svg);
    }
    let mut out = String::new();
    let (mut copied, mut from) = (0, 0);
    while let Some(found) = svg.get(from..).and_then(|rest| rest.find("data:image/")) {
        let start = from + found;
        let after = start + "data:image/".len();
        let Some(rest) = svg.get(after..) else { break };
        let Some(kind) = kinds.iter().find(|k| rest.starts_with(**k)) else {
            from = after;
            continue;
        };
        let text_start = after + kind.len();
        let tail = svg.get(text_start..).unwrap_or_default();
        let length = tail
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
            .count();
        from = text_start + length;
        if length == 0 {
            continue;
        }
        if let Some(replaced) = pass(tail.get(..length).unwrap_or_default()) {
            out.push_str(svg.get(copied..start).unwrap_or_default());
            out.push_str(&replaced);
            copied = from;
        }
    }
    if copied == 0 {
        return Cow::Borrowed(svg);
    }
    out.push_str(svg.get(copied..).unwrap_or_default());
    Cow::Owned(out)
}

/// What a pass made of each picture's base64 text, `None` where it left it as it is; their
/// bytes charged to `ooxml_base::held::DECK_PICTURE_PASSES` while kept.
#[derive(Debug)]
pub(crate) struct Kept(Mutex<(HashMap<String, Option<String>>, Charge)>);

impl Default for Kept {
    fn default() -> Kept {
        Kept(Mutex::new((HashMap::new(), Charge::new(&DECK_PICTURE_PASSES, 0))))
    }
}

impl Kept {
    /// What was made of `encoded`, made by `make` where not kept.
    pub(crate) fn get_or_make(&self, encoded: &str, make: impl FnOnce() -> Option<String>) -> Option<String> {
        if let Some(found) = self.0.lock().ok().and_then(|kept| kept.0.get(encoded).cloned()) {
            return found;
        }
        let made = make();
        if let Ok(mut guard) = self.0.lock() {
            let (kept, charge) = &mut *guard;
            if kept.len() >= KEPT {
                kept.clear();
                charge.set(0);
            }
            let bytes = encoded.len() + made.as_ref().map_or(0, String::len);
            if kept.insert(encoded.to_owned(), made.clone()).is_none() {
                charge.set(charge.bytes() + bytes);
            }
        }
        made
    }
}
