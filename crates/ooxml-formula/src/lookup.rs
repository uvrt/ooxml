//! Owns: `MATCH`, `LOOKUP`, `VLOOKUP`, `HLOOKUP`, `XLOOKUP` and `INDEX`: a value found in one row or
//! column of a range or array, and what stands at the place found.
//!
//! Must not: find a value otherwise than Excel was measured to: in a range that is out of
//! order and holds blanks or several kinds of value, a value greater than all of its kind finds
//! the last of them, and nothing else is found but not calculated.

use crate::arrays::{Array, Size, View};
use crate::collate::Letters;
use crate::columns::{at_line, kind, line, Column, Key, Want};
use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::{area, number, truth};
use crate::grid::{MAX_COLUMN, MAX_ROW};
use crate::number::counting;
use crate::text;
use crate::value::{Area, Cell, ExcelError, Fault, Value};
use std::cmp::Ordering;
use std::rc::Rc;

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
    let looked_in = argument(arguments, 1);
    let found = area(looked_in)?;
    let how = match arguments.get(2) {
        None => 1.0,
        Some(how) => counted(reader, how)?,
    };
    let size = Size::of(looked_in).ok_or(NOT_FOUND)?;
    if size.rows > 1 && size.columns > 1 {
        return Err(NOT_FOUND);
    }
    let search = match how {
        0.0 => Search::Exact,
        how if how > 0.0 => Search::Up,
        _ => Search::Down,
    };
    let line = match (looked_in, found) {
        (Operand::Array(array), _) => find_in(reader, &wanted, array, search)?,
        (_, Some(area)) => find(reader, &wanted, &area, search)?,
        _ => None,
    };
    Ok(Operand::Value(Value::Number(f64::from(line.ok_or(NOT_FOUND)?) + 1.0)))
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

/// The place of `line` in one row or column, from its first cell; `None` past the sheet's end.
fn along(first: Cell, line: u32, across: bool) -> Option<Cell> {
    let at = if across {
        Cell {
            column: first.column + line,
            ..first
        }
    } else {
        Cell {
            row: first.row + line,
            ..first
        }
    };
    (at.row <= MAX_ROW && at.column <= MAX_COLUMN).then_some(at)
}

/// `LOOKUP`: looked for by order in the first row of what is wider than high, or else the first
/// column. What stands beside is in the last one, or in a third argument, a row or a column
/// whichever the other is: a range is read on past its end.
pub(crate) fn by_order(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let wanted = wanted(reader, argument(arguments, 0));
    let wanted = match wanted {
        Err(Halt::Fault(fault @ Fault::Error(_))) => Err(fault),
        wanted => Ok(wanted?),
    };
    let (looked_in, given) = (argument(arguments, 1), arguments.get(2));
    for operand in [Some(looked_in), given].into_iter().flatten() {
        if let Operand::Area(area) = operand {
            reader.column(area, Want::Cells)?; // calculated whatever comes of it
        }
    }
    let wanted = wanted?;
    for operand in [Some(looked_in), given].into_iter().flatten() {
        area(operand)?;
        if matches!(operand, Operand::Missing) {
            return Err(VALUE);
        }
    }
    let size = Size::of(looked_in).unwrap_or(Size::ONE);
    let across = size.columns > size.rows;
    let (row, column) = if across { (Some(0), None) } else { (None, Some(0)) };
    let line = match looked_in {
        Operand::Area(area) => find(reader, &wanted, &narrowed(*area, row, column), Search::Up)?,
        Operand::Array(array) if size.rows == 1 || size.columns == 1 => find_in(reader, &wanted, array, Search::Up)?,
        Operand::Array(array) => match part(reader, array, row, column)? {
            Operand::Array(line) => find_in(reader, &wanted, &line, Search::Up)?,
            _ => None,
        },
        value => {
            let mut one = reader.array(Size::ONE, 1)?;
            one.push(value.value().clone());
            find_in(reader, &wanted, &one, Search::Up)?
        }
    };
    let line = line.ok_or(NOT_FOUND)?;
    let (from, across, last) = match given {
        Some(given) => {
            let size = Size::of(given).unwrap_or(Size::ONE);
            if size.rows > 1 && size.columns > 1 {
                return Err(NOT_FOUND);
            }
            (given, size.rows == 1, 0)
        }
        None => (looked_in, across, size.rows.min(size.columns) - 1),
    };
    Ok(Operand::Value(match from {
        Operand::Area(area) => {
            let first = along(area.first, last, !across);
            match first.and_then(|first| along(first, line, across)) {
                Some(at) => reader.cell(at)?,
                None => Value::Blank,
            }
        }
        Operand::Array(array) => {
            let (row, column) = if across { (last, line) } else { (line, last) };
            let size = array.size();
            if row >= size.rows || column >= size.columns {
                return Err(NOT_FOUND);
            }
            View::Array(array).get(row, column)
        }
        value if line == 0 => value.value().clone(),
        _ => return Err(NOT_FOUND),
    }))
}

