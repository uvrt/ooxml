//! Owns: a source's number as text where no format says how: with the digits it was written
//! with, as people read them ([`number_text`]), a fraction as a percentage ([`percent_text`]),
//! and the text a cell or a category was given before that rule ([`earlier_label`]).
//!
//! A number is taken to Excel's fifteen significant digits first, so what a calculation left
//! in the last bits (`123456789.95000002`) does not count as digits written.
//!
//! Must not: apply a number format (a reference's own does, `ooxml_session::facts`).

use super::Cell;
use ooxml_numfmt::{cell_text, CellValue, Locale, EN_US};

/// The significant digits a double holds, as Excel counts them: a number that has them all is
/// a calculated one.
const SIGNIFICANT: usize = 15;
/// The powers of ten of the first digit written in plain decimals: `0.000000001` to
/// fifteen digits before the point.
const PLAIN: std::ops::Range<i32> = -9..15;

/// `value`'s significant digits after rounding to fifteen, without the zeros that end them,
/// and the power of ten of the first.
fn digits_of(value: f64) -> (String, i32) {
    let text = format!("{:.*e}", SIGNIFICANT - 1, value.abs());
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    (digits.trim_end_matches('0').to_owned(), exponent.parse().unwrap_or(0))
}

/// `digits`, the first standing for ten to `exponent`, in plain decimals.
fn plain(digits: &str, exponent: i32) -> String {
    let places = usize::try_from(exponent.unsigned_abs()).unwrap_or(0);
    if exponent < 0 {
        return format!("0.{}{digits}", "0".repeat(places - 1));
    }
    if digits.len() <= places + 1 {
        return format!("{digits:0<width$}", width = places + 1);
    }
    let (whole, fraction) = digits.split_at(places + 1);
    format!("{whole}.{fraction}")
}

/// `digits` as `d.dddE+xx`, every one of them.
fn scientific(digits: &str, exponent: i32) -> String {
    let (first, rest) = digits.split_at(1);
    let point = if rest.is_empty() { "" } else { "." };
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{first}{point}{rest}E{sign}{:02}", exponent.unsigned_abs())
}

/// A calculated number in plain decimals where General shows it with an exponent for want of
/// room (from 10^11, and under 0.0001 with more digits than fit): a large one rounded to a whole
/// number, a small one to the six significant digits General shows. `None` where `general` has
/// no exponent, or the number it shows is outside [`PLAIN`].
fn without_exponent(magnitude: f64, general: &str) -> Option<String> {
    if !general.contains('E') {
        return None;
    }
    // what General shows: rounding may add a digit (99999999999.96)
    let (digits, exponent) = digits_of(general.parse().ok()?);
    if exponent < 0 {
        return PLAIN.contains(&exponent).then(|| plain(&digits, exponent));
    }
    // a large one is rounded less, so its own digits say whether it is in the range
    if !PLAIN.contains(&digits_of(magnitude).1) {
        return None;
    }
    cell_text(CellValue::Number(magnitude), Some("0"), &EN_US, false)
}

/// A finite number with the digits it was written with: fewer than fifteen, all of them, in
/// plain decimals from `0.000000001` up to 10^15 and with an exponent beyond; a whole number
/// below 10^15 always its own digits; one that needs all fifteen (`1/3`), a calculated one, as
/// the General format shows it, but in that range never with an exponent
/// ([`without_exponent`]). The decimal separator is the locale's.
#[must_use]
pub fn number_text(value: f64, locale: &Locale) -> String {
    let (digits, exponent) = digits_of(value);
    if digits.is_empty() {
        return "0".to_owned();
    }
    let in_range = PLAIN.contains(&exponent);
    let text = if digits.len() >= SIGNIFICANT && !(in_range && value.fract() == 0.0) {
        let general = cell_text(CellValue::Number(value.abs()), None, &EN_US, false).unwrap_or_default();
        without_exponent(value.abs(), &general).unwrap_or(general)
    } else if in_range {
        plain(&digits, exponent)
    } else {
        scientific(&digits, exponent)
    };
    let sign = if value < 0.0 { "-" } else { "" };
    locale.number_text(&format!("{sign}{text}"))
}

