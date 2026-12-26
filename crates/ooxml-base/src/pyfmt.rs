//! Owns: a string as Python's `repr` writes it (`'one'`, `"it's"`), for messages that must
//! read the same from the Rust core as from the Python code it replaces (the differentials
//! compare them); and a float as Python's `repr` writes it (`0.06`, `1e-05`, `2.0`), which
//! is also how Python's `json.dumps` writes one; `%g` ([`general`]); a list's and an optional
//! value's `str` ([`list`], [`optional`]); ooxml-edit's `number_text`; and Python's
//! `round(value, 2)`. These are the one home of these rules: xtask's `check-helpers`
//! refuses a private copy.
//!
//! Must not: be used for anything but messages and JSON written as Python writes it.
//! `str.isprintable` is approximated without Unicode tables: control characters, line and
//! paragraph separators, the Unicode spaces other than U+0020 and the common format
//! characters are escaped.

use std::fmt::Write as _;

/// Python's `repr` of a string.
#[must_use]
pub fn repr_str(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if printable(c) => out.push(c),
            c => escape(c, &mut out),
        }
    }
    out.push(quote);
    out
}

fn escape(c: char, out: &mut String) {
    let code = u32::from(c);
    // Writing to a String cannot fail.
    let _ = if code <= 0xff {
        write!(out, "\\x{code:02x}")
    } else if code <= 0xffff {
        write!(out, "\\u{code:04x}")
    } else {
        write!(out, "\\U{code:08x}")
    };
}

fn printable(c: char) -> bool {
    if c == ' ' {
        return true;
    }
    if c.is_control() {
        return false;
    }
    !matches!(
        u32::from(c),
        0xa0 | 0xad | 0x1680 | 0x2000..=0x200f | 0x2028..=0x202f | 0x205f..=0x2064 | 0x3000 | 0xfeff
    )
}

/// Python's `repr` of a float: the shortest digits that read back as the same float and,
/// of those, the nearest to it, ties to even (`860439047531113.25` is `860439047531113.2`;
/// Rust's `{:e}` breaks such ties upward).
#[must_use]
pub fn repr_float(value: f64) -> String {
    let mut out = String::with_capacity(24);
    write_repr_float(&mut out, value);
    out
}

/// [`repr_float`] written at the end of `out`, with no text of its own made on the way (a
/// call's digest writes every number of its arguments, a sheet's writer every cell's).
pub fn write_repr_float(out: &mut String, value: f64) {
    if value.is_nan() {
        out.push_str("nan");
        return;
    }
    if value.is_infinite() {
        out.push_str(if value > 0.0 { "inf" } else { "-inf" });
        return;
    }
    let mut buffer = zmij::Buffer::new();
    let digits = Digits::of(buffer.format_finite(value));
    let exponent = digits.exponent;
    let digits = digits.as_str();
    if value.is_sign_negative() {
        out.push('-');
    }
    if (-4..16).contains(&exponent) {
        write_fixed(out, digits, exponent + 1);
        return;
    }
    let (head, tail) = digits.split_at(1.min(digits.len()));
    out.push_str(head);
    if !tail.is_empty() {
        out.push('.');
        out.push_str(tail);
    }
    out.push('e');
    out.push(if exponent < 0 { '-' } else { '+' });
    let magnitude = exponent.unsigned_abs();
    if magnitude < 10 {
        out.push('0');
    }
    let _ = write!(out, "{magnitude}");
}

/// A formatted float's significant digits (no leading or trailing zeros; `0` for zero) and
/// the exponent of the first: `-0.00125` is (`125`, -3), `1.5e16` (`15`, 16). Held in place:
/// the shortest form of a float has at most 17 significant digits.
struct Digits {
    bytes: [u8; Digits::ROOM],
    len: usize,
    exponent: i32,
}

impl Digits {
    /// More than the 17 significant digits of the shortest form of any float.
    const ROOM: usize = 24;

