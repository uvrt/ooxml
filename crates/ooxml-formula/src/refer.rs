//! Owns: what a text stands for as a reference (`INDIRECT`, in both notations; a name or a table
//! in it is the host's, [`crate::Cells::written`]), and the references a formula makes of others:
//! `OFFSET` and `:` between two operands. A reference made here is read as one the formula
//! names itself: nothing of it is before its value is needed.
//!
//! Must not: read a cell but an argument, or say the text in a cause: it may come from a cell.

use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::{area, number, truth};
use crate::grid::{column_of, MAX_COLUMN, MAX_ROW};
use crate::lookup::whole;
use crate::parse;
use crate::value::{Area, Cell, ExcelError, Fault, Reason, Value};

/// The most characters `INDIRECT` takes (UTF-16 units, spaces after the reference too).
const MOST_CHARACTERS: usize = 255;

const REFERENCE: Fault = Fault::Error(ExcelError::Reference);
/// A text Excel was not measured with, or takes in a way of its own.
const TEXT: Fault = Fault::Unmeasured("reference_text");
/// Excel makes many references of an array, each a value of its own.
const ARRAY: Fault = Fault::Unmeasured("array_argument");

/// A corner as written: a cell, or a whole column or row.
#[derive(Clone, Copy)]
struct Corner {
    row: Option<u32>,
    column: Option<u32>,
}

/// An argument's value, its error the function's.
fn value(reader: &mut dyn Reader, operand: &Operand) -> Result<Value, Halt> {
    if matches!(operand, Operand::Array(_)) {
        return Err(ARRAY.into());
    }
    match reader.value(operand)? {
        Value::Error(error) => Err(Fault::Error(error).into()),
        value => Ok(value),
    }
}

/// `INDIRECT`: the reference a text spells, `#REF!` where it spells none.
pub(crate) fn indirect(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let text = value(reader, arguments.first().unwrap_or(&Operand::Missing))?;
    let a1 = match arguments.get(1) {
        Some(style) => truth(&value(reader, style)?)?,
        None => true,
    };
    let Value::Text(text) = text else {
        return Err(REFERENCE.into()); // a number's digits spell none, nor does TRUE
    };
    if reader.withholds(&text) {
        return Err(reader.refuse(Reason::Withheld, ""));
    }
    if text.encode_utf16().count() > MOST_CHARACTERS {
        return Err(Fault::Error(ExcelError::Value).into());
    }
    Ok(Operand::Area(spelled(reader, &text, a1)?))
}

fn refused(reader: &dyn Reader, reason: Reason) -> Halt {
    reader.refuse(reason, if reason == Reason::Withheld { "" } else { "INDIRECT" })
}

fn spelled(reader: &dyn Reader, text: &str, a1: bool) -> Result<Area, Halt> {
    let text = text.trim_end_matches(' ');
    let (prefix, written) = prefixed(text);
    let body = match prefix {
        Some(_) => written.trim_start_matches(' '),
        None => written,
    };
    if prefix.is_some_and(|prefix| prefix.contains('[')) {
        return Err(refused(reader, Reason::Unsupported)); // another workbook's
    }
    let table = |part: &str| {
        let word = part.trim_start_matches(' ').split_once('[');
        word.is_some_and(|(word, _)| relative(word, reader.at()).is_none())
    };
    if body.split(':').any(table) {
        // a sheet before it has to be one, whichever (measured)
        prefix.map(|prefix| sheet(reader, prefix)).transpose()?;
        return host(reader, body, body.len() < written.len());
    }
    if body.contains("..") {
        return Err(TEXT.into()); // Excel takes it for `:`
    }
    let mut parts = body.split(':').map(|part| {
        let part = part.trim_matches(' ');
        if a1 {
            corner(part)
        } else {
            relative(part, reader.at())
        }
    });
    let (first, second, more) = (parts.next().flatten(), parts.next(), parts.next());
    let corners = match (first, second, more) {
        // in A1 notation a whole column or row is written twice
        (Some(one), None, _) if !a1 || (one.row.is_some() && one.column.is_some()) => Some((one, one)),
        (Some(first), Some(Some(last)), None) => Some((first, last)),
        _ => None,
    };
    let sheet = match prefix {
        Some(prefix) => sheet(reader, prefix)?,
        None => reader.at().sheet,
    };
    let Some((first, last)) = corners else {
        return name(reader, text, body, body.len() < written.len());
    };
    if first.row.is_some() != last.row.is_some() || first.column.is_some() != last.column.is_some() {
        return Err(if a1 { REFERENCE } else { TEXT }.into());
    }
    let on = |corner: Corner, row, column| Cell {
        sheet,
        row: corner.row.unwrap_or(row),
        column: corner.column.unwrap_or(column),
    };
    Ok(parse::area(on(first, 1, 1), on(last, MAX_ROW, MAX_COLUMN)))
}

