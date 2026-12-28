//! Owns: the functions, one row each ([`TABLE`]): the name, how many arguments, which of them
//! are read and how, and what it gives. A new function is a new row.
//!
//! Must not: read a cell itself, or say what is not calculated beyond an unmeasured input:
//! an argument that is not calculated never reaches a function (`evaluate`).

use crate::arrays::{self, Size};
use crate::collate::Letters;
use crate::evaluate::{Halt, Operand, Reader};
use crate::number::{self, compare, counting, directed, kept, round, settled};
use crate::value::{Area, ExcelError, Fault, Value};
use crate::{criteria, dates, formatted, logs, lookup, ranks, refer, spans, strings, subtotal, text, times};
use std::cmp::Ordering;

/// A function's row.
#[derive(Debug)]
pub(crate) struct Function {
    pub(crate) name: &'static str,
    /// The least and most arguments.
    pub(crate) least: u8,
    pub(crate) most: u8,
    pub(crate) kind: Kind,
    /// What an argument, by its place, is where arrays are calculated.
    pub(crate) within: fn(u8) -> In,
}

/// What a function's argument is where arrays are calculated: inside an argument of
/// `SUMPRODUCT`. Measured, function by function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum In {
    /// An array, the function done for each element of it.
    Each,
    /// An array, given whole.
    Whole,
    /// So in any formula.
    Array,
    /// Calculated as in any other formula: operators in it take one cell of a range.
    Plain,
    /// The same, but the function is done for each cell of a range itself.
    Range,
    /// The function is done for each element of an array, but not of a range.
    Made,
}

impl Function {
    const fn within(self, within: fn(u8) -> In) -> Function {
        Function { within, ..self }
    }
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
    /// The same, giving a reference: of an array, many, which are not calculated.
    Refer(Read),
    /// One argument at a time, the function picking the next: the others are never read.
    Choose(Chooser),
}

/// How a function picks its arguments.
#[derive(Debug)]
pub(crate) struct Chooser {
    /// Whether the argument at a place, of so many, is read as a value; else it may stay a
    /// reference.
    pub(crate) reads: fn(u8, u8) -> bool,
    /// Whether the first argument is held for the choices after it.
    pub(crate) keeps: bool,
    pub(crate) next: Next,
}

/// What comes after an argument (its place from 0, and itself), or first (`None`), of a
/// function given so many; between them the first argument, where it is held.
type Next = fn(Option<(u8, &Operand)>, &Operand, u8) -> Result<Choice, Fault>;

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
        within: |_| In::Whole,
    }
}

const fn numeric(name: &'static str, least: u8, most: u8, run: fn(&[Operand]) -> Outcome) -> Function {
    row(name, least, most, Kind::Of(run)).within(|_| In::Each)
}

const fn read(name: &'static str, least: u8, most: u8, run: Read) -> Function {
    row(name, least, most, Kind::Read(run))
}

const fn refer(name: &'static str, least: u8, most: u8, run: Read) -> Function {
    row(name, least, most, Kind::Refer(run))
}

const fn says(name: &'static str, run: fn(&[Operand]) -> Outcome) -> Function {
    row(name, 1, 1, Kind::Of(run)).within(|_| In::Each)
}

const fn choose(name: &'static str, least: u8, most: u8, reads: fn(u8, u8) -> bool, next: Next) -> Function {
    let keeps = false;
    row(name, least, most, Kind::Choose(Chooser { reads, keeps, next })).within(|_| In::Plain)
}

