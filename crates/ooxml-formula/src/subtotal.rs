//! Owns: `SUBTOTAL`: its functions by number, over the cells it does not leave out. Which it
//! leaves out is the host's ([`crate::Cells::left_out`]).
//!
//! Must not: hold a function another row of the table has (`functions`), or say anything of a
//! range that holds a cell not calculated, left out or not.

use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::{self, number, range, Each, Outcome};
use crate::lookup::argument;
use crate::number::{counting, kept};
use crate::value::{Cell, ExcelError, Fault, Value};
use std::cmp::Ordering;

/// What a variance is of.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Sample,
    All,
}

/// The variance, to the bit as Excel has it: the sums of the numbers and of their squares, put
/// together one way for a sample and another for all.
fn variance(each: &Each<'_>, of: Of) -> Result<f64, Fault> {
    let (mut sum, mut squares, mut count) = (0.0, 0.0, 0.0);
    functions::numbers(each, &mut |n| {
        sum += n;
        squares += n * n;
        count += 1.0;
    })?;
    if count == 0.0 || (count == 1.0 && of == Of::Sample) {
        return Err(Fault::Error(ExcelError::DivideByZero));
    }
    let spread = match of {
        Of::Sample => (squares - sum * sum / count) / (count - 1.0),
        Of::All => (count * squares - sum * sum) / (count * count),
    };
    if spread < 0.0 {
        return Err(Fault::Unmeasured("variance")); // nothing but what the digits left out
    }
    kept(spread)
}

fn run(function: u32, each: &Each<'_>) -> Outcome {
    match function {
        1 => functions::average(each),
        2 => functions::count(each),
        3 => functions::count_filled(each),
        4 => functions::extreme(each, Ordering::Greater),
        5 => functions::extreme(each, Ordering::Less),
        6 => functions::product(each),
        7 => Ok(Value::Number(variance(each, Of::Sample)?.sqrt())),
        8 => Ok(Value::Number(variance(each, Of::All)?.sqrt())),
        9 => Ok(Value::Number(functions::sum(each)?.0)),
        10 => Ok(Value::Number(variance(each, Of::Sample)?)),
        11 => Ok(Value::Number(variance(each, Of::All)?)),
        _ => Err(Fault::Error(ExcelError::Value)),
    }
}

/// `SUBTOTAL`: from 101 on, the function a hundred less, rows hidden by hand left out too.
pub(crate) fn subtotal(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let function = reader.value(argument(arguments, 0))?;
    let mut ranges = Vec::new();
    for argument in arguments.iter().skip(1) {
        if let Operand::Area(area) = argument {
            let view = reader.view(argument)?;
            reader.elements(view.held() as usize * view.size().columns as usize)?;
            ranges.push((area.first, view));
        }
    }
    let function = counting(number(&function)?)?.floor();
    let by_hand = function > 100.0;
    let function = if by_hand { function - 100.0 } else { function };
    let function = crate::lookup::whole(function).ok_or(Fault::Error(ExcelError::Value))?;
    for argument in arguments.iter().skip(1) {
        range(argument)?;
    }
    let reader = &*reader;
    let result = run(function, &|visit| {
        for (first, view) in &ranges {
            for (row, column) in (0..view.held()).flat_map(|row| (0..view.size().columns).map(move |c| (row, c))) {
                let at = Cell {
                    row: first.row + row,
                    column: first.column + column,
                    ..*first
                };
                match view.get(row, column) {
                    Value::Blank => {}
                    value if reader.left_out(at, by_hand) => drop(value),
                    value => visit(&value, false)?,
                }
            }
        }
        Ok(())
    });
    Ok(Operand::Value(result?))
}