    fn of(text: &str) -> Digits {
        let text = text.trim_start_matches('-');
        let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
        let exponent: i32 = exponent.parse().unwrap_or(0);
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let mut digits = Digits {
            bytes: [b'0'; Digits::ROOM],
            len: 0,
            exponent: 0,
        };
        // the zeros before the first significant digit, and those since the last one (kept
        // only where another significant digit follows)
        let (mut leading, mut zeros) = (0usize, 0usize);
        for byte in whole.bytes().chain(fraction.bytes()) {
            match byte {
                b'0' if digits.len == 0 => leading += 1,
                b'0' => zeros += 1,
                _ => {
                    for _ in 0..zeros {
                        digits.push(b'0');
                    }
                    zeros = 0;
                    digits.push(byte);
                }
            }
        }
        if digits.len == 0 {
            digits.push(b'0');
            return digits;
        }
        let whole_len = i32::try_from(whole.len()).unwrap_or(0);
        let leading = i32::try_from(leading).unwrap_or(0);
        digits.exponent = exponent + whole_len - 1 - leading;
        digits
    }

    fn push(&mut self, byte: u8) {
        if let Some(slot) = self.bytes.get_mut(self.len) {
            *slot = byte;
            self.len += 1;
        }
    }

    fn as_str(&self) -> &str {
        // (ASCII digits only)
        std::str::from_utf8(self.bytes.get(..self.len).unwrap_or_default()).unwrap_or("0")
    }
}

/// `digits` with the decimal point after `point` of them (it may fall before the first or
/// after the last), always with a fraction (`2.0`).
fn write_fixed(out: &mut String, digits: &str, point: i32) {
    let count = i32::try_from(digits.len()).unwrap_or(i32::MAX);
    if point <= 0 {
        out.push_str("0.");
        for _ in 0..-point {
            out.push('0');
        }
        out.push_str(digits);
        return;
    }
    if point >= count {
        out.push_str(digits);
        for _ in 0..point - count {
            out.push('0');
        }
        out.push_str(".0");
        return;
    }
    let at = usize::try_from(point).unwrap_or(0);
    let (whole, fraction) = digits.split_at(at.min(digits.len()));
    out.push_str(whole);
    out.push('.');
    out.push_str(fraction);
}

/// A width or a length in points as the Python reference wrote it with `{:g}` *for the values
/// it met*: a whole number as itself, else six decimals with the trailing zeros dropped. Not
/// Python's `%g` ([`general`] is): it keeps every digit up to the sixth decimal
/// (`1234.5678`, where `%g` writes `1234.57`) and never writes an exponent, which reads
/// better for a width.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn fixed6_trimmed(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e16 {
        format!("{}", value as i64)
    } else {
        let text = format!("{value:.6}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// A number as ooxml-edit's `number_text` writes it into a part: a whole number below 10^15
/// as an integer (`3`, never `-0`), anything else as Python's `repr` of the float.
#[must_use]
pub fn number_text(number: f64) -> String {
    let mut out = String::with_capacity(24);
    write_number_text(&mut out, number);
    out
}

/// [`number_text`] written at the end of `out` (a sheet's writer writes every cell's).
#[allow(clippy::cast_possible_truncation)] // whole and below 10^15: exact as an i64
pub fn write_number_text(out: &mut String, number: f64) {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        // whole and below 10^15: exact as an integer (-0 is 0 as an integer)
        let _ = write!(out, "{}", number as i64);
        return;
    }
    write_repr_float(out, number);
}

/// Python's `repr` of a list, its items already written (`[1, 2]`, `['a', 'b']`).
#[must_use]
pub fn list<I>(items: I) -> String
where
    I: IntoIterator,
    I::Item: std::fmt::Display,
{
    let mut out = String::from("[");
    for (k, item) in items.into_iter().enumerate() {
        if k > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "{item}");
    }
    out.push(']');
    out
}

/// Python's `str` (or f-string) of an optional value: `None`, or the value as it displays.
#[must_use]
pub fn optional<T: std::fmt::Display>(value: Option<T>) -> String {
    value.map_or_else(|| "None".to_owned(), |v| v.to_string())
}

