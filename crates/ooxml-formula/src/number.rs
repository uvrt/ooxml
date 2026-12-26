//! Owns: Excel's arithmetic as measured (crates/ooxml-oracle/excel/observations/
//! formulas-excel.json): 15 significant digits where Excel compares, rounds, reads or writes
//! a number, its near-zero rule ([`settled`]), powers and overflow.
//!
//! The same bits on every platform: `+ - * /`, `sqrt` and exact decimal conversion, each
//! held to Excel's bits, and from a maths library only what is listed here, held to Excel at
//! 15 significant digits (`tests/measured.rs`):
//! - `libm::pow`: `^` and `POWER` with an exponent neither whole nor a half.
//!
//! `EXP`, `LN` and `LOG10` are in `logs`: the nearest double, whose last bit may be another in
//! Excel.
//!
//! Must not: read a cell, or know a text's language.

use crate::value::{ExcelError, Fault};
use std::cmp::Ordering;
use std::fmt::Write;

/// The digits Excel keeps.
const DIGITS: usize = 15;
/// The largest number Excel takes in a formula's text.
const LARGEST_WRITTEN: f64 = 9.999_999_999_999_99e307;
/// The most characters of a number written out in full.
const FULL_WIDTH: i32 = 20;

/// Text on the stack, for a number's digits.
#[derive(Default)]
struct Buffer {
    bytes: [u8; 32],
    len: usize,
}

impl Write for Buffer {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let end = self.len + text.len();
        let room = self.bytes.get_mut(self.len..end).ok_or(std::fmt::Error)?;
        room.copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

impl Buffer {
    fn text(&self) -> &str {
        let written = self.bytes.get(..self.len).unwrap_or_default();
        std::str::from_utf8(written).unwrap_or_default()
    }
}

/// A number's magnitude to 15 significant digits, and the power of ten of the first.
struct Decimal {
    digits: [u8; DIGITS],
    exponent: i32,
}

impl Decimal {
    fn of(value: f64) -> Decimal {
        let mut buffer = Buffer::default();
        // fourteen digits after the first, correctly rounded from the exact value
        let _ = write!(buffer, "{:.14e}", value.abs());
        let (mantissa, exponent) = buffer.text().split_once('e').unwrap_or(("0", "0"));
        let mut digits = [0; DIGITS];
        for (slot, b) in digits.iter_mut().zip(mantissa.bytes().filter(u8::is_ascii_digit)) {
            *slot = b - b'0';
        }
        let exponent = exponent.parse().unwrap_or(0);
        Decimal { digits, exponent }
    }

    /// The nearest double to the first `keep` digits, one added to the last where `up`.
    fn value(&self, keep: usize, up: bool) -> f64 {
        let keep = keep.min(DIGITS);
        let whole = self.digits.iter().take(keep).fold(0u64, |n, d| n * 10 + u64::from(*d));
        let power = self.exponent + 1 - i32::try_from(keep).unwrap_or(0);
        scaled(whole + u64::from(up), power)
    }
}

/// `whole` times ten to the `power`, the nearest double.
fn scaled(whole: u64, power: i32) -> f64 {
    let mut buffer = Buffer::default();
    let _ = write!(buffer, "{whole}e{power}");
    buffer.text().parse().unwrap_or(0.0)
}

/// A number of 64 bits times a power of two.
#[derive(Clone, Copy)]
struct Wide {
    bits: u64,
    power: i32,
}

impl Wide {
    /// The nearest to `bits` (and a `rest` below them) times two to the `power`, of two as near
    /// the even one.
    fn nearest(bits: u128, rest: bool, power: i32) -> Wide {
        let over = (128 - bits.leading_zeros()).saturating_sub(64);
        let (whole, half) = (bits >> over, (1u128 << over) >> 1);
        let left = bits - (whole << over);
        let up = over > 0 && (left > half || (left == half && (rest || whole & 1 == 1)));
        let power = power + over.cast_signed();
        // up from the largest is the next power of two
        u64::try_from(whole + u128::from(up)).map_or(
            Wide {
                bits: 1 << 63,
                power: power + 1,
            },
            |bits| Wide { bits, power },
        )
    }

