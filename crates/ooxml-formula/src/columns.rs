//! Owns: what reading a range once finds ([`Column`]), kept with the results, so that the
//! many formulas that look into one range do not each read all of it: that its cells are
//! calculated, which lines hold a value ([`Want::Keys`]), how each kind of value is ordered
//! ([`Want::Order`]), or every value ([`Want::Values`]), and its numbers in order
//! ([`Want::Ranks`]). A range that goes on further down (`A$1:A9` after `A$1:A8`) reads the
//! cells it adds.
//!
//! Must not: say what a formula finds beyond what [`Key`] takes for the same value.

use crate::arrays::Elements;
use crate::evaluate::Setup;
use crate::number::rounded;
use crate::text::{self, Reading};
use crate::value::{Area, Cell, ExcelError, On, Value};
use foldhash::fast::RandomState;
use ooxml_base::Rests;
use std::collections::hash_map::{Entry, HashMap};
use std::sync::Arc;

/// What a range is read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Want {
    /// Its cells calculated, no more.
    Cells,
    Keys,
    Order,
    Values,
    /// The same, and its numbers ordered.
    Ranks,
}

/// What a criterion takes for one value: numbers with the same 15 digits and text that reads
/// as such a number, text case aside.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Number(u64),
    Text(Arc<str>),
    Bool(bool),
    Error(ExcelError),
}

impl Key {
    /// `None` for a blank; `point` as [`text::reading`] has it.
    pub(crate) fn of(value: &Value, point: bool) -> Option<Key> {
        Some(match value {
            Value::Number(n) => Key::Number(rounded(*n).to_bits()),
            Value::Bool(b) => Key::Bool(*b),
            Value::Error(e) => Key::Error(*e),
            Value::Text(t) => match text::reading(t, point) {
                Reading::Number(n) => Key::Number(rounded(n).to_bits()),
                Reading::Unsure | Reading::Words => Key::Text(text::folded(t)),
            },
            Value::Blank | Value::NotCalculated(_) => return None,
        })
    }
}

/// The lines that hold a key, in the range's order: a key held once takes no memory of its own.
#[derive(Debug)]
struct Lines {
    first: u32,
    more: Vec<u32>,
}

/// The lines of one kind of value (numbers, text, logical values), in the range's order.
#[derive(Debug, Default)]
struct Ordered {
    lines: Vec<u32>,
    /// The greatest so far: up to `broken` the one before.
    before: Option<Value>,
    /// The first line that is less than the one before it, or not known to be more.
    broken: Option<u32>,
    /// From the one before `broken`, each line that is the greatest so far.
    tops: Vec<u32>,
    /// The first line not known to be more or less than the greatest before it.
    doubt: Option<u32>,
}

/// What reading a range found, up to a cell; a line is a row or column of it, from 0.
#[derive(Debug, Default)]
pub(crate) struct Column {
    /// The last stored cell read, and the end of the last range read whole.
    pub(crate) seen: Option<Cell>,
    pub(crate) whole: Option<Cell>,
    /// The first cell that is not calculated.
    pub(crate) not: Option<(Cell, Value)>,
    /// The first cell that rests on a value not vouched for, on the day, on the moment.
    unverified: Option<Cell>,
    day: Option<Cell>,
    moment: Option<Cell>,
    keys: HashMap<Key, Lines, RandomState>,
    /// The bytes of every [`Lines::more`].
    more: usize,
    /// The first line of a text that may be a number, and of one with characters whose case
    /// or likeness was not measured.
    unsure: Option<u32>,
    strange: Option<u32>,
    ordered: [Ordered; 3],
    /// Every element row by row to the last stored one, of a range of any width.
    pub(crate) values: Elements,
    /// Its numbers ordered, and its first error ([`Want::Ranks`]).
    ranks: (Vec<f64>, Option<ExcelError>),
    texts: usize,
}

/// A cell's line in a range of one column or one row.
pub(crate) fn line(area: &Area, at: Cell) -> u32 {
    if area.first.column == area.last.column {
        at.row - area.first.row
    } else {
        at.column - area.first.column
    }
}

/// A cell's place in a range, row by row.
pub(crate) fn element(area: &Area, at: Cell) -> usize {
    let width = (area.last.column - area.first.column) as usize + 1;
    (at.row - area.first.row) as usize * width + (at.column - area.first.column) as usize
}