/// Python's `round(value, 2)`: the nearest of two decimals, ties to even on the exact value.
#[must_use]
pub fn round2(value: f64) -> f64 {
    format!("{value:.2}").parse().unwrap_or(value)
}

/// A number as Python's `json` module reads it: a JSON integer is an `int`, anything with a
/// fraction or an exponent a `float`. Python writes the two apart (`5` and `5.0`), so a
/// message that names a number from the arguments keeps which it was.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PyNumber {
    /// An `int` (JSON's `5`).
    Int(i128),
    /// A `float` (JSON's `5.0`, `5e0`).
    Float(f64),
}

impl PyNumber {
    /// The number's value.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // as Python's float(int)
    pub fn value(self) -> f64 {
        match self {
            Self::Int(int) => int as f64,
            Self::Float(float) => float,
        }
    }
}

impl From<f64> for PyNumber {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<i64> for PyNumber {
    fn from(value: i64) -> Self {
        Self::Int(value.into())
    }
}

/// Python's `str` of the number: `5`, `5.0`, `1e-05`.
impl std::fmt::Display for PyNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Int(int) => write!(f, "{int}"),
            Self::Float(float) => f.write_str(&repr_float(*float)),
        }
    }
}

/// `f"{value:.{precision}g}"` (`precision` 0 is taken as 1); `"{value:g}"` is precision 6.
#[must_use]
pub fn general(value: f64, precision: usize) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let precision = precision.max(1);
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value == 0.0 {
        return format!("{sign}0");
    }
    let scientific = format!("{:.*e}", precision - 1, value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let limit = i32::try_from(precision).unwrap_or(i32::MAX);
    if exponent < -4 || exponent >= limit {
        let mantissa = trim_fraction(mantissa);
        let mark = if exponent < 0 { '-' } else { '+' };
        return format!("{sign}{mantissa}e{mark}{:02}", exponent.abs());
    }
    let decimals = usize::try_from(limit - 1 - exponent).unwrap_or(0);
    format!("{sign}{}", trim_fraction(&format!("{:.decimals$}", value.abs())))
}

/// A number's trailing fractional zeros (and a bare point) removed.
fn trim_fraction(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}

/// The decimals of the longest `f64` (the smallest there is); every one after them is a zero.
/// `format!` takes no more than 65,535, and a format code may ask for them.
const MOST_DECIMALS: usize = 1074;

/// `round(value, digits)`: the decimal nearest the exact value, ties to even, read back.
#[must_use]
pub fn round(value: f64, digits: usize) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let digits = digits.min(MOST_DECIMALS);
    format!("{value:.digits$}").parse().unwrap_or(value)
}