/// The functions, by name. `IFNA` alone is `#NAME?` in a file.
static TABLE: [Function; 107] = [
    numeric("ABS", 1, 1, |v| Ok(Value::Number(number(value(v, 0))?.abs()))),
    row(
        "AND",
        1,
        255,
        Kind::Over(|each| logicals(each, true, |all, one| all && one)),
    ),
    row("AVERAGE", 1, 255, Kind::Over(average)),
    read("AVERAGEIF", 2, 3, |r, a| criteria::average_if(r, a)).within(odd),
    read("AVERAGEIFS", 3, 255, |r, a| criteria::average_ifs(r, a)).within(even),
    numeric("CEILING", 2, 2, |v| multiple(v, true)),
    choose("CHOOSE", 2, 255, |place, _| place == 0, choose_nth),
    read("COLUMN", 0, 1, |r, a| place(r, a, |area| area.first.column)),
    read("COLUMNS", 1, 1, |_, a| extent(a, |size| size.columns)).within(|_| In::Array),
    read("_xlfn.CONCAT", 1, 255, |r, a| strings::concat(r, a)),
    read("CONCATENATE", 1, 255, |r, a| strings::concatenate(r, a)).within(|_| In::Each),
    row("COUNT", 1, 255, Kind::Over(count)),
    row("COUNTA", 1, 255, Kind::Over(count_filled)),
    read("COUNTBLANK", 1, 1, |r, a| criteria::count_blank(r, a)),
    read("COUNTIF", 2, 2, |r, a| criteria::count_ifs(r, a)).within(odd),
    read("COUNTIFS", 2, 254, |r, a| criteria::count_ifs(r, a)).within(odd),
    read("DATE", 3, 3, |r, a| dates::date(r, a)).within(|_| In::Each),
    read("DATEDIF", 3, 3, |r, a| spans::between(r, a)).within(|_| In::Each),
    read("DATEVALUE", 1, 1, |r, a| times::date_value(r, a)).within(|_| In::Each),
    read("DAY", 1, 1, |r, a| dates::part(r, a, |date| date.day)).within(|_| In::Each),
    read("EDATE", 2, 2, |r, a| dates::months_on(r, a, false)).within(|_| In::Made),
    read("EOMONTH", 2, 2, |r, a| dates::months_on(r, a, true)).within(|_| In::Made),
    read("EXACT", 2, 2, |r, a| strings::exact(r, a)).within(|_| In::Each),
    numeric("EXP", 1, 1, |v| Ok(Value::Number(logs::exp(number(value(v, 0))?)?))),
    row("FALSE", 0, 0, Kind::Of(|_| Ok(Value::Bool(false)))),
    read("FIND", 2, 3, |r, a| strings::find(r, a, false)).within(|_| In::Each),
    numeric("FLOOR", 2, 2, |v| multiple(v, false)),
    read("HLOOKUP", 3, 4, |r, a| lookup::table(r, a, true)).within(table),
    read("HOUR", 1, 1, |r, a| times::part(r, a, 0)).within(|_| In::Each),
    choose("IF", 2, 3, |place, _| place == 0, choose_if),
    choose("IFERROR", 2, 2, |_, _| true, choose_iferror),
    choose("_xlfn.IFNA", 2, 2, |_, _| true, choose_ifna),
    choose("_xlfn.IFS", 2, 254, |place, _| place % 2 == 0, choose_ifs),
    read("INDEX", 2, 4, |r, a| lookup::index(r, a)).within(|place| if place == 0 { In::Array } else { In::Plain }),
    refer("INDIRECT", 1, 2, |r, a| refer::indirect(r, a)).within(|_| In::Each),
    numeric("INT", 1, 1, |v| Ok(Value::Number(number::floor(number(value(v, 0))?)))),
    says("ISBLANK", |v| Ok(Value::Bool(*value(v, 0) == Value::Blank))),
    says("ISERROR", |v| Ok(Value::Bool(matches!(value(v, 0), Value::Error(_))))),
    says("ISNA", |v| {
        Ok(Value::Bool(*value(v, 0) == Value::Error(ExcelError::NotAvailable)))
    }),
    says("ISNUMBER", |v| Ok(Value::Bool(matches!(value(v, 0), Value::Number(_))))),
    read("_xlfn.ISOWEEKNUM", 1, 1, |r, a| spans::iso_week(r, a)).within(|_| In::Each),
    says("ISTEXT", |v| Ok(Value::Bool(matches!(value(v, 0), Value::Text(_))))),
    read("LARGE", 2, 2, |r, a| ranks::at_place(r, a, true)).within(second),
    read("LEFT", 1, 2, |r, a| strings::end(r, a, false)).within(|_| In::Each),
    read("LEN", 1, 1, |r, a| strings::length(r, a)).within(|_| In::Each),
    numeric("LN", 1, 1, |v| {
        Ok(Value::Number(logs::log(number(value(v, 0))?, false)?))
    }),
    numeric("LOG10", 1, 1, |v| {
        Ok(Value::Number(logs::log(number(value(v, 0))?, true)?))
    }),
    read("LOOKUP", 2, 3, |r, a| lookup::by_order(r, a)).within(|place| if place == 0 { In::Each } else { In::Array }),
    read("LOWER", 1, 1, |r, a| strings::case(r, a, false)).within(|_| In::Each),
    read("MATCH", 2, 3, |r, a| lookup::matched(r, a)).within(|place| if place == 1 { In::Whole } else { In::Each }),
    row("MAX", 1, 255, Kind::Over(|each| extreme(each, Ordering::Greater))),
    read("_xlfn.MAXIFS", 3, 255, |r, a| {
        criteria::extreme_ifs(r, a, Ordering::Greater)
    })
    .within(even),
    read("MEDIAN", 1, 255, |r, a| ranks::median(r, a)),
    read("MID", 3, 3, |r, a| strings::middle(r, a)).within(|_| In::Each),
    row("MIN", 1, 255, Kind::Over(|each| extreme(each, Ordering::Less))),
    read("_xlfn.MINIFS", 3, 255, |r, a| {
        criteria::extreme_ifs(r, a, Ordering::Less)
    })
    .within(even),
    read("MINUTE", 1, 1, |r, a| times::part(r, a, 1)).within(|_| In::Each),
    numeric("MOD", 2, 2, |v| {
        let modulo = number::modulo(number(value(v, 0))?, number(value(v, 1))?);
        Ok(Value::Number(modulo?))
    }),
    read("MONTH", 1, 1, |r, a| dates::part(r, a, |date| date.month)).within(|_| In::Each),
    read("N", 1, 1, |r, a| as_number(r, a)).within(|_| In::Made),
    row("NA", 0, 0, Kind::Of(|_| Err(Fault::Error(ExcelError::NotAvailable)))),
    read("NETWORKDAYS", 2, 3, |r, a| spans::net_work_days(r, a)).within(but_days_off),
    says("NOT", |v| Ok(Value::Bool(!truth(value(v, 0))?))),
    read("NOW", 0, 0, |r, _| Ok(Operand::Value(Value::Number(r.clock(true)?)))),
    refer("OFFSET", 3, 5, |r, a| refer::offset(r, a)).within(|place| if place == 0 { In::Whole } else { In::Each }),
    row(
        "OR",
        1,
        255,
        Kind::Over(|each| logicals(each, false, |any, one| any || one)),
    ),
    row("PI", 0, 0, Kind::Of(|_| Ok(Value::Number(std::f64::consts::PI)))),
    numeric("POWER", 2, 2, |v| {
        let (base, exponent) = (number(value(v, 0))?, number(value(v, 1))?);
        Ok(Value::Number(number::power(base, exponent)?))
    }),
    row("PRODUCT", 1, 255, Kind::Over(product)),
    read("PROPER", 1, 1, |r, a| strings::proper(r, a)).within(|_| In::Each),
    read("RANK", 2, 3, |r, a| ranks::rank(r, a)).within(|place| if place == 1 { In::Whole } else { In::Each }),
    read("REPLACE", 4, 4, |r, a| strings::replace(r, a)).within(|_| In::Each),
    read("REPT", 2, 2, |r, a| strings::repeat(r, a)).within(|_| In::Each),
    read("RIGHT", 1, 2, |r, a| strings::end(r, a, true)).within(|_| In::Each),
    numeric("ROUND", 2, 2, |v| {
        let (n, places) = (number(value(v, 0))?, number(value(v, 1))?);
        Ok(Value::Number(kept(round(n, counting(places)?))?))
    }),
    numeric("ROUNDDOWN", 2, 2, |v| cut(v, false)),
    numeric("ROUNDUP", 2, 2, |v| cut(v, true)),
    read("ROW", 0, 1, |r, a| place(r, a, |area| area.first.row)),
    read("ROWS", 1, 1, |_, a| extent(a, |size| size.rows)).within(|_| In::Array),
    read("SEARCH", 2, 3, |r, a| strings::find(r, a, true)).within(|_| In::Each),
    read("SECOND", 1, 1, |r, a| times::part(r, a, 2)).within(|_| In::Each),
    numeric("SIGN", 1, 1, |v| {
        let n = number(value(v, 0))?;
        Ok(Value::Number(if n == 0.0 { 0.0 } else { n.signum() }))
    }),
    read("SMALL", 2, 2, |r, a| ranks::at_place(r, a, false)).within(second),
    numeric("SQRT", 1, 1, |v| match number(value(v, 0))? {
        n if n < 0.0 => Err(Fault::Error(ExcelError::Number)),
        n => Ok(Value::Number(n.sqrt())),
    }),
    read("SUBSTITUTE", 3, 4, |r, a| strings::substitute(r, a)).within(|_| In::Each),
    read("SUBTOTAL", 2, 255, |r, a| subtotal::subtotal(r, a))
        .within(|place| if place == 0 { In::Each } else { In::Whole }),
    row("SUM", 1, 255, Kind::Over(|each| Ok(Value::Number(sum(each)?.0)))),
    read("SUMIF", 2, 3, |r, a| criteria::sum_if(r, a)).within(odd),
    read("SUMIFS", 3, 255, |r, a| criteria::sum_ifs(r, a)).within(even),
    read("SUMPRODUCT", 1, 255, |r, a| sum_product(r, a)).within(|_| In::Array),
    Function {
        kind: Kind::Choose(Chooser {
            // the last of an even count is what is given where nothing is equal
            reads: |place, count| place == 0 || (place % 2 == 1 && place + 1 < count),
            keeps: true,
            next: choose_switch,
        }),
        ..choose("_xlfn.SWITCH", 3, 254, |_, _| true, choose_switch)
    },
    read("TEXT", 2, 2, |r, a| formatted::formatted(r, a)).within(|_| In::Each),
    read("_xlfn.TEXTJOIN", 3, 255, |r, a| strings::text_join(r, a)),
    read("TIME", 3, 3, |r, a| times::time(r, a)).within(|_| In::Each),
    read("TODAY", 0, 0, |r, _| Ok(Operand::Value(Value::Number(r.clock(false)?)))),
    read("TRIM", 1, 1, |r, a| strings::trim(r, a)).within(|_| In::Each),
    row("TRUE", 0, 0, Kind::Of(|_| Ok(Value::Bool(true)))),
    numeric("TRUNC", 1, 2, |v| cut(v, false)),
    read("UPPER", 1, 1, |r, a| strings::case(r, a, true)).within(|_| In::Each),
    numeric("VALUE", 1, 1, |v| strings::value(value(v, 0))),
    read("VLOOKUP", 3, 4, |r, a| lookup::table(r, a, false)).within(table),
    read("WEEKDAY", 1, 2, |r, a| dates::weekday(r, a)).within(|_| In::Each),
    read("WEEKNUM", 1, 2, |r, a| spans::week(r, a)).within(|_| In::Made),
    read("WORKDAY", 2, 3, |r, a| spans::work_day(r, a)).within(but_days_off),
    read("_xlfn.XLOOKUP", 3, 6, |r, a| lookup::xlookup(r, a)).within(|place| {
        if matches!(place, 1 | 2) {
            In::Array
        } else {
            In::Plain
        }
    }),
    read("YEAR", 1, 1, |r, a| dates::part(r, a, |date| date.year)).within(|_| In::Each),
    read("YEARFRAC", 2, 3, |r, a| spans::years(r, a)).within(|_| In::Made),
];

