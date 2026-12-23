//! Owns: `MATCH`, `VLOOKUP`, `HLOOKUP` and `INDEX`: a value found in one row or column of a
//! range, and what stands at the place found.
//!
//! Must not: find a value otherwise than Excel was measured to: in a range that is out of
//! order and holds blanks or several kinds of value, nothing is found but not calculated.

use crate::columns::{at_line, kind, line, Key, Want};
use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::{area, number, range, truth};
use crate::number::counting;
use crate::text;
use crate::value::{Area, Cell, ExcelError, Fault, Value};
use std::cmp::Ordering;

/// The most characters (UTF-16 units) of a text looked for.
const MAX_WANTED: usize = 255;
/// Below it, a column number is `#REF!` rather than `#VALUE!`.
const LEAST_COLUMN: f64 = -2_147_483_648.0;

const VALUE: Halt = Halt::Fault(Fault::Error(ExcelError::Value));
const REFERENCE: Halt = Halt::Fault(Fault::Error(ExcelError::Reference));
const NOT_FOUND: Halt = Halt::Fault(Fault::Error(ExcelError::NotAvailable));

/// How a value is looked for.
#[derive(Clone, Copy, PartialEq)]
enum Search {
    Exact,
    /// The last that is not more, the range going up.
    Up,
    /// The last before the first that is less, the range going down.
    Down,
}

/// Whether a text is longer than a criterion or a value looked for may be.
pub(crate) fn too_long(text: &str) -> bool {
    text.len() > MAX_WANTED && text.encode_utf16().count() > MAX_WANTED
}

/// The value a lookup looks for, a blank as 0.
fn wanted(reader: &mut dyn Reader, operand: &Operand) -> Result<Value, Halt> {
    match reader.value(operand)? {
        Value::Error(e) => Err(Fault::Error(e).into()),
        Value::Text(t) if too_long(&t) => Err(VALUE),
        Value::Blank => Ok(Value::Number(0.0)),
        value => Ok(value),
    }
}

pub(crate) fn argument(arguments: &[Operand], index: usize) -> &Operand {
    arguments.get(index).unwrap_or(&Operand::Missing)
}

fn counted(reader: &mut dyn Reader, operand: &Operand) -> Result<f64, Halt> {
    Ok(number(&reader.value(operand)?)?)
}

pub(crate) fn matched(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let wanted = wanted(reader, argument(arguments, 0))?;
    let found = area(argument(arguments, 1))?;
    let how = match arguments.get(2) {
        None => 1.0,
        Some(how) => counted(reader, how)?,
    };
    let area = found.ok_or(NOT_FOUND)?;
    if area.first.row != area.last.row && area.first.column != area.last.column {
        return Err(NOT_FOUND);
    }
    let search = match how {
        0.0 => Search::Exact,
        how if how > 0.0 => Search::Up,
        _ => Search::Down,
    };
    let line = find(reader, &wanted, &area, search)?.ok_or(NOT_FOUND)?;
    Ok(Operand::Value(Value::Number(f64::from(line) + 1.0)))
}

/// `VLOOKUP`, and `HLOOKUP` `across`.  Its result is a value, no reference.
pub(crate) fn table(reader: &mut dyn Reader, arguments: &[Operand], across: bool) -> Result<Operand, Halt> {
    let wanted = wanted(reader, argument(arguments, 0))?;
    let found = area(argument(arguments, 1))?;
    let place = counted(reader, argument(arguments, 2))?;
    let near = match arguments.get(3) {
        None => true,
        Some(near) => match reader.value(near)? {
            Value::Text(t) if text::logical(&t).is_none() && t.chars().any(char::is_numeric) => {
                return Err(Fault::Unmeasured("text_number").into())
            }
            near => truth(&near)?,
        },
    };
    let table = found.ok_or(NOT_FOUND)?;
    let mut keys = table;
    if across {
        keys.last.row = table.first.row;
    } else {
        keys.last.column = table.first.column;
    }
    let search = if near { Search::Up } else { Search::Exact };
    let line = find(reader, &wanted, &keys, search)?.ok_or(NOT_FOUND)?;
    let place = counting(place)?.floor();
    let width = if across {
        table.last.row - table.first.row
    } else {
        table.last.column - table.first.column
    };
    if (LEAST_COLUMN..1.0).contains(&place) {
        return Err(VALUE);
    }
    let offset = whole(place - 1.0).filter(|offset| *offset <= width).ok_or(REFERENCE)?;
    let at = if across {
        Cell {
            row: table.first.row + offset,
            column: table.first.column + line,
            ..table.first
        }
    } else {
        Cell {
            row: table.first.row + line,
            column: table.first.column + offset,
            ..table.first
        }
    };
    Ok(Operand::Value(reader.cell(at)?))
}

