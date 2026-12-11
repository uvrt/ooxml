//! Numbers and dates written for a locale: what a delimited field is under each reading of
//! its column ([`Reading`]), and the shapes that read the same under every reading.
//!
//! Numbers (two readings: decimal point, groups `,`; decimal comma, groups `.`):
//! - an optional sign, or the whole number in parentheses (negative, as accounts write it);
//! - digits, either ungrouped or in groups: the first of 1 to 3 digits, then groups of
//!   exactly 3, each after the same separator (the reading's, a space, a no-break space
//!   U+00A0 or a narrow no-break space U+202F);
//! - an optional decimal mark and at least one digit, and an exponent (ungrouped only);
//! - an optional `%` (after an optional space or no-break space): a hundredth, a float;
//! - one currency symbol (Unicode's `Sc`: `$`, `€`, `£`, `¥`, ...) before or after it, set
//!   apart by an optional space ([`currency`]);
//! - no leading zero (`007` stays text, a code); either side of the mark may be left out
//!   (`.5`, `3.`, `,5` under the decimal comma).
//!
//! Dates (two readings: month first, day first):
//! - `D/M/Y` or `M/D/Y` with one separator throughout (`/`, `-` or `.`), day and month of
//!   1 or 2 digits, the year of 4 or 2 ([`century`]: POSIX's window unless a schema gives
//!   another);
//! - year first, the same under both readings: `YYYY/M/D` and `YYYY-M-D` (ISO unpadded);
//! - with the month's name, the same under both readings ([`named_date`]);
//! - either with an optional time after one space: `H:MM`, `:SS`, up to six fraction
//!   digits, and an optional ` AM`/` PM` (a 12-hour clock). Never an offset: that is ISO's.
//!
//! A time alone, `H:MM[:SS[.ffffff]]` with an optional ` AM`/` PM`, is a time of day
//! ([`time_alone`]).

use super::infer::{civil_value, Value};

/// The first year of POSIX's window for two-digit years (`strptime`'s `%y`): `69`-`99` are
/// 1969-1999, `00`-`68` 2000-2068.
pub(crate) const POSIX_FROM: i32 = 1969;

/// The year a two-digit year `yy` is in the century from `from` (`from` up to `from` + 99).
pub(crate) fn century(yy: i64, from: i32) -> i64 {
    let from = i64::from(from);
    from + (yy - from).rem_euclid(100)
}

/// How a column's fields are read: decided for the whole column ([`super::infer::Seen`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reading {
    /// The decimal mark is a comma (`1.234,5`); else a point (`1,234.5`).
    pub(crate) comma: bool,
    /// Day first (`31/12/2026`); else month first (`12/31/2026`).
    pub(crate) dmy: bool,
    /// The column's integers are counts of this many microseconds since 1970 (a schema's
    /// epoch seconds or milliseconds), read as UTC timestamps.
    pub(crate) epoch: Option<i64>,
    /// The column's integers are days written `YYYYMMDD` (a schema's date).
    pub(crate) basic: bool,
    /// The first year of the century of two-digit years ([`century`]).
    pub(crate) from: i32,
}

impl Default for Reading {
    fn default() -> Self {
        Self::of(0)
    }
}

impl Reading {
    /// The four readings of numbers and dates, by their index (comma x 2 + dmy).
    pub(crate) fn of(index: usize) -> Self {
        Self {
            comma: index & 2 != 0,
            dmy: index & 1 != 0,
            epoch: None,
            basic: false,
            from: POSIX_FROM,
        }
    }

    /// Its index among [`Reading::of`]'s.
    pub(crate) fn index(self) -> usize {
        usize::from(self.comma) * 2 + usize::from(self.dmy)
    }
}

/// White space a number's groups, or its `%`, may be set apart with.
const SPACES: [char; 3] = [' ', '\u{a0}', '\u{202f}'];

/// How `text` may read under the two number readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// No mark, space, percent, parentheses, `$` or other than ASCII: the same under both.
    Plain,
    /// Points only, the last not followed by exactly three characters (`12.5`): a decimal
    /// point, never groups, so not a number with a decimal comma.
    PointOnly,
    /// Anything else: read both ways.
    Other,
    /// As [`Shape::Other`], with a `$` or a byte past ASCII: only such a field can be an
    /// amount ([`currency`]).
    Marked,
    /// A `/`, a `:` or an inner `-` (not an exponent's): not a number, perhaps a date.
    Datey,
}

