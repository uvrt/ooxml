//! Owns: the functions, one row each ([`TABLE`]): the name, how many arguments, which of them
//! are read and how, and what it gives. A new function is a new row.
//!
//! Must not: read a cell itself, or say what is not calculated beyond an unmeasured input:
//! an argument that is not calculated never reaches a function (`evaluate`).

use crate::evaluate::{Halt, Operand, Reader};
use crate::number::{self, compare, counting, directed, kept, round, settled};
use crate::value::{Area, ExcelError, Fault, Value};
use crate::{criteria, dates, lookup, text};
use std::cmp::Ordering;

/// A function's row.
#[derive(Debug)]
pub(crate) struct Function {
    pub(crate) name: &'static str,
    /// The least and most arguments.
    pub(crate) least: u8,
    pub(crate) most: u8,
    pub(crate) kind: Kind,
}

/// What a function is given.
#[derive(Debug)]
pub(crate) enum Kind {
    /// Every value of its arguments, ranges cell by cell.
    Over(fn(&Each<'_>) -> Outcome),
    /// One value for each argument, a range's cell in the formula's row or column.
    Of(fn(&[Operand]) -> Outcome),
    /// Its arguments as they are, references unread: it reads what it needs.
    Read(Read),
    /// One argument at a time, the function picking the next: the others are never read.
    Choose(Chooser),
}

/// How a function picks its arguments.
#[derive(Debug)]
pub(crate) struct Chooser {
    /// How many arguments from the first are read as values; the rest may stay references.
    pub(crate) values: u8,
    pub(crate) next: Next,
}

/// What comes after an argument (its place from 0, its value), or first (`None`), of a
/// function given so many.
type Next = fn(Option<(u8, &Value)>, u8) -> Result<Choice, Fault>;

/// What a [`Chooser`] says.
pub(crate) enum Choice {
    /// Read this argument.
    Argument(u8),
    /// The argument just read is the result.
    Keep,
    Give(Value),
}

pub(crate) type Outcome = Result<Value, Fault>;
pub(crate) type Read = fn(&mut dyn Reader, &[Operand]) -> Result<Operand, Halt>;
/// Is given each value in order, and whether it is an argument's own (not a cell's).
pub(crate) type Visit<'v> = dyn FnMut(&Value, bool) -> Result<(), Fault> + 'v;
/// Visits every value of a function's arguments.
pub(crate) type Each<'e> = dyn Fn(&mut Visit<'_>) -> Result<(), Fault> + 'e;

const fn row(name: &'static str, least: u8, most: u8, kind: Kind) -> Function {
    Function {
        name,
        least,
        most,
        kind,
    }
}

const fn numeric(name: &'static str, least: u8, most: u8, run: fn(&[Operand]) -> Outcome) -> Function {
    row(name, least, most, Kind::Of(run))
}

const fn read(name: &'static str, least: u8, most: u8, run: Read) -> Function {
    row(name, least, most, Kind::Read(run))
}

const fn says(name: &'static str, run: fn(&[Operand]) -> Outcome) -> Function {
    row(name, 1, 1, Kind::Of(run))
}

const fn choose(name: &'static str, least: u8, most: u8, values: u8, next: Next) -> Function {
    row(name, least, most, Kind::Choose(Chooser { values, next }))
}

/// The functions, by name. `IFNA` alone is `#NAME?` in a file.
static TABLE: [Function; 49] = [
    numeric("ABS", 1, 1, |v| Ok(Value::Number(number(value(v, 0))?.abs()))),
    row(
        "AND",
        1,
        255,
        Kind::Over(|each| logicals(each, true, |all, one| all && one)),
    ),
    row("AVERAGE", 1, 255, Kind::Over(average)),
    read("AVERAGEIF", 2, 3, |r, a| criteria::average_if(r, a)),
    read("AVERAGEIFS", 3, 255, |r, a| criteria::average_ifs(r, a)),
    read("COLUMN", 0, 1, |r, a| place(r, a, |area| area.first.column)),
    read("COLUMNS", 1, 1, |_, a| {
        extent(a, |area| area.last.column - area.first.column)
    }),
    row("COUNT", 1, 255, Kind::Over(count)),
    row("COUNTA", 1, 255, Kind::Over(count_filled)),
    read("COUNTBLANK", 1, 1, |r, a| criteria::count_blank(r, a)),
    read("COUNTIF", 2, 2, |r, a| criteria::count_ifs(r, a)),
    read("COUNTIFS", 2, 254, |r, a| criteria::count_ifs(r, a)),
    read("DATE", 3, 3, |r, a| dates::date(r, a)),
    read("DAY", 1, 1, |r, a| dates::part(r, a, |date| date.day)),
    read("EDATE", 2, 2, |r, a| dates::months_on(r, a, false)),
    read("EOMONTH", 2, 2, |r, a| dates::months_on(r, a, true)),
    row("FALSE", 0, 0, Kind::Of(|_| Ok(Value::Bool(false)))),
    read("HLOOKUP", 3, 4, |r, a| lookup::table(r, a, true)),
    choose("IF", 2, 3, 1, choose_if),
    choose("IFERROR", 2, 2, 2, choose_iferror),
    choose("_xlfn.IFNA", 2, 2, 2, choose_ifna),
    read("INDEX", 2, 4, |r, a| lookup::index(r, a)),
    numeric("INT", 1, 1, |v| Ok(Value::Number(number::floor(number(value(v, 0))?)))),
    says("ISBLANK", |v| Ok(Value::Bool(*value(v, 0) == Value::Blank))),
    says("ISERROR", |v| Ok(Value::Bool(matches!(value(v, 0), Value::Error(_))))),
    says("ISNA", |v| {
        Ok(Value::Bool(*value(v, 0) == Value::Error(ExcelError::NotAvailable)))
    }),
    says("ISNUMBER", |v| Ok(Value::Bool(matches!(value(v, 0), Value::Number(_))))),
    says("ISTEXT", |v| Ok(Value::Bool(matches!(value(v, 0), Value::Text(_))))),
    read("MATCH", 2, 3, |r, a| lookup::matched(r, a)),
    row("MAX", 1, 255, Kind::Over(|each| extreme(each, Ordering::Greater))),
    row("MIN", 1, 255, Kind::Over(|each| extreme(each, Ordering::Less))),
    numeric("MOD", 2, 2, |v| {
        let modulo = number::modulo(number(value(v, 0))?, number(value(v, 1))?);
        Ok(Value::Number(modulo?))
    }),
    read("MONTH", 1, 1, |r, a| dates::part(r, a, |date| date.month)),
    row("NA", 0, 0, Kind::Of(|_| Err(Fault::Error(ExcelError::NotAvailable)))),
    says("NOT", |v| Ok(Value::Bool(!truth(value(v, 0))?))),
    row(
        "OR",
        1,
        255,
        Kind::Over(|each| logicals(each, false, |any, one| any || one)),
    ),
    row("PRODUCT", 1, 255, Kind::Over(product)),
    numeric("ROUND", 2, 2, |v| {
        let (n, places) = (number(value(v, 0))?, number(value(v, 1))?);
        Ok(Value::Number(kept(round(n, counting(places)?))?))
    }),
    numeric("ROUNDDOWN", 2, 2, |v| cut(v, false)),
    numeric("ROUNDUP", 2, 2, |v| cut(v, true)),
    read("ROW", 0, 1, |r, a| place(r, a, |area| area.first.row)),
    read("ROWS", 1, 1, |_, a| extent(a, |area| area.last.row - area.first.row)),
    row("SUM", 1, 255, Kind::Over(|each| Ok(Value::Number(sum(each)?.0)))),
    read("SUMIF", 2, 3, |r, a| criteria::sum_if(r, a)),
    read("SUMIFS", 3, 255, |r, a| criteria::sum_ifs(r, a)),
    row("TRUE", 0, 0, Kind::Of(|_| Ok(Value::Bool(true)))),
    numeric("TRUNC", 1, 2, |v| cut(v, false)),
    read("VLOOKUP", 3, 4, |r, a| lookup::table(r, a, false)),
    read("YEAR", 1, 1, |r, a| dates::part(r, a, |date| date.year)),
];

/// The function `name` names, case aside.
pub(crate) fn find(name: &str) -> Option<&'static Function> {
    TABLE.iter().find(|f| f.name.eq_ignore_ascii_case(name))
}

