//! Owns: a cell's value as Excel shows it through its number format ([`cell_text`]): the
//! section the value is shown with (by sign, a zero's, a text's, or by condition), numbers
//! rounded as Excel rounds them (15 significant digits, then half away from zero), digits
//! with grouping, scaling, percent, exponents and fractions, `General` in eleven
//! characters, literals and padding, dates and times in Excel's calendar (its 1900 leap
//! day and day 0), elapsed time, a text through the text section, and a logical value or
//! an error as Excel writes it in en-US.
//!
//! Measured in Excel 16.106 Mac (crates/ooxml-oracle/excel/observations/number-text-excel.json,
//! 2026-12-02; its commas and `General` by number-commas-excel-en_US.json, 2026-12-27): each
//! case a cell's text as Excel shows it (Range.Text) in a column wide enough for every number.
//! PowerPoint and Word write a chart's numbers the same way ([`crate::number`]). A colour and a fill character are not printed: text has no
//! colour, and a fill depends on the column's width.
//!
//! Must not: decide a cell's format code or value (the workbook does), or know a column's
//! width: where Excel shows `####` whatever the width (a negative date, a date past
//! 9999-12-31) the text is `None`.

use crate::code::{sections, tokens, Token, TokenKind};
use crate::dates::code_names;
use crate::locale::Locale;
use crate::number::zero_padded;

/// A cell's value, as [`cell_text`] takes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CellValue<'a> {
    /// A number (a date or time is its serial).
    Number(f64),
    /// Text.
    Text(&'a str),
    /// A logical value.
    Bool(bool),
    /// An error, by its code (`#N/A`).
    Error(&'a str),
}

/// The most characters `General` writes a number in, by where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GeneralWidth {
    /// Eleven, a sign beside them: a cell, a chart's label or name.
    Cell,
    /// Nine, a sign among them: a number along a chart's axis.
    Axis,
}

impl GeneralWidth {
    /// The characters `value`'s magnitude has.
    fn room(self, value: f64) -> usize {
        match self {
            GeneralWidth::Cell => 11,
            GeneralWidth::Axis => 9 - usize::from(value < 0.0),
        }
    }
}

/// The significant digits Excel keeps of a number.
const SIGNIFICANT: usize = 15;
/// The last serial Excel shows as a date (9999-12-31), in the 1900 system.
const LAST_SERIAL_1900: f64 = 2_958_465.0;
/// The same in the 1904 system.
const LAST_SERIAL_1904: f64 = 2_957_003.0;

/// `value` as Excel shows it through `code` (`General` when `None` or empty), in `locale`'s
/// separators and date names; a date serial counted from 1904 where `date1904`. `None`
/// where Excel shows `####` whatever the column's width. Many values through one code:
/// [`CellFormat`].
#[must_use]
pub fn cell_text(value: CellValue<'_>, code: Option<&str>, locale: &Locale, date1904: bool) -> Option<String> {
    CellFormat::new(code, locale).text(value, date1904)
}

/// A number format code read once for a locale: its sections' tokens and the date names
/// it writes, to show many values through it.
#[derive(Debug, Clone)]
pub struct CellFormat {
    sections: Vec<Section>,
    names: crate::DateNames,
    locale: Locale,
}

impl CellFormat {
    /// `code` (`General` when `None` or empty) for `locale`.
    #[must_use]
    pub fn new(code: Option<&str>, locale: &Locale) -> CellFormat {
        let code = code.filter(|c| !c.is_empty()).unwrap_or("General");
        CellFormat {
            sections: sections(code).iter().map(|s| Section::read(tokens(s))).collect(),
            names: code_names(code, locale),
            locale: locale.clone(),
        }
    }

    /// `value` as Excel shows it through this code ([`cell_text`]).
    #[must_use]
    pub fn text(&self, value: CellValue<'_>, date1904: bool) -> Option<String> {
        self.text_in(value, date1904, GeneralWidth::Cell)
    }

    /// [`CellFormat::text`], `General` in `width`.
    pub(crate) fn text_in(&self, value: CellValue<'_>, date1904: bool, width: GeneralWidth) -> Option<String> {
        let all = &self.sections;
        match value {
            CellValue::Error(code) => Some(code.to_owned()),
            CellValue::Text(text) => Some(text_through(text, all)),
            CellValue::Bool(b) => Some(text_through(if b { "TRUE" } else { "FALSE" }, all)),
            CellValue::Number(n) if !n.is_finite() => None,
            CellValue::Number(n) => {
                let (section, signed) = section_of(n, all);
                // A section stated empty among several shows nothing: `;;;` hides every
                // number (Excel for Mac 16.106, 2026-10-25, xlsx-agent 0.1's measured table).
                if section.tokens.is_empty() && all.len() > 1 && !all.iter().take(3).any(|s| Condition::of(s).is_some())
                {
                    return Some(String::new());
                }
                self.number(n, section, signed, date1904, width)
            }
        }
    }
}

/// The code's sections for numbers, and the one for text: the fourth, else the last where it
/// holds `@` (measured: `0;"t:"@` shows a text through its second section, a number through its
/// first, and one through `"t:"@` as it is).
fn parted(all: &[Section]) -> (&[Section], Option<&Section>) {
    let text = |s: &Section| s.tokens.iter().any(|t| t.kind == TokenKind::Text) && !s.tokens.iter().any(is_digit);
    match all {
        [_, _, _, fourth, ..] => (all.get(..3).unwrap_or_default(), Some(fourth)),
        [numbers @ .., last] if text(last) => (numbers, Some(last)),
        _ => (all, None),
    }
}

/// A text through the code's text section; as it is without one.
fn text_through(text: &str, all: &[Section]) -> String {
    let (_, section) = parted(all);
    let Some(section) = section else {
        return text.to_owned();
    };
    let mut out = String::new();
    for token in &section.tokens {
        match token.kind {
            TokenKind::Text => out.push_str(text),
            _ => push_literal(&mut out, token),
        }
    }
    out
}

/// A literal token as it shows: quoted and escaped text, a pad's space, a currency; nothing
/// for a colour, condition, fill or other bracket.
fn push_literal(out: &mut String, token: &Token) {
    match token.kind {
        TokenKind::Quoted | TokenKind::Escaped | TokenKind::Literal | TokenKind::Letter => out.push_str(&token.text),
        TokenKind::Pad => out.push(' '),
        TokenKind::Percent => out.push('%'),
        TokenKind::Locale => out.push_str(token.text.split('-').next().unwrap_or("")),
        _ => {}
    }
}