    /// Ten to the `power`, from -16 to 16.
    fn ten(power: i32) -> Wide {
        let five = u128::from(5u64.pow(power.unsigned_abs()));
        if power < 0 {
            let one = 1u128 << 127;
            Wide::nearest(one / five, !one.is_multiple_of(five), power - 127)
        } else {
            Wide::nearest(five, false, power)
        }
    }

    fn times(self, other: Wide) -> Wide {
        let bits = u128::from(self.bits) * u128::from(other.bits);
        Wide::nearest(bits, false, self.power + other.power)
    }
}

/// The double Excel reads for the number `whole` times ten to the `power`: calculated in 64
/// bits, sixteen powers at once and then the others, and rounded to a double from there. About
/// one number of 4,000 is so another double than the nearest (group `numbers-read`); further
/// than 31 powers from 1 the nearest is taken.
fn spelled(whole: u64, power: i32) -> f64 {
    if whole == 0 || power.abs() > 31 {
        return scaled(whole, power);
    }
    let sixteen = power / 16 * 16;
    let read = Wide { bits: whole, power: 0 };
    let read = read.times(Wide::ten(sixteen)).times(Wide::ten(power - sixteen));
    let half = |bits: u64| u32::try_from(bits & u64::from(u32::MAX)).map_or(0.0, f64::from);
    // the second rounding: both halves are exact
    let near = half(read.bits >> 32) * power_of_two(32) + half(read.bits);
    near * power_of_two(read.power)
}

/// Two to the `power`, from -1022 to 1023.
pub(crate) fn power_of_two(power: i32) -> f64 {
    f64::from_bits(u64::from((1023 + power).unsigned_abs()) << 52)
}

/// Below the smallest normal double Excel has 0, and no negative zero.
pub(crate) fn flushed(value: f64) -> f64 {
    if value.is_subnormal() || value == 0.0 {
        0.0
    } else {
        value
    }
}

/// An operation's result as Excel keeps it: past the largest double `#NUM!`.
pub(crate) fn kept(value: f64) -> Result<f64, Fault> {
    if value.is_finite() {
        Ok(flushed(value))
    } else {
        Err(Fault::Error(ExcelError::Number))
    }
}

/// The near-zero rule: `result`, of `left` plus or minus something, is 0 when it is smaller
/// than 2^-49 of the power of two at or under `left`. Excel applies it to a formula's last
/// operation, when that is a `+` or `-` outside parentheses, and once at the end of a sum.
pub(crate) fn settled(left: f64, result: f64) -> f64 {
    let exponent = |x: f64| (x.to_bits() >> 52) & 0x7FF;
    if exponent(result) + 49 < exponent(left) {
        0.0
    } else {
        result
    }
}

/// How two numbers compare: equal when their 15 significant digits are.
pub(crate) fn compare(a: f64, b: f64) -> Ordering {
    let plain = a.partial_cmp(&b).unwrap_or(Ordering::Equal);
    if plain == Ordering::Equal || (a - b).abs() > a.abs().max(b.abs()) * 2e-14 {
        return plain;
    }
    let near = |x: f64| Decimal::of(x).value(DIGITS, false).copysign(x);
    near(a).partial_cmp(&near(b)).unwrap_or(plain)
}

/// A number to 15 significant digits: two that [`compare`] equal are one.
pub(crate) fn rounded(value: f64) -> f64 {
    if value.is_finite() {
        Decimal::of(value).value(DIGITS, false).copysign(value)
    } else {
        value
    }
}

#[allow(clippy::cast_possible_truncation)] // clamped
fn whole(places: f64) -> i32 {
    places.clamp(-400.0, 400.0) as i32
}

/// `ROUND`: the number's 15 significant digits, then half away from zero at `places`
/// decimals (the fraction of `places` dropped).
pub(crate) fn round(value: f64, places: f64) -> f64 {
    let decimal = Decimal::of(value);
    match usize::try_from(decimal.exponent + 1 + whole(places)) {
        Ok(keep) => {
            let up = decimal.digits.get(keep).is_some_and(|d| *d >= 5);
            decimal.value(keep, up).copysign(value)
        }
        Err(_) => 0.0,
    }
}

/// `ROUNDDOWN` and `ROUNDUP`: the number's 15 significant digits cut at `places` decimals;
/// up, one more of the last place added to that (so `ROUNDUP(0.0123,3)` is not the double
/// nearest 0.013).
pub(crate) fn directed(value: f64, places: f64, up: bool) -> f64 {
    let (decimal, places) = (Decimal::of(value), whole(places));
    let (cut, rest) = match usize::try_from(decimal.exponent + 1 + places) {
        Ok(keep) => (
            decimal.value(keep, false),
            decimal.digits.iter().skip(keep).any(|d| *d > 0),
        ),
        Err(_) => (0.0, value != 0.0),
    };
    let unit = if up && rest { scaled(1, -places) } else { 0.0 };
    (cut + unit).copysign(value)
}

/// `INT`: down, of the 15 significant digits where they reach the units.
pub(crate) fn floor(value: f64) -> f64 {
    if value.abs() < 1e15 {
        rounded(value).floor()
    } else {
        value.floor()
    }
}

/// `MOD`: the exact remainder, moved to the divisor's sign.
pub(crate) fn modulo(value: f64, by: f64) -> Result<f64, Fault> {
    if by == 0.0 {
        return Err(Fault::Error(ExcelError::DivideByZero));
    }
    if (value / by).abs() >= 1.1259e12 {
        return Err(Fault::Error(ExcelError::Number));
    }
    let rest = value % by;
    let rest = if rest != 0.0 && (rest < 0.0) != (by < 0.0) {
        rest + by
    } else {
        rest
    };
    Ok(if rest == by { 0.0 } else { flushed(rest) })
}

/// `CEILING` (`up`) and `FLOOR`: how many times `by` goes into the number, to 15 significant
/// digits, made whole; up and down as the numbers lie, for a negative `by` away from 0 and to it.
pub(crate) fn multiple(value: f64, by: f64, up: bool) -> Result<f64, Fault> {
    if value == 0.0 || (by == 0.0 && up) {
        return Ok(0.0);
    }
    if by == 0.0 {
        return Err(Fault::Error(ExcelError::DivideByZero));
    }
    if value > 0.0 && by < 0.0 {
        return Err(Fault::Error(ExcelError::Number));
    }
    let times = rounded(kept(value / by)?);
    kept(if up { times.ceil() } else { times.floor() } * by)
}

/// An argument that counts something, taken for the next whole number where it is a few
/// units in the last place short of it (measured to 1.1E-14); its fraction is the caller's.
pub(crate) fn counting(value: f64) -> Result<f64, Fault> {
    let next = value.ceil();
    let short = next - value;
    if short == 0.0 || short > 1e-4 {
        Ok(value)
    } else if value > 0.0 && short < 1.1e-14 {
        Ok(next)
    } else {
        Err(Fault::Unmeasured("near_whole"))
    }
}

/// `^` and `POWER`: a whole exponent by squaring and multiplying, but of 10 the number as it is
/// written; a negative one the reciprocal of that (to the bit, measured up to 3,000,000,000); a
/// half by `sqrt`; any other by the library.
/// A negative base with another exponent was measured only in part (`(-8)^(1/3)` is -2,
/// `(-2)^1.5` `#NUM!`).
pub(crate) fn power(base: f64, exponent: f64) -> Result<f64, Fault> {
    if base == 0.0 && exponent <= 0.0 {
        let zero = exponent == 0.0;
        return Err(Fault::Error(if zero {
            ExcelError::Number
        } else {
            ExcelError::DivideByZero
        }));
    }
    if exponent == 0.5 {
        return kept(base.sqrt());
    }
    if exponent.fract() != 0.0 {
        return if base < 0.0 {
            Err(Fault::Unmeasured("negative_base"))
        } else {
            kept(libm::pow(base, exponent))
        };
    }
    if exponent.abs() > 3e9 {
        return Err(Fault::Unmeasured("large_exponent"));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // whole, at most 3e9
    let mut left = exponent.abs() as u64;
    if base == 10.0 && left <= 308 {
        let written = match exponent.abs() {
            126.0 => 1.000_000_000_000_000_1e126, // so near halfway that Excel has the other one
            exponent => format!("1e{exponent}").parse().unwrap_or(0.0),
        };
        return kept(if exponent < 0.0 { 1.0 / written } else { written });
    }
    let (mut square, mut result) = (base, 1.0);
    while left > 0 {
        if left & 1 == 1 {
            result *= square;
        }
        square *= square;
        left >>= 1;
    }
    if exponent < 0.0 && flushed(result) == 0.0 {
        return Err(Fault::Error(ExcelError::DivideByZero));
    }
    kept(if exponent < 0.0 { 1.0 / result } else { result })
}

/// The number a text spells (digits, `.`, an exponent; no sign), the digits past the
/// fifteenth dropped, not rounded. `None` past the largest Excel takes.
pub(crate) fn read(text: &str) -> Option<f64> {
    let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let mut power: i32 = exponent.parse().ok()?;
    let (mut whole, mut count, mut after_point) = (0u64, 0, false);
    for b in mantissa.bytes() {
        if b == b'.' {
            after_point = true;
        } else if count == DIGITS {
            power = power.checked_add(i32::from(!after_point))?;
        } else {
            whole = whole * 10 + u64::from(b.wrapping_sub(b'0'));
            count += usize::from(whole > 0);
            power = power.checked_sub(i32::from(after_point))?;
        }
    }
    let value = spelled(whole, power);
    (value <= LARGEST_WRITTEN).then_some(flushed(value))
}

/// A number as `&` joins it: 15 significant digits, written out while that takes at most 20
/// characters, else with an exponent of two digits or more; `.` before the decimals.
pub(crate) fn text(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let decimal = Decimal::of(value);
    let count = DIGITS - decimal.digits.iter().rev().take_while(|d| **d == 0).count();
    let digits: String = decimal
        .digits
        .iter()
        .take(count)
        .map(|d| char::from(b'0' + d))
        .collect();
    let (whole, len) = (decimal.exponent + 1, i32::try_from(count).unwrap_or(0));
    let width = if whole <= 0 {
        2 - whole + len
    } else {
        whole.max(len) + i32::from(len > whole)
    };
    let zeros = |n: i32| "0".repeat(usize::try_from(n).unwrap_or(0));
    let split = |at: i32| {
        let at = usize::try_from(at).unwrap_or(0);
        let (first, rest) = digits.split_at_checked(at).unwrap_or((&digits, ""));
        (first, if rest.is_empty() { "" } else { "." }, rest)
    };
    let sign = if value < 0.0 { "-" } else { "" };
    if width > FULL_WIDTH {
        let (first, point, rest) = split(1);
        let (up, power) = (if whole > 0 { '+' } else { '-' }, decimal.exponent.unsigned_abs());
        format!("{sign}{first}{point}{rest}E{up}{power:02}")
    } else if whole <= 0 {
        format!("{sign}0.{}{digits}", zeros(-whole))
    } else {
        let (first, point, rest) = split(whole);
        format!("{sign}{first}{}{point}{rest}", zeros(whole - len))
    }
}
