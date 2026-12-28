//! Owns: the rows of a source for a chart's categories ([`matched`]), by what both name: a
//! number, a date, a text, else the text a category was given for the row's value, now or
//! earlier ([`by_written_label`]).
//!
//! Must not: choose between two rows, or two categories, that one text names: that is refused.

use super::{invalid, Source};
use ooxml_base::pyfmt::repr_float;
use ooxml_numfmt::Locale;
use ooxml_tools::pyfmt::str_of;
use ooxml_tools::sources::{earlier_label, label, moment_key, runs, Cell};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// What a category is matched by (`_key`): with `moments` (the rows are a date column's) a
/// date or time first, as its label writes it; else its number when it is or reads as one
/// (the locale's decimal separator too), else its text.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Number(u64),
    Text(String),
}

fn key(value: &Cell, locale: &Locale, moments: bool) -> Key {
    if moments {
        if let Some(text) = moment_key(value, locale) {
            return Key::Text(text);
        }
    }
    let number = |n: f64| Key::Number(if n == 0.0 { 0.0f64.to_bits() } else { n.to_bits() });
    match value {
        Cell::Int(digits) => {
            if let Ok(n) = digits.parse::<f64>() {
                return number(n);
            }
        }
        Cell::Float(n) if n.is_finite() => return number(*n),
        Cell::Date(_) | Cell::DateTime(..) | Cell::Time(_) => {
            return Key::Text(label(value, locale, None, None).unwrap_or_default());
        }
        _ => {}
    }
    let text = match value {
        Cell::Text(text) => text.clone(),
        Cell::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
        Cell::Blank => "None".to_owned(),
        Cell::Float(n) => repr_float(*n),
        Cell::Int(digits) => digits.clone(),
        Cell::Other(kind) => kind.clone(),
        Cell::Date(_) | Cell::DateTime(..) | Cell::Time(_) => String::new(),
    };
    let trimmed = text.trim();
    let separator = locale.decimal_separator;
    let swapped = (separator != '.').then(|| trimmed.replace(separator, "."));
    for candidate in std::iter::once(trimmed.to_owned()).chain(swapped) {
        if candidate.is_empty() || candidate.contains(['i', 'I', 'n', 'N']) {
            continue;
        }
        if let Ok(n) = candidate.parse::<f64>() {
            if n.is_finite() {
                return number(n);
            }
        }
    }
    Key::Text(text)
}

/// A chart's category, as its read gives it, as a source value is.
fn category_cell(value: &Value) -> Cell {
    Cell::from_json(value).unwrap_or_else(|| Cell::Text(value.to_string()))
}

