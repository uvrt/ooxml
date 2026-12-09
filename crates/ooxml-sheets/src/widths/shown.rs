//! Owns: the text a number shows in, as AutoFit measures it ([`fit_text`]): Excel's own text
//! (`ooxml-numfmt`'s [`CellFormat`], measured), within the forms xlsx-agent 0.1's fit measured
//! widths of (0.1's `shown.shown_text`); `None` outside them.
//!
//! Decision xlsx-fit-shown-numfmt-2026-12-09 (main's ruling): one formatter, 0.1's measured
//! domain kept. Outside it, and so `None` here: a negative number, zero under a code with a
//! zero section, a date or time code, `General` text longer than seven characters, a
//! fraction (`?`, `/`), a fill (`*`), a condition, a bracket or letter that is no colour or
//! locale, an exponent other than `E+`, a number on a half at its last digit shown where
//! rounding the stored binary number and its shortest decimal disagree, more than 15
//! significant digits, a `#` alone before the point of a number under one, and a point with
//! no digit after it. Where 0.1 gave a text this gives the same one (tests/integration
//! fit_text.rs, against 0.1's own answers).
//!
//! Must not: widen that domain (`CellFormat` shows fractions, conditions, negatives and
//! dates as Excel does; their AutoFit widths are not measured).

use ooxml_numfmt::{classify, sections, tokens, CellFormat, CellValue, Kind, Locale, Token, TokenKind};
use std::cmp::Ordering;

/// The longest `General` text in the domain: 0.1's measured `46027,5`.
const GENERAL_WIDTH: usize = 7;
/// The most significant digits a number is shown with.
const MAX_DIGITS: usize = 15;

/// `number` as Excel shows it through `code`, where 0.1's fit measured that form; `None`
/// otherwise (see the module).
#[must_use]
pub fn fit_text(number: f64, code: Option<&str>, locale: &Locale) -> Option<String> {
    let code = code?;
    if !number.is_finite() || number < 0.0 {
        return None;
    }
    let parts = sections(code);
    let class = classify(code, None)?;
    if (number == 0.0 && parts.len() > 2) || matches!(class.kind, Kind::Date | Kind::Time | Kind::DateTime) {
        return None;
    }
    let shown = |code: &str| CellFormat::new(Some(code), locale).text(CellValue::Number(number), false);
    if class.kind == Kind::Text {
        return general_fits(number).then(|| shown("General")).flatten();
    }
    let first = tokens(parts.first()?);
    measured(number, &first).then(|| shown(code)).flatten()
}

/// Whether 0.1 showed `number` in `General`: its shortest text, at most seven characters.
fn general_fits(number: f64) -> bool {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        return format!("{number:.0}").len() <= GENERAL_WIDTH;
    }
    let text = ooxml_base::pyfmt::repr_float(number);
    !text.contains(['e', 'E']) && text.chars().count() <= GENERAL_WIDTH
}

fn is(token: &Token, kind: TokenKind, text: &str) -> bool {
    token.kind == kind && token.text == text
}

/// The places of the tokens `test` takes.
fn positions(found: &[Token], test: impl Fn(&Token) -> bool) -> Vec<usize> {
    found
        .iter()
        .enumerate()
        .filter(|(_, t)| test(t))
        .map(|(n, _)| n)
        .collect()
}

/// Whether one section's tokens are a form 0.1 measured, for `number` (0.1's `_section`).
fn measured(number: f64, section: &[Token]) -> bool {
    use TokenKind as T;
    let allowed = [
        T::Digit,
        T::Literal,
        T::Quoted,
        T::Escaped,
        T::Pad,
        T::Colour,
        T::Locale,
        T::General,
        T::Percent,
        T::Exponent,
    ];
    if section.iter().any(|t| {
        !allowed.contains(&t.kind) || is(t, T::Digit, "?") || (t.kind == T::Exponent && t.text.get(1..) != Some("+"))
    }) {
        return false;
    }
    let digits = positions(section, |t| t.kind == T::Digit);
    let general = positions(section, |t| t.kind == T::General);
    let percents = section.iter().filter(|t| t.kind == T::Percent).count();
    if percents > 1 || general.len() > 1 || (!digits.is_empty() && !general.is_empty()) {
        return false;
    }
    if let Some(&at) = general.first() {
        return percents == 0 && general_fits(number) && around(section, at, at);
    }
    let (Some(&first), Some(&last)) = (digits.first(), digits.last()) else {
        return percents == 0 && around(section, section.len(), section.len());
    };
    let mut scale = 0;
    while section.get(last + 1 + scale).is_some_and(|t| is(t, T::Literal, ",")) {
        scale += 1;
    }
    let own = section.get(first..=last).unwrap_or_default();
    around(section, first, last + scale) && number_measured(number, own, scale, percents)
}