/// The [`Shape`] of `text`, in one pass over its bytes.
pub(crate) fn shape(text: &str) -> Shape {
    let (mut point, mut last_point, mut other, mut marked, mut previous) = (false, 0, false, false, 0);
    for (at, b) in text.bytes().enumerate() {
        match b {
            b'.' => (point, last_point) = (true, at),
            b'/' | b':' => return Shape::Datey,
            // Not after an exponent's `e`, or a currency symbol's last byte (`$-12`).
            b'-' if at > 0 && !matches!(previous, b'e' | b'E' | b'$' | 0x80..) => return Shape::Datey,
            b'$' | 0x80.. => marked = true,
            b',' | b'%' | b'(' | b' ' => other = true,
            _ => {}
        }
        previous = b;
    }
    match point {
        _ if marked => Shape::Marked,
        _ if other => Shape::Other,
        false => Shape::Plain,
        true if text.len() - last_point - 1 != 3 => Shape::PointOnly,
        true => Shape::Other,
    }
}

/// `text` as a number under the decimal comma (`comma`) or point reading, or `None`.
pub(crate) fn number_in(text: &str, comma: bool) -> Option<Value> {
    let group = if comma { '.' } else { ',' };
    let mut rest = text;
    let mut negative = false;
    if let Some(inner) = rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        (rest, negative) = (inner, true);
    }
    let percent = rest.ends_with('%');
    if let Some(before) = rest.strip_suffix('%') {
        rest = before.strip_suffix(SPACES).unwrap_or(before);
    }
    let sign = rest.chars().next().filter(|c| matches!(c, '+' | '-'));
    if let Some(sign) = sign {
        if negative {
            return None;
        }
        (rest, negative) = (rest.get(1..)?, sign == '-');
    }
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(at) => (rest.get(..at)?, Some(rest.get(at + 1..)?)),
        None => (rest, None),
    };
    // By the mark's byte, not `split_once`: this is the hottest line of an import.
    let mark = if comma { b',' } else { b'.' };
    let (whole, fraction) = match mantissa.bytes().position(|b| b == mark) {
        Some(at) => (mantissa.get(..at)?, Some(mantissa.get(at + 1..)?)),
        None => (mantissa, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    // Either side of the mark may be left out (`.5`, `3.`), not both; no mark, digits.
    let bare = whole.is_empty();
    if fraction.map_or(bare, |f| !(f.is_empty() || digits(f)) || (f.is_empty() && bare))
        || exponent.is_some_and(|e| !digits(e.strip_prefix(['+', '-']).unwrap_or(e)))
    {
        return None;
    }
    let grouped = !bare && !digits(whole);
    if grouped {
        if exponent.is_some() {
            return None;
        }
        groups(whole, group, None)?;
    } else if whole.len() > 1 && whole.starts_with('0') {
        return None;
    }
    let int = fraction.is_none() && exponent.is_none() && !percent;
    // Written as Rust reads it: parsed as it is, without a copy.
    let spelled = !bare && fraction != Some("");
    if spelled
        && !grouped
        && !percent
        && rest.len() + usize::from(sign.is_some()) == text.len()
        && (fraction.is_none() || !comma)
    {
        return if int {
            text.parse().ok().map(Value::Int)
        } else {
            text.parse::<f64>().ok().filter(|f| f.is_finite()).map(Value::Float)
        };
    }
    let mut plain = String::with_capacity(text.len());
    if negative {
        plain.push('-');
    }
    match grouped {
        true => groups(whole, group, Some(&mut plain))?,
        false if bare => plain.push('0'),
        false => plain.push_str(whole),
    }
    if int {
        return plain.parse().ok().map(Value::Int);
    }
    if let Some(fraction) = fraction.filter(|f| !f.is_empty()) {
        plain.push('.');
        plain.push_str(fraction);
    }
    if let Some(exponent) = exponent {
        plain.push('e');
        plain.push_str(exponent);
    }
    let value = plain.parse::<f64>().ok().filter(|f| f.is_finite())?;
    Some(Value::Float(if percent { value / 100.0 } else { value }))
}

/// Whether `whole` is digits grouped by threes after one separator (`group` or a space);
/// the digits pushed to `out`, when given.
fn groups(whole: &str, group: char, mut out: Option<&mut String>) -> Option<()> {
    let separator = whole.chars().find(|c| !c.is_ascii_digit())?;
    if separator != group && !SPACES.contains(&separator) {
        return None;
    }
    let mut parts = whole.split(separator);
    let first = parts.next()?;
    if first.is_empty() || first.len() > 3 || first.starts_with('0') || !first.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if let Some(out) = out.as_deref_mut() {
        out.push_str(first);
    }
    for part in parts {
        if part.len() != 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if let Some(out) = out.as_deref_mut() {
            out.push_str(part);
        }
    }
    Some(())
}

/// A date written day or month first, before its order is known: its two leading numbers,
/// its year (four digits) and its time of day in microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LocalDate {
    a: i64,
    b: i64,
    /// The year as written: four digits, or two ([`LocalDate::short`]).
    year: i64,
    pub(crate) short: bool,
    time: Option<i64>,
}

