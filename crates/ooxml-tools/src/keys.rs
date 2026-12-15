//! Owns: keys compared loosely (ooxml-edit's `tools/keys.py` `loose_key`): one rule every
//! tool that matches keys shares -- Word's table sync, a workbook's recorded values.
//!
//! A key is read as runs -- letters (case folded as Python's `str.casefold`), digits 0-9
//! (compared as a number), or one other character; white space, the invisible characters
//! and the separators `. - _ /` between two runs are one boundary whatever they are, at
//! either end white space is ignored and a separator counts.
//!
//! Must not: guess more than that (no spelling corrections, no reordering).

use ooxml_base::pystr::{casefold, is_alpha};

/// The separators between two runs that are one boundary.
const SEPARATORS: &[char] = &['.', '-', '_', '/'];
/// Characters that print nothing, read as white space.
const INVISIBLE: &[char] = &['\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}', '\u{feff}', '\u{ad}'];

/// One run of a key's loose form.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Run {
    /// Letters, case folded.
    Letters(String),
    /// A number: its digits without leading zeros, ordered by length first.
    Digits(usize, String),
    /// One other character.
    Other(char),
}

fn gap(c: char) -> bool {
    ooxml_base::pystr::py_space(c) || INVISIBLE.contains(&c)
}

/// `text`'s canonical form for loose key matching (`loose_key`): equal for two keys that
/// match loosely, empty for a key of white space only.
#[must_use]
pub fn loose_key(text: &str) -> Vec<Run> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    let boundary = |c: &char| gap(*c) || SEPARATORS.contains(c);
    while let Some(&c) = chars.peek() {
        if boundary(&c) {
            let mut separators = Vec::new();
            while let Some(found) = chars.next_if(boundary) {
                if SEPARATORS.contains(&found) {
                    separators.push(Run::Other(found));
                }
            }
            // at either end white space is ignored and separators count; between two runs
            // they are one boundary, whatever it is made of
            if chars.peek().is_none() || out.is_empty() {
                out.extend(separators);
            }
        } else if c.is_ascii_digit() {
            let digits: String = std::iter::from_fn(|| chars.next_if(char::is_ascii_digit)).collect();
            let digits = digits.trim_start_matches('0');
            let digits = if digits.is_empty() { "0" } else { digits };
            out.push(Run::Digits(digits.len(), digits.to_owned()));
        } else if is_alpha(c) {
            let letters: String = std::iter::from_fn(|| chars.next_if(|l| is_alpha(*l))).collect();
            out.push(Run::Letters(casefold(&letters)));
        } else {
            chars.next();
            out.push(Run::Other(c));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{loose_key, Run};

    #[test]
    fn keys_spelled_two_ways_match_loosely() {
        assert_eq!(loose_key("K7-12.3"), loose_key("k7_12_03"));
        assert_eq!(loose_key("K7 - 12"), loose_key("k7/12"));
        assert_eq!(loose_key("K7"), loose_key("K-7"));
        assert_ne!(loose_key("03-1"), loose_key("031"));
        assert_ne!(loose_key("AB"), loose_key("A B"));
        assert_ne!(loose_key("K7-"), loose_key("K7"));
        assert_eq!(loose_key(" K7\u{200b}"), loose_key("k7"));
        assert!(loose_key(" \u{a0} ").is_empty());
    }

    /// Letters fold as Python's `str.casefold` does (`'ſµςßẞ'.casefold() == 'sμσssss'`), not
    /// as lower case alone.
    #[test]
    fn letters_fold_as_python_s_casefold() {
        assert_eq!(loose_key("ſµςßẞ"), vec![Run::Letters("sμσssss".to_owned())]);
        assert_eq!(loose_key("Straße-7"), loose_key("STRASSE 7"));
        assert_eq!(loose_key("ΜΆΪΟΣ"), loose_key("μάϊοσ"));
        assert_eq!(loose_key("μάϊος"), loose_key("μάϊοσ"));
    }
}