/// The sheet's name before the `!`, with its quotes, and the rest: a `!` in a table's column is
/// none (`Sales[a!b]`).
fn prefixed(text: &str) -> (Option<&str>, &str) {
    let mut quotes = 0;
    let word = text.trim_start_matches('[').len() == text.len();
    let end = text.find(|c| {
        quotes += usize::from(c == '\'');
        matches!(c, '!' | '[') && (c == '!' || word) && (!text.starts_with('\'') || quotes % 2 == 0)
    });
    match end
        .filter(|end| text.get(*end..).is_some_and(|rest| rest.starts_with('!')))
        .and_then(|end| Some((text.get(..end)?, text.get(end + 1..)?)))
    {
        Some((prefix, body)) => (Some(prefix), body),
        None => (None, text),
    }
}

fn sheet(reader: &dyn Reader, prefix: &str) -> Result<u32, Halt> {
    let inside = prefix.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\''));
    let quoted = inside.is_some();
    // a quote in it is written twice; `Jan:Mar` is no one sheet
    if inside.map_or(prefix.contains(':'), |inside| inside.replace("''", "").contains('\'')) {
        return Err(REFERENCE.into());
    }
    let bare = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    match reader.sheet(prefix) {
        Ok(sheet) if quoted || prefix.chars().all(bare) => Ok(sheet),
        Ok(_) if prefix.is_ascii() => Err(REFERENCE.into()), // it has to be quoted
        Ok(_) => Err(TEXT.into()),
        // a workbook's own name (`Book.xlsx!Rate`)
        Err(Reason::Reference) if prefix.to_ascii_lowercase().contains(".xls") => {
            Err(refused(reader, Reason::Unsupported))
        }
        Err(Reason::Reference) => Err(REFERENCE.into()),
        Err(reason) => Err(refused(reader, reason)),
    }
}

/// The cells of the name `body`, `text` with its sheet; `spaced`: spaces come before it.
fn name(reader: &dyn Reader, text: &str, body: &str, spaced: bool) -> Result<Area, Halt> {
    let part = |c: char| c.is_alphanumeric() || "_.\\?".contains(c) || u32::from(c) >= 0xA1;
    let named = body.starts_with(|c: char| part(c) && !c.is_ascii_digit()) && body.chars().all(part);
    if !named {
        return Err(REFERENCE.into());
    }
    host(reader, text, spaced)
}

/// The cells of the name or table `text`, which are the host's.
fn host(reader: &dyn Reader, text: &str, spaced: bool) -> Result<Area, Halt> {
    if spaced {
        return Err(TEXT.into());
    }
    match reader.written(text) {
        Ok(found) => found.ok_or(REFERENCE.into()),
        Err(reason) => Err(refused(reader, reason)),
    }
}

/// The number `digits` are, from 1 to `last`.
fn place(digits: &str, last: u32) -> Option<u32> {
    let all = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    let place = all.then(|| digits.parse().ok()).flatten()?;
    (1..=last).contains(&place).then_some(place)
}

/// `$C$2`, `C`, `$3`.
fn corner(text: &str) -> Option<Corner> {
    let text = text.strip_prefix('$').unwrap_or(text);
    let letters = text.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (name, row) = text.split_at(letters);
    if letters == 0 {
        let row = Some(place(row, MAX_ROW)?);
        return Some(Corner { row, column: None });
    }
    let column = (letters <= 3).then(|| column_of(name.chars()))?;
    let row = match row {
        "" => None,
        row => Some(place(row.strip_prefix('$').unwrap_or(row), MAX_ROW)?),
    };
    let column = Some(column).filter(|column| *column <= MAX_COLUMN)?;
    Some(Corner {
        row,
        column: Some(column),
    })
}

