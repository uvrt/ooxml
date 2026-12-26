//! Owns: `RANK`, `SMALL`, `LARGE` and `MEDIAN`: a number's place among those of a range, and the
//! number at a place. A range's numbers are ordered once for every formula that asks ([`Want::Ranks`]).
//!
//! Must not: take two numbers for one that differ in a bit.

use crate::arrays::View;
use crate::columns::{element, Column, Want};
use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::{number, range};
use crate::lookup::argument;
use crate::number::kept;
use crate::value::{ExcelError, Fault, Value};
use std::sync::Arc;

/// The numbers of an argument, ordered.
enum Numbers {
    Kept(Arc<Column>, usize),
    Made(Vec<f64>),
}

impl Numbers {
    fn ordered(&self) -> &[f64] {
        match self {
            Numbers::Kept(column, elements) => column.ranks(*elements).and_then(Result::ok).unwrap_or_default(),
            Numbers::Made(numbers) => numbers,
        }
    }
}

/// The numbers of `operand`: a range's text, logical values and blanks are passed over (an
/// array's where `made`: not measured for the others), a value of its own is read as a number.
/// The first error is the result.
fn numbers(reader: &mut dyn Reader, operand: &Operand, made: bool) -> Result<Result<Numbers, Fault>, Halt> {
    let area = match operand {
        Operand::Area(area) => area,
        Operand::Array(array) => return listed(reader, &View::Array(array), made),
        operand => return Ok(number(operand.value()).map(|n| Numbers::Made(vec![n]))),
    };
    let column = reader.column(area, Want::Ranks)?;
    let elements = element(area, area.last) + 1;
    let error = match column.ranks(elements) {
        Some(ranks) => ranks.err(),
        None => {
            // more of the column was read for another range
            reader.elements(elements)?;
            column.values.error(elements)
        }
    };
    Ok(match error {
        Some(error) => Err(Fault::Error(error)),
        None if column.ranks(elements).is_none() => Ok(Numbers::Made(column.values.numbers(elements))),
        None => Ok(Numbers::Kept(column, elements)),
    })
}

fn listed(reader: &mut dyn Reader, view: &View<'_>, made: bool) -> Result<Result<Numbers, Fault>, Halt> {
    let size = view.size();
    reader.elements(size.elements())?;
    reader.room(size.elements() * size_of::<f64>())?;
    let mut numbers = Vec::new();
    for row in 0..size.rows {
        for column in 0..size.columns {
            match view.get(row, column) {
                Value::Number(n) => numbers.push(n),
                Value::Error(e) => return Ok(Err(Fault::Error(e))),
                Value::Blank => {}
                _ if made => {}
                _ => return Err(Fault::Unmeasured("array_argument").into()),
            }
        }
    }
    numbers.sort_by(f64::total_cmp);
    Ok(Ok(Numbers::Made(numbers)))
}

/// `RANK`: from the largest, or for an order that is not 0 from the smallest; equal numbers share
/// the first place.
pub(crate) fn rank(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let value = reader.value(argument(arguments, 0))?;
    let order = reader.value(argument(arguments, 2))?;
    let among = numbers(reader, argument(arguments, 1), false)?;
    let value = number(&value)?;
    let up = match order {
        Value::Text(_) => return Err(Fault::Error(ExcelError::Value).into()),
        order => number(&order)? != 0.0,
    };
    range(argument(arguments, 1))?;
    let among = among?;
    let ordered = among.ordered();
    let below = ordered.partition_point(|n| *n < value);
    if ordered.get(below).is_none_or(|n| *n != value) {
        return Err(Fault::Error(ExcelError::NotAvailable).into());
    }
    let before = if up {
        below
    } else {
        ordered.len() - ordered.partition_point(|n| *n <= value)
    };
    #[allow(clippy::cast_precision_loss)] // cells of one sheet
    Ok(Operand::Value(Value::Number(before as f64 + 1.0)))
}

/// `SMALL`, and `LARGE` for the `largest`: a place with a fraction is cut for the one and the next
/// for the other, to the bit.
pub(crate) fn at_place(reader: &mut dyn Reader, arguments: &[Operand], largest: bool) -> Result<Operand, Halt> {
    let place = reader.value(argument(arguments, 1))?;
    let among = argument(arguments, 0);
    let numbers = numbers(reader, among, false)?;
    // an error of an argument's own comes before one in a cell
    let (numbers, place) = match among {
        Operand::Area(_) => {
            let place = number(&place)?;
            (numbers?, place)
        }
        _ => (numbers?, number(&place)?),
    };
    let ordered = numbers.ordered();
    #[allow(clippy::cast_precision_loss)] // cells of one sheet
    let count = ordered.len() as f64;
    let from_start = if largest {
        count - place.ceil()
    } else {
        place.floor() - 1.0
    };
    let found = crate::lookup::whole(from_start).filter(|_| (1.0..=count).contains(&place));
    let found = found.and_then(|at| ordered.get(at as usize));
    let number = found.ok_or(Fault::Error(ExcelError::Number))?;
    Ok(Operand::Value(Value::Number(*number)))
}

/// `MEDIAN`: of an even count, half the way from the lower of the middle two to the other.
pub(crate) fn median(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let own = |operand: &Operand| !matches!(operand, Operand::Area(_) | Operand::Array(_));
    let mut each = Vec::with_capacity(arguments.len());
    for operand in arguments {
        each.push((own(operand), numbers(reader, operand, true)?));
    }
    // an error of an argument's own comes before one in a cell
    each.sort_by_key(|(own, _)| !own);
    let each = each
        .into_iter()
        .map(|(_, numbers)| numbers)
        .collect::<Result<Vec<_>, _>>()?;
    let mut all = Vec::new();
    let ordered = if let [one] = each.as_slice() {
        one.ordered()
    } else {
        let count = each.iter().map(|numbers| numbers.ordered().len()).sum::<usize>();
        reader.elements(count)?;
        reader.room(count * size_of::<f64>())?;
        all.reserve(count);
        for numbers in &each {
            all.extend_from_slice(numbers.ordered());
        }
        all.sort_by(f64::total_cmp);
        &all
    };
    let middle = ordered.len() / 2;
    let upper = *ordered.get(middle).ok_or(Fault::Error(ExcelError::Number))?;
    let median = if ordered.len() % 2 == 1 {
        upper
    } else {
        let lower = ordered.get(middle - 1).copied().unwrap_or(upper);
        lower + kept(upper - lower)? / 2.0
    };
    Ok(Operand::Value(Value::Number(kept(median)?)))
}