/// A whole number that may be a row or column.
pub(crate) fn whole(value: f64) -> Option<u32> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // checked
    (0.0..=f64::from(u32::MAX)).contains(&value).then_some(value as u32)
}

/// `INDEX`: a reference, to a row or column whole for 0; of an array, its values there.
pub(crate) fn index(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let from = argument(arguments, 0);
    let size = match Size::of(from) {
        Some(size) => size,
        None => {
            area(from)?;
            Size::ONE
        }
    };
    let mut places = [None; 3];
    for (slot, operand) in places.iter_mut().zip(arguments.iter().skip(1)) {
        *slot = Some(counting(counted(reader, operand)?)?.floor());
    }
    let [first, second, number] = places;
    let first = first.unwrap_or(0.0);
    let (rows, columns) = (size.rows - 1, size.columns - 1);
    let (row, column) = match second {
        Some(second) => (first, second),
        None if rows == 0 => (0.0, first),
        None => (first, 0.0),
    };
    if row < 0.0 || column < 0.0 || number.is_some_and(|n| n < 1.0) {
        return Err(VALUE);
    }
    let is_array = matches!(from, Operand::Array(_)); // the row whole, then
    let one_missing = second.is_none() && rows > 0 && columns > 0 && !is_array;
    if one_missing || number.is_some_and(|n| n > 1.0) {
        return Err(REFERENCE);
    }
    let place = |at: f64, last: u32| match at {
        0.0 => Ok(None),
        at => whole(at - 1.0).filter(|at| *at <= last).map(Some).ok_or(REFERENCE),
    };
    let (row, column) = (place(row, rows)?, place(column, columns)?);
    let area = match from {
        Operand::Area(area) => area,
        Operand::Array(array) => return part(reader, array, row, column),
        value => return Ok(value.clone()),
    };
    Ok(Operand::Area(narrowed(*area, row, column)))
}

/// A row, a column or an element of an array, or all of it.
fn part(reader: &mut dyn Reader, array: &Rc<Array>, row: Option<u32>, column: Option<u32>) -> Result<Operand, Halt> {
    let view = View::Array(array);
    let (whole, held) = (view.size(), view.held());
    let (size, held) = match (row, column) {
        (None, None) => return Ok(Operand::Array(Rc::clone(array))),
        (Some(row), Some(column)) => return Ok(Operand::Value(view.get(row, column))),
        (Some(_), None) => (Size { rows: 1, ..whole }, 1),
        (None, Some(_)) => (Size { columns: 1, ..whole }, held),
    };
    let mut part = reader.array(size, held)?;
    for line in 0..held.max(size.columns) {
        if line % 8 == 0 {
            reader.elements(8)?;
        }
        part.push(view.get(row.unwrap_or(line), column.unwrap_or(line)));
    }
    Ok(Operand::Array(Rc::new(part)))
}