/// A section's condition (`[>=100]`): its comparison and what it compares with.
struct Condition<'t> {
    op: &'t str,
    bound: f64,
}

impl Condition<'_> {
    fn of(section: &Section) -> Option<Condition<'_>> {
        let inner = &section.tokens.iter().find(|t| t.kind == TokenKind::Condition)?.text;
        let op = ["<=", ">=", "<>", "<", ">", "="]
            .iter()
            .find(|op| inner.starts_with(**op))?;
        let bound = inner.get(op.len()..)?.trim().parse().ok()?;
        Some(Condition { op, bound })
    }

    fn holds(&self, value: f64) -> bool {
        match self.op {
            "<=" => value <= self.bound,
            ">=" => value >= self.bound,
            "<>" => value != self.bound,
            "<" => value < self.bound,
            ">" => value > self.bound,
            _ => value == self.bound,
        }
    }

    /// Whether it takes negative numbers alone, whose section says their sign itself.
    fn takes_negatives(&self) -> bool {
        matches!((self.op, self.bound), ("<", b) if b <= 0.0)
            || matches!((self.op, self.bound), ("<=" | "=", b) if b < 0.0)
    }

    /// Whether it leaves no number over zero.
    fn leaves_negatives(&self) -> bool {
        matches!(self.op, ">" | ">=") && self.bound <= 0.0
    }
}

/// The section a number shows through, and whether its sign is written (a section for negative
/// numbers alone writes none: its own literals say it).
fn section_of(value: f64, all: &[Section]) -> (&Section, bool) {
    let numeric = parted(all).0;
    if let Some((first, condition)) = numeric.first().and_then(|s| Some((s, Condition::of(s)?))) {
        if condition.holds(value) {
            return (first, !condition.takes_negatives());
        }
        return match numeric.get(1).map(|second| (second, Condition::of(second))) {
            None => (&NOTHING, true),
            Some((second, None)) => (second, !condition.leaves_negatives()),
            Some((second, Some(own))) if own.holds(value) => (second, !own.takes_negatives()),
            Some(_) => (numeric.get(2).unwrap_or(&NOTHING), true),
        };
    }
    match numeric {
        [] => (&NOTHING, true),
        [_, negative, ..] if value < 0.0 => (negative, false),
        [_, _, zero, ..] if value == 0.0 => (zero, true),
        [positive, ..] => (positive, true),
    }
}

impl CellFormat {
    /// A number through one section.
    fn number(
        &self,
        value: f64,
        section: &Section,
        signed: bool,
        date1904: bool,
        width: GeneralWidth,
    ) -> Option<String> {
        let (tokens, locale) = (section.tokens.as_slice(), &self.locale);
        let is = |k: TokenKind| tokens.iter().any(|t| t.kind == k);
        if section.is_moment() {
            return moment(value, tokens, &self.names, locale, date1904);
        }
        if is(TokenKind::Digit) {
            return match fraction_slash(tokens) {
                Some(slash) => fraction(value, section, slash, signed, locale),
                None => Some(digits(value, section, signed, locale)),
            };
        }
        // General, or literals alone
        let mut out = String::from(if signed && value < 0.0 { "-" } else { "" });
        let number = || locale.number_text(&general(value, width.room(value)));
        let mut placed = false;
        for token in tokens {
            match token.kind {
                TokenKind::General if !placed => {
                    out.push_str(&number());
                    placed = true;
                }
                _ => push_literal(&mut out, token),
            }
        }
        if tokens.is_empty() {
            out.push_str(&number());
        }
        Some(out)
    }
}

// -- sections -----------------------------------------------------------------------------

/// A section as a number shows through it: its tokens without the commas that do not show, and
/// what those do.
#[derive(Debug, Clone)]
struct Section {
    tokens: Vec<Token>,
    /// Thousands are written apart.
    grouping: bool,
    /// The thousands the number is divided by.
    scale: i32,
    /// Commas end it after a digit.
    ends_in_commas: bool,
}

/// A section that shows nothing of its own.
static NOTHING: Section = Section {
    tokens: Vec::new(),
    grouping: false,
    scale: 0,
    ends_in_commas: false,
};

impl Section {
    /// `tokens` with each run of commas read by what stands beside it (measured,
    /// number-commas-excel-en_US.json).  After a digit or the point a run does not show: between
    /// two digits before the point it groups; right before the point and a digit, or with no digit
    /// or point after it but one right there, it divides by a thousand a comma, but not beside an exponent; elsewhere it does
    /// nothing.  After anything else it is one comma of the text.
    fn read(tokens: Vec<Token>) -> Section {
        let mut section = Section {
            tokens,
            ..NOTHING.clone()
        };
        let has = |k: TokenKind| section.tokens.iter().any(|t| t.kind == k);
        if section.is_moment() || !has(TokenKind::Digit) {
            return section;
        }
        let exponent = has(TokenKind::Exponent);
        let read = std::mem::take(&mut section.tokens);
        let last = read.iter().rposition(|t| is_digit(t) || is_point(t)).unwrap_or(0);
        let mut pointed = false;
        let mut index = 0;
        while let Some(token) = read.get(index) {
            let run = read.iter().skip(index).take_while(|t| is_comma(t)).count();
            if run == 0 {
                pointed |= is_point(token);
                section.tokens.push(token.clone());
                index += 1;
                continue;
            }
            let after = index + run;
            let at_point = read.get(after).is_some_and(is_point);
            let rest = after + usize::from(at_point);
            if !section.tokens.last().is_some_and(|t| is_digit(t) || is_point(t)) {
                section.tokens.push(token.clone());
            } else if read.get(after).is_some_and(is_digit) {
                section.grouping |= !pointed;
            } else if rest > last || (at_point && read.get(rest).is_some_and(is_digit)) {
                section.ends_in_commas |= after == read.len();
                if !exponent {
                    section.scale = section.scale.saturating_add(i32::try_from(run).unwrap_or(i32::MAX));
                }
            }
            index = after;
        }
        section
    }

    /// Whether it shows a date or a time.
    fn is_moment(&self) -> bool {
        use TokenKind::{AmPm, Date, Elapsed, Time};
        self.tokens
            .iter()
            .any(|t| matches!(t.kind, Date | Time | Elapsed | AmPm))
    }
}