/// `R2C3`, `R[-1]C`, `C[2]` for a formula at `at`.
fn relative(text: &str, at: Cell) -> Option<Corner> {
    let (row, rest) = axis(text, ['R', 'r'], at.row, MAX_ROW)?;
    let (column, rest) = axis(rest, ['C', 'c'], at.column, MAX_COLUMN)?;
    (rest.is_empty() && (row.is_some() || column.is_some())).then_some(Corner { row, column })
}

/// The row or column at the start of `text`, and what follows it: past the grid's edge it goes
/// on at the other one.
fn axis(text: &str, letter: [char; 2], at: u32, last: u32) -> Option<(Option<u32>, &str)> {
    let Some(rest) = text.strip_prefix(letter) else {
        return Some((None, text));
    };
    let Some(offset) = rest.strip_prefix('[') else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (digits, after) = rest.split_at(digits);
        return Some(match digits {
            "" => (Some(at), rest),
            digits => (Some(place(digits, last)?), after),
        });
    };
    let (offset, after) = offset.split_once(']')?;
    let away = match offset.strip_prefix(['+', '-']).unwrap_or(offset) {
        "" if offset.is_empty() => 0,
        digits if digits.trim_start_matches('0').is_empty() && !digits.is_empty() => 0,
        digits => place(digits, last - 1)?,
    };
    let back = offset.starts_with('-') && away > 0;
    let from = at - 1 + if back { last - away } else { away };
    Some((Some(from % last + 1), after))
}

/// `OFFSET`: a range as far from another, and as high and wide as said. Every argument's error
/// comes before a place off the sheet.
pub(crate) fn offset(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let base = referred(arguments.first().unwrap_or(&Operand::Missing))?;
    let mut numbers = [None; 4];
    for (found, operand) in numbers.iter_mut().zip(arguments.iter().skip(1)) {
        let read = number(&value(reader, operand)?)?;
        *found = (!matches!(operand, Operand::Missing)).then_some(read);
    }
    let [down, right, high, wide] = numbers;
    let rows = along(base.first.row, base.last.row, (down, high), MAX_ROW)?;
    let columns = along(base.first.column, base.last.column, (right, wide), MAX_COLUMN)?;
    let sheet = base.first.sheet;
    let on = |row, column| Cell { sheet, row, column };
    Ok(Operand::Area(Area {
        first: on(rows.0, columns.0),
        last: on(rows.1, columns.1),
    }))
}

/// The first and last row or column `away` from those of the base, and `size` of them: from the
/// first one up or left where that is negative. Decimals are cut off, but the sign is the
/// number's own: -0.5 is one more down (measured).
fn along(first: u32, last: u32, (away, size): (Option<f64>, Option<f64>), most: u32) -> Result<(u32, u32), Fault> {
    let from = f64::from(first) + away.unwrap_or(0.0).trunc();
    let to = match size {
        None => from + f64::from(last - first),
        Some(size) if size < 0.0 => from + size.trunc() + 1.0,
        Some(size) if size < 1.0 => return Err(REFERENCE),
        Some(size) => from + size.trunc() - 1.0,
    };
    let on = |at: f64| whole(at).filter(|at| (1..=most).contains(at)).ok_or(REFERENCE);
    Ok((on(from.min(to))?, on(from.max(to))?))
}

/// The smallest range that holds both operands of `:`, the left one's error first.
pub(crate) fn between(first: &Operand, last: &Operand) -> Result<Area, Fault> {
    let (one, other) = (referred(first)?, referred(last)?);
    if one.first.sheet != other.first.sheet {
        return Err(Fault::Error(ExcelError::Value));
    }
    let (from, to) = (parse::area(one.first, other.first), parse::area(one.last, other.last));
    Ok(Area {
        first: from.first,
        last: to.last,
    })
}

fn referred(operand: &Operand) -> Result<Area, Fault> {
    if matches!(operand, Operand::Array(_)) {
        return Err(ARRAY);
    }
    area(operand)?.ok_or(Fault::Unmeasured("argument"))
}
