//! Owns: a chart's number written through a format code, as PowerPoint and Word write it
//! (measured, powerpoint/observations/chart-numbers.json and word/observations/chart-numbers-word.json):
//! as a cell shows it ([`crate::cell`]), nothing where a cell shows `####`, and `General` in nine
//! characters along an axis.
//!
//! Must not: decide which format code applies.

use crate::cell::{CellFormat, CellValue, GeneralWidth};
use crate::code::{is_date_code, sections};
use crate::locale::Locale;

/// `value` as a chart's label or name shows it through `code` (`General` where none).
#[must_use]
pub fn format_number(value: f64, code: Option<&str>, locale: &Locale, date1904: bool) -> String {
    shown(value, code, locale, date1904, GeneralWidth::Cell)
}

/// `value` as it shows along a chart's axis.
#[must_use]
pub fn format_axis_number(value: f64, code: Option<&str>, locale: &Locale, date1904: bool) -> String {
    shown(value, code, locale, date1904, GeneralWidth::Axis)
}

fn shown(value: f64, code: Option<&str>, locale: &Locale, date1904: bool, width: GeneralWidth) -> String {
    CellFormat::new(code, locale)
        .text_in(CellValue::Number(value), date1904, width)
        .unwrap_or_default()
}

/// Whether the section `format_code` shows `value` through is a date.
#[must_use]
pub fn shows_date(format_code: Option<&str>, value: f64) -> bool {
    let Some(code) = format_code.filter(|c| !c.is_empty()) else {
        return false;
    };
    let count = sections(code).len();
    let index = if value == 0.0 && count > 2 {
        2
    } else if value < 0.0 && count > 1 {
        1
    } else {
        0
    };
    is_date_code(Some(code), Some(index))
}

/// `number` in at least `width` characters, zeros before its digits: `{:0width$}` for a width a
/// format code gives, which may be longer than the 65,535 `format!` takes.
pub(crate) fn zero_padded(number: i64, width: usize) -> String {
    let sign = if number < 0 { "-" } else { "" };
    let digits = number.unsigned_abs().to_string();
    let zeros = "0".repeat(width.saturating_sub(sign.len() + digits.len()));
    format!("{sign}{zeros}{digits}")
}

#[cfg(test)]
mod tests {
    use super::{format_axis_number, format_number};
    use crate::{Locale, EN_US};

    #[test]
    fn numbers_write_as_charts_write_them() {
        for (value, code, written) in [
            (1234.5678, None, "1234.5678"),
            (1234.5, Some("#,##0.00"), "1,234.50"),
            (0.25, Some("0%"), "25%"),
            (-3.0, Some("0;(0)"), "(3)"),
            (0.0, Some("0;-0;\"zero\""), "zero"),
            (12345.0, Some("0.00E+00"), "1.23E+04"),
            (0.5, Some("#.##"), ".5"),
            (1500000.0, Some("#,##0,,\"M\""), "2M"),
            (1234.5678, Some("0,.0"), "1.2"),
            (3.0, Some("\"$\"#,##0"), "$3"),
            (-1.0, Some("yyyy-mm-dd"), ""),
            (f64::NAN, None, ""),
        ] {
            assert_eq!(format_number(value, code, &EN_US, false), written, "{value} {code:?}");
        }
    }

    #[test]
    fn numbers_have_the_locales_separators() {
        let locale = Locale::new(',', '.', "dmy", "nl-BE", ';').unwrap();
        for (value, code, label, axis) in [
            (1234.5678, None, "1234,5678", "1234,5678"),
            (-2.0 / 3.0, None, "-0,666666667", "-0,666667"),
            (123_456_789_012.0, None, "1,23457E+11", "1,235E+11"),
            (1_234_567.891, Some("#,##0,.0"), "1.234,6", "1.234,6"),
            (1_234_567.891, Some("#,##0.00"), "1.234.567,89", "1.234.567,89"),
        ] {
            assert_eq!(format_number(value, code, &locale, false), label);
            assert_eq!(format_axis_number(value, code, &locale, false), axis);
        }
    }
}