/// The range an argument is, an error where it is one; `None` for another value.
pub(crate) fn area(operand: &Operand) -> Result<Option<Area>, Fault> {
    match (operand, operand.value()) {
        (Operand::Area(area), _) => Ok(Some(*area)),
        (_, Value::Error(e)) => Err(Fault::Error(*e)),
        _ => Ok(None),
    }
}

/// The range an argument has to be: Excel takes no formula with another value there.
pub(crate) fn range(operand: &Operand) -> Result<Area, Fault> {
    area(operand)?.ok_or(Fault::Unmeasured("argument"))
}

/// `ROW` and `COLUMN`: of a range the first one's.
fn place(reader: &mut dyn Reader, arguments: &[Operand], of: fn(Area) -> u32) -> Result<Operand, Halt> {
    let area = match arguments.first() {
        Some(operand) => range(operand)?,
        None => Area {
            first: reader.at(),
            last: reader.at(),
        },
    };
    Ok(Operand::Value(Value::Number(f64::from(of(area)))))
}

/// `ROWS` and `COLUMNS`; 1 for a value.
fn extent(arguments: &[Operand], of: fn(Area) -> u32) -> Result<Operand, Halt> {
    let area = area(arguments.first().unwrap_or(&Operand::Missing))?;
    Ok(Operand::Value(Value::Number(f64::from(area.map_or(0, of)) + 1.0)))
}

