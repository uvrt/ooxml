//! Owns: keys compared loosely (ooxml-edit's `tools/keys.py` `loose_key`): one rule every
//! tool that matches keys shares -- Word's table sync, a workbook's recorded values; and
//! whether two keys are one but for leading zeros or a letter prefix ([`near`]), the rule by
//! which a read finds the one row a key given a little differently means.
//!
//! A key is read as runs -- letters (case folded as Python's `str.casefold`), digits 0-9
//! (compared as a number), or one other character; white space, the invisible characters
//! and the separators `. - _ /` between two runs are one boundary whatever they are, at
//! either end white space is ignored and a separator counts.
//!
//! Must not: guess more than that (no spelling corrections, no reordering), or say which of
//! several rows is meant: a caller takes a near key only where one row alone has one, says so
//! ([`near_note`]), and never where it writes, adds or joins rows by key.

use crate::pyfmt::repr_str;
use crate::pystr::{casefold, is_alpha, py_space};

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
    py_space(c) || INVISIBLE.contains(&c)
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

/// Whether `a` and `b`, not equal, are one key but for one of two things: leading zeros (`7`
/// and `007`, `R-7` and `R-07`), or a letter prefix one of them alone has (`12` and `R-12`).
/// Never both at once (`7` is not `R-007`), never two prefixes (`R-12` is not `S-12`), and
/// never a key without a digit. Zeros after a decimal point or comma are no leading zeros
/// (`1.05` is not `1.5`).
#[must_use]
pub fn near(a: &str, b: &str) -> bool {
    a != b
        && (without_prefix(a) == Some(b)
            || without_prefix(b) == Some(a)
            || without_zeros(a).is_some_and(|a| Some(a) == without_zeros(b)))
}

/// The most near keys a note names.
const NOTED: usize = 10;

/// What a reply says of near keys taken from `source`: each key asked for and the one used.
#[must_use]
pub fn near_note<'k>(source: &str, taken: impl IntoIterator<Item = (&'k str, &'k str)>) -> String {
    let said: Vec<String> = taken
        .into_iter()
        .map(|(asked, used)| format!("{} for {}", repr_str(used), repr_str(asked)))
        .collect();
    let more = match said.len().saturating_sub(NOTED) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    let shown = said.get(..NOTED.min(said.len())).unwrap_or_default().join(", ");
    format!(
        "{source}: no row has the key as given; read {shown}{more}, the only one that differs by leading zeros or a \
         letter prefix alone"
    )
}

/// `key` after its letter prefix: letters and at most one separator or space, before a digit.
#[must_use]
pub fn without_prefix(key: &str) -> Option<&str> {
    let rest = key.trim_start_matches(is_alpha);
    let bare = rest
        .strip_prefix(|c| SEPARATORS.contains(&c) || py_space(c))
        .unwrap_or(rest);
    (rest.len() < key.len() && bare.starts_with(|c: char| c.is_ascii_digit())).then_some(bare)
}

/// `key` with the leading zeros of each number in it left out; `None` without a digit.
#[must_use]
pub fn without_zeros(key: &str) -> Option<String> {
    let mut out = String::with_capacity(key.len());
    let mut digits = false;
    let mut chars = key.chars().peekable();
    let mut before = [' ', ' '];
    while let Some(c) = chars.next() {
        let leads = c == '0' && !before[1].is_ascii_digit();
        let decimal = matches!(before[1], '.' | ',') && before[0].is_ascii_digit();
        digits |= c.is_ascii_digit();
        // (a zero left out is no digit before the next: `007` leaves out both)
        if leads && !decimal && chars.peek().is_some_and(char::is_ascii_digit) {
            continue;
        }
        out.push(c);
        before = [before[1], c];
    }
    digits.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::{loose_key, near, Run};

    #[test]
    fn a_near_key_differs_by_leading_zeros_or_by_a_prefix() {
        for (a, b) in [
            ("7", "007"),
            ("07", "007"),
            ("0", "000"),
            ("R-7", "R-07"),
            ("2026-1-5", "2026-01-05"),
            ("12", "R-12"),
            ("12", "R12"),
            ("12-4", "REQ 12-4"),
        ] {
            assert!(near(a, b) && near(b, a), "{a} {b}");
        }
        for (a, b) in [
            ("7", "7"),
            ("7", "R-007"),
            ("R-12", "S-12"),
            ("12", "R--12"),
            ("12", "3-12"),
            ("2", "R-12"),
            ("1.5", "1.05"),
            ("7", "70"),
            ("north", "R-north"),
            ("North", "north"),
            ("", "0"),
        ] {
            assert!(!near(a, b) && !near(b, a), "{a} {b}");
        }
    }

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