// -- numbers ------------------------------------------------------------------------------

/// The decimal digits of `value`'s magnitude to Excel's 15 significant digits: the digits
/// and the power of ten of the first (`0.125` is `125`, -1).
fn significant(value: f64) -> (Vec<u8>, i32) {
    if value == 0.0 {
        return (vec![0], 0);
    }
    let magnitude = value.abs();
    if magnitude.fract() == 0.0 && magnitude < 1e15 {
        // a whole number of at most 15 digits is its own digits (the common case, and the
        // exact formatting below is slow)
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let whole = magnitude as u64;
        let mut digits: Vec<u8> = whole.to_string().bytes().map(|b| b - b'0').collect();
        let exponent = i32::try_from(digits.len()).unwrap_or(1) - 1;
        digits.resize(SIGNIFICANT, 0);
        return (digits, exponent);
    }
    let text = format!("{:.*e}", SIGNIFICANT - 1, magnitude);
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    (digits, exponent.parse().unwrap_or(0))
}

/// `value`'s magnitude rounded half away from zero to `places` decimals, from its
/// significant digits: the whole part's digits (at least one) and the decimals.
fn rounded(value: f64, places: usize) -> (Vec<u8>, Vec<u8>) {
    let (digits, exponent) = significant(value);
    // the digit at position k (from the first) stands for 10^(exponent - k)
    let keep = i64::from(exponent) + 1 + i64::try_from(places).unwrap_or(0);
    let mut kept: Vec<u8> = if keep <= 0 {
        Vec::new()
    } else {
        let n = usize::try_from(keep).unwrap_or(0);
        let mut out: Vec<u8> = digits.iter().copied().take(n).collect();
        out.resize(n, 0);
        out
    };
    let next = usize::try_from(keep)
        .ok()
        .and_then(|k| digits.get(k))
        .copied()
        .unwrap_or(0);
    let next = if keep < 0 { 0 } else { next };
    if next >= 5 {
        let mut carry = true;
        for d in kept.iter_mut().rev() {
            if *d == 9 {
                *d = 0;
            } else {
                *d += 1;
                carry = false;
                break;
            }
        }
        if carry {
            kept.insert(0, 1);
        }
    }
    // kept holds every digit down to 10^-places; the whole part is all but the last `places`
    let total = kept.len();
    let (whole, decimals) = if total >= places {
        let (w, d) = kept.split_at(total - places);
        (w.to_vec(), d.to_vec())
    } else {
        let mut d = vec![0; places - total];
        d.extend(kept);
        (Vec::new(), d)
    };
    let mut whole: Vec<u8> = whole.into_iter().skip_while(|d| *d == 0).collect();
    if whole.is_empty() {
        whole.push(0);
    }
    (whole, decimals)
}

fn text_of(digits: &[u8]) -> String {
    digits.iter().map(|d| char::from(b'0' + d)).collect()
}

/// `General`: `value`'s magnitude in at most `room` characters.  With the decimals that fit where
/// they hold every digit it has, or as many as the scientific form would; else in that form, its
/// decimals as many as fit (measured, number-commas-excel-en_US.json, and chart-numbers.json for
/// an axis' nine).
fn general(value: f64, room: usize) -> String {
    let magnitude = value.abs();
    if magnitude == 0.0 {
        return "0".into();
    }
    let (digits, exponent) = significant(magnitude);
    let power = usize::try_from(exponent.unsigned_abs()).unwrap_or(usize::MAX);
    let mark = if power < 100 { "E+00".len() } else { "E+000".len() };
    let scientific_places = room.saturating_sub("0.".len() + mark);
    let (whole, zeros) = if exponent < 0 { (1, power) } else { (power + 1, 0) };
    if whole <= room {
        let places = room.saturating_sub(whole + 1);
        // the digits shown, from the first that is not a zero
        let kept = if exponent < 0 {
            (places + 1).saturating_sub(zeros)
        } else {
            whole + places
        };
        let own = digits.iter().rposition(|d| *d != 0).map_or(0, |last| last + 1);
        if own <= kept || kept > scientific_places {
            let (whole, decimals) = rounded(magnitude, places);
            let shown = format!("{}.{}", text_of(&whole), text_of(&decimals));
            let shown = shown.trim_end_matches('0').trim_end_matches('.');
            if shown.len() <= room {
                return shown.to_owned();
            }
        }
    }
    scientific(magnitude, scientific_places)
}

/// `magnitude` as `d.dddE+xx`: at most `places` decimals, the exponent in two digits or more.
fn scientific(magnitude: f64, places: usize) -> String {
    let (digits, mut exponent) = significant(magnitude);
    let (first, rest) = digits.split_first().unwrap_or((&0, &[]));
    let scaled: f64 = format!("{first}.{}", text_of(rest)).parse().unwrap_or(0.0);
    let (mut whole, mut decimals) = rounded(scaled, places);
    if whole.len() > 1 {
        // 9.99999 rounded up to 10
        exponent += 1;
        (whole, decimals) = rounded(scaled / 10.0, places);
    }
    let mantissa = format!("{}.{}", text_of(&whole), text_of(&decimals));
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}E{sign}{:02}", exponent.unsigned_abs())
}

/// A digits section's parts: the integer placeholders and what lies between them, the
/// decimals', the exponent's, and how the number is scaled.
#[derive(Default)]
struct Pattern<'t> {
    /// Before the first placeholder.
    prefix: Vec<&'t Token>,
    /// The integer part: placeholders and literals between them.
    integer: Vec<&'t Token>,
    /// A decimal point is written.
    point: bool,
    /// The decimals: placeholders and literals between them.
    decimals: Vec<&'t Token>,
    /// `E+` / `E-` and its placeholders.
    exponent: Option<(&'t Token, Vec<&'t Token>)>,
    /// After the last placeholder.
    suffix: Vec<&'t Token>,
    /// `%` signs.
    percents: i32,
}

fn is_digit(t: &Token) -> bool {
    t.kind == TokenKind::Digit
}

fn is_comma(t: &Token) -> bool {
    t.kind == TokenKind::Literal && t.text == ","
}

fn is_point(t: &Token) -> bool {
    t.kind == TokenKind::Literal && t.text == "."
}