/// `f"{value:.{digits}f}"`.
#[must_use]
pub fn fixed(value: f64, digits: usize) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let written = digits.min(MOST_DECIMALS);
    let zeros = "0".repeat(digits - written);
    format!("{value:.written$}{zeros}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn decimals_past_those_a_number_has_are_zeros() {
        for value in [0.1, -2.5, 5e-324, f64::MAX] {
            let exact = format!("{value:.1074}");
            assert_eq!(super::fixed(value, 1074), exact);
            assert_eq!(
                super::fixed(value, 70_000),
                format!("{exact}{}", "0".repeat(70_000 - 1074))
            );
            assert_eq!(super::round(value, 70_000).to_bits(), value.to_bits());
        }
    }

    #[test]
    fn number_text_writes_whole_numbers_as_the_exact_format_does() {
        let mut seed: u64 = 7;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut checked = vec![
            0.0,
            -0.0,
            1.0,
            -1.0,
            999_999_999_999_999.0,
            -999_999_999_999_999.0,
            1e15,
            1e15 - 1.0,
        ];
        for _ in 0..200_000 {
            let bits = next();
            let magnitude =
                f64::from(u32::try_from(bits >> 40).unwrap_or(0)) * 10f64.powi(i32::try_from(bits % 12).unwrap_or(0));
            checked.push(if bits & 1 == 1 {
                -magnitude.trunc()
            } else {
                magnitude.trunc()
            });
            checked.push(f64::from_bits(bits));
        }
        for number in checked {
            let before = if number.fract() == 0.0 && number.abs() < 1e15 {
                format!("{:.0}", number + 0.0)
            } else {
                super::repr_float(number)
            };
            assert_eq!(super::number_text(number), before, "{number:e}");
        }
    }

    use super::{repr_float, repr_str, round2, PyNumber};

    /// repr_float as it was written before phase 5 A3 made it write in place: the reference.
    mod before {
        pub(super) fn repr_float(value: f64) -> String {
            if value.is_nan() {
                return "nan".into();
            }
            if value.is_infinite() {
                return if value > 0.0 { "inf" } else { "-inf" }.into();
            }
            let mut buffer = zmij::Buffer::new();
            let (digits, exponent) = shortest(buffer.format_finite(value));
            let sign = if value.is_sign_negative() { "-" } else { "" };
            if (-4..16).contains(&exponent) {
                let point = exponent + 1;
                let fixed = fixed_digits(&digits, point);
                return format!("{sign}{fixed}");
            }
            let (head, tail) = digits.split_at(1.min(digits.len()));
            let fraction = if tail.is_empty() {
                String::new()
            } else {
                format!(".{tail}")
            };
            let exp_sign = if exponent < 0 { '-' } else { '+' };
            format!("{sign}{head}{fraction}e{exp_sign}{:02}", exponent.abs())
        }

        /// A formatted float's significant digits (no leading or trailing zeros; `0` for zero) and
        /// the exponent of the first: `-0.00125` is (`125`, -3), `1.5e16` (`15`, 16).
        fn shortest(text: &str) -> (String, i32) {
            let text = text.trim_start_matches('-');
            let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
            let exponent: i32 = exponent.parse().unwrap_or(0);
            let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
            let all = format!("{whole}{fraction}");
            let significant = all.trim_start_matches('0');
            let leading = all.len() - significant.len();
            let digits = significant.trim_end_matches('0');
            if digits.is_empty() {
                return ("0".into(), 0);
            }
            let whole_len = i32::try_from(whole.len()).unwrap_or(0);
            let leading = i32::try_from(leading).unwrap_or(0);
            (digits.into(), exponent + whole_len - 1 - leading)
        }

        /// `digits` with the decimal point after `point` of them (it may fall before the first or
        /// after the last), always with a fraction (`2.0`).
        fn fixed_digits(digits: &str, point: i32) -> String {
            let count = i32::try_from(digits.len()).unwrap_or(i32::MAX);
            if point <= 0 {
                let zeros = "0".repeat(usize::try_from(-point).unwrap_or(0));
                return format!("0.{zeros}{digits}");
            }
            if point >= count {
                let zeros = "0".repeat(usize::try_from(point - count).unwrap_or(0));
                return format!("{digits}{zeros}.0");
            }
            let at = usize::try_from(point).unwrap_or(0);
            let (whole, fraction) = digits.split_at(at.min(digits.len()));
            format!("{whole}.{fraction}")
        }
    }

    #[test]
    fn numbers_keep_int_and_float_apart() {
        assert_eq!(PyNumber::from(5).to_string(), "5");
        assert_eq!(PyNumber::from(5.0).to_string(), "5.0");
        assert_eq!(PyNumber::Float(1e-5).to_string(), "1e-05");
        assert!((PyNumber::from(-3).value() + 3.0).abs() < f64::EPSILON);
    }

    #[test]
    fn strings_read_as_python_writes_them() {
        assert_eq!(repr_str("one"), "'one'");
        assert_eq!(repr_str("it's"), "\"it's\"");
        assert_eq!(repr_str("a'b\"c"), "'a\\'b\"c'");
        assert_eq!(repr_str("a\nb\u{b}"), "'a\\nb\\x0b'");
    }

    /// Written in place, a float reads as it did through its temporary texts: on every kind
    /// of float (powers of ten around the fixed range's edges, ties, subnormals, the
    /// largest) and on 200,000 made-up bit patterns.
    #[test]
    fn floats_written_in_place_read_as_before() {
        let mut values = vec![
            0.0,
            -0.0,
            5e-324,
            -5e-324,
            f64::MAX,
            f64::MIN,
            f64::MIN_POSITIVE,
            860_439_047_531_113.2,
        ];
        for exponent in -330..=310 {
            let power = 10f64.powi(exponent);
            values.extend([
                power,
                -power,
                1.5 * power,
                0.999_999_999_999_999_9 * power,
                123_456_789.123 * power,
            ]);
        }
        let mut seed: u64 = 7;
        for _ in 0..100_000 {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            values.push(f64::from_bits(seed));
            values.push(f64::from(u32::try_from(seed >> 40).unwrap_or(0)) / 100.0);
        }
        for value in values {
            assert_eq!(repr_float(value), before::repr_float(value), "{value:e}");
        }
    }

    #[test]
    fn floats_read_as_python_writes_them() {
        assert_eq!(repr_float(2.0), "2.0");
        assert_eq!(repr_float(0.06), "0.06");
        assert_eq!(repr_float(1e-5), "1e-05");
        assert_eq!(repr_float(1e16), "1e+16");
        assert_eq!(repr_float(-1.5), "-1.5");
        assert_eq!(repr_float(0.0), "0.0");
        assert_eq!(repr_float(-0.0), "-0.0");
        assert_eq!(repr_float(1e-4), "0.0001");
        assert_eq!(repr_float(123_456_789_012_345.6), "123456789012345.6");
        assert_eq!(repr_float(1.5e16), "1.5e+16");
        assert_eq!(repr_float(5e-324), "5e-324");
        assert_eq!(repr_float(f64::MAX), "1.7976931348623157e+308");
    }

    #[test]
    fn a_tie_between_two_shortest_takes_the_even_digit() {
        // both read back as the same double, equally near it: Python takes the even one
        // (860439047531113.25, -1425502010969177.25 and 26363981746409.3125, by their bits)
        for (bits, repr) in [
            (0x4308_7484_9e3b_534a_u64, "860439047531113.2"),
            (0xc314_41f2_33f6_3165, "-1425502010969177.2"),
            (0x42b7_fa57_c450_e950, "26363981746409.312"),
        ] {
            assert_eq!(repr_float(f64::from_bits(bits)), repr);
        }
    }

    /// `<bits> <repr>` per line, CPython's (tests/data/repr/sweep.py).
    fn sweep(text: &str) {
        let mut wrong = Vec::new();
        for line in text.lines() {
            let (hex, want) = line.split_once(' ').expect("bits and repr");
            let value = f64::from_bits(u64::from_str_radix(hex, 16).expect("hex bits"));
            let got = repr_float(value);
            if got != want {
                wrong.push(format!("{want} -> {got}"));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} differ: {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(5)]
        );
    }

    #[test]
    fn floats_read_as_cpython_writes_them() {
        sweep(include_str!("../tests/data/repr/repr.txt"));
    }

    /// The large run: `OOXML_REPR_SWEEP=<sweep.py's output> cargo test -p ooxml-base --lib
    /// generated_sweep -- --ignored`.
    #[test]
    #[ignore = "a local run over a generated file"]
    fn floats_of_a_generated_sweep_read_as_cpython_writes_them() {
        let path = std::env::var("OOXML_REPR_SWEEP").expect("OOXML_REPR_SWEEP names the sweep");
        sweep(&std::fs::read_to_string(path).expect("the sweep"));
    }

    #[test]
    fn rounds_to_two_decimals_as_python() {
        assert!((round2(1.005) - 1.0).abs() < 1e-12);
        assert!((round2(2.675) - 2.67).abs() < 1e-12);
        assert!((round2(12.3456) - 12.35).abs() < 1e-12);
    }
}
