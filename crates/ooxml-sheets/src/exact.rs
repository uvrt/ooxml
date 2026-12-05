//! Owns: exact arithmetic over a workbook's doubles, as xlsx-agent 0.1.43's derive does it
//! (derive.py, "Exact arithmetic" and "Rounding"):
//! - a sum kept exactly while values stream in, as Shewchuk's partials ([`Partials`]), and
//!   read as `math.fsum` reads them ([`Partials::sum`]);
//! - a rational ([`Ratio`], Python's `Fraction`) of those exact sums, a mean, a share, a
//!   median's midpoint, rounded once to the nearest double ([`Ratio::to_f64`], as
//!   `float(Fraction)`), so no value rounds twice;
//! - [`median`] of the values kept, and [`round_half_away`], `round` half away from zero on
//!   the decimal Python's `repr` shows (`Decimal(repr(x))`), so 2.675 rounds to 2.68;
//! - a double as that decimal, exactly ([`Ratio::of_repr`]), and whether a value is a base
//!   plus a whole number of steps ([`on_step`], 0.1's schema `step`);
//! - a ratio ordered, rounded half to even at a number of places and written out in full
//!   ([`Ratio::round_even`], [`Ratio::plain`]: `format(Decimal, "f")`), as a compare writes
//!   how far a value moved.
//!
//! Must not: read a workbook or know a measure's name: callers decide what to sum and what
//! to divide by.

use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, Zero};
use ooxml_base::pyfmt::repr_float;
use std::cmp::Ordering;

/// A sum of doubles held exactly: Shewchuk's non-overlapping partials, smallest first, as
/// `math.fsum` keeps them (and xlsx-agent 0.1's `profile._add_partial`, one value at a
/// time). The values are finite, as a workbook's are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Partials(Vec<f64>);

impl Partials {
    /// No values yet.
    #[must_use]
    pub fn new() -> Partials {
        Partials(Vec::new())
    }

    /// Adds `value` to the sum, exactly.
    pub fn add(&mut self, value: f64) {
        shewchuk(&mut self.0, value, true);
    }

    /// The partials, smallest first.
    #[must_use]
    pub fn partials(&self) -> &[f64] {
        &self.0
    }

    /// Whether nothing was added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The sum rounded once to the nearest double, ties to even: CPython's `math.fsum` of
    /// the partials, as 0.1 reads them (a zero is not kept there, so a sum of -0.0 is 0.0).
    #[must_use]
    pub fn sum(&self) -> f64 {
        let mut partials = Vec::with_capacity(self.0.len());
        for value in &self.0 {
            shewchuk(&mut partials, *value, false);
        }
        rounded(&partials)
    }

    /// The sum, exactly (0.1's `_exact`: the sum of the partials' Fractions).
    #[must_use]
    pub fn exact(&self) -> Ratio {
        self.0
            .iter()
            .fold(Ratio::zero(), |sum, p| sum.add(&Ratio::from_f64(*p)))
    }
}

/// Adds `value` to Shewchuk's `partials`, exactly: the partials smallest first, none
/// overlapping. `keep_zero`: whether a zero greatest partial is kept, as 0.1's
/// `_add_partial` keeps it (`math.fsum` does not).
fn shewchuk(partials: &mut Vec<f64>, value: f64, keep_zero: bool) {
    let mut x = value;
    let mut kept = Vec::with_capacity(partials.len() + 1);
    for y in partials.iter().copied() {
        let (big, small) = if x.abs() < y.abs() { (y, x) } else { (x, y) };
        let hi = big + small;
        let lo = small - (hi - big);
        if lo != 0.0 {
            kept.push(lo);
        }
        x = hi;
    }
    if keep_zero || x != 0.0 {
        kept.push(x);
    }
    *partials = kept;
}

/// The sum of Shewchuk's partials rounded once, ties to even (the end of CPython's
/// `math.fsum`).
fn rounded(partials: &[f64]) -> f64 {
    // from the greatest partial down, until the sum is no longer exact
    let mut rest = partials.iter().rev().copied();
    let Some(mut hi) = rest.next() else {
        return 0.0;
    };
    let mut lo = 0.0;
    let mut below: Option<f64> = None;
    while let Some(y) = rest.next() {
        let x = hi;
        hi = x + y;
        lo = y - (hi - x);
        if lo != 0.0 {
            below = rest.next();
            break;
        }
    }
    // round half to even where the partials below make the halfway case lean one way
    if let Some(below) = below {
        if (lo < 0.0 && below < 0.0) || (lo > 0.0 && below > 0.0) {
            let y = lo * 2.0;
            let x = hi + y;
            if y == x - hi {
                hi = x;
            }
        }
    }
    hi
}