/// The parts of a `D/M/Y` or `M/D/Y` date (with its time), or `None`.
pub(crate) fn local_date(text: &str) -> Option<LocalDate> {
    let (date, time) = match text.split_once(' ') {
        Some((date, time)) => (date, Some(time_of_day(time)?)),
        None => (text, None),
    };
    let separator = date.chars().find(|c| !c.is_ascii_digit())?;
    if !matches!(separator, '/' | '-' | '.') {
        return None;
    }
    let mut parts = date.split(separator);
    let (a, b, y) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || !(1..=2).contains(&a.len()) || !(1..=2).contains(&b.len()) {
        return None;
    }
    if !matches!(y.len(), 2 | 4) {
        return None;
    }
    Some(LocalDate {
        a: number(a)?,
        b: number(b)?,
        year: number(y)?,
        short: y.len() == 2,
        time,
    })
}

impl LocalDate {
    /// The date read day first (`dmy`) or month first, a two-digit year in the century from
    /// `from`, if it is a day of the calendar.
    pub(crate) fn value(self, dmy: bool, from: i32) -> Option<Value> {
        let (day, month) = if dmy { (self.a, self.b) } else { (self.b, self.a) };
        let year = if self.short {
            century(self.year, from)
        } else {
            self.year
        };
        civil_value(year, month, day, self.time)
    }
}

/// A date with its month's name, in English or any language whose names the tables hold
/// (ooxml-numfmt's measured names: Dutch, German, French, Spanish, Italian), in any case, an
/// abbreviation with or without its point; a name two languages give different months is
/// none. Two forms, each with an optional time after one space:
/// - day first: `5 Jan 2026`, `05-Jan-2026`, `5. Januar 2026`;
/// - month first: `January 5, 2026`, `Jan 5 2026`.
///
/// The year has four digits or two ([`century`] from `from`). The value, and whether the
/// year had two digits.
pub(crate) fn named_date(text: &str, from: i32) -> Option<(Value, bool)> {
    // A year, a time's minutes or seconds, or AM/PM ends it.
    if !text
        .as_bytes()
        .last()
        .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'm' | b'M'))
    {
        return None;
    }
    let first = text.as_bytes().first()?;
    let (day, month, rest) = if first.is_ascii_digit() {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let (day, rest) = text.split_at(digits);
        let rest = rest.strip_prefix('.').unwrap_or(rest);
        let separator = rest.chars().next().filter(|c| matches!(c, ' ' | '-'))?;
        let (month, rest) = rest.get(1..)?.split_once(separator)?;
        (day, month, rest)
    } else {
        let (month, rest) = text.split_once(' ')?;
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (day, rest) = rest.split_at(digits);
        let rest = rest.strip_prefix(',').unwrap_or(rest);
        (day, month, rest.strip_prefix(' ')?)
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (year, rest) = rest.split_at(digits);
    let time = match rest {
        "" => None,
        _ => Some(time_of_day(rest.strip_prefix(' ')?)?),
    };
    if !(1..=2).contains(&day.len()) || !matches!(year.len(), 2 | 4) {
        return None;
    }
    let month = month_of(month)?;
    let short = year.len() == 2;
    let year: i64 = number(year)?;
    let year = if short { century(year, from) } else { year };
    Some((civil_value(year, month, number(day)?, time)?, short))
}