fn cut(values: &[Operand], up: bool) -> Outcome {
    let (n, places) = (number(value(values, 0))?, number(value(values, 1))?);
    Ok(Value::Number(kept(directed(n, places, up))?))
}

fn value(values: &[Operand], index: usize) -> &Value {
    values.get(index).map_or(&Value::Blank, Operand::value)
}

/// A value where a number is wanted.
pub(crate) fn number(value: &Value) -> Result<f64, Fault> {
    match value {
        Value::Number(n) => Ok(*n),
        Value::Bool(b) => Ok(f64::from(u8::from(*b))),
        Value::Text(t) => text::number(t),
        Value::Error(e) => Err(Fault::Error(*e)),
        Value::Blank | Value::NotCalculated(_) => Ok(0.0),
    }
}

/// A value where a condition is wanted; text only as `TRUE` or `FALSE`.
pub(crate) fn truth(value: &Value) -> Result<bool, Fault> {
    match value {
        Value::Bool(b) => Ok(*b),
        Value::Text(t) => text::logical(t).ok_or(Fault::Error(ExcelError::Value)),
        other => Ok(number(other)? != 0.0),
    }
}

/// Each value but errors. An argument's own error is the result before one in a cell,
/// whatever their order (`SUM(A7,1/0)` is `#DIV/0!` over an `#N/A` in A7).
fn without_errors(each: &Each<'_>, visit: &mut Visit<'_>) -> Result<(), Fault> {
    let mut held = None;
    each(&mut |value, own| match value {
        Value::Error(e) if !own => {
            held.get_or_insert(*e);
            Ok(())
        }
        value => visit(value, own),
    })?;
    held.map_or(Ok(()), |e| Err(Fault::Error(e)))
}

/// Each number of the arguments: a cell's text, logical value and blank are passed over, an
/// argument's own are read as numbers.
fn numbers(each: &Each<'_>, visit: &mut dyn FnMut(f64)) -> Result<(), Fault> {
    without_errors(each, &mut |value, own| {
        if own || matches!(value, Value::Number(_)) {
            visit(number(value)?);
        }
        Ok(())
    })
}

/// The sum, from the left, and how many numbers; the near-zero rule on the last one added.
fn sum(each: &Each<'_>) -> Result<(f64, f64), Fault> {
    let (mut before, mut total, mut count) = (0.0, 0.0, 0.0);
    numbers(each, &mut |n| {
        before = total;
        total += n;
        count += 1.0;
    })?;
    Ok((settled(before, kept(total)?), count))
}

fn average(each: &Each<'_>) -> Outcome {
    match sum(each)? {
        (_, 0.0) => Err(Fault::Error(ExcelError::DivideByZero)),
        (total, count) => Ok(Value::Number(kept(total / count)?)),
    }
}

/// From the left; an argument left out is passed over, and nothing left is 0.
fn product(each: &Each<'_>) -> Outcome {
    let mut result = None;
    without_errors(each, &mut |value, own| {
        if matches!(value, Value::Number(_)) || (own && *value != Value::Blank) {
            result = Some(number::flushed(result.unwrap_or(1.0) * number(value)?));
        }
        Ok(())
    })?;
    Ok(Value::Number(kept(result.unwrap_or(0.0))?))
}

