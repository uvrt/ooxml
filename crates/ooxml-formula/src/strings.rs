//! Owns: the functions that cut, find, change and join text, and `VALUE`.
//!
//! **Characters.** `LEFT` and `RIGHT` count a character outside the first 65,536 (an emoji) as
//! one. The others count it as two, or as one in a workbook that says so (Excel's compatibility
//! version), and may cut it in half: text with one is not calculated there.
//!
//! Must not: change the case of a letter, or take two characters for one, that Excel was not
//! measured to; or write a number by a format (`formatted`).

use crate::arrays::View;
use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::{number, truth, Outcome};
use crate::lookup::{self, argument};
use crate::number::counting;
use crate::text::{self, MAX_TEXT};
use crate::value::{ExcelError, Fault, Value};
use std::sync::Arc;

const VALUE: Fault = Fault::Error(ExcelError::Value);
/// Past it a count is `#VALUE!`.
const LARGEST: f64 = 2_147_483_647.0;

/// The values of a function's arguments, one left out a blank: all of them before an error of one.
pub(crate) fn values<const N: usize>(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<[Value; N], Halt> {
    let mut values = [const { Value::Blank }; N];
    for (value, operand) in values.iter_mut().zip(arguments) {
        *value = reader.value(operand)?;
    }
    Ok(values)
}

fn give(text: impl Into<Arc<str>>) -> Result<Operand, Halt> {
    Ok(Operand::Value(Value::Text(text.into())))
}

/// A text that may be longer than a cell's: `#VALUE!` then.
fn give_short(text: String) -> Result<Operand, Halt> {
    if text::past(&text) {
        return Err(VALUE.into());
    }
    give(text)
}

#[allow(clippy::cast_precision_loss)] // a cell's text
fn count(count: usize) -> Operand {
    Operand::Value(Value::Number(count as f64))
}

/// A whole number of characters, at least `least`, from one already cut.
fn characters(n: f64, least: f64) -> Result<usize, Fault> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped
    let whole = n.clamp(0.0, LARGEST) as usize;
    if n < least {
        Err(VALUE)
    } else {
        Ok(whole)
    }
}

/// The same, `#VALUE!` where it is large: measured to 99 and from 1,000,000.
fn few(n: f64, least: f64) -> Result<usize, Fault> {
    match characters(n, least)? {
        count if count >= 1_000_000 => Err(VALUE),
        count if count > MAX_TEXT => Err(Fault::Unmeasured("character_count")),
        count => Ok(count),
    }
}

/// Text whose characters every function counts alike.
fn plain(text: &str) -> Result<(), Fault> {
    if text.chars().any(|c| c > '\u{FFFF}') {
        return Err(Fault::Unmeasured("emoji"));
    }
    Ok(())
}

/// The text after its first `count` characters, and those.
fn split(text: &str, count: usize) -> (&str, &str) {
    let at = if text.is_ascii() {
        count.min(text.len())
    } else {
        text.char_indices().nth(count).map_or(text.len(), |(at, _)| at)
    };
    text.split_at_checked(at).unwrap_or((text, ""))
}

/// `LEFT`, and `RIGHT` for the `last`.
pub(crate) fn end(reader: &mut dyn Reader, arguments: &[Operand], last: bool) -> Result<Operand, Halt> {
    let [text, wanted] = values(reader, arguments)?;
    let text = text::of(&text, reader.setup().en_us)?;
    let wanted = if arguments.len() > 1 { number(&wanted)? } else { 1.0 };
    let wanted = if wanted < 0.0 {
        wanted
    } else {
        counting(wanted)?.floor()
    };
    let wanted = characters(wanted, 0.0)?;
    if last {
        let all = text.chars().count();
        give(split(&text, all.saturating_sub(wanted)).1)
    } else {
        give(split(&text, wanted).0)
    }
}

/// `MID`: its numbers cut, however near the next.
pub(crate) fn middle(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let [text, start, wanted] = values(reader, arguments)?;
    let text = text::of(&text, reader.setup().en_us)?;
    let (start, wanted) = (number(&start)?, number(&wanted)?);
    if start.max(wanted) > LARGEST {
        return Err(VALUE.into());
    }
    let (start, wanted) = (characters(start, 1.0)?, characters(wanted, 0.0)?);
    plain(&text)?;
    give(split(split(&text, start - 1).1, wanted).0)
}

pub(crate) fn length(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let [text] = values(reader, arguments)?;
    let text = text::of(&text, reader.setup().en_us)?;
    plain(&text)?;
    Ok(count(text.chars().count()))
}

/// `TRIM`: spaces alone, one left between words.
pub(crate) fn trim(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let [text] = values(reader, arguments)?;
    let text = text::of(&text, reader.setup().en_us)?;
    let words: Vec<&str> = text.split(' ').filter(|word| !word.is_empty()).collect();
    give(words.join(" "))
}