/// The month (1-12) `word` names, or `None` (no name, or names of two months).
fn month_of(word: &str) -> Option<i64> {
    let word = word.strip_suffix('.').unwrap_or(word);
    if word.len() < 3 || !word.chars().all(char::is_alphabetic) {
        return None;
    }
    let word = word.to_lowercase();
    let mut found = None;
    for language in ["en", "nl", "de", "fr", "es", "it"] {
        let Some(names) = ooxml_numfmt::measured_names(language) else {
            continue;
        };
        let hit = |n: &str| n.trim_end_matches('.').to_lowercase() == word;
        for (k, (name, short)) in names.months.iter().zip(names.short_months.iter()).enumerate() {
            if hit(name) || hit(short) || (language == "en" && k == 8 && word == "sept") {
                let month = k as i64 + 1;
                if found.is_some_and(|m| m != month) {
                    return None;
                }
                found = Some(month);
            }
        }
    }
    found
}

/// A time of day alone (`10:30`, `10:30:15.25`, `1:30 PM`): microseconds since midnight.
pub(crate) fn time_alone(text: &str) -> Option<i64> {
    time_of_day(text)
}

/// Whether `c` is a currency symbol: Unicode's general category `Sc` (Unicode 17).
fn is_currency(c: char) -> bool {
    matches!(c,
        '$' | '\u{a2}'..='\u{a5}' | '\u{58f}' | '\u{60b}' | '\u{7fe}' | '\u{7ff}' | '\u{9f2}' | '\u{9f3}'
        | '\u{9fb}' | '\u{af1}' | '\u{bf9}' | '\u{e3f}' | '\u{17db}' | '\u{20a0}'..='\u{20c1}' | '\u{a838}'
        | '\u{fdfc}' | '\u{fe69}' | '\u{ff04}' | '\u{ffe0}' | '\u{ffe1}' | '\u{ffe5}' | '\u{ffe6}'
        | '\u{11fdd}'..='\u{11fe0}' | '\u{1e2ff}' | '\u{1ecb0}')
}

/// Whether `text` may begin with a currency symbol (after an optional sign or parenthesis).
pub(crate) fn starts_currency(text: &str) -> bool {
    let text = text.trim_start_matches(['(', '-', '+']);
    text.chars().next().is_some_and(is_currency)
}

/// An amount with one currency symbol before or after it (`$12.50`, `-$12`, `$-12`,
/// `($1,234)`, `12,50 €`, `€ 12`): the symbol, and the amount without it (sign and
/// parentheses kept); `None` with no symbol, a percent, or nothing but the symbol.
pub(crate) fn currency(text: &str) -> Option<(char, String)> {
    let (open, body, close) = match text.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        Some(inner) => ("(", inner, ")"),
        None => ("", text, ""),
    };
    let (mut sign, body) = match body.strip_prefix(['-', '+']) {
        Some(rest) => (body.get(..1)?, rest),
        None => ("", body),
    };
    let (first, last) = (body.chars().next()?, body.chars().next_back()?);
    let (symbol, mut rest) = if is_currency(first) {
        (first, body.get(first.len_utf8()..)?.trim_start_matches(SPACES))
    } else if is_currency(last) {
        (last, body.get(..body.len() - last.len_utf8())?.trim_end_matches(SPACES))
    } else {
        return None;
    };
    if sign.is_empty() {
        if let Some(after) = rest.strip_prefix(['-', '+']) {
            (sign, rest) = (rest.get(..1)?, after);
        }
    }
    let bad = |c: char| c == '%' || is_currency(c) || matches!(c, '-' | '+' | '(' | ')');
    if rest.is_empty() || rest.contains(bad) || rest.starts_with(SPACES) || rest.ends_with(SPACES) {
        return None;
    }
    Some((symbol, format!("{open}{sign}{rest}{close}")))
}

/// An integer written `YYYYMMDD` (ISO 8601's basic format), years 1000 to 9999, as days
/// since 1970, if it is a day of the calendar.
#[inline]
pub(crate) fn basic_date(n: i64) -> Option<Value> {
    if !(10_000_101..=99_991_231).contains(&n) {
        return None;
    }
    civil_value(n / 10_000, n / 100 % 100, n % 100, None)
}