fn pattern(section: &[Token]) -> Pattern<'_> {
    let mut p = Pattern::default();
    let last = section.iter().rposition(is_digit).unwrap_or(0);
    let point = section.iter().take(last + 2).position(is_point);
    let first = section.iter().position(is_digit).unwrap_or(section.len());
    // (a point before every digit is the number's own: `"a". 0` shows 12 as `a12. 0`)
    let first = point.map_or(first, |point| point.min(first));
    let exponent = section.iter().position(|t| t.kind == TokenKind::Exponent);
    p.percents = i32::try_from(section.iter().filter(|t| t.kind == TokenKind::Percent).count()).unwrap_or(0);
    let mantissa_last = section
        .get(..exponent.unwrap_or(last + 1))
        .and_then(|s| s.iter().rposition(is_digit))
        .unwrap_or(last);
    for (i, token) in section.iter().enumerate() {
        if i < first {
            p.prefix.push(token);
        } else if exponent.is_some_and(|e| i >= e) {
            match p.exponent.as_mut() {
                None => p.exponent = Some((token, Vec::new())),
                Some((_, digits)) if is_digit(token) => digits.push(token),
                Some(_) => p.suffix.push(token),
            }
        } else if point == Some(i) {
            p.point = true;
        } else if i > mantissa_last {
            p.suffix.push(token);
        } else if point.is_some_and(|point| i > point) {
            p.decimals.push(token);
        } else {
            p.integer.push(token);
        }
    }
    p
}

/// Placeholders filled from the right with `digits` (an integer part): extra digits go
/// before the first placeholder; `0` writes a zero, `?` a space, `#` nothing.
fn fill_integer(tokens: &[&Token], digits: &str, group: Option<char>) -> String {
    let places = tokens.iter().filter(|t| is_digit(t)).count();
    let shown: Vec<char> = if digits == "0" {
        Vec::new()
    } else {
        digits.chars().collect()
    };
    let mut out: Vec<String> = Vec::new();
    let mut remaining = shown.len();
    let mut slot = places;
    for token in tokens.iter().rev() {
        if is_digit(token) {
            slot -= 1;
            if remaining > 0 {
                remaining -= 1;
                let mut text = shown.get(remaining).map(char::to_string).unwrap_or_default();
                if slot == 0 && remaining > 0 {
                    // the leftmost placeholder takes every digit left
                    let head: String = shown.get(..remaining).unwrap_or_default().iter().collect();
                    text = format!("{head}{text}");
                    remaining = 0;
                }
                out.push(text);
            } else {
                out.push(
                    match token.text.as_str() {
                        "0" => "0",
                        "?" => " ",
                        _ => "",
                    }
                    .to_owned(),
                );
            }
        } else {
            let mut text = String::new();
            push_literal(&mut text, token);
            out.push(text);
        }
    }
    if remaining > 0 {
        let head: String = shown.get(..remaining).unwrap_or_default().iter().collect();
        out.push(head);
    }
    out.reverse();
    let joined: String = out.concat();
    match group {
        Some(separator) => grouped(&joined, separator),
        None => joined,
    }
}

/// Digits grouped by three with `separator`, from the right (the integer part only).
fn grouped(text: &str, separator: char) -> String {
    let digits: Vec<char> = text.chars().collect();
    let first = digits.iter().position(char::is_ascii_digit);
    let last = digits.iter().rposition(char::is_ascii_digit);
    let (Some(first), Some(last)) = (first, last) else {
        return text.to_owned();
    };
    let run: Vec<char> = digits.get(first..=last).unwrap_or_default().to_vec();
    if !run.iter().all(char::is_ascii_digit) {
        return text.to_owned();
    }
    let mut out = String::new();
    for (i, c) in run.iter().enumerate() {
        if i > 0 && (run.len() - i).is_multiple_of(3) {
            out.push(separator);
        }
        out.push(*c);
    }
    let head: String = digits.get(..first).unwrap_or_default().iter().collect();
    let tail: String = digits.get(last + 1..).unwrap_or_default().iter().collect();
    format!("{head}{out}{tail}")
}

/// Decimal placeholders filled from the left: `0` keeps a zero, `#` drops trailing zeros,
/// `?` turns them into spaces.
fn fill_decimals(tokens: &[&Token], digits: &[u8]) -> String {
    // past the last digit that is not a zero, optional placeholders show nothing (or a space)
    let shown = digits.iter().rposition(|d| *d != 0).map_or(0, |last| last + 1);
    let mut out = String::new();
    let mut k = 0;
    for token in tokens {
        if is_digit(token) {
            if k < shown || token.text == "0" {
                out.push(char::from(b'0' + digits.get(k).copied().unwrap_or(0)));
            } else if token.text == "?" {
                out.push(' ');
            }
            k += 1;
        } else {
            push_literal(&mut out, token);
        }
    }
    out
}

fn literals(tokens: &[&Token]) -> String {
    let mut out = String::new();
    for token in tokens {
        push_literal(&mut out, token);
    }
    out
}

/// A number through a digits section.
fn digits(value: f64, section: &Section, signed: bool, locale: &Locale) -> String {
    let p = pattern(&section.tokens);
    let mut magnitude = value.abs() * 100f64.powi(p.percents) / 1000f64.powi(section.scale);
    let places = p.decimals.iter().filter(|t| is_digit(t)).count();
    let group = section.grouping.then_some(locale.thousands_separator);
    let (body, nonzero) = if let Some((mark, exponent_digits)) = &p.exponent {
        let integer_places = p.integer.iter().filter(|t| is_digit(t)).count();
        let (_, mut power) = significant(magnitude);
        if magnitude == 0.0 {
            power = 0;
        }
        let step = i32::try_from(integer_places).unwrap_or(1);
        // (a mantissa without an integer part is under one)
        let mut shift = match step {
            0 if magnitude != 0.0 => power + 1,
            0 | 1 => power,
            _ => power.div_euclid(step) * step,
        };
        let mut mantissa = magnitude / 10f64.powi(shift);
        let (mut whole, mut decimals) = rounded(mantissa, places);
        let full = if step == 0 {
            whole != [0]
        } else {
            whole.len() > integer_places
        };
        if full && magnitude != 0.0 {
            shift += step.max(1);
            mantissa = magnitude / 10f64.powi(shift);
            let (w, d) = rounded(mantissa, places);
            whole = w;
            decimals = d;
        }
        magnitude = mantissa;
        let mut out = if magnitude == 0.0 {
            // a zero fills every integer placeholder
            let zeros = "0".repeat(integer_places);
            group.map_or(zeros.clone(), |separator| grouped(&zeros, separator))
        } else {
            fill_integer(&p.integer, &text_of(&whole), group)
        };
        if p.point {
            out.push(locale.decimal_separator);
        }
        out.push_str(&fill_decimals(&p.decimals, &decimals));
        let width = exponent_digits.len().max(1);
        let plus = mark.text.ends_with('+');
        let sign = if shift < 0 {
            "-"
        } else if plus {
            "+"
        } else {
            ""
        };
        out.push_str(&mark.text[..1]);
        out.push_str(sign);
        out.push_str(&zero_padded(i64::from(shift.unsigned_abs()), width));
        (out, magnitude != 0.0)
    } else {
        let (whole, decimals) = rounded(magnitude, places);
        let nonzero = whole.iter().chain(decimals.iter()).any(|d| *d != 0);
        let mut out = fill_integer(&p.integer, &text_of(&whole), group);
        if p.point {
            out.push(locale.decimal_separator);
        }
        out.push_str(&fill_decimals(&p.decimals, &decimals));
        (out, nonzero)
    };
    let sign = if signed && value < 0.0 && nonzero { "-" } else { "" };
    format!("{sign}{}{body}{}", literals(&p.prefix), literals(&p.suffix))
}

