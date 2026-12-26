//! Owns: a value of many cells: how its elements are held ([`Elements`], [`Array`]), how an
//! operand is looked at by row and column ([`View`]), and one operation carried out for each
//! element of its operands ([`each`]).
//!
//! Only the rows down to the last one that differs are held: the last held row stands for all
//! below it, so a whole column costs its stored cells. What is *done* with such rows is done
//! for each of them: a tenth added a million times is no million times a tenth.
//!
//! Must not: say what an operation gives, or read a cell but through a [`Reader`].

use crate::columns::{Column, Want};
use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::In;
use crate::value::{ExcelError, Fault, Value};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// How many elements count as one cell read.
pub(crate) const A_CELL: usize = 8;
/// The element of an array where one of its operands is too short.
const NONE_THERE: Value = Value::Error(ExcelError::NotAvailable);
/// What a text takes beside its characters: its place, and the room it may have to spare.
const TEXT: usize = 64;

/// The bits every number that is not finite has, and no finite one: what else an element may
/// be is told by the bits after them, and its detail by the last 32.
const NO_NUMBER: u64 = 0x7FF0_0000_0000_0000;
const BLANK: u64 = NO_NUMBER | 1 << 32;
const FALSE: u64 = NO_NUMBER | 2 << 32;
const TRUE: u64 = FALSE | 1;
const ERROR: u64 = NO_NUMBER | 3 << 32;
/// One of [`Elements::others`], by its place there.
const OTHER: u64 = NO_NUMBER | 4 << 32;
const DETAIL: u64 = 0xFFFF_FFFF;

/// Values, eight bytes each; text beside them. Packed and unpacked here alone.
#[derive(Debug, Default)]
pub(crate) struct Elements {
    packed: Vec<u64>,
    /// Text, and any number that is not finite: such a number's own bits are never packed.
    others: Vec<Value>,
}

impl Elements {
    pub(crate) fn push(&mut self, value: Value) {
        let bits = match value {
            Value::Number(n) if n.is_finite() => n.to_bits(),
            Value::Blank => BLANK,
            Value::Bool(b) => FALSE | u64::from(b),
            Value::Error(e) => ERROR | e.place(),
            value => {
                self.others.push(value);
                OTHER | (self.others.len() as u64 - 1)
            }
        };
        self.packed.push(bits);
    }

