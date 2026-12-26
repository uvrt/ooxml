//! Owns: `EXP`, `LN` and `LOG10`: the nearest double to the exact result, which is found as a
//! sum of two doubles. Excel has them from its platform's library, which gives that too but
//! where the exact result lies about halfway between two: there it may give the other one. So
//! the last bit can differ from Excel's, in about 2 of 1,000 ordinary arguments (measured: `EXP`
//! 4 of 2,100, `LN` none of 1,999, `LOG10` 12 of 2,614); rarely that changes the 15th digit.
//!
//! The same bits on every platform: `+ - * /`, and `libm::log` for a first guess whose last
//! bits do not show.
//!
//! Must not: take a result from a library, or from the platform.

use crate::number::{flushed, kept, power_of_two};
use crate::value::{ExcelError, Fault};
use std::f64::consts::{LN_2, LOG10_E};

/// A number as the sum of two doubles, the second at most half a unit in the last place of
/// the first: about 32 digits. So the first is the nearest double to it.
#[derive(Clone, Copy)]
struct Pair(f64, f64);

const LN_2_PAIR: Pair = Pair(LN_2, 2.319_046_813_846_299_6e-17);
const LOG10_E_PAIR: Pair = Pair(LOG10_E, 1.098_319_650_216_765e-17);

impl Pair {
    /// `a + b` exactly.
    fn sum(a: f64, b: f64) -> Pair {
        let sum = a + b;
        let of_b = sum - a;
        Pair(sum, (a - (sum - of_b)) + (b - of_b))
    }

    /// `a * b` exactly, for numbers far from the largest.
    fn product(a: f64, b: f64) -> Pair {
        let halves = |x: f64| {
            let shifted = x * 134_217_729.0; // 2^27 + 1
            let high = shifted - (shifted - x);
            (high, x - high)
        };
        let (product, (a, a_low), (b, b_low)) = (a * b, halves(a), halves(b));
        Pair(product, ((a * b - product) + a * b_low + a_low * b) + a_low * b_low)
    }

    fn plus(self, other: Pair) -> Pair {
        let (high, low) = (Pair::sum(self.0, other.0), Pair::sum(self.1, other.1));
        let sum = Pair::sum(high.0, high.1 + low.0);
        Pair::sum(sum.0, sum.1 + low.1)
    }

    fn times(self, other: Pair) -> Pair {
        let product = Pair::product(self.0, other.0);
        Pair::sum(product.0, product.1 + (self.0 * other.1 + self.1 * other.0))
    }

    /// Times a power of two, exact.
    fn scaled(self, by: f64) -> Pair {
        Pair(self.0 * by, self.1 * by)
    }
}

/// e to the `value`, less 1 and over two to the second: `(p, k)` for `(1 + p) * 2^k`, 1 + p
/// between 0.7 and 1.5.
fn exponential(value: f64) -> (Pair, i32) {
    const HALVED: i32 = 8;
    // a sum this large has no room for a fraction: its last 32 bits are the whole number
    const WHOLE: f64 = 6_755_399_441_055_744.0; // 1.5 * 2^52
    let twos = (value / LN_2 + WHOLE).to_bits() & u64::from(u32::MAX);
    let twos = u32::try_from(twos).unwrap_or(0).cast_signed();
    let whole = LN_2_PAIR.times(Pair(-f64::from(twos), 0.0));
    let part = Pair::sum(value, whole.0).plus(Pair(whole.1, 0.0));
    let part = part.scaled(power_of_two(-HALVED)); // at most 0.0014
    let mut less_one = Pair(0.0, 0.0);
    for n in (1..=10).rev() {
        // p = part / n * (1 + p)
        let over = part.times(inverse(n));
        less_one = over.plus(over.times(less_one));
    }
    for _ in 0..HALVED {
        less_one = less_one.scaled(2.0).plus(less_one.times(less_one));
    }
    (less_one, twos)
}

