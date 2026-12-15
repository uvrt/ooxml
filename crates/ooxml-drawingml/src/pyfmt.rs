//! Owns: writing a coordinate as ooxml-common writes it into path data (`_fmt` in
//! `drawingml/read.py`): rounded to three decimals as Python's `round(value, 3)` rounds
//! (the exact binary value, ties to even), a whole number without a point, anything else
//! as `%g` writes it (six significant digits).
//!
//! Must not: write any other number format, or `%g` itself (`ooxml_base::pyfmt::general` does).

/// `round(value, 3)`: the decimal nearest the exact value, ties to even, read back.
fn round3(value: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    format!("{value:.3}").parse().unwrap_or(value)
}

/// A coordinate as ooxml-common's `_fmt` writes it: `0`, `12.346`, `1.23457e+08`.
pub fn coordinate(value: f64) -> String {
    let rounded = round3(value);
    if !rounded.is_finite() {
        return if rounded.is_nan() {
            "nan".into()
        } else if rounded > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }
    if rounded == rounded.trunc() {
        let whole = format!("{rounded:.0}");
        return if whole == "-0" { "0".into() } else { whole };
    }
    ooxml_base::pyfmt::general(rounded, 6)
}

#[cfg(test)]
mod tests {
    use super::coordinate;

    #[test]
    fn coordinates_write_as_python_writes_them() {
        for (value, written) in [
            (0.0, "0"),
            (-0.0, "0"),
            (12.3456, "12.346"),
            (0.0625, "0.062"),
            (1.0005, "1"),
            (12345.6785, "12345.7"),
            (0.0005, "0.001"),
            (123_456_789.25, "1.23457e+08"),
            (-2.5, "-2.5"),
            (1e17 + 0.5, "100000000000000000"),
        ] {
            assert_eq!(coordinate(value), written, "{value}");
        }
    }
}