    pub(crate) fn get(&self, index: usize) -> Option<Value> {
        let bits = *self.packed.get(index)?;
        if bits & NO_NUMBER != NO_NUMBER {
            return Some(Value::Number(f64::from_bits(bits)));
        }
        let detail = bits & DETAIL;
        Some(match bits {
            BLANK => Value::Blank,
            FALSE | TRUE => Value::Bool(bits == TRUE),
            _ if bits & !DETAIL == ERROR => Value::Error(ExcelError::at_place(detail)),
            _ => self.others.get(usize::try_from(detail).ok()?)?.clone(),
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.packed.len()
    }

    /// Blanks up to `len` elements.
    pub(crate) fn fill(&mut self, len: usize) {
        self.packed.resize(self.packed.len().max(len), BLANK);
    }

    /// How many more elements there has to be room for before it holds `len`.
    pub(crate) fn short_of(&self, len: usize) -> usize {
        if len <= self.packed.capacity() {
            return 0;
        }
        len.max(self.packed.capacity() * 2) - self.packed.len()
    }

    pub(crate) fn reserve(&mut self, more: usize) {
        self.packed.reserve_exact(more);
    }

    /// The first error of the first `len`.
    pub(crate) fn error(&self, len: usize) -> Option<ExcelError> {
        let bits = self.packed.iter().take(len).find(|bits| *bits & !DETAIL == ERROR)?;
        Some(ExcelError::at_place(bits & DETAIL))
    }

    /// The numbers of the first `len`, ordered.
    pub(crate) fn numbers(&self, len: usize) -> Vec<f64> {
        let numbers = self
            .packed
            .iter()
            .take(len)
            .filter(|bits| *bits & NO_NUMBER != NO_NUMBER);
        let mut numbers: Vec<f64> = numbers.map(|bits| f64::from_bits(*bits)).collect();
        numbers.sort_by(f64::total_cmp);
        numbers
    }

    /// An element as a factor: 0 where it is no number.
    fn factor(&self, index: usize) -> f64 {
        match self.packed.get(index) {
            Some(bits) if bits & NO_NUMBER != NO_NUMBER => f64::from_bits(*bits),
            Some(bits) if bits & !DETAIL == OTHER => match self.get(index) {
                Some(Value::Number(n)) => n,
                _ => 0.0,
            },
            _ => 0.0,
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        self.packed.capacity() * size_of::<u64>() + self.others.capacity() * size_of::<Value>()
    }
}

/// Bytes counted as long as what takes them is held.
#[derive(Debug, Default)]
pub(crate) struct Charge {
    total: Rc<Cell<usize>>,
    bytes: usize,
}

impl Charge {
    pub(crate) fn new(total: &Rc<Cell<usize>>, bytes: usize) -> Charge {
        let mut charge = Charge {
            total: Rc::clone(total),
            bytes: 0,
        };
        charge.add(bytes);
        charge
    }

    fn add(&mut self, bytes: usize) {
        self.bytes += bytes;
        self.total.set(self.total.get() + bytes);
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        self.total.set(self.total.get().saturating_sub(self.bytes));
    }
}

/// Rows and columns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Size {
    pub(crate) rows: u32,
    pub(crate) columns: u32,
}

impl Size {
    pub(crate) const ONE: Size = Size { rows: 1, columns: 1 };

    /// A range's or an array's; `None` for one value.
    pub(crate) fn of(operand: &Operand) -> Option<Size> {
        match operand {
            Operand::Area(area) => Some(Size {
                rows: area.last.row - area.first.row + 1,
                columns: area.last.column - area.first.column + 1,
            }),
            Operand::Array(array) => Some(array.size),
            _ => None,
        }
    }

    pub(crate) fn elements(self) -> usize {
        self.rows as usize * self.columns as usize
    }
}

/// What an operation made for each element of its operands, or part of it while one of the
/// cells it needs is calculated first.
#[derive(Debug)]
pub(crate) struct Array {
    size: Size,
    /// The rows held.
    held: u32,
    elements: Elements,
    charge: Charge,
}

impl Array {
    /// One with room for `held` rows, already counted in `charge`.
    pub(crate) fn new(size: Size, held: u32, charge: Charge) -> Array {
        let elements = Elements {
            packed: Vec::with_capacity(Array::length(size, held)),
            others: Vec::new(),
        };
        Array {
            size,
            held,
            elements,
            charge,
        }
    }

    fn length(size: Size, held: u32) -> usize {
        held as usize * size.columns as usize
    }

    /// The bytes [`Array::new`] takes.
    pub(crate) fn room(size: Size, held: u32) -> usize {
        size_of::<Array>() + Array::length(size, held) * size_of::<u64>()
    }

    /// The next element, row by row. Whether it takes bytes not asked for before.
    pub(crate) fn push(&mut self, value: Value) -> bool {
        let text = match &value {
            Value::Text(text) => TEXT + text.len(),
            _ => 0,
        };
        self.charge.add(text);
        self.elements.push(value);
        text > 0
    }

    pub(crate) fn size(&self) -> Size {
        self.size
    }

    /// Each element, those of the rows not held too, and how many came before it; a blank as
    /// the empty text it is to a function over many values, which counts it and no more.
    pub(crate) fn visit(&self, visit: &mut dyn FnMut(&Value, u64) -> Result<(), Fault>) -> Result<(), Fault> {
        let empty = Value::Text("".into());
        let mut done = 0;
        for row in 0..self.size.rows {
            for column in 0..self.size.columns {
                match View::Array(self).get(row, column) {
                    Value::Blank => visit(&empty, done)?,
                    value => visit(&value, done)?,
                }
                done += 1;
            }
        }
        Ok(())
    }

    /// Row and column of each element it does not hold yet.
    fn missing(&self) -> impl Iterator<Item = (u32, u32)> {
        let columns = self.size.columns;
        let next = u32::try_from(self.elements.len() / columns as usize).unwrap_or(u32::MAX);
        let start = u32::try_from(self.elements.len() % columns as usize).unwrap_or(0);
        let rows = (next..self.held).flat_map(move |row| (0..columns).map(move |column| (row, column)));
        rows.skip(start as usize)
    }

    /// Whether it holds all it will.
    pub(crate) fn whole(&self) -> bool {
        self.elements.len() >= Array::length(self.size, self.held)
    }
}

/// An operand by row and column.
pub(crate) enum View<'a> {
    One(Value),
    Range {
        size: Size,
        column: Arc<Column>,
        /// Its bytes, where the results do not hold it.
        _charge: Option<Charge>,
    },
    Array(&'a Array),
}

impl View<'_> {
    pub(crate) fn size(&self) -> Size {
        match self {
            View::One(_) => Size::ONE,
            View::Range { size, .. } => *size,
            View::Array(array) => array.size,
        }
    }

    /// The rows after which every row is the same as the last of them.
    pub(crate) fn held(&self) -> u32 {
        match self {
            View::One(_) => 1,
            View::Range { size, column, .. } => {
                let stored = column.values.len().div_ceil(size.columns as usize);
                u32::try_from(stored + 1).map_or(size.rows, |rows| rows.min(size.rows))
            }
            View::Array(array) => array.held,
        }
    }

    /// The place of an element inside its size among those held.
    fn place(&self, row: u32, column: u32) -> usize {
        let row = match self {
            View::Array(array) => row.min(array.held.saturating_sub(1)),
            _ => row,
        };
        row as usize * self.size().columns as usize + column as usize
    }

    pub(crate) fn get(&self, row: u32, column: u32) -> Value {
        let place = self.place(row, column);
        let held = match self {
            View::One(value) => return value.clone(),
            View::Range { column, .. } => column.values.get(place),
            View::Array(array) => array.elements.get(place),
        };
        held.unwrap_or(Value::Blank)
    }

    /// The element as a factor: 0 where it is no number.
    pub(crate) fn factor(&self, row: u32, column: u32) -> f64 {
        let place = self.place(row, column);
        match self {
            View::One(Value::Number(n)) => *n,
            View::One(_) => 0.0,
            View::Range { column, .. } => column.values.factor(place),
            View::Array(array) => array.elements.factor(place),
        }
    }

    /// Its first error, row by row.
    pub(crate) fn error(&self) -> Option<ExcelError> {
        match self {
            View::One(Value::Error(error)) => Some(*error),
            View::One(_) => None,
            View::Range { column, size, .. } => column.values.error(size.elements()),
            View::Array(array) => array.elements.error(usize::MAX),
        }
    }

    /// The element at a place of a larger array: a single row or column repeats, and past the
    /// end of any other there is none.
    fn spread(&self, row: u32, column: u32) -> Option<Value> {
        let size = self.size();
        let row = if size.rows == 1 { 0 } else { row };
        let column = if size.columns == 1 { 0 } else { column };
        (row < size.rows && column < size.columns).then(|| self.get(row, column))
    }

    /// The rows that differ of an array of `rows` made from it.
    fn spread_held(&self, rows: u32) -> u32 {
        match self.size().rows {
            1 => 1,
            own if own < rows => own + 1,
            _ => self.held(),
        }
    }
}

/// Each operand by row and column, every range calculated before the first is looked at.
pub(crate) fn views<'a>(
    reader: &mut dyn Reader,
    operands: impl Iterator<Item = &'a Operand> + Clone,
) -> Result<Vec<View<'a>>, Halt> {
    for operand in operands.clone() {
        if let Operand::Area(area) = operand {
            if area.first != area.last {
                reader.column(area, Want::Values)?;
            }
        }
    }
    operands.map(|operand| reader.view(operand)).collect()
}