/// A letter as `UPPER` or `LOWER` has it: of ASCII, Latin-1 and Latin Extended-A, each measured.
fn cased(c: char, up: bool) -> Result<char, Fault> {
    let one = |mut cased: Box<dyn Iterator<Item = char>>| cased.next().filter(|_| cased.next().is_none());
    let (upper, lower) = (one(Box::new(c.to_uppercase())), one(Box::new(c.to_lowercase())));
    Ok(match c {
        'ß' | 'ĸ' | 'ŉ' | 'ſ' => c,
        'İ' if !up => 'i',
        '\0'..='\u{7F}' | 'À'..='ž' | 'ª' | 'º' => if up { upper } else { lower }.unwrap_or(c),
        _ if upper == Some(c) && lower == Some(c) => c,
        _ => return Err(Fault::Unmeasured("letter_case")),
    })
}

pub(crate) fn case(reader: &mut dyn Reader, arguments: &[Operand], up: bool) -> Result<Operand, Halt> {
    let [text] = values(reader, arguments)?;
    let text = text::of(&text, reader.setup().en_us)?;
    let text = text.chars().map(|c| cased(c, up)).collect::<Result<String, Fault>>();
    give(text?)
}

/// `PROPER`: a letter after a letter small, any other a capital; of a letter without case the
/// next is small too.
pub(crate) fn proper(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let [text] = values(reader, arguments)?;
    let text = text::of(&text, reader.setup().en_us)?;
    let mut within = false;
    let proper = text.chars().map(|c| {
        let small = cased(c, false)?;
        let first = c.is_alphabetic() && !within;
        within = c.is_alphabetic();
        if first {
            cased(small, true)
        } else {
            Ok(small)
        }
    });
    give(proper.collect::<Result<String, Fault>>()?)
}

/// `FIND`, and `SEARCH` with `patterns` and case aside.
pub(crate) fn find(reader: &mut dyn Reader, arguments: &[Operand], patterns: bool) -> Result<Operand, Halt> {
    let [wanted, text, start] = values(reader, arguments)?;
    let en_us = reader.setup().en_us;
    let (wanted, text) = (text::of(&wanted, en_us)?, text::of(&text, en_us)?);
    let start = if arguments.len() > 2 {
        characters(counting(number(&start)?)?.floor(), 1.0)?
    } else {
        1
    };
    plain(&text)?;
    let (before, rest) = split(&text, start - 1);
    if before.chars().count() < start - 1 || (patterns && rest.is_empty()) {
        return Err(VALUE.into());
    }
    let found = if patterns {
        search(reader, &wanted, rest)?
    } else {
        rest.find(&*wanted)
            .and_then(|at| rest.get(..at))
            .map(|before| before.chars().count())
    };
    Ok(count(found.ok_or(VALUE)? + start))
}

/// How many characters come before the first place where `text` goes on like `pattern`.
fn search(reader: &mut dyn Reader, pattern: &str, text: &str) -> Result<Option<usize>, Halt> {
    if pattern.is_ascii() && text.is_ascii() && !pattern.contains(['*', '?', '~']) {
        return Ok(text.to_ascii_lowercase().find(&pattern.to_ascii_lowercase()));
    }
    // a `~` with nothing after it says nothing
    let marks = pattern.len() - pattern.trim_end_matches('~').len();
    let pattern = if marks % 2 == 1 {
        pattern.strip_suffix('~').unwrap_or(pattern)
    } else {
        pattern
    };
    let pattern = format!("{pattern}*");
    for (at, (from, _)) in text.char_indices().enumerate() {
        if reader.like(&pattern, text.get(from..).unwrap_or_default())? {
            return Ok(Some(at));
        }
    }
    Ok(None)
}

/// `SUBSTITUTE`: each place in turn, or the one asked for, counted from every character on.
pub(crate) fn substitute(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let [text, old, new, which] = values(reader, arguments)?;
    let en_us = reader.setup().en_us;
    let (text, old, new) = (text::of(&text, en_us)?, text::of(&old, en_us)?, text::of(&new, en_us)?);
    let which = match which {
        _ if arguments.len() < 4 => None,
        Value::Bool(_) => return Err(VALUE.into()),
        which => Some(few(counting(number(&which)?)?.floor(), 1.0)?),
    };
    if old.is_empty() {
        return give(text);
    }
    let Some(which) = which else {
        let places = text.matches(&*old).count();
        reader.room((text.len() + places * new.len()).min(MAX_TEXT * 4))?;
        if places * new.len() > MAX_TEXT * 4 {
            return Err(VALUE.into());
        }
        return give_short(text.replace(&*old, &new));
    };
    let mut places = text
        .char_indices()
        .filter(|(at, _)| text.get(*at..).is_some_and(|t| t.starts_with(&*old)));
    match places.nth(which - 1) {
        None => give(Arc::clone(&text)),
        Some((at, _)) => {
            let (before, rest) = text.split_at_checked(at).unwrap_or((&text, ""));
            give_short([before, &new, rest.get(old.len()..).unwrap_or_default()].concat())
        }
    }
}