/// The cell at a [`line`] of one row or column.
pub(crate) fn at_line(area: &Area, line: u32) -> Cell {
    if area.first.column == area.last.column {
        Cell {
            row: area.first.row + line,
            ..area.first
        }
    } else {
        Cell {
            column: area.first.column + line,
            ..area.first
        }
    }
}

/// The kinds of value a lookup tells apart; `None` for what it passes over.
pub(crate) fn kind(value: &Value) -> Option<usize> {
    match value {
        Value::Number(_) => Some(0),
        Value::Text(_) => Some(1),
        Value::Bool(_) => Some(2),
        Value::Blank | Value::Error(_) | Value::NotCalculated(_) => None,
    }
}

impl Column {
    /// Whether all is known of the range that ends at `last`.
    pub(crate) fn covers(&self, last: Cell) -> bool {
        self.whole.is_some_and(|whole| whole >= last) || self.not.as_ref().is_some_and(|(at, _)| *at <= last)
    }

    /// What the range that ends at `last` rests on.
    pub(crate) fn on(&self, last: Cell) -> On {
        let within = |first: Option<Cell>| first.is_some_and(|at| at <= last);
        On {
            unverified: within(self.unverified),
            rests: match (within(self.moment), within(self.day)) {
                (true, _) => Rests::Moment,
                (false, true) => Rests::Day,
                (false, false) => Rests::Neither,
            },
        }
    }

    /// What any of it rests on of the clock.
    pub(crate) fn rests(&self) -> Rests {
        let day = self.day.map_or(Rests::Neither, |_| Rests::Day);
        self.moment.map_or(day, |_| Rests::Moment)
    }

    /// The next stored cell, at `at`, rests on `on`.
    pub(crate) fn note(&mut self, at: Cell, on: On) {
        let first = match on.rests {
            Rests::Neither => None,
            Rests::Day => Some(&mut self.day),
            Rests::Moment => Some(&mut self.moment),
        };
        for first in first.into_iter().chain(on.unverified.then_some(&mut self.unverified)) {
            first.get_or_insert(at);
        }
    }

    /// The next stored cell of `area`.
    pub(crate) fn put(&mut self, area: &Area, at: Cell, value: &Value, want: Want, setup: &Setup) {
        self.seen = Some(at);
        match want {
            Want::Cells => {}
            Want::Keys => self.put_key(line(area, at), value, setup.en_us),
            Want::Values | Want::Ranks => {
                self.values.fill(element(area, at));
                self.values.push(value.clone());
                if let Value::Text(t) = value {
                    self.texts += t.len() + 16;
                }
            }
            Want::Order => {
                let Some(ordered) = kind(value).and_then(|kind| self.ordered.get_mut(kind)) else {
                    return;
                };
                let line = line(area, at);
                let order = ordered.before.as_ref().map(|b| text::ordered(b, value, setup.letters));
                let goes_on = order.is_none_or(|order| order.is_ok_and(std::cmp::Ordering::is_le));
                if !goes_on {
                    if ordered.broken.is_none() {
                        ordered.broken = Some(line);
                        ordered.tops.extend(ordered.lines.last());
                    }
                    if matches!(order, Some(Err(_))) {
                        ordered.doubt.get_or_insert(line);
                    }
                } else if ordered.broken.is_some() {
                    ordered.tops.push(line);
                }
                ordered.lines.push(line);
                if goes_on {
                    ordered.before = Some(value.clone());
                }
            }
        }
    }

    /// Its numbers ordered and its first error found, once it is read whole.
    pub(crate) fn rank(&mut self) {
        let len = self.values.len();
        self.ranks = (self.values.numbers(len), self.values.error(len));
    }

    /// The numbers of the range of so many elements, ordered, or its first error; `None` where
    /// more was read.
    pub(crate) fn ranks(&self, elements: usize) -> Option<Result<&[f64], ExcelError>> {
        let (numbers, error) = &self.ranks;
        (self.values.len() <= elements).then(|| error.map_or(Ok(numbers.as_slice()), Err))
    }