// -- fractions ----------------------------------------------------------------------------

/// The `/` of a fraction section: a literal slash after a digit placeholder.
fn fraction_slash(section: &[Token]) -> Option<usize> {
    let slash = section
        .iter()
        .position(|t| t.kind == TokenKind::Literal && t.text == "/")?;
    section.get(..slash)?.iter().any(is_digit).then_some(slash)
}

/// The largest numerator Excel shows over a denominator it chooses, and the value past which
/// such a fraction without an integer part shows `####` (measured, round 72 R1b: 2147483647/2
/// shows, 1073741824.5 through `?/?` shows 1073741825/1, 2147483647 itself shows `####`).
const CHOSEN_NUMERATOR_MOST: f64 = 2_147_483_647.0;

/// The most digits a denominator Excel chooses is looked for with: a `u64` holds every number
/// of 19. A code of more places is searched no further, only filled out to its places.
const CHOSEN_DENOMINATOR_DIGITS: usize = 19;

/// The largest denominator of `places` digits, at most [`CHOSEN_DENOMINATOR_DIGITS`] of them.
fn largest_denominator(places: usize) -> u64 {
    (0..places.min(CHOSEN_DENOMINATOR_DIGITS)).fold(0, |most, _| most * 10 + 9)
}

/// The fraction Excel shows of `x` (0 <= x, the fractional part or, without an integer part,
/// the whole value) over a denominator of at most `most` digits' worth: `(numerator,
/// denominator)`, `None` past [`CHOSEN_NUMERATOR_MOST`].
///
/// Measured (round 72 R1b, `fraction-excel-en_US.json`): the denominators are those of the
/// continued fraction of `x` as doubles compute it (`y = 1 / (y - floor y)`), each numerator
/// `x` times the denominator rounded half up; the last one whose denominator is at most
/// `most` and whose numerator fits. That is not always the nearest fraction (0.6045196759
/// shows 26/43, not 55/91), and a value the doubles carry a little off an exact fraction may
/// step past it (0.4375 through `# ?/?` shows 4/9).
///
/// It ends for every `x` and `most`: `y` is at least 1 after the first step, so each
/// denominator is at least the sum of the two before it, and the search is over at the first
/// one a `u64` does not hold (the 94th at the latest, as Fibonacci's numbers grow).
fn chosen_fraction(x: f64, most: u64) -> Option<(u64, u64)> {
    if x >= CHOSEN_NUMERATOR_MOST {
        return None;
    }
    let numerator = |d: u64| {
        #[allow(clippy::cast_precision_loss)]
        let n = (x * d as f64 + 0.5).floor();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        (n <= CHOSEN_NUMERATOR_MOST).then_some(n as u64)
    };
    let mut best = (numerator(1)?, 1);
    let (mut y, mut before, mut denominator) = (x, 0u64, 1u64);
    loop {
        let rest = y - y.floor();
        if rest <= 0.0 || !rest.is_finite() {
            return Some(best);
        }
        y = 1.0 / rest;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let next = denominator
            .checked_mul(y.floor() as u64)
            .and_then(|d| d.checked_add(before));
        let Some(next) = next.filter(|d| *d <= most) else {
            return Some(best);
        };
        let Some(n) = numerator(next) else {
            return Some(best);
        };
        best = (n, next);
        (before, denominator) = (denominator, next);
    }
}

/// A placeholder run filled from the right with `text`: `?` a space, `0` a zero, `#`
/// nothing where no digit is left; extra digits before the first.
fn fill_right(places: &[&Token], text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let extra = chars.len().saturating_sub(places.len());
    out.extend(chars.iter().take(extra));
    let pad = places.len().saturating_sub(chars.len());
    for (i, place) in places.iter().enumerate() {
        if i < pad {
            match place.text.as_str() {
                "0" => out.push('0'),
                "?" => out.push(' '),
                _ => {}
            }
        } else if let Some(c) = chars.get(extra + i - pad) {
            out.push(*c);
        }
    }
    out
}

/// A placeholder run filled from the left (a denominator): `?` pads with spaces after.
fn fill_left(places: &[&Token], text: &str) -> String {
    let mut out = text.to_owned();
    for place in places.iter().skip(text.chars().count()) {
        if place.text == "?" {
            out.push(' ');
        }
    }
    out
}

/// The largest numerator Excel shows over a fixed denominator (`?/8`); past it the cell
/// shows `####` (measured: 32760/8 and 32752/16 show, 32768/8 and 32768/16 do not).
const FIXED_NUMERATOR_MOST: u64 = 32_767;

/// A whole number's digits as Excel keeps them (15 significant).
fn whole_digits(whole: f64) -> String {
    text_of(&rounded(whole, 0).0)
}

/// A fraction section's parts: literals before, the integer placeholders, what lies between
/// them and the numerator's, the numerator's and denominator's placeholders, literals after,
/// and a denominator written as a number (`?/8`).
struct FractionPattern<'t> {
    prefix: Vec<&'t Token>,
    integer: Vec<&'t Token>,
    between: Vec<&'t Token>,
    numerator: Vec<&'t Token>,
    denominator: Vec<&'t Token>,
    suffix: Vec<&'t Token>,
    fixed: Option<u64>,
}