fn extreme(each: &Each<'_>, wanted: Ordering) -> Outcome {
    let mut best: Option<f64> = None;
    numbers(each, &mut |n| {
        if best.is_none_or(|b| n.partial_cmp(&b) == Some(wanted)) {
            best = Some(n);
        }
    })?;
    Ok(Value::Number(best.unwrap_or(0.0)))
}

fn count(each: &Each<'_>) -> Outcome {
    let mut count = 0.0;
    each(&mut |value, own| {
        let counts = match value {
            Value::Number(_) => true,
            Value::Bool(_) | Value::Blank => own,
            Value::Text(t) if own => match text::number(t) {
                Err(Fault::Unmeasured(input)) => return Err(Fault::Unmeasured(input)),
                read => read.is_ok(),
            },
            _ => false,
        };
        count += f64::from(u8::from(counts));
        Ok(())
    })?;
    Ok(Value::Number(count))
}

fn count_filled(each: &Each<'_>) -> Outcome {
    let mut count = 0.0;
    each(&mut |value, own| {
        count += f64::from(u8::from(own || *value != Value::Blank));
        Ok(())
    })?;
    Ok(Value::Number(count))
}

/// `AND` and `OR`: every argument is read, so an error anywhere is the result; text that is
/// no logical value is passed over, a cell's always; `#VALUE!` where nothing is left.
fn logicals(each: &Each<'_>, start: bool, join: fn(bool, bool) -> bool) -> Outcome {
    let (mut result, mut any) = (start, false);
    without_errors(each, &mut |value, own| {
        let one = match value {
            Value::Text(t) if own => text::logical(t),
            Value::Text(_) => None,
            Value::Blank if !own => None,
            other => Some(truth(other)?),
        };
        if let Some(one) = one {
            (result, any) = (join(result, one), true);
        }
        Ok(())
    })?;
    if any {
        Ok(Value::Bool(result))
    } else {
        Err(Fault::Error(ExcelError::Value))
    }
}

fn choose_if(read: Option<(u8, &Value)>, count: u8) -> Result<Choice, Fault> {
    Ok(match read {
        None => Choice::Argument(0),
        Some((0, condition)) if truth(condition)? => Choice::Argument(1),
        Some((0, _)) if count > 2 => Choice::Argument(2),
        Some((0, _)) => Choice::Give(Value::Bool(false)),
        Some(_) => Choice::Keep,
    })
}

fn choose_iferror(read: Option<(u8, &Value)>, _: u8) -> Result<Choice, Fault> {
    Ok(match read {
        None => Choice::Argument(0),
        Some((0, Value::Error(_))) => Choice::Argument(1),
        Some(_) => Choice::Keep,
    })
}

fn choose_ifna(read: Option<(u8, &Value)>, _: u8) -> Result<Choice, Fault> {
    Ok(match read {
        None => Choice::Argument(0),
        Some((0, Value::Error(ExcelError::NotAvailable))) => Choice::Argument(1),
        Some(_) => Choice::Keep,
    })
}

/// Whether two values stand as `accept` says; a blank is the other's 0, empty text or
/// `FALSE`, and numbers come before text before logical values.
pub(crate) fn compared(a: &Value, b: &Value, accept: fn(Ordering) -> bool, ordered: bool) -> Outcome {
    let order = match (a, b) {
        (Value::Error(e), _) | (_, Value::Error(e)) => return Err(Fault::Error(*e)),
        (Value::Text(_) | Value::Blank, Value::Text(_)) | (Value::Text(_), Value::Blank) => {
            let (a, b) = (plain(a), plain(b));
            if text::equal(a, b)? {
                Ordering::Equal
            } else if ordered {
                text::order(a, b)?
            } else {
                Ordering::Less // than which of the two does not matter
            }
        }
        (Value::Bool(_) | Value::Blank, Value::Bool(_)) | (Value::Bool(_), Value::Blank) => truth(a)?.cmp(&truth(b)?),
        (Value::Number(_) | Value::Blank, Value::Number(_) | Value::Blank) => compare(number(a)?, number(b)?),
        _ => rank(a).cmp(&rank(b)),
    };
    Ok(Value::Bool(accept(order)))
}

fn plain(value: &Value) -> &str {
    if let Value::Text(t) = value {
        t
    } else {
        ""
    }
}

fn rank(value: &Value) -> u8 {
    match value {
        Value::Text(_) => 1,
        Value::Bool(_) => 2,
        _ => 0,
    }
}
