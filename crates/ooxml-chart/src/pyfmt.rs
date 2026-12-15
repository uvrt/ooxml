//! Owns: Python's `round(value)` to an integer, as the chart layout rounds. The other
//! numbers it writes as the Python reference writes them -- `round(value, digits)`,
//! `f"{value:.Nf}"`, `f"{value:.Ng}"` -- are ooxml-base's, re-exported here; `repr(float)`
//! is `ooxml_base::pyfmt::repr_float`.
//!
//! Must not: write any other format.

/// Python's `round(value)` to an integer: ties to even.
pub fn round_half_even(value: f64) -> f64 {
    let rounded = value.round();
    if (value - value.trunc()).abs() == 0.5 {
        2.0 * (value / 2.0).round()
    } else {
        rounded
    }
}

pub use ooxml_base::pyfmt::{fixed, general, round};

#[cfg(test)]
mod tests {
    use super::{fixed, general, round, round_half_even};

    #[test]
    fn general_writes_as_python_does() {
        for (value, precision, written) in [
            (0.0, 6, "0"),
            (1234567.0, 6, "1.23457e+06"),
            (0.0001, 6, "0.0001"),
            (0.00001234, 6, "1.234e-05"),
            (12.5, 6, "12.5"),
            (100.0, 6, "100"),
            (2.0 / 3.0, 3, "0.667"),
        ] {
            assert_eq!(general(value, precision), written, "{value} {precision}");
        }
    }

    #[test]
    fn rounding_is_python_rounding() {
        assert_eq!(fixed(0.125, 2), "0.12");
        assert_eq!(round(2.675, 2), 2.67);
        assert_eq!(round_half_even(2.5), 2.0);
        assert_eq!(round_half_even(3.5), 4.0);
        assert_eq!(round_half_even(-2.5), -2.0);
    }
}
