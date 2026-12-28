//! Owns: `COUNTIF`, `SUMIF`, `AVERAGEIF`, their `...IFS`, `MAXIFS`, `MINIFS` and `COUNTBLANK`: what a criterion
//! says ([`Criterion`]), and the cells of its range that meet it.
//!
//! Must not: take a text for a number or date only some regions read as one: a cell or a
//! criterion where that would matter is not calculated.

use crate::collate::Letters;
use crate::columns::{at_line, line, Column, Key, Want};
use crate::evaluate::{Halt, Operand, Reader, Setup};
use crate::functions::range;
use crate::grid::{MAX_COLUMN, MAX_ROW};
use crate::lookup::too_long;
use crate::number::{compare, kept};
use crate::text::{self, Reading};
use crate::value::{Area, Cell, ExcelError, Fault, Value};
use std::cmp::Ordering;
use std::sync::Arc;

/// How a cell stands to a criterion's value.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Is {
    Equal,
    Not,
    Less,
    AtMost,
    More,
    AtLeast,
}

impl Is {
    /// The operators a criterion's text may start with.
    const MARKS: [(&'static str, Is); 6] = [
        ("<>", Is::Not),
        ("<=", Is::AtMost),
        (">=", Is::AtLeast),
        ("=", Is::Equal),
        ("<", Is::Less),
        (">", Is::More),
    ];

    fn takes(self, order: Ordering) -> bool {
        match self {
            Is::Equal => order.is_eq(),
            Is::Not => order.is_ne(),
            Is::Less => order.is_lt(),
            Is::AtMost => order.is_le(),
            Is::More => order.is_gt(),
            Is::AtLeast => order.is_ge(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Wanted {
    /// A value of one kind: a number, a logical value, an error, or text; the text one that
    /// some region may read as a number, too.
    Value(Value),
    /// A text with `*` or `?`.
    Like(Arc<str>),
    /// Nothing after the operator: a blank, and for `""` alone an empty text too.
    Blank {
        or_empty: bool,
    },
    Nothing,
}

/// What a cell has to be.
#[derive(Debug, Clone, PartialEq)]
struct Criterion {
    is: Is,
    wanted: Wanted,
    /// As [`text::reading`] has it.
    point: bool,
    letters: Letters,
}

impl Criterion {
    fn of(value: Value, setup: Setup) -> Result<Criterion, Fault> {
        let (point, letters) = (setup.en_us, setup.letters);
        let Value::Text(text) = value else {
            let value = if value == Value::Blank {
                Value::Number(0.0)
            } else {
                value
            };
            return Ok(Criterion {
                is: Is::Equal,
                wanted: Wanted::Value(value),
                point,
                letters,
            });
        };
        if too_long(&text) {
            return Err(Fault::Error(ExcelError::Value));
        }
        let mark = Is::MARKS.iter().find(|(mark, _)| text.starts_with(mark));
        let (is, rest) = mark.map_or((Is::Equal, &*text), |(mark, is)| (*is, text.split_at(mark.len()).1));
        let wanted = if rest.is_empty() {
            match is {
                Is::Equal | Is::Not => Wanted::Blank {
                    or_empty: text.is_empty(),
                },
                _ => Wanted::Nothing,
            }
        } else if matches!(is, Is::Equal | Is::Not) && rest.contains(['*', '?']) {
            Wanted::Like(rest.into())
        } else if let Some(logical) = text::logical(rest) {
            Wanted::Value(Value::Bool(logical))
        } else if let Some(error) = ExcelError::from_code(rest) {
            Wanted::Value(Value::Error(error))
        } else if rest.starts_with('#') && rest.ends_with(['!', '?']) {
            return Err(Fault::Unmeasured("error_code"));
        } else if let Reading::Number(n) = text::reading(rest, point) {
            Wanted::Value(Value::Number(n))
        } else {
            Wanted::Value(Value::Text(rest.into()))
        };
        Ok(Criterion {
            is,
            wanted,
            point,
            letters,
        })
    }

    /// The key of the cells that meet it, where one says it.
    fn key(&self) -> Option<Key> {
        match &self.wanted {
            Wanted::Value(Value::Text(t)) if text::strange(t) || text::reading(t, self.point) == Reading::Unsure => {
                None
            }
            Wanted::Value(value) if self.is == Is::Equal => Key::of(value, self.point),
            _ => None,
        }
    }

    fn met(&self, reader: &mut dyn Reader, cell: &Value) -> Result<bool, Halt> {
        let is = self.is;
        let unlike = is == Is::Not; // a value of another kind
        Ok(match (&self.wanted, cell) {
            (Wanted::Nothing, _) => false,
            (Wanted::Blank { or_empty }, cell) => {
                let blank = *cell == Value::Blank || (*or_empty && matches!(cell, Value::Text(t) if t.is_empty()));
                blank != unlike
            }
            (Wanted::Like(pattern), Value::Text(t)) => reader.like(pattern, t)? != unlike,
            (Wanted::Value(Value::Number(n)), Value::Number(cell)) => is.takes(compare(*cell, *n)),
            (Wanted::Value(Value::Number(n)), Value::Text(t)) if is == Is::Equal => {
                match text::reading(t, self.point) {
                    Reading::Number(cell) => compare(cell, *n).is_eq(),
                    Reading::Words => false,
                    Reading::Unsure => return Err(Fault::Unmeasured("text_number").into()),
                }
            }
            (Wanted::Value(Value::Bool(b)), Value::Bool(cell)) => is.takes(cell.cmp(b)),
            (Wanted::Value(Value::Error(e)), Value::Error(cell)) => match is {
                Is::Equal => cell == e,
                Is::Not => cell != e,
                _ => return Err(Fault::Unmeasured("error_order").into()),
            },
            (Wanted::Value(Value::Text(wanted)), cell) => self.text_met(wanted, cell)?,
            _ => unlike,
        })
    }

    fn text_met(&self, wanted: &str, cell: &Value) -> Result<bool, Fault> {
        let unsure = text::reading(wanted, self.point) == Reading::Unsure;
        let doubt = Err(Fault::Unmeasured("text_number"));
        match (cell, self.is) {
            (Value::Number(_), _) if unsure => doubt,
            (Value::Text(cell), Is::Equal | Is::Not) => {
                let equal = text::equal(cell, wanted)?;
                // a number text is not left out by `<>`, and is met by another way to write it
                if unsure
                    && equal == (self.is == Is::Not)
                    && (equal || text::reading(cell, self.point) != Reading::Words)
                {
                    return doubt;
                }
                Ok(equal == (self.is == Is::Equal))
            }
            (Value::Text(_), _) if unsure => doubt,
            (Value::Text(cell), is) => Ok(is.takes(if text::equal(cell, wanted)? {
                Ordering::Equal
            } else {
                text::order(cell, wanted, self.letters)?
            })),
            _ => Ok(self.is == Is::Not),
        }
    }
}

/// The ranges and criteria of one function, all of one size.
struct Conditions(Vec<(Area, Criterion)>);

/// The cell of `area` that `at` is in `of`.
fn beside(area: &Area, of: &Area, at: Cell) -> Cell {
    Cell {
        row: area.first.row + (at.row - of.first.row),
        column: area.first.column + (at.column - of.first.column),
        ..area.first
    }
}

fn size(area: &Area) -> (u32, u32) {
    (area.last.row - area.first.row, area.last.column - area.first.column)
}

impl Conditions {
    fn of(reader: &mut dyn Reader, pairs: &[Operand]) -> Result<Conditions, Halt> {
        let ranges = pairs.iter().step_by(2).map(range);
        let ranges = ranges.collect::<Result<Vec<_>, _>>()?;
        if ranges.len() * 2 != pairs.len() {
            return Err(Fault::Unmeasured("argument").into());
        }
        let mut conditions = Vec::with_capacity(ranges.len());
        for (area, criterion) in ranges.iter().zip(pairs.iter().skip(1).step_by(2)) {
            let criterion = Criterion::of(reader.value(criterion)?, reader.setup())?;
            if ranges.first().map(size) != Some(size(area)) {
                return Err(Fault::Error(ExcelError::Value).into());
            }
            conditions.push((*area, criterion));
        }
        Ok(Conditions(conditions))
    }

    /// Whether the conditions but `known` are met beside `at` of `of`, and all their cells
    /// before `count` conditions.
    fn met(&self, reader: &mut dyn Reader, of: &Area, at: Cell, known: usize, count: usize) -> Result<bool, Halt> {
        for (index, (area, criterion)) in self.0.iter().enumerate().take(count) {
            if index == known {
                continue;
            }
            let cell = reader.cell(beside(area, of, at))?;
            if !criterion.met(reader, &cell)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Every range calculated; the condition the fewest cells meet by their key, if any.
    fn fewest(&self, reader: &mut dyn Reader) -> Result<Option<(usize, Arc<Column>, Key)>, Halt> {
        let mut fewest: Option<(usize, Arc<Column>, Key)> = None;
        let mut least = u32::MAX;
        for (index, (area, criterion)) in self.0.iter().enumerate() {
            let one = area.first.row == area.last.row || area.first.column == area.last.column;
            let Some(key) = criterion.key().filter(|_| one) else {
                reader.column(area, Want::Cells)?;
                continue;
            };
            let column = reader.column(area, Want::Keys)?;
            let last = line(area, area.last);
            if column.sure(&key, last) {
                let count = column.count(&key, last);
                if fewest.is_none() || count < least {
                    (fewest, least) = (Some((index, column, key)), count);
                }
            }
        }
        Ok(fewest)
    }

    /// Each cell that meets them all, in the first range's order, given beside in `values`;
    /// blank ones there left out.
    fn each(
        &self,
        reader: &mut dyn Reader,
        values: &Area,
        visit: &mut dyn FnMut(&Value) -> Result<(), Fault>,
    ) -> Result<(), Halt> {
        reader.column(values, Want::Cells)?;
        let all = self.0.len();
        if let Some((index, column, key)) = self.fewest(reader)? {
            let Some((area, _)) = self.0.get(index) else {
                return Ok(());
            };
            for line in column.lines(&key, line(area, area.last)) {
                let at = at_line(area, line);
                if self.met(reader, area, at, index, all)? {
                    visit(&reader.cell(beside(values, area, at))?)?;
                }
            }
            return Ok(());
        }
        let mut after = None;
        while let Some((at, value)) = reader.next(values, after)? {
            after = Some(at);
            if matches!(value, Value::Number(_) | Value::Error(_)) && self.met(reader, values, at, all, all)? {
                visit(&value)?;
            }
        }
        Ok(())
    }

    /// How many cells meet them all.
    fn count(&self, reader: &mut dyn Reader) -> Result<f64, Halt> {
        let all = self.0.len();
        let Some((first, _)) = self.0.first() else {
            return Ok(0.0);
        };
        if let Some((index, column, key)) = self.fewest(reader)? {
            let Some((area, _)) = self.0.get(index) else {
                return Ok(0.0);
            };
            let last = line(area, area.last);
            if all == 1 {
                return Ok(f64::from(column.count(&key, last)));
            }
            let mut count = 0.0;
            for line in column.lines(&key, last) {
                let at = at_line(area, line);
                count += f64::from(u8::from(self.met(reader, area, at, index, all)?));
            }
            return Ok(count);
        }
        // the cells that are not stored are blank: all counted where every condition is met
        // by a blank, less each stored one that fails (once, at the first it fails)
        let mut sized = None;
        for (index, (_, criterion)) in self.0.iter().enumerate() {
            if !criterion.met(reader, &Value::Blank)? {
                sized = Some(index);
                break;
            }
        }
        let mut count = 0.0;
        for (index, (area, criterion)) in self.0.iter().enumerate() {
            if sized.is_some_and(|sized| sized != index) {
                continue;
            }
            let before = if sized.is_some() { all } else { index };
            let mut after = None;
            while let Some((at, value)) = reader.next(area, after)? {
                after = Some(at);
                let met = criterion.met(reader, &value)?;
                if met == sized.is_some() && self.met(reader, area, at, index, before)? {
                    count += 1.0;
                }
            }
        }
        let (rows, columns) = size(first);
        let whole = (f64::from(rows) + 1.0) * (f64::from(columns) + 1.0);
        Ok(if sized.is_some() { count } else { whole - count })
    }
}

fn split(arguments: &[Operand], at: usize) -> (&[Operand], &[Operand]) {
    arguments.split_at_checked(at).unwrap_or((arguments, &[]))
}

pub(crate) fn count_ifs(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let count = Conditions::of(reader, arguments)?.count(reader)?;
    Ok(Operand::Value(Value::Number(count)))
}

pub(crate) fn count_blank(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let area = range(arguments.first().unwrap_or(&Operand::Missing))?;
    let blank = Criterion::of(Value::Text("".into()), reader.setup())?;
    let count = Conditions(vec![(area, blank)]).count(reader)?;
    Ok(Operand::Value(Value::Number(count)))
}

/// The sum of the cells that meet the conditions, from the first, and how many numbers;
/// without the near-zero rule `SUM` has.
fn sum(reader: &mut dyn Reader, conditions: &Conditions, values: &Area) -> Result<(f64, f64), Halt> {
    let (mut sum, mut count) = (0.0, 0.0);
    conditions.each(reader, values, &mut |value| {
        match value {
            Value::Number(n) => (sum, count) = (sum + n, count + 1.0),
            Value::Error(e) => return Err(Fault::Error(*e)),
            _ => {}
        }
        Ok(())
    })?;
    Ok((kept(sum)?, count))
}

fn average((sum, count): (f64, f64)) -> Result<Operand, Halt> {
    if count == 0.0 {
        return Err(Fault::Error(ExcelError::DivideByZero).into());
    }
    Ok(Operand::Value(Value::Number(kept(sum / count)?)))
}

/// `SUMIF` and `AVERAGEIF`: the third argument says where the cells to add start; how many
/// there are the first says.
fn one(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<(f64, f64), Halt> {
    let (pair, values) = split(arguments, 2);
    let mut tested = range(pair.first().unwrap_or(&Operand::Missing))?;
    let values = values.first().map(range).transpose()?;
    let conditions = Conditions::of(reader, pair)?;
    if let Some(values) = values {
        let (rows, columns) = size(&tested);
        tested = Area {
            first: values.first,
            last: Cell {
                row: values.first.row + rows,
                column: values.first.column + columns,
                ..values.first
            },
        };
        if tested.last.row > MAX_ROW || tested.last.column > MAX_COLUMN {
            return Err(Fault::Unmeasured("off_the_sheet").into());
        }
    }
    sum(reader, &conditions, &tested)
}

/// The conditions of an `...IFS`, and the cells it takes.
fn conditions(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<(Conditions, Area), Halt> {
    let (values, pairs) = split(arguments, 1);
    let values = range(values.first().unwrap_or(&Operand::Missing))?;
    let conditions = Conditions::of(reader, pairs)?;
    if conditions.0.first().map(|(area, _)| size(area)) != Some(size(&values)) {
        return Err(Fault::Error(ExcelError::Value).into());
    }
    Ok((conditions, values))
}

fn many(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<(f64, f64), Halt> {
    let (conditions, values) = conditions(reader, arguments)?;
    sum(reader, &conditions, &values)
}

/// `MAXIFS` and `MINIFS`: 0 where no number meets the conditions.
pub(crate) fn extreme_ifs(reader: &mut dyn Reader, arguments: &[Operand], wanted: Ordering) -> Result<Operand, Halt> {
    let (conditions, values) = conditions(reader, arguments)?;
    let mut best: Option<f64> = None;
    conditions.each(reader, &values, &mut |value| {
        match value {
            Value::Number(n) if best.is_none_or(|b| n.partial_cmp(&b) == Some(wanted)) => best = Some(*n),
            Value::Error(e) => return Err(Fault::Error(*e)),
            _ => {}
        }
        Ok(())
    })?;
    Ok(Operand::Value(Value::Number(best.unwrap_or(0.0))))
}

pub(crate) fn sum_if(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    Ok(Operand::Value(Value::Number(one(reader, arguments)?.0)))
}

pub(crate) fn sum_ifs(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    Ok(Operand::Value(Value::Number(many(reader, arguments)?.0)))
}

pub(crate) fn average_if(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    average(one(reader, arguments)?)
}

pub(crate) fn average_ifs(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    average(many(reader, arguments)?)
}
