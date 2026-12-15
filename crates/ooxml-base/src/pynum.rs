//! Owns: Python's `min` and `max` of two floats, as the ported geometry reads them: the
//! first argument unless the second is strictly less (greater). Rust's `f64::min` and
//! `f64::max` differ where Python's choice shows: of `0.0` and `-0.0` Python keeps the first,
//! and a NaN first argument is kept (Rust's drops a NaN). And Python's float `%`
//! ([`py_mod`]), whose result takes the divisor's sign (Rust's takes the dividend's).
//!
//! These are the one home of these rules: a crate does not keep its own copy (xtask's
//! `copied_helpers_live_in_their_homes` test refuses one).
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

/// Python's `x % y` of floats: the result has the divisor's sign, a zero one too
/// (`-4.0 % 2.0` is `0.0`, `4.0 % -2.0` is `-0.0`); NaN where Python raises (`y` zero).
#[must_use]
pub fn py_mod(x: f64, y: f64) -> f64 {
    let m = x % y;
    if m == 0.0 {
        0.0_f64.copysign(y)
    } else if (m < 0.0) != (y < 0.0) {
        m + y
    } else {
        m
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