/// Whether an operation is done for each element of an operand.
pub(crate) fn by_element(within: In, operand: &Operand) -> bool {
    match operand {
        Operand::Array(_) => matches!(within, In::Each | In::Made),
        Operand::Area(area) => area.first != area.last && matches!(within, In::Each | In::Range),
        _ => false,
    }
}

/// `run` for each element of the operands taken [`by_element`], the others the same for each;
/// `made` goes on where it was left. Of an `operator`, [`A_CELL`] elements count as a cell, and
/// one that an operand is too short for is `#N/A`; a function is given that as its argument.
pub(crate) fn each(
    reader: &mut dyn Reader,
    operands: &[Operand],
    within: fn(u8) -> In,
    operator: bool,
    made: &mut Option<Array>,
    mut run: impl FnMut(&mut dyn Reader, &[Operand]) -> Result<Operand, Halt>,
) -> Result<(), Halt> {
    let taken = (0..=u8::MAX).zip(operands);
    let taken: Vec<_> = taken
        .filter(|(index, operand)| by_element(within(*index), operand))
        .collect();
    let views = views(reader, taken.iter().map(|(_, operand)| *operand))?;
    let mut given = Vec::with_capacity(operands.len());
    for (index, operand) in (0..=u8::MAX).zip(operands) {
        given.push(match operand {
            Operand::Area(area) if within(index) == In::Each => Operand::Value(if area.first == area.last {
                reader.cell(area.first)?
            } else {
                Value::Blank
            }),
            operand => operand.clone(),
        });
    }
    let size = views.iter().map(View::size).fold(Size::ONE, |a, b| Size {
        rows: a.rows.max(b.rows),
        columns: a.columns.max(b.columns),
    });
    let held = views.iter().map(|view| view.spread_held(size.rows)).max();
    let held = held.unwrap_or(1).min(size.rows);
    let array = match made {
        Some(array) => array,
        None => made.insert(reader.array(size, held)?),
    };
    let every = if operator { A_CELL } else { 1 };
    for (row, column) in array.missing() {
        if array.elements.len() % every == 0 {
            reader.elements(A_CELL)?;
        }
        let mut short = false;
        for ((index, _), view) in taken.iter().zip(&views) {
            let value = view.spread(row, column);
            short |= value.is_none();
            if let Some(slot) = given.get_mut(usize::from(*index)) {
                *slot = Operand::Value(value.unwrap_or(NONE_THERE));
            }
        }
        let value = if short && operator {
            NONE_THERE
        } else {
            match run(reader, &given).and_then(|found| reader.value(&found)) {
                Ok(value) => value,
                Err(Halt::Fault(Fault::Error(error))) => Value::Error(error),
                Err(halt) => return Err(halt),
            }
        };
        if array.push(value) {
            reader.room(0)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_value_comes_back_as_it_was_and_no_number_as_another_kind() {
        let mut values = vec![
            Value::Blank,
            Value::Bool(false),
            Value::Bool(true),
            Value::Text("".into()),
        ];
        values.push(Value::Text("12".into()));
        values.extend((0..7).map(|place| Value::Error(ExcelError::at_place(place))));
        let least = f64::from_bits(1);
        for n in [
            0.0,
            -0.0,
            1.5,
            -2.0,
            least,
            -least,
            f64::MIN_POSITIVE,
            f64::MAX,
            f64::MIN,
        ] {
            values.push(Value::Number(n));
        }
        // no number: infinities, and what is packed for the other kinds, as a number's bits
        for bits in [
            NO_NUMBER,
            BLANK,
            FALSE,
            TRUE,
            ERROR,
            ERROR | 6,
            OTHER,
            OTHER | 1,
            !0,
            NO_NUMBER | 1,
        ] {
            for sign in [0, 1 << 63] {
                values.push(Value::Number(f64::from_bits(bits | sign)));
            }
        }
        let mut elements = Elements::default();
        values.iter().for_each(|value| elements.push(value.clone()));
        elements.fill(values.len() + 1);
        assert_eq!(elements.get(values.len()), Some(Value::Blank));
        assert_eq!(elements.get(values.len() + 1), None);
        for (index, value) in values.iter().enumerate() {
            let found = elements.get(index).unwrap();
            match (&found, value) {
                (Value::Number(a), Value::Number(b)) => assert_eq!(a.to_bits(), b.to_bits()),
                _ => assert_eq!(&found, value),
            }
            let factor = elements.factor(index);
            match value {
                Value::Number(n) => assert_eq!(factor.to_bits(), n.to_bits()),
                _ => assert_eq!(factor.to_bits(), 0),
            }
        }
        assert_eq!(elements.error(5), None);
        assert_eq!(elements.error(values.len()), Some(ExcelError::Null));
    }
}
