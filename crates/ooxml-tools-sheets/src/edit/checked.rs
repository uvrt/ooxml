//! Owns: whether a value written into a cell meets the data validation that covers it, as
//! xlsx-agent 0.1.43 checks one without evaluating anything (`validations.check`):
//! `invalid`, `unchecked` (a rule only a calculation decides, or a list with a value not
//! calculated) or nothing.
//!
//! Must not: refuse a write (the reply warns), or evaluate a formula.

use ooxml_base::pystr::{casefold, py_float, py_space, py_strip};
use ooxml_formula::{tokens, TokenKind};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::cells::{read_area, CellData, ReadSettings, ValueType};
use ooxml_sheets::source::{Regions, Uncalculated, ValidationRule};
use ooxml_sheets::{Area, Cell, Workbook};
use std::collections::HashMap;

/// A value as the check reads it (the writer's plan).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Checked<'a> {
    Blank,
    Formula,
    Text(&'a str),
    Number(f64),
    Bool(bool),
    /// A date, a date and time or a time: its serial, and its ISO text.
    Date {
        serial: f64,
        iso: &'a str,
    },
}

/// What the check found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found<'r> {
    Invalid,
    Unchecked,
    /// Not in a list that has values not calculated: unchecked, and why.
    NotCalculated(&'r Uncalculated),
}

/// The bounds read, by rule: kept for the call's other cells.
pub(crate) type Bounds = HashMap<(String, usize), (Option<f64>, Option<f64>)>;

/// Whether `value` written into `cell` meets the first of `rules` (one sheet's) that
/// covers it; `None` where it does, no rule covers it, or it is a blank.
pub(crate) fn check<'r>(
    book: &Workbook,
    regions: &Regions,
    settings: &ReadSettings,
    rules: &'r [ValidationRule],
    cell: Cell,
    value: &Checked<'_>,
    memo: &mut Bounds,
) -> Option<Found<'r>> {
    let rule = rules.iter().find(|r| r.rule.areas.iter().any(|a| a.contains(cell)))?;
    let kind = rule.rule.kind.as_str();
    if matches!(value, Checked::Blank) || matches!(kind, "none" | "any" | "") {
        return None;
    }
    if matches!(value, Checked::Formula) {
        return Some(Found::Unchecked);
    }
    if kind == "list" {
        let list = rule.list.as_ref()?;
        if !list.resolved || list.cut {
            return Some(Found::Unchecked);
        }
        if listed(value, &list.values) {
            return None;
        }
        return Some(if list.uncalculated.cells() > 0 {
            Found::NotCalculated(&list.uncalculated)
        } else {
            Found::Invalid
        });
    }
    if !matches!(kind, "whole" | "decimal" | "date" | "textLength") {
        return Some(Found::Unchecked);
    }
    let measured = if kind == "textLength" {
        let Checked::Text(text) = value else {
            return Some(Found::Unchecked);
        };
        f64::from(u32::try_from(text.chars().count()).unwrap_or(u32::MAX))
    } else {
        let number = match value {
            Checked::Number(number) | Checked::Date { serial: number, .. } => number,
            _ => return Some(Found::Invalid),
        };
        if kind == "whole" && number.fract() != 0.0 {
            return Some(Found::Invalid);
        }
        *number
    };
    let operator = rule.operator.as_deref().unwrap_or("between");
    let two = matches!(operator, "between" | "notBetween");
    let test: fn(f64, f64, f64) -> bool = match operator {
        "between" => |x, a, b| a <= x && x <= b,
        "notBetween" => |x, a, b| !(a <= x && x <= b),
        "equal" => |x, a, _| x == a,
        "notEqual" => |x, a, _| x != a,
        "greaterThan" => |x, a, _| x > a,
        "lessThan" => |x, a, _| x < a,
        "greaterThanOrEqual" => |x, a, _| x >= a,
        "lessThanOrEqual" => |x, a, _| x <= a,
        _ => return Some(Found::Unchecked),
    };
    let key = (rule.sheet.clone(), rule.index);
    let (low, high) = *memo.entry(key).or_insert_with(|| {
        (
            bound(book, regions, settings, rule, rule.rule.formula1.as_deref()),
            if two {
                bound(book, regions, settings, rule, rule.rule.formula2.as_deref())
            } else {
                Some(0.0)
            },
        )
    });
    let (Some(low), Some(high)) = (low, high) else {
        return Some(Found::Unchecked);
    };
    (!test(measured, low, high)).then_some(Found::Invalid)
}

