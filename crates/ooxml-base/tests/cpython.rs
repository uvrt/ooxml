//! The Python-behaviour helpers against CPython 3.12's own answers (tools/pyfmt_cases.py
//! wrote `tests/data/pyfmt`): `%g`, float `%`, `int()`, `SequenceMatcher.ratio` and
//! `get_close_matches`, `float()`; and the forms written without a CPython counterpart.

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_base::difflib::close::{close_matches, ratio};
use ooxml_base::pyfmt::{fixed6_trimmed, general, list, number_text, optional};
use ooxml_base::pynum::py_mod;
use ooxml_base::pystr::{py_float, py_int};

/// `text` from the hex of its UTF-8 bytes (`-`: empty).
fn unhex(hex: &str) -> String {
    if hex == "-" {
        return String::new();
    }
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect();
    String::from_utf8(bytes).expect("UTF-8")
}

/// A float from the hex of its bits.
fn float(hex: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(hex, 16).expect("bits"))
}

/// Each line's fields; at least `least` lines.
fn lines(text: &str, least: usize) -> Vec<Vec<&str>> {
    let out: Vec<Vec<&str>> = text.lines().map(|l| l.split(' ').collect()).collect();
    assert!(out.len() >= least, "{} lines", out.len());
    out
}

#[test]
fn general_is_cpython_s_percent_g() {
    for fields in lines(include_str!("data/pyfmt/general.txt"), 2000) {
        let (value, precision) = (float(fields[0]), fields[1].parse().expect("precision"));
        assert_eq!(general(value, precision), fields[2], "{value:?} .{precision}g");
    }
}

#[test]
fn py_mod_is_cpython_s_float_modulo() {
    for fields in lines(include_str!("data/pyfmt/mod.txt"), 1000) {
        let (x, y, want) = (float(fields[0]), float(fields[1]), float(fields[2]));
        let got = py_mod(x, y);
        assert!(
            got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
            "{x:?} % {y:?}: {got:?}, CPython {want:?}"
        );
    }
}

#[test]
fn py_int_is_cpython_s_int() {
    for fields in lines(include_str!("data/pyfmt/int.txt"), 1000) {
        let given = unhex(fields[0]);
        let want = (fields[1] != "None").then(|| fields[1].parse::<i64>().expect("int"));
        assert_eq!(py_int(&given), want, "int({given:?})");
    }
}

#[test]
fn py_float_is_cpython_s_float() {
    for fields in lines(include_str!("data/pyfmt/float.txt"), 1000) {
        let given = unhex(fields[0]);
        let got = py_float(&given);
        if fields[1] == "None" {
            assert_eq!(got, None, "float({given:?})");
        } else {
            let want = float(fields[1]);
            let got = got.unwrap_or_else(|| panic!("float({given:?}) is {want:?}"));
            assert!(
                got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                "float({given:?})"
            );
        }
    }
}

#[test]
fn ratio_is_cpython_s_sequence_matcher() {
    for fields in lines(include_str!("data/pyfmt/ratio.txt"), 500) {
        let a: Vec<char> = unhex(fields[0]).chars().collect();
        let b: Vec<char> = unhex(fields[1]).chars().collect();
        let want: f64 = fields[2].parse().expect("ratio");
        assert!((ratio(&a, &b) - want).abs() < 1e-12, "{a:?} {b:?}");
    }
}

#[test]
fn close_matches_are_cpython_s_get_close_matches() {
    for fields in lines(include_str!("data/pyfmt/close.txt"), 100) {
        let word = unhex(fields[0]);
        let options: Vec<String> = fields[1].split(',').map(unhex).collect();
        let options: Vec<&str> = options.iter().map(String::as_str).collect();
        let want: Vec<String> = if fields[2] == "-" {
            Vec::new()
        } else {
            fields[2].split(',').map(unhex).collect()
        };
        assert_eq!(close_matches(&word, &options, 6, 0.5), want, "{word:?} in {options:?}");
    }
}

#[test]
fn lists_and_optionals_read_as_python_writes_them() {
    assert_eq!(list([1, 2, 3]), "[1, 2, 3]");
    assert_eq!(list(Vec::<u32>::new()), "[]");
    assert_eq!(list(["'a'", "'b'"]), "['a', 'b']");
    assert_eq!(optional(Some(5)), "5");
    assert_eq!(optional(None::<i64>), "None");
    assert_eq!(optional(Some("x")), "x");
}

#[test]
fn numbers_are_written_as_ooxml_edit_writes_them() {
    assert_eq!(number_text(3.0), "3");
    assert_eq!(number_text(-0.0), "0");
    assert_eq!(number_text(2.5), "2.5");
    assert_eq!(number_text(1e15), "1000000000000000.0");
    assert_eq!(number_text(1e16), "1e+16");
    assert_eq!(number_text(1e-7), "1e-07");
}

#[test]
fn widths_keep_six_decimals_without_an_exponent() {
    assert_eq!(fixed6_trimmed(12.0), "12");
    assert_eq!(fixed6_trimmed(1234.5678), "1234.5678");
    assert_eq!(fixed6_trimmed(33.333_333_33), "33.333333");
    assert_eq!(fixed6_trimmed(0.000_012), "0.000012");
}