/// An exact rational, always in lowest terms with a positive denominator (Python's
/// `Fraction`, for the operations a derive makes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ratio {
    num: BigInt,
    den: BigInt,
}

impl Default for Ratio {
    fn default() -> Ratio {
        Ratio::zero()
    }
}

impl Ratio {
    /// Zero.
    #[must_use]
    pub fn zero() -> Ratio {
        Ratio {
            num: BigInt::zero(),
            den: BigInt::one(),
        }
    }

    /// `n / d`; `None` when `d` is 0.
    #[must_use]
    pub fn of(n: i64, d: i64) -> Option<Ratio> {
        (d != 0).then(|| Ratio::reduced(BigInt::from(n), BigInt::from(d)))
    }

    /// A finite double, exactly (`Fraction(x)`); -0.0 is 0. Not finite: `None`.
    #[must_use]
    pub fn try_from_f64(x: f64) -> Option<Ratio> {
        if !x.is_finite() {
            return None;
        }
        let bits = x.to_bits();
        let exponent = i32::try_from((bits >> 52) & 0x7ff).unwrap_or(0);
        let fraction = bits & ((1 << 52) - 1);
        let (mantissa, exponent) = if exponent == 0 {
            (fraction, -1074)
        } else {
            (fraction | (1 << 52), exponent - 1075)
        };
        let mut num = BigInt::from(mantissa);
        if x.is_sign_negative() {
            num = -num;
        }
        let ratio = if exponent >= 0 {
            Ratio {
                num: num << exponent.unsigned_abs(),
                den: BigInt::one(),
            }
        } else {
            Ratio::reduced(num, BigInt::one() << exponent.unsigned_abs())
        };
        Some(ratio)
    }

    /// A finite double, exactly; a value not finite is taken as 0 (a workbook holds none).
    #[must_use]
    pub fn from_f64(x: f64) -> Ratio {
        Ratio::try_from_f64(x).unwrap_or_else(Ratio::zero)
    }

    fn reduced(num: BigInt, den: BigInt) -> Ratio {
        let (num, den) = if den.is_negative() { (-num, -den) } else { (num, den) };
        let gcd = num.gcd(&den);
        if gcd.is_one() || gcd.is_zero() {
            return Ratio { num, den };
        }
        Ratio {
            num: num / &gcd,
            den: den / &gcd,
        }
    }

    /// Whether it is 0.
    #[must_use]
    pub fn is_zero(&self) -> bool {
        self.num.is_zero()
    }

    /// The decimal Python's `repr` shows for a finite double, exactly (`Decimal(repr(x))`:
    /// 0.1 is one tenth, not the double nearest it); not finite: `None`.
    #[must_use]
    pub fn of_repr(x: f64) -> Option<Ratio> {
        if !x.is_finite() {
            return None;
        }
        let text = repr_float(x);
        let (negative, body) = text.strip_prefix('-').map_or((false, text.as_str()), |b| (true, b));
        let (mantissa, exponent) = body.split_once('e').unwrap_or((body, "0"));
        let exponent: i64 = exponent.parse().ok()?;
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let mut num: BigInt = format!("{whole}{fraction}").parse().ok()?;
        if negative {
            num = -num;
        }
        let place = exponent - i64::try_from(fraction.len()).ok()?;
        let ten = |n: i64| num_traits::pow(BigInt::from(10), usize::try_from(n.unsigned_abs()).unwrap_or(0));
        Some(if place >= 0 {
            Ratio {
                num: num * ten(place),
                den: BigInt::one(),
            }
        } else {
            Ratio::reduced(num, ten(place))
        })
    }

    /// A whole number, exactly.
    #[must_use]
    pub fn whole(n: i64) -> Ratio {
        Ratio {
            num: BigInt::from(n),
            den: BigInt::one(),
        }
    }

    /// Whether it is a whole number.
    #[must_use]
    pub fn is_whole(&self) -> bool {
        self.den.is_one()
    }

    /// `self - other`.
    #[must_use]
    pub fn sub(&self, other: &Ratio) -> Ratio {
        Ratio::reduced(&self.num * &other.den - &other.num * &self.den, &self.den * &other.den)
    }

