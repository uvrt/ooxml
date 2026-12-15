//! Owns: Python's `min` and `max` of two floats, as the ported geometry reads them: the
//! first argument unless the second is strictly less (greater). Rust's `f64::min` and
//! `f64::max` differ where Python's choice shows: of `0.0` and `-0.0` Python keeps the first,
//! and a NaN first argument is kept (Rust's drops a NaN).
//!
//! These are the one home of these rules: a crate does not keep its own copy (xtask's
//! `copied_helpers_live_in_ooxml_base` test refuses one).
//!
//! Must not: be used where the Python it replaces compares more than two values another way.

/// Python's `max(a, b)` of floats: `a` unless `b` is greater.
#[must_use]
pub fn py_max(a: f64, b: f64) -> f64 {
    if b > a {
        b
    } else {
        a
    }
}

/// Python's `min(a, b)` of floats: `a` unless `b` is less.
#[must_use]
pub fn py_min(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_of_equals_and_a_nan_first_are_kept() {
        assert_eq!(py_max(1.0, 2.0), 2.0);
        assert_eq!(py_min(1.0, 2.0), 1.0);
        assert!(py_max(-0.0, 0.0).is_sign_negative());
        assert!(py_min(0.0, -0.0).is_sign_positive());
        assert!(py_max(f64::NAN, 1.0).is_nan());
        assert!(py_min(f64::NAN, 1.0).is_nan());
        assert_eq!(py_max(1.0, f64::NAN), 1.0);
    }
}
