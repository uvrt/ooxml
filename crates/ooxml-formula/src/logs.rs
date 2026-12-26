//! Owns: `EXP`, `LN` and `LOG10`. Excel has them from its platform's library, which rounds to
//! the nearest double but where the exact result lies about halfway between two: there it may
//! give either. Here the exact result is found as a sum of two doubles, and is a value only
//! where it is clear of halfway by more than Excel was ever seen to miss by (about 4,000
//! arguments each, half of them chosen to lie there: groups `exp` to `log10-ties`).
//!
//! The same bits on every platform: `+ - * /`, and `libm::log` for a first guess whose last
//! bits do not show.
//!
//! Must not: give a double that Excel may round otherwise.

use crate::number::{flushed, kept, power_of_two};
use crate::value::{ExcelError, Fault};
use std::f64::consts::{LN_2, LOG10_E};

/// How far from halfway, in units of the last place, a result has to be: Excel missed the
/// nearest double by up to 0.0144 for `EXP`, 0.0051 for `LN` and 0.0091 for `LOG10`.
const CLEAR_EXP: f64 = 0.02;
const CLEAR_LN: f64 = 0.01;
const CLEAR_LOG10: f64 = 0.02;
/// Around 1 `LOG10` misses by more the nearer it is (0.07 at 0.99).
const NEAR_ONE: std::ops::RangeInclusive<f64> = 0.9..=1.1;

/// A number as the sum of two doubles, the second at most half a unit in the last place of
/// the first: about 32 digits.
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

    /// The nearest double, where halfway is further than `clear`.
    fn rounded(self, clear: f64) -> Result<f64, Fault> {
        let Pair(near, rest) = self;
        let unit = f64::from_bits(near.abs().to_bits() + 1) - near.abs();
        if near + (rest - clear * unit) == near + (rest + clear * unit) {
            Ok(near)
        } else {
            Err(Fault::Unmeasured("last_digit"))
        }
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
    let near = Pair(1.0, 0.0).plus(less_one).rounded(CLEAR_EXP)?;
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
    if !ten {
        return logarithm(value).rounded(CLEAR_LN);
    }
    if NEAR_ONE.contains(&value) {
        return Err(Fault::Unmeasured("last_digit"));
    }
    logarithm(value).times(LOG10_E_PAIR).rounded(CLEAR_LOG10)
}
