//! Owns: `xlsx_read`'s `validations` (0.1's `_validations`): the data-validation rules over
//! the whole target -- not only its first page; a range as asked, before it is clipped to
//! the used range, since input cells are often empty -- each as 0.1's `as_dict` gives it,
//! with its formulas when `formulas` asks; at most `limit`, the rest counted.
//!
//! Must not: give a rule's formulas or a list's values unasked.

use super::calculate::list_said;
use super::found::Found;
use super::read_error;
use crate::call::BookCall;
use ooxml_sheets::source::ValidationRule;
use ooxml_sheets::{Area, Cell};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::collections::HashSet;

/// The most ranges of a rule's cells a rule lists; the rest are counted.
const CELLS_SHOWN: usize = 20;

/// The rules over `found`'s whole target, as `{"validations": [...]}` and
/// `more_validations` past `limit`.
pub(super) fn validations(
    call: &BookCall<'_>,
    found: &Found<'_>,
    formulas: bool,
    limit: usize,
) -> Result<Map<String, Value>, ToolError> {
    let mut out = Map::new();
    let Some(area) = target_area(found) else {
        out.insert("validations".into(), Value::Array(Vec::new()));
        return Ok(out);
    };
    let (mut shown, mut more) = (Vec::new(), 0usize);
    let mut seen: HashSet<(String, usize)> = HashSet::new();
    for (name, _, part) in found.places(&[area]) {
        let Some(sheet) = call.book.sheets().iter().find(|s| s.name == name) else {
            continue;
        };
        let rules = call.tables().validations(sheet).map_err(|e| read_error(call, e))?;
        for rule in rules {
            if !rule.rule.areas.iter().any(|a| overlaps(*a, part)) || !seen.insert((rule.sheet.clone(), rule.index)) {
                continue;
            }
            if shown.len() < limit {
                shown.push(Value::Object(rule_json(&rule, formulas)));
            } else {
                more += 1;
            }
        }
    }
    out.insert("validations".into(), Value::Array(shown));
    if more > 0 {
        out.insert("more_validations".into(), Value::from(more));
    }
    Ok(out)
}

/// The area the rules are looked for over: the range as asked, else the area read, else a
/// key set's rows from the first to the last.
fn target_area(found: &Found<'_>) -> Option<Area> {
    if let Some(area) = found.whole.or(found.area) {
        return Some(area);
    }
    let rows: Vec<Area> = found.rows.as_ref()?.iter().filter_map(|p| found.row_area(*p)).collect();
    let (first, last) = (rows.first()?, rows.last()?);
    Some(Area {
        first: Cell {
            row: rows.iter().map(|r| r.first.row).min()?,
            column: first.first.column,
        },
        last: Cell {
            row: rows.iter().map(|r| r.last.row).max()?,
            column: last.last.column,
        },
    })
}

fn overlaps(one: Area, two: Area) -> bool {
    !(one.last.row < two.first.row
        || two.last.row < one.first.row
        || one.last.column < two.first.column
        || two.last.column < one.first.column)
}

/// The rule as 0.1's `as_dict` gives it: everything but content, and with `formulas` its
/// formulas.
fn rule_json(rule: &ValidationRule, formulas: bool) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("sheet".into(), Value::from(rule.sheet.as_str()));
    let origin = if rule.rule.x14 { "x14" } else { "standard" };
    out.insert("origin".into(), Value::from(origin));
    out.insert("type".into(), Value::from(rule.rule.kind.as_str()));
    if let Some(operator) = &rule.operator {
        out.insert("operator".into(), Value::from(operator.as_str()));
    }
    if rule.rule.allow_blank {
        out.insert("allow_blank".into(), Value::Bool(true));
    }
    let shown: Vec<&str> = rule.cells.iter().take(CELLS_SHOWN).map(String::as_str).collect();
    out.insert("cells".into(), Value::from(shown.join(" ")));
    if rule.cells.len() > CELLS_SHOWN {
        out.insert("more_cells".into(), Value::from(rule.cells.len() - CELLS_SHOWN));
    }
    if let Some(list) = &rule.list {
        out.insert("source".into(), Value::from(list.source));
        out.insert("resolved".into(), Value::Bool(list.resolved));
        let texts = [("reason", &list.reason), ("range", &list.range), ("name", &list.name)];
        for (key, value) in texts {
            if let Some(value) = value {
                out.insert(key.into(), Value::from(value.as_str()));
            }
        }
        if let Some(count) = list.count {
            out.insert("count".into(), Value::from(count));
        }
        if list.cut {
            out.insert("cut".into(), Value::Bool(true));
        }
        list_said(&mut out, &list.uncalculated);
        if !list.uses.is_empty() {
            out.insert(
                "uses".into(),
                list.uses.iter().map(|u| Value::from(u.as_str())).collect(),
            );
        }
    }
    if formulas {
        for (key, value) in [("formula1", &rule.rule.formula1), ("formula2", &rule.rule.formula2)] {
            if let Some(value) = value {
                out.insert(key.into(), Value::from(value.as_str()));
            }
        }
    }
    out
}