/// A finite fraction times 100, with its percent sign: the decimals it was written with
/// ([`number_text`]); a calculated one's at most two, or as many as show two significant
/// digits (`0.0033%`), so that only 0 is `0%`.
#[must_use]
pub fn percent_text(value: f64, locale: &Locale) -> String {
    // (times 100 on the digits: the product of doubles may differ in its last)
    let (digits, exponent) = digits_of(value);
    let exponent = exponent + 2;
    let (first, rest) = digits.split_at(digits.len().min(1));
    let magnitude: f64 = format!("{first}.{rest}e{exponent}").parse().unwrap_or(0.0);
    let hundred = magnitude.copysign(value);
    if digits.len() < SIGNIFICANT || !PLAIN.contains(&exponent) {
        return number_text(hundred, locale) + "%";
    }
    let places = usize::try_from(1 - exponent).unwrap_or(0).max(2);
    let format = format!("0.{}", "0".repeat(places));
    let text = cell_text(CellValue::Number(hundred), Some(&format), &EN_US, false).unwrap_or_default();
    locale.number_text(text.trim_end_matches('0').trim_end_matches('.')) + "%"
}

/// The text [`super::label`] gave a number before it wrote numbers this way (Python's
/// `%.15g`: `1e-05`, `0.333333333333333`), where that is another: a document made then holds it.
#[must_use]
pub fn earlier_label(value: &Cell, locale: &Locale) -> Option<String> {
    let Cell::Float(value) = value else {
        return None;
    };
    let text = locale.number_text(&ooxml_base::pyfmt::general(*value, SIGNIFICANT));
    (text != number_text(*value, locale)).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: f64) -> String {
        number_text(value, &EN_US)
    }

    #[test]
    fn a_number_keeps_the_digits_it_was_written_with() {
        for (value, shown) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.5, "1.5"),
            (-0.000_01, "-0.00001"),
            (12_345_678.901_2, "12345678.9012"),
            (123_456_789.95, "123456789.95"),
            (8_712_345_678_906.0, "8712345678906"),
            (120.0, "120"),
            // a calculation's last bits are no digits
            (0.1 + 0.2, "0.3"),
            (123_456_789.950_000_02, "123456789.95"),
            // fourteen digits, then fifteen
            (1.234_567_890_123_4, "1.2345678901234"),
            (1.234_567_890_123_45, "1.23456789"),
            (123_456_789_012.34, "123456789012.34"),
            (123_456_789_012.345, "123456789012"),
            // a whole number keeps all fifteen
            (356_938_035_643_809.0, "356938035643809"),
            (-999_999_999_999_999.0, "-999999999999999"),
            (1.0 / 3.0, "0.333333333"),
            (-2.0 / 3.0, "-0.666666667"),
        ] {
            assert_eq!(text(value), shown, "{value:?}");
        }
    }

    #[test]
    fn plain_decimals_stop_at_fifteen_digits_before_and_nine_zeros_after_the_point() {
        for (value, shown) in [
            (100_000_000_000_000.0, "100000000000000"),
            (1e15, "1E+15"),
            (1.5e15, "1.5E+15"),
            (1e20, "1E+20"),
            (1.234_567_890_12e100, "1.23456789012E+100"),
            (0.000_000_001, "0.000000001"),
            (0.000_000_001_25, "0.00000000125"),
            (0.000_000_000_999, "9.99E-10"),
            (1.234_567_890_1e-10, "1.2345678901E-10"),
        ] {
            assert_eq!(text(value), shown, "{value:?}");
        }
    }

    /// General shows eleven digits before the point, so it takes an exponent from 10^11, and
    /// under 0.0001 where a number has more digits than fit.
    #[test]
    fn a_calculated_number_takes_no_exponent_in_the_plain_range() {
        for (value, shown) in [
            // where General shows plain decimals, as it does
            (1_234_567_890.123_45, "1234567890"),
            (12_345_678_901.234_5, "12345678901"),
            (12_345_678_901.567_8, "12345678902"),
            (99_999_999_999.456_7, "99999999999"),
            (0.000_123_456_789_012_345, "0.000123457"),
            // where it takes an exponent; a rounding may add a digit
            (99_999_999_999.961_2, "100000000000"),
            (100_000_000_000.123, "100000000000"),
            (123_456_789_012.545, "123456789013"),
            (999_999_999_999.961, "1000000000000"),
            (99_999_999_999_999.4, "99999999999999"),
            (99_999_999_999_999.9, "100000000000000"),
            (999_999_999_999_999.4, "999999999999999"),
            (999_999_999_999_998.6, "999999999999999"),
            (0.000_099_999_912_345_678_9, "0.0000999999"),
            (0.000_099_999_999_123_456_7, "0.0001"),
            (0.000_012_345_678_901_234_5, "0.0000123457"),
            (0.000_000_001_234_567_890_123_45, "0.00000000123457"),
            (0.000_000_001_000_001_234_567_89, "0.000000001"),
            // from just under the range, what is shown is in it
            (9.999_999_991_234_56e-10, "0.000000001"),
            // beyond
            (9.876_543_210_123_45e-10, "9.87654E-10"),
            (999_999_999_999_999.9, "1E+15"),
            (1_234_567_890_123_456.0, "1.23457E+15"),
        ] {
            assert_eq!(text(value), shown, "{value:?}");
            assert_eq!(text(-value), format!("-{shown}"), "{value:?}");
        }
    }

    #[test]
    fn the_decimal_separator_is_the_locales() {
        let dutch = Locale::new(',', '.', "dmy", "nl-BE", ';').unwrap();
        assert_eq!(number_text(1234.5, &dutch), "1234,5");
        assert_eq!(number_text(1.0 / 3.0, &dutch), "0,333333333");
        assert_eq!(number_text(1.5e15, &dutch), "1,5E+15");
        assert_eq!(number_text(0.000_012_345_678_901_234_5, &dutch), "0,0000123457");
        assert_eq!(number_text(-123_456_789_012.345, &dutch), "-123456789012");
        assert_eq!(percent_text(1.0 / 30_000.0, &dutch), "0,0033%");
        assert_eq!(percent_text(1.0 / 3.0, &dutch), "33,33%");
        assert_eq!(
            earlier_label(&Cell::Float(1.0 / 3.0), &dutch).as_deref(),
            Some("0,333333333333333")
        );
    }

    #[test]
    fn a_percentage_keeps_its_decimals_and_a_calculated_one_two() {
        for (value, shown) in [
            (0.0, "0%"),
            (0.5, "50%"),
            (1.0, "100%"),
            (0.001_25, "0.125%"),
            (1e-7, "0.00001%"),
            (0.07 * 3.0, "21%"),
            (0.123_456_789_012_34, "12.345678901234%"),
            (0.123_456_789_012_345, "12.35%"),
            (1.0 / 3.0, "33.33%"),
            (-2.0 / 3.0, "-66.67%"),
            // at least two significant digits
            (1.0 / 700.0, "0.14%"),
            (1.0 / 1_300.0, "0.077%"),
            (0.000_999_999_123_456_789, "0.1%"),
            (1.0 / 30_000.0, "0.0033%"),
            (-1.0 / 30_000.0, "-0.0033%"),
            (1.0 / 3_000_000.0, "0.000033%"),
            (1.0 / 90_000_000_000.0, "0.0000000011%"),
            // beyond the plain range
            (1.0 / 3e12, "3.33333E-11%"),
            (12_345_678_901_234.5, "1.23457E+15%"),
        ] {
            assert_eq!(percent_text(value, &EN_US), shown, "{value:?}");
        }
    }

    #[test]
    fn the_earlier_text_is_given_where_it_is_another() {
        let earlier = |v: f64| earlier_label(&Cell::Float(v), &EN_US);
        assert_eq!(earlier(0.000_01).as_deref(), Some("1e-05"));
        assert_eq!(earlier(1.0 / 3.0).as_deref(), Some("0.333333333333333"));
        assert_eq!(earlier(1e20).as_deref(), Some("1e+20"));
        assert_eq!(earlier(0.1 + 0.2), None);
        assert_eq!(earlier(1.5), None);
        assert_eq!(earlier_label(&Cell::Int("12".into()), &EN_US), None);
    }
}
