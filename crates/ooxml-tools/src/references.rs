//! Owns: what a reference to a value looks like in a text (ooxml-edit's `textfacts.REFERENCE`,
//! `references`): `(\\?)\{\{([^{}]{1,500})\}\}`, found left to right without overlap, a backslash
//! before it escaping it; and which of them name a source ([`inside_address`]).
//!
//! Must not: resolve one, or know which prefixes there are (the caller gives them).

use crate::sources::qualified;
use ooxml_base::pystr::py_strip;

/// How many values one argument may reference.
pub const MAX_FACTS: usize = 50;
/// The longest inside of a reference, in characters.
const INSIDE_MAX: usize = 500;

/// One `{{...}}` found in text: where it is (characters), whether escaped, its inside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// Its first character (the backslash of an escaped one).
    pub start: usize,
    /// The character after its last.
    pub end: usize,
    /// Whether a backslash escapes it.
    pub escaped: bool,
    /// What is between the braces.
    pub inside: String,
}

/// Every `{{...}}` in `chars`, escaped or not (`REFERENCE.finditer`).
#[must_use]
pub fn found(chars: &[char]) -> Vec<Reference> {
    let braces = |at: usize, c: char| chars.get(at) == Some(&c) && chars.get(at + 1) == Some(&c);
    let inner = |from: usize| -> Option<usize> {
        let run = chars
            .get(from..)?
            .iter()
            .take(INSIDE_MAX + 1)
            .take_while(|c| **c != '{' && **c != '}')
            .count();
        ((1..=INSIDE_MAX).contains(&run) && braces(from + run, '}')).then_some(from + run)
    };
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let escaped = chars.get(at) == Some(&'\\') && braces(at + 1, '{');
        let open = if escaped { at + 1 } else { at };
        let matched = (escaped || braces(at, '{')).then(|| inner(open + 2)).flatten();
        match matched {
            Some(close) => {
                out.push(Reference {
                    start: at,
                    end: close + 2,
                    escaped,
                    inside: chars.get(open + 2..close).unwrap_or_default().iter().collect(),
                });
                at = close + 2;
            }
            None => at += 1,
        }
    }
    out
}

/// The address a reference's inside names, or `None` when it is no reference (`_inside`):
/// its text stripped, when it starts with a known prefix and has more.
#[must_use]
pub fn inside_address(text: &str, known: &[String]) -> Option<String> {
    let body = py_strip(text);
    let address = qualified(body).map_or(body, |(_, rest)| rest);
    known
        .iter()
        .any(|p| address.starts_with(p.as_str()) && address.chars().count() > p.chars().count())
        .then(|| body.to_owned())
}

/// The references in `text` that are not escaped: each and its address (`references`).
#[must_use]
pub fn references(text: &str, known: &[String]) -> Vec<(Reference, String)> {
    let chars: Vec<char> = text.chars().collect();
    found(&chars)
        .into_iter()
        .filter(|r| !r.escaped)
        .filter_map(|r| inside_address(&r.inside, known).map(|a| (r, a)))
        .collect()
}