/// Whether the text before token `first` and after token `last` is text 0.1 showed.
fn around(section: &[Token], first: usize, last: usize) -> bool {
    let after = section.get(last + 1..).unwrap_or_default();
    plain(section.get(..first).unwrap_or(section)) && plain(after)
}

/// Tokens of text as 0.1 showed them (0.1's `_text`): no point, comma or slash outside the number.
fn plain(found: &[Token]) -> bool {
    found.iter().all(|t| match t.kind {
        TokenKind::Literal => !matches!(t.text.as_str(), "." | "," | "/"),
        TokenKind::Quoted | TokenKind::Escaped | TokenKind::Pad | TokenKind::Locale | TokenKind::Colour => true,
        TokenKind::Percent => true,
        _ => false,
    })
}

/// Whether the number's own part (its first placeholder to its last) is a form 0.1 measured
/// (0.1's `_number`), for `number`.
fn number_measured(number: f64, found: &[Token], scale: usize, percents: usize) -> bool {
    use TokenKind as T;
    let exponent = found.iter().position(|t| t.kind == T::Exponent);
    let (mantissa, power) = match exponent {
        Some(e) => (
            found.get(..e).unwrap_or_default(),
            found.get(e + 1..).unwrap_or_default(),
        ),
        None => (found, &[][..]),
    };
    if exponent.is_some() && (scale > 0 || power.is_empty() || power.iter().any(|t| !is(t, T::Digit, "0"))) {
        return false;
    }
    let point = mantissa.iter().position(|t| is(t, T::Literal, "."));
    let (whole, fraction) = match point {
        None => (mantissa, &[][..]),
        Some(p) => (
            mantissa.get(..p).unwrap_or_default(),
            mantissa.get(p + 1..).unwrap_or_default(),
        ),
    };
    if point.is_some() && (fraction.is_empty() || fraction.iter().any(|t| t.kind != T::Digit)) {
        return false;
    }
    // the fraction's 0s first, then its #s
    if fraction
        .iter()
        .zip(fraction.iter().skip(1))
        .any(|(a, b)| a.text != "0" && b.text == "0")
    {
        return false;
    }
    let places = fraction.len();
    let required = fraction.iter().filter(|t| t.text == "0").count();
    let placeholders: Vec<&Token> = whole.iter().filter(|t| t.kind == T::Digit).collect();
    let slots = positions(whole, |t| t.kind == T::Digit);
    let (Some(&s0), Some(&s1)) = (slots.first(), slots.last()) else {
        return false;
    };
    let comma = |t: &Token| is(t, T::Literal, ",");
    let inner = whole.get(s0..s1).unwrap_or_default();
    let grouped = inner.iter().any(comma);
    if whole.get(s1..).unwrap_or_default().iter().any(comma) {
        return false;
    }
    let between = inner.iter().any(|t| t.kind != T::Digit && !comma(t));
    if between && (grouped || placeholders.iter().any(|t| t.text != "0")) {
        return false;
    }
    if whole.iter().any(|t| {
        !(t.kind == T::Digit || comma(t) || matches!(t.kind, T::Literal | T::Quoted | T::Escaped | T::Pad))
            || (t.kind == T::Literal && matches!(t.text.as_str(), "." | "/"))
    }) {
        return false;
    }
    let zeros = placeholders.iter().filter(|t| t.text == "0").count();
    let shift = 2 * i32::try_from(percents).unwrap_or(0) - 3 * i32::try_from(scale).unwrap_or(0);
    let places_i = i32::try_from(places).unwrap_or(0);
    if exponent.is_some() {
        if placeholders.len() != 1 || placeholders.first().is_some_and(|t| t.text != "0") {
            return false;
        }
        if number == 0.0 {
            return true;
        }
        let power = Decimal::of(number).exponent + shift;
        let mut fits = Decimal::of(number).agreed(shift - power, places_i);
        if fits && mantissa_rounds_to_ten(number, shift - power, places_i) {
            fits = Decimal::of(number).agreed(shift - power - 1, places_i);
        }
        return fits && !(places > 0 && required == 0 && whole_after_rounding(number, shift - power, places_i));
    }
    let shown = Decimal::of(number);
    if !shown.agreed(shift, places_i) || shown.significant(shift, places_i) > MAX_DIGITS {
        return false;
    }
    let scaled = number * 10f64.powi(shift);
    let rounded = (scaled * 10f64.powi(places_i)).round() / 10f64.powi(places_i);
    if rounded < 1.0 && zeros == 0 {
        return false; // a `#` alone before the point of a number under one
    }
    !(places > 0 && required == 0 && whole_after_rounding(number, shift, places_i))
}