pub(crate) fn replace(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let [text, start, wanted, new] = values(reader, arguments)?;
    let en_us = reader.setup().en_us;
    let text = text::of(&text, en_us)?;
    let (start, wanted) = (number(&start)?, number(&wanted)?);
    let new = text::of(&new, en_us)?;
    let wanted = if wanted < 0.0 {
        wanted
    } else {
        counting(wanted)?.floor()
    };
    let (start, wanted) = (few(counting(start)?.floor(), 1.0)?, few(wanted, 0.0)?);
    plain(&text)?;
    let (before, rest) = split(&text, start - 1);
    give_short([before, &new, split(rest, wanted).1].concat())
}

/// `REPT`: its number cut, however near the next.
pub(crate) fn repeat(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let [text, times] = values(reader, arguments)?;
    let text = text::of(&text, reader.setup().en_us)?;
    let times = number(&times)?;
    if times > LARGEST {
        return Err(VALUE.into());
    }
    let times = characters(times, 0.0)?;
    if lookup::too_long(&text) {
        return Err(Fault::Unmeasured("text_length").into()); // `#VALUE!` for the longest
    }
    if text.encode_utf16().count().saturating_mul(times) > MAX_TEXT {
        return Err(VALUE.into());
    }
    if text.is_empty() {
        return give(text);
    }
    give(text.repeat(times))
}

pub(crate) fn exact(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let [one, other] = values(reader, arguments)?;
    let en_us = reader.setup().en_us;
    let same = text::of(&one, en_us)? == text::of(&other, en_us)?;
    Ok(Operand::Value(Value::Bool(same)))
}

/// `CONCATENATE`: one value of each argument, as `&` joins them.
pub(crate) fn concatenate(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let mut parts = Vec::with_capacity(arguments.len());
    for argument in arguments {
        parts.push(reader.value(argument)?);
    }
    let mut text = String::new();
    for part in &parts {
        text::push(&mut text, part, reader.setup().en_us)?;
        if text::past(&text) {
            return Err(Fault::Unmeasured("text_length").into());
        }
    }
    give(text)
}

/// The elements of `arguments` by row and column, all calculated; their first error, an
/// argument's own before a cell's.
fn listed<'a>(reader: &mut dyn Reader, arguments: &'a [Operand]) -> Result<(Vec<View<'a>>, Option<ExcelError>), Halt> {
    let (mut views, mut own, mut inside) = (Vec::with_capacity(arguments.len()), None, None);
    for argument in arguments {
        let view = reader.view(argument)?;
        reader.elements(view.held() as usize * view.size().columns as usize)?;
        let error = view.error();
        let first = match argument {
            Operand::Area(_) | Operand::Array(_) | Operand::Cell(_) => &mut inside,
            Operand::Value(_) | Operand::Missing => &mut own,
        };
        *first = first.or(error);
        views.push(view);
    }
    Ok((views, own.or(inside)))
}

/// `CONCAT`: every value of its arguments.
pub(crate) fn concat(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let (views, error) = listed(reader, arguments)?;
    joined(reader, &views, error, None)
}

/// `TEXTJOIN`: a mark between them, of a range each in turn; empty ones passed over, or not.
pub(crate) fn text_join(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let (marks, parts) = arguments.split_at_checked(1).unwrap_or((arguments, &[]));
    let skips = argument(parts, 0);
    let skip = reader.value(skips)?;
    let (marks, mark_error) = listed(reader, marks)?;
    let (views, error) = listed(reader, parts.get(1..).unwrap_or_default())?;
    if let Some(error) = mark_error {
        return Err(Fault::Error(error).into());
    }
    let skip = matches!(skips, Operand::Missing) || truth(&skip)?;
    joined(reader, &views, error, marks.first().map(|marks| (marks, skip)))
}

fn joined(
    reader: &mut dyn Reader,
    views: &[View<'_>],
    error: Option<ExcelError>,
    between: Option<(&View<'_>, bool)>,
) -> Result<Operand, Halt> {
    if let Some(error) = error {
        return Err(Fault::Error(error).into());
    }
    let en_us = reader.setup().en_us;
    let (mut text, mut count) = (String::new(), 0_u32);
    for view in views {
        let size = view.size();
        // the rows after those a range holds are blank
        let blank_after = matches!(view, View::Range { .. }) && between.is_none_or(|(_, skip)| skip);
        let rows = if blank_after { view.held() } else { size.rows };
        for (row, column) in (0..rows).flat_map(|row| (0..size.columns).map(move |column| (row, column))) {
            if (row * size.columns + column) % 64 == 0 {
                reader.elements(64)?;
            }
            let part = text::of(&view.get(row, column), en_us)?;
            if let Some((marks, skip)) = between {
                if part.is_empty() && skip {
                    continue;
                }
                if count > 0 {
                    let (size, at) = (marks.size(), count - 1);
                    let place = (at / size.columns % size.rows, at % size.columns);
                    text::push(&mut text, &marks.get(place.0, place.1), en_us)?;
                }
                count += 1;
            }
            text.push_str(&part);
            if text::past(&text) {
                return Err(VALUE.into());
            }
        }
    }
    give(text)
}

/// `VALUE`: a number, or one a text spells.
pub(crate) fn value(value: &Value) -> Outcome {
    match value {
        Value::Bool(_) => Err(VALUE),
        value => Ok(Value::Number(number(value)?)),
    }
}