fn refs(tokens: Option<&[Token]>) -> Vec<&Token> {
    tokens.unwrap_or_default().iter().collect()
}

/// A denominator written as a number, as the code writes it.
fn written_out(denominator: &[&Token]) -> String {
    denominator.iter().map(|t| t.text.as_str()).collect()
}

fn fraction_pattern(section: &[Token], slash: usize) -> FractionPattern<'_> {
    let before = section.get(..slash).unwrap_or_default();
    let after = section.get(slash + 1..).unwrap_or_default();
    // the numerator: the last run of placeholders before the slash; an integer part before it
    let numerator_start = before.iter().rposition(|t| !is_digit(t)).map_or(0, |i| i + 1);
    let head = before.get(..numerator_start).unwrap_or_default();
    let (prefix, integer, between) = match head.iter().rposition(is_digit) {
        Some(last) => {
            let start = head.iter().position(is_digit).unwrap_or(0);
            (
                refs(head.get(..start)),
                refs(head.get(start..=last)),
                refs(head.get(last + 1..)),
            )
        }
        None => (refs(Some(head)), Vec::new(), Vec::new()),
    };
    // the denominator: placeholders, or a fixed number written as digits from 1 to 9 first
    // (its zeros read as `0` placeholders: `?/10`, `?/100` are tenths and hundredths)
    let written = |t: &Token| t.kind == TokenKind::Literal && t.text.chars().all(|c| c.is_ascii_digit());
    let fixed_number = after.first().is_some_and(written);
    let end = after
        .iter()
        .position(|t| {
            if fixed_number {
                !(written(t) || (is_digit(t) && t.text == "0"))
            } else {
                !(is_digit(t) || written(t))
            }
        })
        .unwrap_or(after.len());
    let denominator = refs(after.get(..end));
    let fixed = if fixed_number {
        // (one of more digits than a `u64` holds is as far past any numerator shown)
        Some(written_out(&denominator).parse().unwrap_or(u64::MAX))
    } else {
        None
    };
    FractionPattern {
        prefix,
        integer,
        between,
        numerator: refs(before.get(numerator_start..)),
        denominator,
        suffix: refs(after.get(end..)),
        fixed,
    }
}

/// A number through a fraction section (`# ?/?`, `# ??/??`, `?/8`); `None` where Excel
/// shows `####` (a numerator past [`FIXED_NUMERATOR_MOST`] over a fixed denominator, or past
/// [`CHOSEN_NUMERATOR_MOST`] over one it chooses; commas after the denominator).
fn fraction(value: f64, section: &Section, slash: usize, signed: bool, locale: &Locale) -> Option<String> {
    if section.ends_in_commas && value != 0.0 {
        return None;
    }
    let p = fraction_pattern(&section.tokens, slash);
    let group = section.grouping.then_some(locale.thousands_separator);
    let magnitude = value.abs();
    let has_integer = !p.integer.is_empty();
    let mut whole = if has_integer { magnitude.trunc() } else { 0.0 };
    let part = magnitude - whole;
    let (mut n, d) = match p.fixed {
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        Some(d) => ((part * d as f64 + 0.5).floor() as u64, d),
        None => chosen_fraction(part, largest_denominator(p.denominator.len()))?,
    };
    if p.fixed.is_some() && n > FIXED_NUMERATOR_MOST {
        return None;
    }
    if has_integer && n == d && n != 0 {
        whole += 1.0;
        n = 0;
    }
    let mut out = literals(&p.prefix);
    if has_integer && n == 0 {
        // a whole number: the integer, the fraction's place blank
        let integer = fill_integer(&p.integer, &whole_digits(whole), group).replace(' ', "");
        out.push_str(if integer.is_empty() { "0" } else { &integer });
        let width = p.numerator.len() + 1 + p.denominator.len() + literals(&p.between).chars().count();
        out.push_str(&" ".repeat(width));
    } else {
        if has_integer {
            let text = if whole == 0.0 {
                String::new()
            } else {
                whole_digits(whole)
            };
            let text = fill_right(&p.integer, &text);
            out.push_str(&group.map_or(text.clone(), |separator| grouped(&text, separator)));
            out.push_str(&literals(&p.between));
            out.push_str(&fill_right(&p.numerator, &n.to_string()));
        } else {
            out.push_str(&fill_right(&p.numerator, &n.to_string()));
        }
        out.push('/');
        if p.fixed.is_some() {
            out.push_str(&written_out(&p.denominator));
        } else {
            out.push_str(&fill_left(&p.denominator, &d.to_string()));
        }
    }
    out.push_str(&literals(&p.suffix));
    let negative = value < 0.0 && signed && (has_integer || n != 0);
    Some(format!("{}{out}", if negative { "-" } else { "" }))
}

// -- dates and times ----------------------------------------------------------------------

/// A calendar day of Excel's: its year, month, day and weekday (Monday 0).
struct Day {
    year: i64,
    month: u32,
    day: u32,
    weekday: usize,
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, u32::try_from(month).unwrap_or(1), u32::try_from(day).unwrap_or(1))
}

/// Excel's day of a whole serial: in the 1900 system day 0 is 1900-01-00 and day 60 the
/// 29th of February 1900 that never was; in the 1904 system day 0 is 1904-01-01.
fn excel_day(serial: i64, date1904: bool) -> Day {
    if date1904 {
        let (year, month, day) = civil_from_days(days_from_civil(1904, 1, 1) + serial);
        let weekday = usize::try_from((serial + 4).rem_euclid(7)).unwrap_or(0);
        return Day {
            year,
            month,
            day,
            weekday,
        };
    }
    // 1900-01-01 (serial 1) was a Sunday to Excel
    let weekday = usize::try_from((serial + 5).rem_euclid(7)).unwrap_or(0);
    let (year, month, day) = match serial {
        0 => (1900, 1, 0),
        60 => (1900, 2, 29),
        1..=59 => civil_from_days(days_from_civil(1899, 12, 31) + serial),
        _ => civil_from_days(days_from_civil(1899, 12, 30) + serial),
    };
    Day {
        year,
        month,
        day,
        weekday,
    }
}

/// A serial's clock: the seconds since day 0, and the hour, minute and second of its day.
struct Clock {
    seconds: i64,
    hour: i64,
    minute: i64,
    second: i64,
}

