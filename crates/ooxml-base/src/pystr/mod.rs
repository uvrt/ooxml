//! Owns: Python's `str` predicates the ported code must read exactly as Python reads them,
//! where Rust's standard library reads a different property: `str.isalpha` (general
//! category L*; Rust's `char::is_alphabetic` is Unicode's Alphabetic, which also takes
//! combining vowel signs and letter numbers), `str.isdecimal`, `str.isdigit` and
//! `str.isnumeric` (Numeric_Type Decimal; or Digit; or Numeric -- Rust's `char::is_numeric`
//! is the general categories Nd, Nl and No, which differ from all three: it takes vulgar
//! fractions and Roman numerals but not the CJK number ideographs), `str.isalnum`, and the
//! word character of `re`'s `\w` in a `str` pattern (`isalnum` or `_`), and whether
//! `unicodedata.category` names a combining mark (Mn, Mc or Me); and `str.casefold`
//! ([`casefold`]: Rust's lower case folds neither `ß` nor a final sigma, and lowers letters
//! newer than Python's Unicode data).
//!
//! And what reads a `str` as Python does: its white space ([`py_space`], `str.isspace`:
//! Unicode's White_Space and the four information separators, which Rust's
//! `char::is_whitespace` leaves out), `str.strip`, `str.split()` and `" ".join(text.split())`
//! ([`py_strip`], [`py_split`], [`py_flat`]), and the numbers `float(text)` and `int(text)`
//! read ([`py_float`], [`py_int`]).
//!
//! These are the one home of these rules: a crate does not keep its own copy (xtask's
//! `copied_helpers_live_in_their_homes` test refuses one).
//!
//! The tables ([`tables`]) are generated from CPython 3.12 (Unicode 15.0.0, the version the
//! gates run) by tools/pystr_tables.py.
//!
//! Must not: be used where the Python it replaces reads another predicate.

mod tables;

use tables::{ALPHA, DECIMAL, DIGITS, FOLDS, MARKS, NUMERIC, UNASSIGNED};

/// Whether `c` is in `table` (sorted inclusive ranges).
fn within(table: &[(char, char)], c: char) -> bool {
    table
        .binary_search_by(|&(low, high)| {
            if high < c {
                std::cmp::Ordering::Less
            } else if low > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Python's `str.isalpha` for one character.
#[must_use]
pub fn is_alpha(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    within(ALPHA, c)
}

/// Python's `str.isdecimal` for one character (`re`'s `\d` in a `str` pattern).
#[must_use]
pub fn is_decimal(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_digit();
    }
    within(DECIMAL, c)
}

/// The value of a decimal digit as Python's `int` and `Decimal` read it (`unicodedata.decimal`),
/// any script's; `None` for a character that is no decimal digit. (Each run of decimal digits
/// in the table starts at a zero and spans whole tens.)
#[must_use]
pub fn decimal_value(c: char) -> Option<u32> {
    if c.is_ascii() {
        return c.to_digit(10);
    }
    let run = DECIMAL.iter().find(|(low, high)| (*low..=*high).contains(&c))?;
    Some((u32::from(c) - u32::from(run.0)) % 10)
}

/// Python's `str.isdigit` for one character.
#[must_use]
pub fn is_digit(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_digit();
    }
    within(DIGITS, c)
}

/// Python's `str.isnumeric` for one character.
#[must_use]
pub fn is_numeric(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_digit();
    }
    within(NUMERIC, c)
}

/// Python's `str.isalnum` for one character: `isalpha`, `isdecimal`, `isdigit` or
/// `isnumeric` (the last takes the other two).
#[must_use]
pub fn is_alnum(c: char) -> bool {
    is_alpha(c) || is_numeric(c)
}

/// A word character of `re`'s `\w` in a `str` pattern: `isalnum`, or `_`.
#[must_use]
pub fn is_word(c: char) -> bool {
    c == '_' || is_alnum(c)
}

/// Whether `unicodedata.category(c)` is a combining mark: Mn, Mc or Me.
#[must_use]
pub fn is_mark(c: char) -> bool {
    !c.is_ascii() && within(MARKS, c)
}