/// Where arrays are calculated, the functions that are then others: `ROW` and `COLUMN` of a
/// range are all its rows or columns, and `IFERROR` gives a range whole, which any other
/// formula takes one cell of.
static IN_ARRAYS: [Function; 4] = [
    read("COLUMN", 0, 1, |r, a| places(r, a, true)),
    choose("IFERROR", 2, 2, |place, _| place == 0, choose_iferror),
    choose("_xlfn.IFNA", 2, 2, |place, _| place == 0, choose_ifna),
    read("ROW", 0, 1, |r, a| places(r, a, false)),
];

fn odd(place: u8) -> In {
    if place % 2 == 1 {
        In::Each
    } else {
        In::Whole
    }
}

fn even(place: u8) -> In {
    if place == 0 {
        In::Whole
    } else {
        odd(place - 1)
    }
}

/// `SMALL` and `LARGE`.
fn second(place: u8) -> In {
    if place == 1 {
        In::Each
    } else {
        In::Whole
    }
}

/// `NETWORKDAYS` and `WORKDAY`.
fn but_days_off(place: u8) -> In {
    if place == 2 {
        In::Whole
    } else {
        In::Made
    }
}

/// `VLOOKUP` and `HLOOKUP`.
fn table(place: u8) -> In {
    if place == 2 {
        In::Range
    } else {
        In::Plain
    }
}