/// A date token (`d` to `dddd`, `m` to `mmmmm`, `yy`, `yyyy`) of `day`; `None` for an
/// era, or a Buddhist or Thai year (not measured).
fn date_part(low: &str, day: &Day, names: &crate::DateNames) -> Option<String> {
    let month = usize::try_from(day.month).unwrap_or(1).saturating_sub(1);
    let pick = |list: &[&str], i: usize| list.get(i).copied().unwrap_or("").to_owned();
    Some(match (low.chars().next()?, low.len()) {
        ('d', 1) => day.day.to_string(),
        ('d', 2) => format!("{:02}", day.day),
        ('d', 3) => pick(names.short_days, day.weekday),
        ('d', _) => pick(names.days, day.weekday),
        ('m', 1) => day.month.to_string(),
        ('m', 2) => format!("{:02}", day.month),
        ('m', 3) => pick(names.short_months, month),
        ('m', 5) => pick(names.months, month).chars().take(1).collect(),
        ('m', _) => pick(names.months, month),
        ('y', 1 | 2) => format!("{:02}", day.year % 100),
        ('y', _) => format!("{:04}", day.year),
        _ => return None,
    })
}

/// A time token (`h`, `hh`, `m`, `mm`, `s`, `ss`) of `clock`, the hour in twelve where an
/// AM/PM marker is written.
fn time_part(low: &str, clock: &Clock, twelve: bool) -> Option<String> {
    let value = match low.chars().next()? {
        'h' if twelve => match clock.hour % 12 {
            0 => 12,
            h => h,
        },
        'h' => clock.hour,
        'm' => clock.minute,
        's' => clock.second,
        _ => return None,
    };
    Some(if low.len() > 1 {
        format!("{value:02}")
    } else {
        value.to_string()
    })
}