/// Whether a list's `allowed` values hold `value` (0.1's `_listed`).
fn listed(value: &Checked<'_>, allowed: &[CellData]) -> bool {
    allowed.iter().any(|item| match (value, item) {
        (Checked::Text(text), CellData::Text(item)) => stripped_fold(item) == stripped_fold(text),
        (Checked::Bool(b), CellData::Bool(item)) => item == b,
        (Checked::Bool(b), CellData::Text(item)) => {
            item.trim_matches(py_space).to_uppercase() == if *b { "TRUE" } else { "FALSE" }
        }
        (Checked::Number(n), CellData::Integer(i)) => (*i as f64) == *n,
        (Checked::Number(n), CellData::Float(f)) => f == n,
        (Checked::Number(n), CellData::Text(t)) => py_float(t).is_some_and(|f| f == *n),
        (Checked::Date { iso, .. }, CellData::Text(t)) => t.trim_matches(py_space) == *iso,
        _ => false,
    })
}

/// `text` stripped and case folded, as 0.1 compared a listed value (`str(v).strip().casefold()`).
fn stripped_fold(text: &str) -> String {
    casefold(py_strip(text))
}

/// A rule's bound as a number: a number written, or one cell holding a number and no
/// formula (0.1's `_bound`); `None` for anything else.
fn bound(
    book: &Workbook,
    regions: &Regions,
    settings: &ReadSettings,
    rule: &ValidationRule,
    formula: Option<&str>,
) -> Option<f64> {
    let text = formula.unwrap_or_default().trim_matches(py_space);
    let text = text.strip_prefix('=').unwrap_or(text).trim_matches(py_space);
    if text.is_empty() {
        return None;
    }
    if let Some(number) = py_float(text) {
        return Some(number);
    }
    let found: Vec<_> = tokens(text)
        .ok()?
        .into_iter()
        .filter(|t| !(t.kind == TokenKind::Other && t.text.trim_matches(py_space).is_empty()))
        .collect();
    let [token] = found.as_slice() else { return None };
    if token.kind != TokenKind::Ref || token.book || token.body().contains(':') {
        return None;
    }
    let sheet = if token.sheet.is_empty() {
        unquoted(&rule.sheet)
    } else {
        unquoted(token.sheet.trim_end_matches('!'))
    };
    let entry: &SheetEntry = book
        .sheets()
        .iter()
        .find(|s| stripped_fold(&s.name) == stripped_fold(&sheet))?;
    if regions.sheet_withheld(&entry.name) {
        return None;
    }
    let cell = Cell::parse(&token.body().replace('$', "")).ok()?;
    let area = Area::spanning(cell, cell);
    let read = read_area(book, entry, area, settings).ok()?;
    let value = read.rows.first()?.first()?.as_ref()?;
    if value.formula.is_some() || matches!(value.v, CellData::Bool(_)) {
        return None;
    }
    match (value.t, &value.v) {
        (ValueType::Number | ValueType::Percent, CellData::Integer(i)) => Some(*i as f64),
        (ValueType::Number | ValueType::Percent, CellData::Float(f)) => Some(*f),
        _ => value.serial,
    }
}

/// A sheet's name as an address writes it, its quotes taken off.
fn unquoted(name: &str) -> String {
    match name.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')) {
        Some(inner) => inner.replace("''", "'"),
        None => name.to_owned(),
    }
}