    /// `self + other`.
    #[must_use]
    pub fn add(&self, other: &Ratio) -> Ratio {
        if self.den == other.den {
            return Ratio::reduced(&self.num + &other.num, self.den.clone());
        }
        Ratio::reduced(&self.num * &other.den + &other.num * &self.den, &self.den * &other.den)
    }

    /// `self / n`; `None` when `n` is 0.
    #[must_use]
    pub fn div_int(&self, n: i64) -> Option<Ratio> {
        (n != 0).then(|| Ratio::reduced(self.num.clone(), &self.den * BigInt::from(n)))
    }

    /// `self / other`; `None` when `other` is 0.
    #[must_use]
    pub fn div(&self, other: &Ratio) -> Option<Ratio> {
        (!other.is_zero()).then(|| Ratio::reduced(&self.num * &other.den, &self.den * &other.num))
    }

    /// The nearest double, ties to even, as `float(Fraction)` (CPython's correctly rounded
    /// integer division); past the largest double, infinite (where Python raises).
    #[must_use]
    pub fn to_f64(&self) -> f64 {
        let negative = self.num.is_negative();
        let a = self.num.abs();
        let b = &self.den;
        if a.is_zero() {
            return 0.0;
        }
        // a / b = q / 2^k (plus a remainder), with q of 54 or 55 bits
        let k = i64::try_from(b.bits()).unwrap_or(i64::MAX) - i64::try_from(a.bits()).unwrap_or(0) + 54;
        let (n, d) = if k >= 0 {
            (a << k.unsigned_abs(), b.clone())
        } else {
            (a, b << k.unsigned_abs())
        };
        let (q, r) = n.div_rem(&d);
        let q_bits = i64::try_from(q.bits()).unwrap_or(0);
        // the bits below the double's last place: 53 significant ones, or the subnormals'
        let drop = (q_bits - 53).max(k - 1074);
        let magnitude = if drop > q_bits {
            0.0 // under half the least subnormal
        } else {
            let drop_u = drop.unsigned_abs();
            let mut m = &q >> drop_u;
            let rest = &q - (&m << drop_u);
            let half = BigInt::one() << (drop_u - 1);
            let up = match rest.cmp(&half) {
                Ordering::Greater => true,
                Ordering::Equal => !r.is_zero() || m.is_odd(),
                Ordering::Less => false,
            };
            if up {
                m += 1;
            }
            let (_, digits) = m.to_u64_digits();
            let m = digits.first().copied().unwrap_or(0);
            #[allow(clippy::cast_precision_loss)] // m is at most 2^53: exact
            scale(m as f64, drop - k)
        };
        if negative {
            -magnitude
        } else {
            magnitude
        }
    }
}

impl Ratio {
    /// Whether it is below 0.
    #[must_use]
    pub fn is_negative(&self) -> bool {
        self.num.is_negative()
    }

    /// Its whole part, toward 0 (`int(x)`); `None` past an `i64`.
    #[must_use]
    pub fn trunc(&self) -> Option<i64> {
        i64::try_from(&self.num / &self.den).ok()
    }

    /// Rounded to `places` decimal places, half to even (`round(Decimal, places)`).
    #[must_use]
    pub fn round_even(&self, places: u32) -> Ratio {
        let scale = num_traits::pow(BigInt::from(10), usize::try_from(places).unwrap_or(0));
        let scaled = &self.num * &scale;
        let (mut q, r) = scaled.div_mod_floor(&self.den);
        let twice = &r * 2;
        if twice > self.den || (twice == self.den && q.is_odd()) {
            q += 1;
        }
        Ratio::reduced(q, scale)
    }

    /// Written out in full as a decimal, without an exponent or trailing zeros (`-0.01`,
    /// `3`): `format(Decimal, "f")` of the same value, trimmed; `None` for a ratio whose
    /// decimal never ends.
    #[must_use]
    pub fn plain(&self) -> Option<String> {
        let mut den = self.den.clone();
        let (mut twos, mut fives) = (0_usize, 0_usize);
        while (&den % 2_u32).is_zero() {
            den /= 2_u32;
            twos += 1;
        }
        while (&den % 5_u32).is_zero() {
            den /= 5_u32;
            fives += 1;
        }
        if !den.is_one() {
            return None;
        }
        let places = twos.max(fives);
        let scaled = &self.num.abs() * num_traits::pow(BigInt::from(10), places) / &self.den;
        let digits = format!("{scaled:0>width$}", width = places + 1);
        let (whole, fraction) = digits.split_at(digits.len() - places);
        let fraction = fraction.trim_end_matches('0');
        let sign = if self.num.is_negative() { "-" } else { "" };
        Some(if fraction.is_empty() {
            format!("{sign}{whole}")
        } else {
            format!("{sign}{whole}.{fraction}")
        })
    }
}