/// Whether `number` times ten to `shift`, rounded to `places` decimals, has no fraction left
/// (0.1's "a point with no digit after it": `0.##` of 5).
fn whole_after_rounding(number: f64, shift: i32, places: i32) -> bool {
    let units = (number * 10f64.powi(shift + places)).round();
    units % 10f64.powi(places) == 0.0
}

/// Whether the mantissa rounds up to ten (`9.995E+00` in `0.00E+00`).
fn mantissa_rounds_to_ten(number: f64, shift: i32, places: i32) -> bool {
    (number * 10f64.powi(shift + places)).round() >= 10f64.powi(places + 1)
}

/// A number's shortest decimal digits (Python's `repr`), and its exact binary value's.
struct Decimal {
    /// The shortest digits, first one not zero.
    digits: Vec<u8>,
    /// The power of ten of the first digit.
    exponent: i32,
    /// The exact value's digits at the same exponent.
    exact: Vec<u8>,
}

impl Decimal {
    fn of(number: f64) -> Decimal {
        let (digits, exponent) = mantissa(&format!("{number:e}"));
        let (exact, exact_exponent) = mantissa(&format!("{number:.1100e}"));
        let exact = if exact_exponent == exponent {
            exact
        } else {
            digits.clone()
        };
        Decimal {
            digits,
            exponent,
            exact,
        }
    }

    /// The digits kept up to the last one shown (`places` decimals of the number times ten to
    /// `shift`), with zeros in front for a number under that digit; the last kept's place.
    fn kept(&self, shift: i32, places: i32) -> (Vec<u8>, i32) {
        let last = self.exponent + shift + places; // the last kept digit's place in `digits`
        if last < 0 {
            let zeros = usize::try_from(-last).unwrap_or(0);
            let mut out = vec![0u8; zeros];
            out.extend(&self.digits);
            return (out, 0);
        }
        (self.digits.clone(), last)
    }

    /// Whether rounding the stored binary number half to even, and its shortest decimal half
    /// up and half to even, give the same digits (0.1's `_agreed`).
    fn agreed(&self, shift: i32, places: i32) -> bool {
        let (digits, last) = self.kept(shift, places);
        let at = usize::try_from(last).unwrap_or(0);
        let tie = digits.len() == at + 2 && digits.get(at + 1) == Some(&5);
        if !tie {
            return true;
        }
        let odd = digits.get(at).is_some_and(|d| d % 2 == 1);
        odd && compare(&self.exact, &self.digits) != Ordering::Less
    }

    /// How many significant digits the shown number keeps (0.1's `MAX_DIGITS` check).
    fn significant(&self, shift: i32, places: i32) -> usize {
        let last = self.exponent + shift + places;
        let kept = usize::try_from(last + 1).unwrap_or(0).min(self.digits.len());
        let found = self.digits.get(..kept).unwrap_or_default();
        found.iter().rposition(|d| *d != 0).map_or(0, |end| end + 1)
    }
}

/// The digits and the exponent of Rust's `{:e}` form (`1.2345e4`).
fn mantissa(text: &str) -> (Vec<u8>, i32) {
    let (digits, exponent) = text.split_once('e').unwrap_or((text, "0"));
    let digits: Vec<u8> = digits.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    let end = digits.iter().rposition(|d| *d != 0).map_or(1, |e| e + 1);
    (
        digits.get(..end).unwrap_or_default().to_vec(),
        exponent.parse().unwrap_or(0),
    )
}

/// Two digit strings at one exponent compared as numbers.
fn compare(a: &[u8], b: &[u8]) -> Ordering {
    let length = a.len().max(b.len());
    let at = |s: &[u8], i: usize| s.get(i).copied().unwrap_or(0);
    (0..length)
        .map(|i| at(a, i).cmp(&at(b, i)))
        .find(|o| *o != Ordering::Equal)
        .unwrap_or(Ordering::Equal)
}