/// The function `name` names, case aside; `arrays`: where arrays are calculated.
pub(crate) fn find(name: &str, arrays: bool) -> Option<&'static Function> {
    let there = if arrays { IN_ARRAYS.as_slice() } else { &[] };
    there.iter().chain(&TABLE).find(|f| f.name.eq_ignore_ascii_case(name))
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
    let area = placed(reader, arguments)?;
    Ok(Operand::Value(Value::Number(f64::from(of(area)))))
}

/// The range `ROW` and `COLUMN` are asked about.
fn placed(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Area, Fault> {
    let at = reader.at();
    arguments.first().map_or(Ok(Area { first: at, last: at }), range)
}

/// `ROW` and `COLUMN` (`across`) of each row or column.
fn places(reader: &mut dyn Reader, arguments: &[Operand], across: bool) -> Result<Operand, Halt> {
    let area = placed(reader, arguments)?;
    let (from, to, size): (_, _, fn(u32) -> Size) = if across {
        (area.first.column, area.last.column, |columns| Size { rows: 1, columns })
    } else {
        (area.first.row, area.last.row, |rows| Size { rows, columns: 1 })
    };
    let size = size(to - from + 1);
    let mut array = reader.array(size, size.rows)?;
    for place in from..=to {
        if (place - from) % 8 == 0 {
            reader.elements(8)?;
        }
        array.push(Value::Number(f64::from(place)));
    }
    Ok(Operand::Array(array.into()))
}

/// `ROWS` and `COLUMNS`; 1 for a value.
fn extent(arguments: &[Operand], of: fn(Size) -> u32) -> Result<Operand, Halt> {
    let operand = arguments.first().unwrap_or(&Operand::Missing);
    let size = Size::of(operand).map_or_else(|| area(operand).map(|_| Size::ONE), Ok)?;
    Ok(Operand::Value(Value::Number(f64::from(of(size)))))
}

/// `SUMPRODUCT`: arguments of one size, multiplied and added in order, every row of a whole
/// column too. What is no number is 0, a computed logical value too. The first argument with
/// an error, or that is one blank or left out, says the result; only then their sizes do.
fn sum_product(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    const VALUE: Halt = Halt::Fault(Fault::Error(ExcelError::Value));
    let views = arrays::views(reader, arguments.iter())?;
    for view in &views {
        reader.elements(view.held() as usize * view.size().columns as usize)?;
        if matches!(view, arrays::View::One(Value::Blank)) {
            return Err(VALUE);
        }
        if let Some(error) = view.error() {
            return Err(Fault::Error(error).into());
        }
    }
    let size = views.first().map_or(Size::ONE, arrays::View::size);
    if views.iter().any(|view| view.size() != size) {
        return Err(VALUE);
    }
    let held = views.iter().map(arrays::View::held).max().unwrap_or(1).min(size.rows);
    let mut total = 0.0;
    let mut last = vec![0.0; size.columns as usize];
    let mut done = 0;
    let mut count = |reader: &mut dyn Reader, each: usize| {
        done += 1;
        if done % 64 == 1 {
            reader.elements(64 * each)?;
        }
        Ok::<_, Halt>(())
    };
    for row in 0..held {
        for (column, last) in (0..).zip(&mut last) {
            count(reader, views.len())?;
            let mut product = None;
            for view in &views {
                let factor = view.factor(row, column);
                product = Some(product.map_or(Ok(factor), |product: f64| kept(product * factor))?);
            }
            *last = product.unwrap_or(0.0);
            total += *last;
        }
    }
    if last.iter().any(|product| *product != 0.0) {
        for _ in held..size.rows {
            for product in &last {
                count(reader, 1)?;
                total += product;
            }
        }
    }
    Ok(Operand::Value(Value::Number(kept(total)?)))
}

/// `N`: a number, a logical value as one, 0 for text; of a range, of its first cell.
fn as_number(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let value = match arguments.first() {
        Some(Operand::Area(area)) => reader.cell(area.first)?,
        Some(Operand::Array(_)) => return Err(Fault::Unmeasured("array_argument").into()),
        operand => operand.map_or(Value::Blank, |operand| operand.value().clone()),
    };
    Ok(Operand::Value(match value {
        Value::Text(_) => Value::Number(0.0),
        value => Value::Number(number(&value)?),
    }))
}

/// `CEILING`, and `FLOOR`.
fn multiple(values: &[Operand], up: bool) -> Outcome {
    let (n, by) = (number(value(values, 0))?, number(value(values, 1))?);
    Ok(Value::Number(number::multiple(n, by, up)?))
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
pub(crate) fn numbers(each: &Each<'_>, visit: &mut dyn FnMut(f64)) -> Result<(), Fault> {
    without_errors(each, &mut |value, own| {
        if own || matches!(value, Value::Number(_)) {
            visit(number(value)?);
        }
        Ok(())
    })
}

/// The sum, from the left, and how many numbers; the near-zero rule on the last one added.
pub(crate) fn sum(each: &Each<'_>) -> Result<(f64, f64), Fault> {
    let (mut before, mut total, mut count) = (0.0, 0.0, 0.0);
    numbers(each, &mut |n| {
        before = total;
        total += n;
        count += 1.0;
    })?;
    Ok((settled(before, kept(total)?), count))
}

pub(crate) fn average(each: &Each<'_>) -> Outcome {
    match sum(each)? {
        (_, 0.0) => Err(Fault::Error(ExcelError::DivideByZero)),
        (total, count) => Ok(Value::Number(kept(total / count)?)),
    }
}

/// From the left; an argument left out is passed over, and nothing left is 0.
pub(crate) fn product(each: &Each<'_>) -> Outcome {
    let mut result = None;
    without_errors(each, &mut |value, own| {
        if matches!(value, Value::Number(_)) || (own && *value != Value::Blank) {
            result = Some(number::flushed(result.unwrap_or(1.0) * number(value)?));
        }
        Ok(())
    })?;
    Ok(Value::Number(kept(result.unwrap_or(0.0))?))
}

pub(crate) fn extreme(each: &Each<'_>, wanted: Ordering) -> Outcome {
    let mut best: Option<f64> = None;
    numbers(each, &mut |n| {
        if best.is_none_or(|b| n.partial_cmp(&b) == Some(wanted)) {
            best = Some(n);
        }
    })?;
    Ok(Value::Number(best.unwrap_or(0.0)))
}

pub(crate) fn count(each: &Each<'_>) -> Outcome {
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

pub(crate) fn count_filled(each: &Each<'_>) -> Outcome {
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

fn choose_if(read: Option<(u8, &Operand)>, _: &Operand, count: u8) -> Result<Choice, Fault> {
    Ok(match read {
        None => Choice::Argument(0),
        Some((0, condition)) if truth(condition.value())? => Choice::Argument(1),
        Some((0, _)) if count > 2 => Choice::Argument(2),
        Some((0, _)) => Choice::Give(Value::Bool(false)),
        Some(_) => Choice::Keep,
    })
}

fn choose_iferror(read: Option<(u8, &Operand)>, _: &Operand, _: u8) -> Result<Choice, Fault> {
    Ok(match read.map(|(place, operand)| (place, operand.value())) {
        None => Choice::Argument(0),
        Some((0, Value::Error(_))) => Choice::Argument(1),
        Some(_) => Choice::Keep,
    })
}

fn choose_ifna(read: Option<(u8, &Operand)>, _: &Operand, _: u8) -> Result<Choice, Fault> {
    Ok(match read.map(|(place, operand)| (place, operand.value())) {
        None => Choice::Argument(0),
        Some((0, Value::Error(ExcelError::NotAvailable))) => Choice::Argument(1),
        Some(_) => Choice::Keep,
    })
}

/// `CHOOSE`: the fraction of the place dropped, however near the next.
fn choose_nth(read: Option<(u8, &Operand)>, _: &Operand, count: u8) -> Result<Choice, Fault> {
    Ok(match read {
        None => Choice::Argument(0),
        Some((0, place)) => {
            let place = lookup::whole(number(place.value())?.floor()).and_then(|place| u8::try_from(place).ok());
            let place = place.filter(|place| (1..count).contains(place));
            Choice::Argument(place.ok_or(Fault::Error(ExcelError::Value))?)
        }
        Some(_) => Choice::Keep,
    })
}

/// The result of `IFS` and `SWITCH`: one left out is 0, not the blank it is of `IF` and `CHOOSE`.
fn chosen(result: &Operand) -> Choice {
    if matches!(result, Operand::Missing) {
        Choice::Give(Value::Number(0.0))
    } else {
        Choice::Keep
    }
}

/// The argument at `place`, or `#N/A` past the last.
fn or_none(place: u8, count: u8) -> Result<Choice, Fault> {
    if place < count {
        Ok(Choice::Argument(place))
    } else {
        Err(Fault::Error(ExcelError::NotAvailable))
    }
}

/// `IFS`: conditions as `IF` has them, each before its result.
fn choose_ifs(read: Option<(u8, &Operand)>, _: &Operand, count: u8) -> Result<Choice, Fault> {
    match read {
        None if count % 2 == 1 => Err(Fault::Unmeasured("argument")), // Excel takes no such formula
        None => Ok(Choice::Argument(0)),
        Some((place, condition)) if place % 2 == 0 => {
            let met = truth(condition.value())?;
            or_none(place + if met { 1 } else { 2 }, count)
        }
        Some((_, result)) => Ok(chosen(result)),
    }
}

/// `SWITCH`: values equal as `=` has them, but of one kind; a blank is 0.
fn choose_switch(read: Option<(u8, &Operand)>, first: &Operand, count: u8) -> Result<Choice, Fault> {
    match read {
        None => Ok(Choice::Argument(0)),
        Some((0, wanted)) => match wanted.value() {
            Value::Error(e) => Err(Fault::Error(*e)),
            _ => Ok(Choice::Argument(1)),
        },
        Some((place, value)) if place % 2 == 1 && place + 1 < count => {
            let (value, wanted) = (value.value(), first.value());
            let equal = match value {
                Value::Error(e) => return Err(Fault::Error(*e)),
                _ if rank(value) == rank(wanted) => {
                    compared(wanted, value, Ordering::is_eq, None)? == Value::Bool(true)
                }
                _ => false,
            };
            or_none(place + if equal { 1 } else { 2 }, count)
        }
        Some((_, result)) => Ok(chosen(result)),
    }
}

/// Whether two values stand as `accept` says; a blank is the other's 0, empty text or
/// `FALSE`, and numbers come before text before logical values.
pub(crate) fn compared(a: &Value, b: &Value, accept: fn(Ordering) -> bool, ordered: Option<Letters>) -> Outcome {
    let order = match (a, b) {
        (Value::Error(e), _) | (_, Value::Error(e)) => return Err(Fault::Error(*e)),
        (Value::Text(_) | Value::Blank, Value::Text(_)) | (Value::Text(_), Value::Blank) => {
            let (a, b) = (plain(a), plain(b));
            if text::equal(a, b)? {
                Ordering::Equal
            } else if let Some(letters) = ordered {
                text::order(a, b, letters)?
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