/// What a date or time section writes, the serial rounded to its smallest unit; `None`
/// for a negative serial or a date past 9999-12-31 (Excel shows `####`).
fn moment(value: f64, section: &[Token], names: &crate::DateNames, locale: &Locale, date1904: bool) -> Option<String> {
    let last = if date1904 { LAST_SERIAL_1904 } else { LAST_SERIAL_1900 };
    if value < 0.0 {
        return None;
    }
    // sub-second digits: placeholders after a point that follows seconds
    let fraction_digits = section.iter().filter(|t| t.kind == TokenKind::Digit).count();
    let unit = 10f64.powi(i32::try_from(fraction_digits).unwrap_or(0));
    let ticks = (value * 86_400.0 * unit + 0.5).floor();
    let total_seconds = (ticks / unit).floor();
    #[allow(clippy::cast_possible_truncation)]
    let (sub, seconds) = ((ticks - total_seconds * unit) as i64, total_seconds as i64);
    let serial = seconds.div_euclid(86_400);
    let has_date = section.iter().any(|t| t.kind == TokenKind::Date);
    #[allow(clippy::cast_precision_loss)]
    if (has_date && serial as f64 > last) || value > last + 1.0 {
        return None;
    }
    let in_day = seconds.rem_euclid(86_400);
    let clock = Clock {
        seconds,
        hour: in_day / 3600,
        minute: in_day / 60 % 60,
        second: in_day % 60,
    };
    let twelve = section.iter().any(|t| t.kind == TokenKind::AmPm);
    let day = excel_day(serial, date1904);
    let mut out = String::new();
    let mut after_point = false;
    let mut sub_text = zero_padded(sub, fraction_digits);
    for token in section {
        let low = token.text.to_lowercase();
        match token.kind {
            TokenKind::Date => out.push_str(&date_part(&low, &day, names)?),
            TokenKind::Time => out.push_str(&time_part(&low, &clock, twelve)?),
            TokenKind::Elapsed => {
                let total = match low.chars().next() {
                    Some('h') => clock.seconds / 3600,
                    Some('m') => clock.seconds / 60,
                    _ => clock.seconds,
                };
                out.push_str(&zero_padded(total, low.len()));
            }
            TokenKind::AmPm => {
                let (am, pm) = token.text.split_once('/').unwrap_or(("AM", "PM"));
                out.push_str(if clock.hour >= 12 { pm } else { am });
            }
            TokenKind::Digit => {
                if after_point && !sub_text.is_empty() {
                    out.push(sub_text.remove(0));
                }
            }
            TokenKind::Literal if token.text == "." => {
                after_point = true;
                out.push(locale.decimal_separator);
            }
            _ => push_literal(&mut out, token),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::{cell_text, chosen_fraction, CellValue};
    use crate::EN_US;

    fn shown(value: CellValue<'_>, code: &str) -> Option<String> {
        cell_text(value, Some(code), &EN_US, false)
    }

    #[test]
    fn a_section_stated_empty_hides_the_number() {
        for value in [12.5, -3.0, 0.0] {
            assert_eq!(shown(CellValue::Number(value), ";;;").unwrap(), "");
        }
        assert_eq!(shown(CellValue::Number(-3.0), "0;;0").unwrap(), "");
        assert_eq!(shown(CellValue::Text("x"), ";;;").unwrap(), "");
        assert_eq!(shown(CellValue::Number(12.5), "").unwrap(), "12.5");
    }

    #[test]
    fn numbers_show_through_their_code_in_en_us() {
        assert_eq!(shown(CellValue::Number(1234.5), "#,##0.00").unwrap(), "1,234.50");
        assert_eq!(shown(CellValue::Number(2.5), "0").unwrap(), "3");
        assert_eq!(shown(CellValue::Number(-0.004), "0.00").unwrap(), "0.00");
        assert_eq!(shown(CellValue::Number(0.125), "0.0%").unwrap(), "12.5%");
        assert_eq!(
            shown(CellValue::Number(12_345_678_901_234.0), "General").unwrap(),
            "1.23457E+13"
        );
        assert_eq!(shown(CellValue::Number(0.0), "0;-0;\"zero\"").unwrap(), "zero");
        assert_eq!(
            shown(CellValue::Number(1.0), "\"$\"#,##0.00_);(\"$\"#,##0.00)").unwrap(),
            "$1.00 "
        );
    }

    #[test]
    fn other_values_show_as_excel_writes_them() {
        assert_eq!(shown(CellValue::Bool(true), "0.00").unwrap(), "TRUE");
        assert_eq!(shown(CellValue::Text("abc"), "0;-0;0;\"text:\"@").unwrap(), "text:abc");
        assert_eq!(shown(CellValue::Error("#N/A"), "@").unwrap(), "#N/A");
    }

    #[test]
    fn dates_follow_excels_calendar() {
        assert_eq!(shown(CellValue::Number(60.0), "yyyy-mm-dd").unwrap(), "1900-02-29");
        assert_eq!(shown(CellValue::Number(1.0), "dddd").unwrap(), "Sunday");
        assert_eq!(
            shown(CellValue::Number(46027.75), "d-mmm-yy h:mm AM/PM").unwrap(),
            "5-Jan-26 6:00 PM"
        );
        assert_eq!(
            cell_text(CellValue::Number(0.0), Some("yyyy-mm-dd dddd"), &EN_US, true).unwrap(),
            "1904-01-01 Friday"
        );
        assert!(shown(CellValue::Number(-1.0), "d-mmm-yy").is_none());
        assert!(shown(CellValue::Number(5000.0), "?/8").is_none());
    }

    /// Measured (round 72 R1b): Excel's fraction, not the nearest one; tenths written out.
    #[test]
    fn fractions_are_the_ones_excel_chooses() {
        let n = |value: f64, code: &str| shown(CellValue::Number(value), code);
        assert_eq!(n(0.604_519_675_9, "# ??/??").unwrap(), " 26/43");
        assert_eq!(n(0.4375, "# ?/?").unwrap(), " 4/9");
        assert_eq!(n(-0.5, "??/??").unwrap(), "- 1/2 ");
        assert_eq!(n(2.75, "?/10").unwrap(), "28/10");
        assert_eq!(n(1_073_741_824.5, "?/?").unwrap(), "1073741825/1");
        assert_eq!(n(123_456_789.123, "??/??").unwrap(), "987654313/8 ");
        assert!(n(2_147_483_647.0, "?/?").is_none());
    }

    /// As many places as a code has: past 19 the search goes no further, and the denominator's
    /// places are filled as any others.
    #[test]
    fn a_fraction_of_any_number_of_places_is_found() {
        for value in [3.3e-11, 7e-13, 1.2e-19, 1e-300, 1.0 / 3.0, 0.567, 1238.567] {
            let with = |places: usize| shown(CellValue::Number(value), &format!("?/{}", "?".repeat(places))).unwrap();
            let most = with(19);
            for places in [20, 21, 63, 64, 100, 200, 70_000] {
                let width = most.find('/').unwrap() + 1 + places;
                let spaces = " ".repeat(width - most.len());
                assert_eq!(with(places), format!("{most}{spaces}"), "{value} {places}");
            }
        }
        let one = |value: f64, places: usize| {
            let text = shown(CellValue::Number(value), &format!("?/{}", "?".repeat(places))).unwrap();
            text.trim_end().to_owned()
        };
        assert_eq!(one(3.3e-11, 64), "262144/7943757575757575");
        assert_eq!(one(7e-13, 64), "4096/5851428571428571");
        // the largest denominators of 18 and of 19 digits
        assert_eq!(one(1.2e-19, 18), "0/1");
        assert_eq!(one(1.2e-19, 19), "1/8333333333333332992");
        assert_eq!(one(1e-19, 20), "0/1");
    }

    /// The search ends without a limit of its own: at the first denominator a `u64` does not hold.
    #[test]
    fn the_search_for_a_fraction_ends_without_a_limit() {
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut seed: u64 = 7;
            for x in [
                3.3e-11,
                7e-13,
                5e-324,
                1e-300,
                1e-20,
                0.618_033_988_749_894_9,
                0.0,
                1e9 + 0.1,
            ] {
                assert!(chosen_fraction(x, u64::MAX).is_some());
            }
            for _ in 0..100_000 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let x = f64::from_bits(seed).abs();
                if x.is_finite() {
                    chosen_fraction(x, u64::MAX);
                }
            }
            done.send(()).unwrap();
        });
        let ended = wait.recv_timeout(std::time::Duration::from_secs(60));
        assert!(ended.is_ok(), "the search does not end");
    }

    #[test]
    fn a_denominator_written_with_more_digits_than_a_u64_holds_is_past_every_numerator() {
        let n = |value: f64| shown(CellValue::Number(value), &format!("# ?/1{}", "0".repeat(30)));
        assert!(n(0.5).is_none());
        assert_eq!(n(2.0).unwrap(), format!("2{}", " ".repeat(34)));
        assert_eq!(
            shown(CellValue::Number(0.0), "?/100000000000000000000").unwrap(),
            "0/100000000000000000000"
        );
    }

    /// Each comma of a run was followed to the run's end: 100,000 of them took 20 seconds.
    #[test]
    fn a_code_of_very_many_commas_is_read_once() {
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let code = |end: &str| format!("0{}{end}", ",".repeat(400_000));
            let written = [code(".0"), code("0.0")].map(|c| shown(CellValue::Number(1.5), &c));
            done.send(written).unwrap();
        });
        let written = wait.recv_timeout(std::time::Duration::from_secs(60));
        assert_eq!(written.unwrap(), [Some("0.0".into()), Some("01.5".into())]);
    }

    /// `format!` takes a width of at most 65,535.
    #[test]
    fn a_code_of_very_many_places_is_written() {
        let places = 70_000;
        let zeros = |n: usize| "0".repeat(n);
        let n = |value: f64, code: &str| shown(CellValue::Number(value), code).unwrap();
        assert_eq!(
            n(1200.0, &format!("0.0E+{}", zeros(places))),
            format!("1.2E+{}3", zeros(places - 1))
        );
        assert_eq!(
            n(0.5, &format!("[{}]", "h".repeat(places))),
            format!("{}12", zeros(places - 2))
        );
        assert_eq!(
            n(0.0, &format!("ss.{}", zeros(places))),
            format!("00.{}", zeros(places))
        );
        assert_eq!(
            n(1.5, &format!("0.{}", zeros(places))),
            format!("1.5{}", zeros(places - 1))
        );
        let chart = |code: &str| crate::format_number(1200.0, Some(code), &EN_US, false);
        assert_eq!(
            chart(&format!("0.0E+{}", zeros(places))),
            format!("1.2E+{}3", zeros(places - 1))
        );
        assert_eq!(
            chart(&format!("0.{}", zeros(places))),
            format!("1200.{}", zeros(places))
        );
    }
}