/// 1 / `n`.
fn inverse(n: i32) -> Pair {
    let n = f64::from(n);
    let near = 1.0 / n;
    let back = Pair::product(near, n);
    Pair(near, ((1.0 - back.0) - back.1) / n)
}

/// `EXP`; past the largest double `#NUM!`.
pub(crate) fn exp(value: f64) -> Result<f64, Fault> {
    if value > 710.0 {
        return Err(Fault::Error(ExcelError::Number));
    }
    if value < -746.0 {
        return Ok(0.0);
    }
    let (less_one, twos) = exponential(value);
    let near = Pair(1.0, 0.0).plus(less_one).0;
    let half = twos / 2;
    kept(near * power_of_two(half) * power_of_two(twos - half))
}

/// The natural logarithm of a number above 0: a guess, and what it is short of.
fn logarithm(value: f64) -> Pair {
    let guess = libm::log(value);
    let (less_one, twos) = exponential(-guess);
    let half = twos / 2;
    let value = value * power_of_two(half) * power_of_two(twos - half); // near 1 / (1 + p)
    let short = Pair::product(value, less_one.0).plus(Pair(value * less_one.1, 0.0));
    Pair(guess, 0.0).plus(Pair(value - 1.0, 0.0).plus(short))
}

/// `LN`, and `LOG10` for `ten`; `#NUM!` of 0 and below.
pub(crate) fn log(value: f64, ten: bool) -> Result<f64, Fault> {
    let value = flushed(value);
    if value <= 0.0 {
        return Err(Fault::Error(ExcelError::Number));
    }
    if value == 1.0 {
        return Ok(0.0);
    }
    let log = logarithm(value);
    Ok(if ten { log.times(LOG10_E_PAIR) } else { log }.0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// How far the exact result is from halfway between two doubles, in units of the last place.
    fn from_halfway(exact: Pair) -> f64 {
        let unit = f64::from_bits(exact.0.abs().to_bits() + 1) - exact.0.abs();
        0.5 - (exact.1 / unit).abs()
    }

    /// The furthest from halfway that Excel gave the other double, a little more. Around 1 its
    /// `LOG10` does so the further the nearer it is.
    fn sure(name: &str, value: f64) -> f64 {
        match name {
            "EXP" => 0.015,
            "LN" => 0.006,
            _ if (0.9..=1.1).contains(&value) => 0.075,
            _ => 0.01,
        }
    }

    #[test]
    fn away_from_halfway_it_is_excels_to_the_bit_and_near_it_a_neighbour() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ooxml-oracle/excel/observations/formulas-excel.json"
        );
        let measured: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (mut away, mut near) = (0, 0);
        for case in measured["groups"]
            .as_object()
            .unwrap()
            .values()
            .flat_map(|g| g.as_array().unwrap())
        {
            let [formula, kind, excel] = [0, 1, 2].map(|i| case[i].as_str().unwrap());
            let argument = formula.strip_suffix(')').and_then(|f| f.split_once('('));
            let Some((name @ ("EXP" | "LN" | "LOG10"), text)) = argument else {
                continue;
            };
            let digits = text.strip_prefix('-').unwrap_or(text);
            if kind != "n" || digits.parse::<f64>().is_err() {
                continue;
            }
            let read = crate::number::read(digits).unwrap();
            let value = if digits == text { read } else { -read };
            let (ours, exact) = match name {
                "EXP" => (exp(value), Pair(1.0, 0.0).plus(exponential(value).0)),
                "LN" => (log(value, false), logarithm(value)),
                _ => (log(value, true), logarithm(value).times(LOG10_E_PAIR)),
            };
            let (ours, excel) = (ours.unwrap(), excel.parse::<f64>().unwrap());
            if ours == 0.0 || from_halfway(exact) > sure(name, value) {
                assert_eq!(ours.to_bits(), excel.to_bits(), "{formula}");
                away += 1;
            } else {
                assert!(ours.to_bits().abs_diff(excel.to_bits()) <= 1, "{formula}");
                near += 1;
            }
        }
        assert!(away > 8000 && near > 1000, "{away} away, {near} near");
    }
}