    fn put_key(&mut self, line: u32, value: &Value, point: bool) {
        let Some(key) = Key::of(value, point) else { return };
        if let (Key::Text(folded), Value::Text(t)) = (&key, value) {
            if matches!(text::reading(t, point), Reading::Unsure) {
                self.unsure.get_or_insert(line);
            }
            if text::strange(t) {
                self.strange.get_or_insert(line);
            }
            self.texts += folded.len() + 16;
        }
        match self.keys.entry(key) {
            Entry::Vacant(place) => {
                let more = Vec::new();
                place.insert(Lines { first: line, more });
            }
            Entry::Occupied(place) => {
                let more = &mut place.into_mut().more;
                let before = more.capacity();
                more.push(line);
                self.more += (more.capacity() - before) * size_of::<u32>();
            }
        }
    }

    /// Whether the lines of `key` up to `last` are all a criterion finds there: `false` where
    /// a text may be the same number or the same text, not measured.
    pub(crate) fn sure(&self, key: &Key, last: u32) -> bool {
        let doubt = match key {
            Key::Number(_) => self.unsure,
            Key::Text(_) => self.strange,
            Key::Bool(_) | Key::Error(_) => None,
        };
        doubt.is_none_or(|line| line > last)
    }

    /// The lines that hold `key`, up to `last`.
    pub(crate) fn lines<'c>(&'c self, key: &Key, last: u32) -> impl Iterator<Item = u32> + 'c {
        let lines = self.keys.get(key).into_iter();
        let lines = lines.flat_map(|lines| std::iter::once(lines.first).chain(lines.more.iter().copied()));
        lines.take_while(move |line| *line <= last)
    }

    /// The same, from `last` up.
    pub(crate) fn lines_up<'c>(&'c self, key: &Key, last: u32) -> impl Iterator<Item = u32> + 'c {
        let lines = self.keys.get(key).filter(|lines| lines.first <= last).into_iter();
        lines.flat_map(move |lines| {
            let more = lines.more.partition_point(|line| *line <= last);
            let more = lines.more.iter().take(more).rev().copied();
            more.chain(std::iter::once(lines.first))
        })
    }

    /// How many lines hold `key`, up to `last`: found by halves, however many there are.
    pub(crate) fn count(&self, key: &Key, last: u32) -> u32 {
        let Some(lines) = self.keys.get(key).filter(|lines| lines.first <= last) else {
            return 0;
        };
        let more = lines.more.partition_point(|line| *line <= last);
        1 + u32::try_from(more).unwrap_or(u32::MAX - 1)
    }

    /// The lines of a kind of value up to `last`, and whether they are in order.
    pub(crate) fn ordered(&self, kind: usize, last: u32) -> (&[u32], bool) {
        let Some(ordered) = self.ordered.get(kind) else {
            return (&[], true);
        };
        let count = ordered.lines.partition_point(|line| *line <= last);
        let lines = ordered.lines.get(..count).unwrap_or_default();
        (lines, ordered.broken.is_none_or(|line| line > last))
    }

    /// The line of the greatest of a kind of value up to `last`, where they are out of order;
    /// `None` where it is not known.
    pub(crate) fn greatest(&self, kind: usize, last: u32) -> Option<u32> {
        let ordered = self.ordered.get(kind)?;
        if ordered.doubt.is_some_and(|line| line <= last) {
            return None;
        }
        let count = ordered.tops.partition_point(|line| *line <= last);
        ordered.tops.get(count.checked_sub(1)?).copied()
    }

    /// The bytes it takes.
    pub(crate) fn bytes(&self) -> usize {
        let lines = self
            .ordered
            .iter()
            .map(|o| (o.lines.capacity() + o.tops.capacity()) * 4)
            .sum::<usize>();
        size_of::<Column>()
            + self.keys.capacity() * (size_of::<(Key, Lines)>() + 1)
            + self.more
            + lines
            + self.texts
            + self.values.bytes()
            + self.ranks.0.capacity() * size_of::<f64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::number::compare;

    #[test]
    fn numbers_have_one_key_where_they_compare_equal() {
        let base = 0.3f64;
        for ulps in 0..40u64 {
            for near in [
                f64::from_bits(base.to_bits() + ulps),
                f64::from_bits(base.to_bits() - ulps),
            ] {
                let same = Key::of(&Value::Number(near), true) == Key::of(&Value::Number(base), true);
                assert_eq!(same, compare(near, base).is_eq(), "{near:?}");
            }
        }
    }
}