impl PartialOrd for Ratio {
    fn partial_cmp(&self, other: &Ratio) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Ratio {
    fn cmp(&self, other: &Ratio) -> Ordering {
        (&self.num * &other.den).cmp(&(&other.num * &self.den))
    }
}

/// `x * 2^e`, exactly where the result is a double (`ldexp`); past the largest, infinite.
fn scale(mut x: f64, mut e: i64) -> f64 {
    // steps of at most 2^±1000 keep every step exact: x has at most 53 bits and the result
    // is reached from above (e < 0) or overflows to infinity (e > 0)
    while e != 0 {
        let step = e.clamp(-1000, 1000);
        x *= f64::from_bits(u64::try_from(step + 1023).unwrap_or(0) << 52);
        e -= step;
    }
    x
}

/// Whether `value` is `base` plus a whole number of `step`s (0.1's schema check
/// `(value - base) % step == 0`, on the decimals): exact, where 0.1's 28-digit decimals
/// round, or refuse a quotient past 28 digits. A `step` of 0 has no steps: `false`.
#[must_use]
pub fn on_step(value: &Ratio, base: &Ratio, step: &Ratio) -> bool {
    value.sub(base).div(step).is_some_and(|steps| steps.is_whole())
}

/// The median of `values` (0.1's: of the values sorted, the middle one, or the exact
/// midpoint of the middle two rounded once); `None` for none.
#[must_use]
pub fn median(values: &[f64]) -> Option<f64> {
    let mut ordered = values.to_vec();
    ordered.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let n = ordered.len();
    let upper = *ordered.get(n / 2)?;
    if n % 2 == 1 {
        return Some(Ratio::from_f64(upper).to_f64());
    }
    let lower = *ordered.get(n / 2 - 1)?;
    let sum = Ratio::from_f64(lower).add(&Ratio::from_f64(upper));
    sum.div_int(2).map(|m| m.to_f64())
}

/// `x` rounded to `digits` decimals (negative: to tens, hundreds...), half away from zero,
/// from the decimal Python's `repr` shows for it (0.1's `_round`: `Decimal(repr(x))`
/// quantized `ROUND_HALF_UP`, back to a double, `+ 0.0`). Not finite: `x` itself.
#[must_use]
pub fn round_half_away(x: f64, digits: i32) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let text = repr_float(x);
    let (negative, body) = text.strip_prefix('-').map_or((false, text.as_str()), |b| (true, b));
    let (mantissa, exponent) = body.split_once('e').unwrap_or((body, "0"));
    let exponent: i64 = exponent.parse().unwrap_or(0);
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    // the decimal is `coefficient * 10^place`
    let coefficient: Vec<u8> = whole.bytes().chain(fraction.bytes()).map(|b| b - b'0').collect();
    let place = exponent - i64::try_from(fraction.len()).unwrap_or(0);
    let target = -i64::from(digits);
    if place >= target {
        return x + 0.0;
    }
    let dropped = usize::try_from(target - place).unwrap_or(usize::MAX);
    let kept_len = coefficient.len().saturating_sub(dropped);
    let mut kept: Vec<u8> = coefficient.iter().take(kept_len).copied().collect();
    // half up: the first digit dropped is 5 or more (the rest only add to it)
    let first_dropped = if dropped <= coefficient.len() {
        coefficient.get(kept_len).copied().unwrap_or(0)
    } else {
        0
    };
    if first_dropped >= 5 {
        let mut carry = true;
        for digit in kept.iter_mut().rev() {
            if *digit == 9 {
                *digit = 0;
            } else {
                *digit += 1;
                carry = false;
                break;
            }
        }
        if carry {
            kept.insert(0, 1);
        }
    }
    if kept.is_empty() {
        kept.push(0);
    }
    let digits_text: String = kept.iter().map(|d| char::from(b'0' + d)).collect();
    let sign = if negative { "-" } else { "" };
    let rounded: f64 = format!("{sign}{digits_text}e{target}").parse().unwrap_or(x);
    rounded + 0.0
}

#[cfg(test)]
mod tests;