/// A year-first date with `/` or `-` and unpadded day or month (`2026/4/3`,
/// `2026-4-3`), with its time: the same under every reading; `None` otherwise.
pub(crate) fn year_first(text: &str) -> Option<Value> {
    let (date, time) = match text.split_once(' ') {
        Some((date, time)) => (date, Some(time_of_day(time)?)),
        None => (text, None),
    };
    let separator = date.chars().nth(4).filter(|c| matches!(c, '/' | '-'))?;
    let mut parts = date.split(separator);
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || y.len() != 4 || !(1..=2).contains(&m.len()) || !(1..=2).contains(&d.len()) {
        return None;
    }
    civil_value(number(y)?, number(m)?, number(d)?, time)
}

/// `H:MM`, `H:MM:SS` and up to six fraction digits, then optionally ` AM` or ` PM`: the
/// microseconds since midnight.
fn time_of_day(text: &str) -> Option<i64> {
    let upper = |s: &str| s.eq_ignore_ascii_case("AM") || s.eq_ignore_ascii_case("PM");
    let (clock, half) = match text.rsplit_once(' ') {
        Some((clock, half)) if upper(half) => (clock, Some(half.eq_ignore_ascii_case("PM"))),
        _ => (text, None),
    };
    let mut parts = clock.split(':');
    let (h, m) = (parts.next()?, parts.next()?);
    let s = parts.next();
    if parts.next().is_some() || !(1..=2).contains(&h.len()) || m.len() != 2 {
        return None;
    }
    let (mut hour, minute): (i64, i64) = (number(h)?, number(m)?);
    let (second, micros) = match s.map(|s| s.split_once('.').unwrap_or((s, ""))) {
        None => (0, 0),
        Some((s, f)) if s.len() == 2 && f.len() <= 6 && (f.is_empty() || number::<i64>(f).is_some()) => {
            let micros = if f.is_empty() {
                0
            } else {
                number::<i64>(f)? * 10i64.pow(6 - f.len() as u32)
            };
            (number(s)?, micros)
        }
        Some(_) => return None,
    };
    if let Some(pm) = half {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + if pm { 12 } else { 0 };
    }
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(((hour * 60 + minute) * 60 + second) * 1_000_000 + micros)
}