/// [`find`] in the one row or column of an array.
fn find_in(reader: &mut dyn Reader, wanted: &Value, array: &Array, search: Search) -> Result<Option<u32>, Halt> {
    let view = View::Array(array);
    let Size { rows, columns } = view.size();
    let lines = if columns == 1 { view.held() } else { columns };
    let get = |line: u32| {
        if columns == 1 {
            view.get(line, 0)
        } else {
            view.get(0, line)
        }
    };
    if search == Search::Exact {
        let pattern = match wanted {
            Value::Text(t) if t.contains(['*', '?', '~']) => Some(t),
            _ => None,
        };
        for line in 0..lines {
            if line % 8 == 0 {
                reader.elements(8)?;
            }
            let found = match (get(line), pattern) {
                (Value::Text(t), Some(pattern)) => reader.like(pattern, &t)?,
                (value, None) if kind(&value) == kind(wanted) => text::same(&value, wanted)?,
                _ => false,
            };
            if found {
                return Ok(Some(line));
            }
        }
        return Ok(None);
    }
    // the rows after those held are as the last of them
    let more = lines < rows.max(columns);
    let tail = more && kind(&get(lines - 1)).is_some_and(|held| kind(wanted) == Some(held));
    if tail && search == Search::Down {
        return Err(Fault::Unmeasured("lookup_order").into()); // the last of the equal ones
    }
    // as a range: its lines in order, held as long as it is looked into
    let first = reader.at();
    let last = Cell {
        row: first.row + lines - 1,
        ..first
    };
    let as_range = Area { first, last };
    let mut column = Column::default();
    let setup = reader.setup();
    reader.room(lines as usize * size_of::<u64>())?;
    for line in 0..lines {
        reader.elements(1)?;
        let value = get(line);
        if value != Value::Blank {
            column.put(&as_range, at_line(&as_range, line), &value, Want::Order, &setup);
        }
    }
    let in_order = kind(wanted).is_none_or(|kind| column.ordered(kind, lines - 1).1);
    if tail && !in_order {
        return Err(Fault::Unmeasured("lookup_order").into()); // the halves fall among the rows not held
    }
    let found = ordered(
        wanted,
        &column,
        rows.max(columns) - 1,
        search,
        setup.letters,
        &mut |line| {
            reader.elements(1)?;
            Ok(get(line))
        },
    )?;
    Ok(found.map(|line| if tail && line + 1 == lines { rows - 1 } else { line }))
}

/// The line of one row or column that holds `wanted`; values of another kind, blanks and
/// errors are passed over.
fn find(reader: &mut dyn Reader, wanted: &Value, area: &Area, search: Search) -> Result<Option<u32>, Halt> {
    let last = line(area, area.last);
    if search == Search::Exact {
        return match (wanted, Key::of(wanted, reader.setup().en_us)) {
            (Value::Text(t), Some(key)) if !text::strange(t) && !t.contains(['*', '?', '~']) => {
                exact(reader, wanted, &key, area, false)
            }
            (Value::Text(t), _) => like(reader, t, area),
            (_, Some(key)) => exact(reader, wanted, &key, area, false),
            (_, None) => Ok(None),
        };
    }
    let column = reader.column(area, Want::Order)?;
    let letters = reader.setup().letters;
    ordered(wanted, &column, last, search, letters, &mut |line| {
        reader.cell(at_line(area, line))
    })
}