/// Python's `str.casefold`: each character's full case folding (`ß` and `ẞ` to `ss`, `ς`
/// to `σ`), else its lower case, a character at a time (no final-sigma rule); a character
/// Unicode 15.0 had not assigned is kept, as CPython 3.12 keeps it (the standard library's
/// newer data lowers some).
#[must_use]
pub fn casefold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        match FOLDS.binary_search_by_key(&c, |&(from, _)| from) {
            Ok(at) => out.push_str(FOLDS.get(at).map_or("", |&(_, to)| to)),
            Err(_) if within(UNASSIGNED, c) => out.push(c),
            Err(_) => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Whether `c` is white space to Python (`str.isspace`, what `str.strip()`, `str.split()`
/// and `\s` take): Unicode's White_Space, plus the four information separators (U+001C to
/// U+001F).
#[must_use]
pub fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python's `str.strip()`.
#[must_use]
pub fn py_strip(text: &str) -> &str {
    text.trim_matches(py_space)
}

/// Python's `str.split()`: the words between runs of white space.
#[must_use]
pub fn py_split(text: &str) -> Vec<&str> {
    text.split(py_space).filter(|w| !w.is_empty()).collect()
}

/// `text`'s words joined by single spaces, as Python's `" ".join(text.split())` writes them.
#[must_use]
pub fn py_flat(text: &str) -> String {
    py_split(text).join(" ")
}

/// Whether `digits` is one or more ASCII digits with single underscores between them.
fn digit_part(digits: &str) -> bool {
    !digits.is_empty()
        && !digits.starts_with('_')
        && !digits.ends_with('_')
        && !digits.contains("__")
        && digits.chars().all(|c| c.is_ascii_digit() || c == '_')
}

/// A number's body (after its sign) is `digits [. digits] [e [sign] digits]`, either side of
/// the point possibly empty but not both.
fn numeric_body(body: &str) -> bool {
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(i) => (body.get(..i).unwrap_or(""), Some(body.get(i + 1..).unwrap_or(""))),
        None => (body, None),
    };
    let mantissa_ok = match mantissa.split_once('.') {
        Some((whole, fraction)) => {
            (!whole.is_empty() || !fraction.is_empty())
                && (whole.is_empty() || digit_part(whole))
                && (fraction.is_empty() || digit_part(fraction))
        }
        None => digit_part(mantissa),
    };
    let exponent_ok = exponent.is_none_or(|e| digit_part(e.strip_prefix(['+', '-']).unwrap_or(e)));
    mantissa_ok && exponent_ok
}

/// `text` as Python's `int()` and `float()` read it first
/// (`_PyUnicode_TransformDecimalAndSpaceToASCII`): without the white space around it --
/// Unicode's White_Space, *not* the information separators U+001C to U+001F that
/// `str.isspace` (and so [`py_strip`]) also takes (CPython 3.12 refuses `int("\x1c9")`) --
/// and with any script's decimal digits written as ASCII ones.
fn number_chars(text: &str) -> String {
    let text = text.trim_matches(char::is_whitespace);
    text.chars()
        .map(|c| match decimal_value(c) {
            Some(d) if !c.is_ascii() => char::from_digit(d, 10).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// `text` as Python's `float(text)` reads it: surrounding white space, an optional sign, a
/// decimal number with optional exponent and single underscores between digits, or `inf`,
/// `infinity` or `nan` in any case; any script's decimal digits. Correctly rounded, as both
/// languages round.
#[must_use]
pub fn py_float(text: &str) -> Option<f64> {
    // the common case, ASCII digits, a point, an exponent and signs only (no white space or
    // underscore: nothing to take away), read without a copy
    if !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        let (negative, body) = match text.as_bytes().first() {
            Some(b'-') => (true, text.get(1..)?),
            Some(b'+') => (false, text.get(1..)?),
            _ => (false, text),
        };
        let magnitude = if numeric_body(body) {
            body.parse::<f64>().ok()?
        } else {
            return None;
        };
        return Some(if negative { -magnitude } else { magnitude });
    }
    let s = number_chars(text);
    let s = s.as_str();
    let (negative, body) = match s.as_bytes().first() {
        Some(b'-') => (true, s.get(1..)?),
        Some(b'+') => (false, s.get(1..)?),
        _ => (false, s),
    };
    let lower = body.to_ascii_lowercase();
    let magnitude = match lower.as_str() {
        "inf" | "infinity" => f64::INFINITY,
        "nan" => f64::NAN,
        _ if numeric_body(body) => body.replace('_', "").parse::<f64>().ok()?,
        _ => return None,
    };
    Some(if negative { -magnitude } else { magnitude })
}

/// `text` as Python's `int(text)` reads it: surrounding white space, an optional sign and
/// digits (any script's decimal digits) with single underscores between them; `None` for
/// anything else, or a value outside `i64`.
#[must_use]
pub fn py_int(text: &str) -> Option<i64> {
    // the common case, ASCII digits only (at most 18: within i64), read without a copy
    if (1..=18).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()) {
        return text.parse::<i64>().ok();
    }
    let s = number_chars(text);
    let s = s.as_str();
    let body = s.strip_prefix(['+', '-']).unwrap_or(s);
    if !digit_part(body) {
        return None;
    }
    s.replace('_', "").parse::<i64>().ok()
}

/// Python's `str.isdigit` for a string: not empty, and every character a digit.
#[must_use]
pub fn str_is_digit(text: &str) -> bool {
    !text.is_empty() && text.chars().all(is_digit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn py_float_reads_plain_numbers_as_the_whole_reading_does() {
        // a space around the text takes the reading that copies it: the same answer
        for text in [
            "0",
            "12.5",
            "-3",
            "+4.25",
            "1e5",
            "1E+5",
            "2.5e-3",
            ".5",
            "5.",
            "-.5",
            "1e",
            "e5",
            ".",
            "-",
            "+",
            "--1",
            "1-2",
            "1.2.3",
            "1e5e5",
            "1e+",
            "00012",
            "1.7976931348623157e309",
            "-0",
        ] {
            let slow = py_float(&format!(" {text} "));
            assert_eq!(py_float(text).map(f64::to_bits), slow.map(f64::to_bits), "{text}");
        }
    }

    #[test]
    fn casefold_is_python_s() {
        assert_eq!(casefold("Straße ΣΑΣ"), "strasse σασ");
        assert_eq!(casefold("ẞ"), "ss");
        assert_eq!(casefold("ÜBERBLICK"), "überblick");
        assert_eq!(casefold("ﬁ"), "fi");
    }

    /// Every code point folded alone, against CPython 3.12.5's own `str.casefold`: the SHA-256
    /// of each fold's UTF-8 followed by a 0xFF byte, code points in order, surrogates left out.
    #[test]
    fn every_character_casefolds_as_python_s() {
        let mut digest = crate::sha256::Sha256::new();
        let mut count = 0;
        for c in (0..=0x10_FFFF).filter_map(char::from_u32) {
            digest.update(casefold(&c.to_string()).as_bytes());
            digest.update(&[0xFF]);
            count += 1;
        }
        let hex: String = digest.finish().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(count, 1_112_064);
        assert_eq!(hex, "8bf349389b1358c51880d63fa4dd97473229c4c6155a02fdba874dacdcd91b85");
    }

    #[test]
    fn white_space_is_python_s() {
        for c in [
            ' ', '\t', '\n', '\x0b', '\x0c', '\r', '\x1c', '\x1f', '\u{85}', '\u{a0}', '\u{2028}', '\u{3000}',
        ] {
            assert!(py_space(c), "{c:?}");
        }
        for c in ['a', '\u{200b}', '\u{180e}', '\u{feff}', '\x1b'] {
            assert!(!py_space(c), "{c:?}");
        }
        assert_eq!(py_strip("\x1c a b \u{3000}"), "a b");
        assert_eq!(py_split(" a\x1fb  c "), ["a", "b", "c"]);
        assert_eq!(py_flat("\n a \t b\u{a0}c "), "a b c");
        assert!(py_split(" \x1d ").is_empty());
    }

    #[test]
    fn numbers_read_as_python_reads_them() {
        assert_eq!(py_float(" 12 "), Some(12.0));
        assert_eq!(py_float("\u{3000}12\u{85}"), Some(12.0));
        // CPython 3.12's float() does not strip the separators str.isspace takes
        assert_eq!(py_float("\x1c12\x1f"), None);
        assert_eq!(py_float("1_000.5"), Some(1000.5));
        assert_eq!(py_float("-.5e1"), Some(-5.0));
        assert_eq!(py_float("1."), Some(1.0));
        assert_eq!(py_float("+1E+2"), Some(100.0));
        assert_eq!(py_float("Infinity"), Some(f64::INFINITY));
        assert_eq!(py_float("-inf"), Some(f64::NEG_INFINITY));
        assert!(py_float("nan").is_some_and(f64::is_nan));
        for bad in [
            "", ".", "1_", "_1", "1__0", "1._5", "1_.5", "e5", "1e", "0x10", "1 2", "--1",
        ] {
            assert_eq!(py_float(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn integers_read_as_python_reads_them() {
        assert_eq!(py_int(" 12 "), Some(12));
        // ASCII digits alone (the quick read) as the full one reads them
        assert_eq!(py_int("007"), Some(7));
        assert_eq!(py_int("999999999999999999"), Some(999_999_999_999_999_999));
        assert_eq!(py_int("9223372036854775807"), Some(i64::MAX));
        assert_eq!(py_int("9223372036854775808"), None);
        assert_eq!(py_int("+1_000"), Some(1000));
        assert_eq!(py_int("-3"), Some(-3));
        assert_eq!(py_int("-0"), Some(0));
        assert_eq!(py_int("\u{a0}7\u{2028}"), Some(7));
        assert_eq!(py_int("\x1e7"), None);
        for bad in ["", "3.0", "1e3", "x", "1__0", "_1", "1_", "+", "99999999999999999999"] {
            assert_eq!(py_int(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn combining_marks_are_marks() {
        for c in ['\u{301}', '\u{94d}', '\u{947}', '\u{e31}', '\u{20dd}'] {
            assert!(is_mark(c), "{c:?}");
        }
        for c in ['a', '٣', '²', '·'] {
            assert!(!is_mark(c), "{c:?}");
        }
    }

    #[test]
    fn digits_python_reads_as_digits() {
        // ASCII, superscripts, circled and Arabic-Indic digits, a mathematical digit.
        for c in [
            '0', '9', '²', '³', '¹', '⁰', '₉', '①', '⑨', '⓪', '❶', '٣', '۵', '０', '𝟎', '🄀',
        ] {
            assert!(is_digit(c), "{c:?} is a digit in Python");
            assert!(c.is_numeric());
        }
    }

    #[test]
    fn numeric_characters_python_reads_as_no_digit() {
        // Where `isnumeric` and `isdigit` differ: vulgar fractions, Roman numerals, circled
        // numbers past nine, Bengali currency numerators, the CJK zero and the letter numbers.
        for c in ['½', '¼', '¾', '⅓', 'Ⅻ', 'ⅰ', '⑩', '⑳', '৴', '〇', '〡', 'ᛮ', '𐅀'] {
            assert!(c.is_numeric() && is_numeric(c), "{c:?} is numeric");
            assert!(!is_digit(c), "{c:?} is no digit in Python");
        }
    }

    #[test]
    fn a_decimal_digit_s_value_is_python_s() {
        for (c, value) in [('7', 7), ('٣', 3), ('۵', 5), ('０', 0), ('𝟗', 9), ('𝟎', 0)] {
            assert_eq!(decimal_value(c), Some(value), "{c:?}");
        }
        assert_eq!(decimal_value('²'), None);
        assert_eq!(decimal_value('a'), None);
    }

    #[test]
    fn other_characters_are_no_digits() {
        for c in ['a', ' ', '-', '五', '\u{10ffff}'] {
            assert!(!is_digit(c));
        }
    }

    #[test]
    fn strings() {
        assert!(str_is_digit("2024"));
        assert!(str_is_digit("²٣"));
        assert!(!str_is_digit(""));
        assert!(!str_is_digit("1½"));
    }

    #[test]
    fn letters_as_python_reads_them() {
        // general category L*: the feminine ordinal, micro, a title-case digraph, a modifier
        // letter, a CJK number ideograph
        for c in ['a', 'Z', 'ª', 'µ', 'ǅ', 'ʰ', '五'] {
            assert!(is_alpha(c) && is_alnum(c) && is_word(c), "{c:?} is a letter in Python");
        }
        // Rust's Alphabetic, not Python's letters: a combining vowel sign, a spacing mark,
        // the Greek iota subscript, the letter numbers
        for c in ['\u{93e}', '\u{903}', '\u{345}', 'ⅰ', 'ᛮ'] {
            assert!(c.is_alphabetic() && !is_alpha(c), "{c:?} is no letter in Python");
        }
        assert!(!is_alpha('_') && !is_alnum('_') && is_word('_'));
        assert!(!is_word('\u{93e}') && !is_word('-'));
    }

    #[test]
    fn decimals_and_numerics_as_python_reads_them() {
        for c in ['0', '٣', '０', '𝟎'] {
            assert!(is_decimal(c) && is_digit(c) && is_numeric(c), "{c:?} is decimal");
        }
        for c in ['²', '①'] {
            assert!(!is_decimal(c) && is_digit(c), "{c:?} is a digit, not decimal");
        }
        // CJK number ideographs: numeric in Python, not in Rust (general category Lo)
        for c in ['五', '〇', '兆'] {
            assert!(is_numeric(c) && is_alnum(c), "{c:?} is numeric in Python");
        }
        assert!(!'五'.is_numeric());
        assert!(!is_numeric('a') && !is_numeric(' '));
    }

    #[test]
    fn tables_are_sorted_and_disjoint() {
        for table in [ALPHA, DECIMAL, DIGITS, NUMERIC, MARKS, UNASSIGNED] {
            for pair in table.windows(2) {
                assert!(pair[0].0 <= pair[0].1 && pair[0].1 < pair[1].0);
            }
            assert!(table.first().is_some_and(|(low, _)| !low.is_ascii()));
        }
    }
}