/// The row for each of the chart's categories `wanted`, matched by label (`_matched`): a
/// number by value, a date column's by the date written ISO or in the locale, else by the text
/// written for the row's value ([`by_written_label`]); every
/// category needs exactly one row, and every row a category.
pub(super) fn matched(
    source: &Source<'_>,
    column: usize,
    wanted: &[Value],
    field: &str,
) -> Result<Vec<usize>, ToolError> {
    let (rows, locale, read) = (source.rows, &source.locale, source.read);
    let moments = rows
        .type_of(column)
        .is_some_and(|t| matches!(t, "date" | "datetime" | "time"))
        || rows
            .rows
            .iter()
            .any(|r| matches!(r.get(column), Some(Cell::Date(_) | Cell::DateTime(..) | Cell::Time(_))));
    let keys: Vec<Key> = wanted.iter().map(|c| key(&category_cell(c), locale, moments)).collect();
    let mut distinct = keys.clone();
    distinct.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
    distinct.dedup();
    if distinct.len() != keys.len() {
        let message = "the chart has two categories alike, so rows cannot be matched to them by label; set values by \
                       position instead";
        return Err(ToolError::refusal(Refusal::Ambiguous, message, WayOut::call(read.clone())).at("from"));
    }
    let mut found: HashMap<Key, usize> = HashMap::new();
    for row in 0..rows.rows.len() {
        let value = rows.value(row, column);
        if label(value, locale, None, None).is_none() {
            let message = format!(
                "{} is blank: a row is matched to a category by its label",
                rows.where_is(row, column)
            );
            return Err(invalid(message, field, read));
        }
        let k = key(value, locale, moments);
        if let Some(first) = found.get(&k) {
            let message = format!(
                "rows {} and {} of {} have the same category",
                first + 1,
                row + 1,
                rows.address
            );
            return Err(ToolError::refusal(Refusal::Ambiguous, message, WayOut::call(read.clone())).at(field));
        }
        found.insert(k, row);
    }
    let mut placed: Vec<Option<usize>> = keys.iter().map(|k| found.get(k).copied()).collect();
    by_written_label(source, column, wanted, &mut placed, field)?;
    let shown = str_of;
    let missing: Vec<String> = wanted
        .iter()
        .zip(&placed)
        .filter(|(_, row)| row.is_none())
        .map(|(c, _)| shown(c))
        .collect();
    if !missing.is_empty() {
        let message = format!(
            "no row of {} for the chart's categor{} {}{}",
            rows.address,
            if missing.len() == 1 { "y" } else { "ies" },
            missing.iter().take(5).cloned().collect::<Vec<_>>().join(", "),
            if missing.len() > 5 { " and more" } else { "" }
        );
        let options = WayOut::names(wanted.iter().take(50).map(shown)).unwrap_or_else(|| WayOut::call(read.clone()));
        return Err(ToolError::refusal(Refusal::NotFound, message, options).at(field));
    }
    let order: Vec<usize> = placed.into_iter().flatten().collect();
    let mut extra: Vec<usize> = (0..rows.rows.len()).filter(|r| !order.contains(r)).collect();
    extra.sort_unstable();
    if !extra.is_empty() {
        let message = format!(
            "row{} {} of {} match no category of the chart: add_category first, or leave them out of the source",
            if extra.len() > 1 { "s" } else { "" },
            runs(&extra),
            rows.address
        );
        return Err(ToolError::refusal(Refusal::Refused, message, WayOut::call(read.clone())).at("from"));
    }
    Ok(order)
}

/// The rows of the categories `placed` has none for, by the text a chart's category was given
/// for the row's value: its label, or the one written earlier (`TRUE`, `0.333333333` for 1/3,
/// `0.333333333333333` before). Only rows no category names itself are looked at; a text that
/// is two rows', or a row that is two categories', is refused.
fn by_written_label(
    source: &Source<'_>,
    column: usize,
    wanted: &[Value],
    placed: &mut [Option<usize>],
    field: &str,
) -> Result<(), ToolError> {
    let (rows, locale) = (source.rows, &source.locale);
    if placed.iter().all(Option::is_some) {
        return Ok(());
    }
    let ambiguous = |message: String| {
        let read = WayOut::call(source.read.clone());
        Err(ToolError::refusal(Refusal::Ambiguous, message, read).at(field))
    };
    let mut free: HashMap<String, Vec<usize>> = HashMap::new();
    for row in (0..rows.rows.len()).filter(|row| !placed.contains(&Some(*row))) {
        let value = rows.value(row, column);
        let written = label(value, locale, rows.type_of(column), None);
        for text in written.into_iter().chain(earlier_label(value, locale)) {
            free.entry(text).or_default().push(row);
        }
    }
    let mut taken = HashSet::new();
    for (category, place) in wanted.iter().zip(placed).filter(|(_, place)| place.is_none()) {
        let row = match free.get(str_of(category).trim()).map(Vec::as_slice) {
            None | Some([]) => continue,
            Some([row]) => *row,
            Some([first, second, ..]) => {
                return ambiguous(format!(
                    "rows {} and {} of {} have the same category",
                    first + 1,
                    second + 1,
                    rows.address
                ))
            }
        };
        if !taken.insert(row) {
            return ambiguous(format!(
                "row {} of {} is two of the chart's categories: set values by position instead",
                row + 1,
                rows.address
            ));
        }
        *place = Some(row);
    }
    Ok(())
}