/// The line up to `last` found by order, `get` giving the value of each.
fn ordered(
    wanted: &Value,
    column: &Column,
    last: u32,
    search: Search,
    letters: Letters,
    get: &mut dyn FnMut(u32) -> Result<Value, Halt>,
) -> Result<Option<u32>, Halt> {
    let Some(kind) = kind(wanted) else { return Ok(None) };
    let (lines, in_order) = column.ordered(kind, last);
    let mut compared = |line: u32| Ok::<_, Halt>(text::ordered(&get(line)?, wanted, letters)?);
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
        if let Some(greatest) = column.greatest(kind, last) {
            if text::ordered(&get(greatest)?, wanted, letters) == Ok(Ordering::Less) {
                return Ok(lines.last().copied());
            }
        }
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

/// The first line equal to `wanted`, or the last (`back`): a number to the bit, text case aside.
fn exact(reader: &mut dyn Reader, wanted: &Value, key: &Key, area: &Area, back: bool) -> Result<Option<u32>, Halt> {
    let last = line(area, area.last);
    let column = reader.column(area, Want::Keys)?;
    let mut found = None;
    let (mut down, mut up) = (column.lines(key, last), column.lines_up(key, last));
    while let Some(line) = if back { up.next() } else { down.next() } {
        let value = reader.cell(at_line(area, line))?;
        if kind(&value) == kind(wanted) && text::same(&value, wanted)? {
            found = Some(line);
            break;
        }
    }
    if matches!(key, Key::Text(_)) && !column.sure(key, found.filter(|_| !back).unwrap_or(last)) {
        return Err(Fault::Unmeasured("text_compare").into());
    }
    Ok(found)
}

/// How `XLOOKUP` looks for a value.
#[derive(Clone, Copy)]
struct Sought {
    /// Equal, or else the nearest that is less or greater; `None` for a pattern.
    how: Option<Ordering>,
    /// The last of those that are found, not the first.
    back: bool,
    /// The range is said to be in order, up or down: Excel then looks by halves.
    order: Option<Ordering>,
}

/// `XLOOKUP`: a reference to the row or column of the third argument beside the value found.
pub(crate) fn xlookup(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let wanted = reader.value(argument(arguments, 0))?;
    let (looked_in, given) = (argument(arguments, 1), argument(arguments, 2));
    let looked = reader.view(looked_in)?;
    if let Operand::Area(area) = given {
        reader.column(area, Want::Cells)?;
    }
    let how = reader.value(argument(arguments, 4))?;
    let from = match argument(arguments, 5) {
        Operand::Missing => Value::Number(1.0),
        from => reader.value(from)?,
    };
    if let Value::Error(e) = wanted {
        return Err(Fault::Error(e).into());
    }
    area(looked_in)?;
    area(given)?;
    let (how, from) = (number(&how)?.floor(), number(&from)?.floor());
    let (rows, columns) = (looked.size().rows, looked.size().columns);
    let size = Size::of(given).unwrap_or(Size::ONE);
    let fits = (columns == 1 && rows == size.rows) || (rows == 1 && columns == size.columns);
    let down = columns == 1 && rows == size.rows;
    let how = match how {
        0.0 => Some(Ordering::Equal),
        -1.0 => Some(Ordering::Less),
        1.0 => Some(Ordering::Greater),
        2.0 => None,
        _ => return Err(VALUE),
    };
    let (back, order) = match from {
        1.0 => (false, None),
        -1.0 => (true, None),
        2.0 if how.is_some() => (false, Some(Ordering::Less)),
        -2.0 if how.is_some() => (false, Some(Ordering::Greater)),
        _ => return Err(VALUE),
    };
    if !fits {
        return Err(VALUE);
    }
    // a pattern is a text's alone
    let how = match wanted {
        Value::Text(_) => how,
        _ => how.or(Some(Ordering::Equal)),
    };
    let sought = Sought { how, back, order };
    let Some(line) = sought_in(reader, &wanted, looked_in, &looked, sought)? else {
        return match argument(arguments, 3) {
            Operand::Missing => Err(NOT_FOUND),
            instead => Ok(instead.clone()),
        };
    };
    let (row, column) = if down { (Some(line), None) } else { (None, Some(line)) };
    match given {
        Operand::Area(area) => Ok(Operand::Area(narrowed(*area, row, column))),
        Operand::Array(array) => part(reader, array, row, column),
        value => Ok(value.clone()),
    }
}

/// A row or column of a range, or a cell.
fn narrowed(mut area: Area, row: Option<u32>, column: Option<u32>) -> Area {
    if let Some(row) = row {
        area.first.row += row;
        area.last.row = area.first.row;
    }
    if let Some(column) = column {
        area.first.column += column;
        area.last.column = area.first.column;
    }
    area
}

/// The line `sought`, by what a range is known for where that says it, or value by value.
fn sought_in(
    reader: &mut dyn Reader,
    wanted: &Value,
    operand: &Operand,
    view: &View<'_>,
    sought: Sought,
) -> Result<Option<u32>, Halt> {
    if let (Operand::Area(area), None, Some(kind)) = (operand, sought.order, kind(wanted)) {
        let key = Key::of(wanted, reader.setup().en_us);
        match (sought.how, key) {
            (Some(Ordering::Equal), Some(key)) if !matches!(wanted, Value::Text(t) if text::strange(t)) => {
                return exact(reader, wanted, &key, area, sought.back);
            }
            (Some(how @ (Ordering::Less | Ordering::Greater)), _) => {
                let column = reader.column(area, Want::Order)?;
                let (lines, in_order) = column.ordered(kind, line(area, area.last));
                if in_order {
                    if let Some(line) = nearest(reader, wanted, area, lines, how, sought.back)? {
                        return Ok(Some(line));
                    }
                }
            }
            _ => {}
        }
    }
    each_line(reader, wanted, view, sought)
}

/// The places among `lines`, of one kind and going up, of those equal to `value`: the first, and
/// the one past the last.
fn among(reader: &mut dyn Reader, value: &Value, area: &Area, lines: &[u32]) -> Result<(usize, usize), Halt> {
    let letters = reader.setup().letters;
    let mut before = |equal: bool| {
        let (mut from, mut to) = (0, lines.len());
        while from < to {
            let middle = (from + to) / 2;
            let Some(line) = lines.get(middle) else { break };
            let order = text::ordered(&reader.cell(at_line(area, *line))?, value, letters)?;
            if order.is_lt() || (equal && order.is_eq()) {
                from = middle + 1;
            } else {
                to = middle;
            }
        }
        Ok::<_, Halt>(from)
    };
    Ok((before(false)?, before(true)?))
}

/// The line of `lines` that is equal or else nearest; `None` where that is of another kind, or
/// there is none.
fn nearest(
    reader: &mut dyn Reader,
    wanted: &Value,
    area: &Area,
    lines: &[u32],
    how: Ordering,
    back: bool,
) -> Result<Option<u32>, Halt> {
    let (mut first, mut past) = among(reader, wanted, area, lines)?;
    if first == past {
        let near = if how.is_lt() { first.checked_sub(1) } else { Some(first) };
        let Some(line) = near.and_then(|near| lines.get(near)) else {
            return Ok(None);
        };
        let value = reader.cell(at_line(area, *line))?;
        (first, past) = among(reader, &value, area, lines)?;
    }
    let found = if back { past.checked_sub(1) } else { Some(first) };
    Ok(found.and_then(|at| lines.get(at)).copied())
}

/// How two values stand, of whatever kinds: numbers before text before logical values.
fn across_kinds(a: &Value, b: &Value, letters: Letters) -> Result<Ordering, Fault> {
    match kind(a).cmp(&kind(b)) {
        Ordering::Equal => text::ordered(a, b, letters),
        order => Ok(order),
    }
}

/// Whether `value` is one that is `sought`, or may be the nearest; blanks and errors are not.
fn may_be(reader: &mut dyn Reader, value: &Value, wanted: &Value, how: Option<Ordering>) -> Result<bool, Halt> {
    Ok(match (value, wanted, how) {
        (Value::Text(t), Value::Text(pattern), None) => reader.like(pattern, t)?,
        (_, _, None) => false,
        (value, Value::Blank, _) => *value == Value::Blank,
        (value, ..) if kind(value).is_none() => false,
        (value, wanted, Some(Ordering::Equal)) => kind(value) == kind(wanted) && text::same(value, wanted)?,
        (value, wanted, Some(how)) => {
            let order = across_kinds(value, wanted, reader.setup().letters)?;
            order.is_eq() || order == how
        }
    })
}

/// The line `sought` of a row or column, by looking at each.
fn each_line(reader: &mut dyn Reader, wanted: &Value, view: &View<'_>, sought: Sought) -> Result<Option<u32>, Halt> {
    let unknown = || Halt::from(Fault::Unmeasured("lookup_order"));
    let letters = reader.setup().letters;
    let blank = *wanted == Value::Blank;
    let near = sought.how.filter(|how| how.is_ne() && !blank);
    if blank && sought.order.is_some() {
        return Err(unknown());
    }
    let size = view.size();
    let across = size.rows == 1;
    let lines = if across { size.columns } else { view.held() };
    let (mut first, mut last, mut best) = (None, None, None::<Value>);
    let mut before: Option<Value> = None;
    for line in 0..lines {
        if line % 8 == 0 {
            reader.elements(8)?;
        }
        let value = if across { view.get(0, line) } else { view.get(line, 0) };
        if let Some(order) = sought.order {
            let found = before
                .as_ref()
                .map_or(Ok(order), |b| text::ordered(b, &value, letters))?;
            if kind(&value).is_none() || kind(&value) != kind(wanted) || found == order.reverse() {
                return Err(unknown());
            }
            before = Some(value.clone());
        }
        if !may_be(reader, &value, wanted, sought.how)? {
            continue;
        }
        let nearer = match (&best, near) {
            (None, _) => Ordering::Less,
            (Some(_), None) => Ordering::Equal,
            (Some(best), Some(Ordering::Less)) => across_kinds(best, &value, letters)?,
            (Some(best), Some(_)) => across_kinds(&value, best, letters)?,
        };
        match nearer {
            Ordering::Less => (first, last, best) = (Some(line), Some(line), Some(value)),
            Ordering::Equal => last = Some(line),
            Ordering::Greater => {}
        }
        if near.is_none() && !sought.back && sought.order.is_none() {
            break;
        }
    }
    if blank && first.is_none() && sought.how == Some(Ordering::Less) {
        return Err(unknown()); // a blank stands after some of the kinds
    }
    // the rows after those held are as the last of them
    let last = last.map(|line| {
        if !across && line + 1 == lines {
            size.rows - 1
        } else {
            line
        }
    });
    if sought.order.is_some() && first != last {
        return Err(unknown()); // which of the equal ones, the halves say
    }
    Ok(if sought.back { last } else { first })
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