/// A whole number that may be a row or column.
fn whole(value: f64) -> Option<u32> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // checked
    (0.0..=f64::from(u32::MAX)).contains(&value).then_some(value as u32)
}

/// `INDEX`: a reference, to a row or column whole for 0.
pub(crate) fn index(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let area = range(argument(arguments, 0))?;
    let mut places = [None; 3];
    for (slot, operand) in places.iter_mut().zip(arguments.iter().skip(1)) {
        *slot = Some(counting(counted(reader, operand)?)?.floor());
    }
    let [first, second, number] = places;
    let first = first.unwrap_or(0.0);
    let rows = area.last.row - area.first.row;
    let columns = area.last.column - area.first.column;
    let (row, column) = match second {
        Some(second) => (first, second),
        None if rows == 0 => (0.0, first),
        None => (first, 0.0),
    };
    if row < 0.0 || column < 0.0 || number.is_some_and(|n| n < 1.0) {
        return Err(VALUE);
    }
    let one_missing = second.is_none() && rows > 0 && columns > 0;
    if one_missing || number.is_some_and(|n| n > 1.0) {
        return Err(REFERENCE);
    }
    let mut found = area;
    if row > 0.0 {
        let offset = whole(row - 1.0).filter(|offset| *offset <= rows).ok_or(REFERENCE)?;
        found.first.row = area.first.row + offset;
        found.last.row = found.first.row;
    }
    if column > 0.0 {
        let offset = whole(column - 1.0)
            .filter(|offset| *offset <= columns)
            .ok_or(REFERENCE)?;
        found.first.column = area.first.column + offset;
        found.last.column = found.first.column;
    }
    Ok(Operand::Area(found))
}

/// The line of one row or column that holds `wanted`; values of another kind, blanks and
/// errors are passed over.
fn find(reader: &mut dyn Reader, wanted: &Value, area: &Area, search: Search) -> Result<Option<u32>, Halt> {
    let last = line(area, area.last);
    let Some(kind) = kind(wanted) else { return Ok(None) };
    if search == Search::Exact {
        return match (wanted, Key::of(wanted, reader.setup().en_us)) {
            (Value::Text(t), Some(key)) if !text::strange(t) && !t.contains(['*', '?', '~']) => {
                exact(reader, wanted, &key, area, last)
            }
            (Value::Text(t), _) => like(reader, t, area),
            (_, Some(key)) => exact(reader, wanted, &key, area, last),
            (_, None) => Ok(None),
        };
    }
    let column = reader.column(area, Want::Order)?;
    let (lines, in_order) = column.ordered(kind, last);
    let mut compared = |line: u32| Ok::<_, Halt>(text::ordered(&reader.cell(at_line(area, line))?, wanted)?);
    if search == Search::Down {
        let mut best = None;
        for line in lines {
            match compared(*line)? {
                Ordering::Less => break,
                Ordering::Equal => return Ok(Some(*line)),
                Ordering::Greater => best = Some(*line),
            }
        }
        return Ok(best);
    }
    if !in_order && lines.len() <= last as usize {
        return Err(Fault::Unmeasured("lookup_order").into());
    }
    // halves as Excel does, which shows where the values are out of order
    let (mut from, mut to, mut best) = (0, lines.len(), None);
    while from < to {
        let middle = (from + to - 1) / 2;
        let Some(line) = lines.get(middle) else { break };
        match compared(*line)? {
            Ordering::Greater => to = middle,
            Ordering::Less => (from, best) = (middle + 1, Some(*line)),
            Ordering::Equal => {
                best = Some(*line);
                for line in lines.iter().skip(middle + 1) {
                    if compared(*line)?.is_ne() {
                        break;
                    }
                    best = Some(*line);
                }
                break;
            }
        }
    }
    Ok(best)
}

/// The first line equal to `wanted`: a number to the bit, text case aside.
fn exact(reader: &mut dyn Reader, wanted: &Value, key: &Key, area: &Area, last: u32) -> Result<Option<u32>, Halt> {
    let column = reader.column(area, Want::Keys)?;
    let mut found = None;
    for line in column.lines(key, last) {
        let value = reader.cell(at_line(area, line))?;
        if kind(&value) == kind(wanted) && text::same(&value, wanted)? {
            found = Some(line);
            break;
        }
    }
    if matches!(key, Key::Text(_)) && !column.sure(key, found.unwrap_or(last)) {
        return Err(Fault::Unmeasured("text_compare").into());
    }
    Ok(found)
}

/// The first text like a pattern.
fn like(reader: &mut dyn Reader, pattern: &str, area: &Area) -> Result<Option<u32>, Halt> {
    reader.column(area, Want::Cells)?;
    let mut after = None;
    while let Some((at, value)) = reader.next(area, after)? {
        if matches!(&value, Value::Text(t) if reader.like(pattern, t)?) {
            return Ok(Some(line(area, at)));
        }
        after = Some(at);
    }
    Ok(None)
}