/// Digits only, as a number.
fn number<T: std::str::FromStr>(digits: &str) -> Option<T> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(text: &str) -> [Option<Value>; 2] {
        [number_in(text, false), number_in(text, true)]
    }

    #[test]
    fn numbers_per_reading() {
        use Value::{Float, Int};
        assert_eq!(num("1,234.56"), [Some(Float(1234.56)), None]);
        assert_eq!(num("1.234,56"), [None, Some(Float(1234.56))]);
        assert_eq!(num("1 234,56"), [None, Some(Float(1234.56))]);
        assert_eq!(num("1\u{a0}234,56"), [None, Some(Float(1234.56))]);
        assert_eq!(num("1\u{202f}234.5"), [Some(Float(1234.5)), None]);
        assert_eq!(num("1,234"), [Some(Int(1234)), Some(Float(1.234))]);
        assert_eq!(num("1.234"), [Some(Float(1.234)), Some(Int(1234))]);
        assert_eq!(num("1,234,567"), [Some(Int(1_234_567)), None]);
        assert_eq!(num("1.234.567"), [None, Some(Int(1_234_567))]);
        assert_eq!(num("(12.5)"), [Some(Float(-12.5)), None]);
        assert_eq!(num("(12,5)"), [None, Some(Float(-12.5))]);
        assert_eq!(num("-12"), [Some(Int(-12)), Some(Int(-12))]);
        assert_eq!(num("12%"), [Some(Float(0.12)), Some(Float(0.12))]);
        assert_eq!(num("12,5 %"), [None, Some(Float(0.125))]);
        assert_eq!(num("1e3"), [Some(Float(1000.0)), Some(Float(1000.0))]);
        for text in ["1,23", "12,5"] {
            assert_eq!(num(text)[0], None, "{text}");
        }
        assert_eq!(num("1,234e3"), [None, Some(Float(1234.0))]);
    }

    #[test]
    fn a_mark_at_either_end() {
        use Value::Float;
        // Excel reads `.5`, `-.5` and `3.` (csv-open-excel.json); the decimal comma's own
        // (`,5`) is Windows' reading by symmetry: Excel for Mac reads a CSV with a point.
        assert_eq!(num(".5"), [Some(Float(0.5)), None]);
        assert_eq!(num(",5"), [None, Some(Float(0.5))]);
        assert_eq!(num("3."), [Some(Float(3.0)), None]);
        assert_eq!(num("-,5"), [None, Some(Float(-0.5))]);
        assert_eq!(num("1,234."), [Some(Float(1234.0)), None]);
        assert_eq!(num("1 234 567,"), [None, Some(Float(1_234_567.0))]);
    }

    #[test]
    fn not_numbers() {
        for text in [
            "007",
            ".",
            ",",
            "-.",
            ".e3",
            "1.2.3",
            "1.2345,6",
            "-(1)",
            "(-1)",
            "0,123,456",
            "12-",
            "$12",
        ] {
            assert_eq!(num(text), [None, None], "{text}");
        }
    }

    #[test]
    fn shapes() {
        assert_eq!(shape("12"), Shape::Plain);
        assert_eq!(shape("-1e3"), Shape::Plain);
        assert_eq!(shape("12.5"), Shape::PointOnly);
        assert_eq!(shape("1.2.3"), Shape::PointOnly);
        assert_eq!(shape("1e-3"), Shape::Plain);
        for text in ["2026-04-03", "03/04/2026", "3.4.2026 10:00", "1 234-"] {
            assert_eq!(shape(text), Shape::Datey, "{text}");
        }
        for text in ["1.234", "0.123", "1,5", "12%", "(1)", "1 234"] {
            assert_eq!(shape(text), Shape::Other, "{text}");
        }
        for text in ["1\u{a0}234", "$12", "$-12", "12,50 €"] {
            assert_eq!(shape(text), Shape::Marked, "{text}");
        }
    }

    #[test]
    fn dates_per_reading() {
        let d = |text: &str| local_date(text).map(|l| [l.value(false, POSIX_FROM), l.value(true, POSIX_FROM)]);
        let day = |y, m, dd| civil_value(y, m, dd, None);
        assert_eq!(d("03/04/2026"), Some([day(2026, 3, 4), day(2026, 4, 3)]));
        assert_eq!(d("13/04/2026"), Some([None, day(2026, 4, 13)]));
        assert_eq!(d("04/13/2026"), Some([day(2026, 4, 13), None]));
        assert_eq!(d("3.4.2026"), Some([day(2026, 3, 4), day(2026, 4, 3)]));
        assert_eq!(d("03-04-26"), Some([day(2026, 3, 4), day(2026, 4, 3)]));
        // POSIX's window: 69-99 are 1969-1999, 00-68 2000-2068; a schema may move it.
        assert_eq!(d("1/2/68").map(|v| v[0]), Some(day(2068, 1, 2)));
        assert_eq!(d("1/2/69").map(|v| v[0]), Some(day(1969, 1, 2)));
        assert_eq!(local_date("1/2/50").and_then(|l| l.value(false, 1950)), day(1950, 1, 2));
        assert_eq!(local_date("1/2/49").and_then(|l| l.value(false, 1950)), day(2049, 1, 2));
        assert_eq!(
            (century(0, 1969), century(99, 1969), century(5, 1900)),
            (2000, 1999, 1905)
        );
        let stamp = |h: i64, m: i64| civil_value(2026, 4, 3, Some((h * 60 + m) * 60_000_000));
        assert_eq!(d("03/04/2026 13:45").map(|v| v[1]), Some(stamp(13, 45)));
        assert_eq!(d("4/3/2026 1:45 PM").map(|v| v[0]), Some(stamp(13, 45)));
        assert_eq!(d("4/3/2026 12:05 am").map(|v| v[0]), Some(stamp(0, 5)));
        for text in [
            "1.5",
            "3/4",
            "03/04/2026 13:45+02:00",
            "03/04/2026 13:45 PM",
            "3/4-2026",
            "123/4/2026",
            "10:30",
        ] {
            assert_eq!(d(text), None, "{text}");
        }
        assert_eq!(year_first("2026/4/3"), day(2026, 4, 3));
        assert_eq!(
            year_first("2026-4-3 08:00:01.5"),
            civil_value(2026, 4, 3, Some(28_801_500_000))
        );
        assert_eq!(year_first("2026.4.3"), None);
    }
}
