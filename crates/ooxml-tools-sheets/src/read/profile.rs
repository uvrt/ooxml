//! Owns: `xlsx_profile` (xlsx-agent 0.1.43's handler, `tools/read.py`, and
//! `profile.profile`): a table's or region's columns profiled in full ([`super::tally`]),
//! paged by column within the page's characters -- a column too big for a page by itself
//! given compact, its values and allowed values counted -- each text cut at
//! [`PROFILE_TEXT`] characters and each list at [`ALLOWED_SHOWN`] values, what was cut
//! counted in `cut`.
//!
//! The cells are read as `xlsx_read` reads a table's (cleaned by its declared rules), a shared
//! formula knowing its group only when the group's first cell is in the pass over the
//! columns profiled (0.1's pass over their data rows alone).
//!
//! Must not: give a validation's formula.

use super::page::{data, ReadValue, MARGIN};
use super::size::{cursor as cursor_of, parse_cursor, size, BadCursor};
use super::tally::Tally;
use super::{address_error, describe, read_error};
use crate::args::XlsxProfile;
use crate::call::BookCall;
use ooxml_base::Cancel;
use ooxml_sheets::address::{parse_address, quote_sheet, Address, Column, Kind};
use ooxml_sheets::source::{read_table, AllowedList, Region, TableCells};
use ooxml_sheets::{Area, Cell};
use ooxml_tools::{Done, Refusal, ToolError, TryCall, WayOut};
use serde_json::{Map, Value};

/// Text in a profile (a value, an allowed value) is cut at this many characters.
const PROFILE_TEXT: usize = 200;
/// The most allowed values a profile shows per validation list; the rest are counted.
const ALLOWED_SHOWN: usize = 100;

/// `xlsx_profile`'s handler (see the module's notes).
///
/// # Errors
/// A target that is not a table, region or column, a column given twice, what the address
/// names that cannot be read, a cursor no page of this target gave.
pub(crate) fn xlsx_profile(args: &XlsxProfile, call: &BookCall<'_>, _: &dyn Cancel) -> Result<Done<Value>, ToolError> {
    let address = parse_address(&args.target).map_err(address_error)?;
    let table = match &address {
        Address::Table(table) if matches!(table.kind(), Kind::Table | Kind::Region | Kind::Column) => table,
        _ => {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "xlsx_profile takes a table or region (t:Products) or one of its columns (t:Products[Price])",
                describe(call),
            )
            .at("target"))
        }
    };
    let column = match table.selection().column() {
        Some(Column::Name(name)) => Some(name.clone()),
        _ => None,
    };
    let columns = args.columns.as_ref().filter(|c| !c.is_empty());
    if column.is_some() && columns.is_some() {
        return Err(without(
            call,
            "columns",
            "give a column in the target or columns, not both",
        ));
    }
    let cells = read_table(
        call.book,
        call.regions,
        &table.whole(),
        None,
        (call.settings, call.sources),
    )
    .map_err(|e| read_error(call, e))?;
    let region = &cells.region;
    let wanted: Vec<String> = match (column, columns) {
        (Some(column), _) => vec![column],
        (None, Some(columns)) => columns.clone(),
        (None, None) => region.columns.clone(),
    };
    let names = named(call, region, &wanted)?;
    let text = region.whole_text();
    let start = start(call, args, &text, names.len())?;
    let page: Vec<String> = names.iter().skip(start).take(call.limits.list_items).cloned().collect();
    let stats = profile(call, &cells, &page)?;

    let mut data = Map::new();
    data.insert("target".into(), Value::from(text.as_str()));
    data.insert("range".into(), Value::from(region.whereabouts()));
    data.insert("rows".into(), Value::from(region.rows()));
    data.insert("columns".into(), Value::Array(Vec::new()));
    let mut room = data.clone();
    room.insert("cut".into(), cut_room());
    let budget = to_i64(call.limits.result_chars)
        - to_i64(MARGIN)
        - to_i64(size(&Value::Object(room)))
        - to_i64(summary(&text, 1, names.len(), names.len(), true).chars().count());
    let (shown, full, (text_cut, allowed_cut)) = page_of(stats, budget);
    let given = shown.len();
    data.insert("columns".into(), Value::Array(shown));
    let end = start + given;
    let mut cut = Map::new();
    let mut next_cursor = None;
    if end < names.len() {
        cut.insert("columns".into(), Value::from(names.len() - end));
        if full {
            cut.insert("chars".into(), Value::Bool(true));
        }
        next_cursor = Some(cursor_of(&text, end, 0));
    }
    for (key, n) in [("text", text_cut), ("allowed_values", allowed_cut)] {
        if n > 0 {
            cut.insert(key.into(), Value::from(n));
        }
    }
    if !cut.is_empty() {
        data.insert("cut".into(), Value::Object(cut));
    }
    let mut done = Done::new(summary(&text, start + 1, end, names.len(), next_cursor.is_some()));
    done.data = Some(Value::Object(data));
    done.total = Some(u64::try_from(names.len()).unwrap_or(u64::MAX));
    done.next_cursor = next_cursor;
    Ok(done)
}

/// The profiles that fit in `budget` characters, the first one always (compact when it does
/// not fit whole); whether one more did not fit; how many texts and allowed values were cut.
fn page_of(stats: Vec<Map<String, Value>>, budget: i64) -> (Vec<Value>, bool, (usize, usize)) {
    let (mut used, mut full) = (0i64, false);
    let (mut text, mut allowed) = (0usize, 0usize);
    let mut shown: Vec<Value> = Vec::new();
    for item in stats {
        let (mut shaped, mut cut) = shape(item.clone(), false);
        let mut taken = to_i64(size(&shaped)) + 1;
        if used + taken > budget {
            if !shown.is_empty() {
                full = true;
                break;
            }
            (shaped, cut) = shape(item, true);
            taken = to_i64(size(&shaped)) + 1;
        }
        shown.push(shaped);
        used += taken;
        text += cut.0;
        allowed += cut.1;
    }
    (shown, full, (text, allowed))
}

/// The columns `wanted` names, each as the region spells it, once, in the order asked.
fn named(call: &BookCall<'_>, region: &Region, wanted: &[String]) -> Result<Vec<String>, ToolError> {
    let mut names: Vec<String> = Vec::new();
    for name in wanted {
        let index = region.column_index(name).map_err(|e| read_error(call, e))?;
        let canonical = region.columns.get(index).cloned().unwrap_or_default();
        if !names.contains(&canonical) {
            names.push(canonical);
        }
    }
    Ok(names)
}

fn to_i64(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// The room a page keeps for its `cut`, at its largest.
fn cut_room() -> Value {
    serde_json::json!({"columns": 16384, "chars": true, "text": 100_000, "allowed_values": 100_000})
}

fn summary(target: &str, first: usize, last: usize, total: usize, more: bool) -> String {
    let text = if last >= first {
        format!("{target}: columns {first}-{last} of {total}")
    } else {
        format!("{target}: no columns")
    };
    if more {
        text + "; more with next_cursor"
    } else {
        text
    }
}

/// The refusal of `field`, its way out the call made again without it.
fn without(call: &BookCall<'_>, field: &str, message: &str) -> ToolError {
    let mut arguments = call.arguments.clone();
    arguments.remove(field);
    let way_out = WayOut::call(TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    });
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(field)
}

/// The first column of the page: the cursor's, refused unless a page of this target gave it.
fn start(call: &BookCall<'_>, args: &XlsxProfile, target: &str, count: usize) -> Result<usize, ToolError> {
    let Some(given) = args.cursor.as_deref().filter(|c| !c.is_empty()) else {
        return Ok(0);
    };
    let refused = |message: String| without(call, "cursor", &message);
    match parse_cursor(given, target) {
        Err(BadCursor::Form) => Err(refused("cursor is not one this tool gave".into())),
        Err(BadCursor::Other) => Err(refused(format!("cursor belongs to another target than {target}"))),
        Ok((first, column)) if column > 0 || first >= count => {
            Err(refused("cursor is past the end of the columns".into()))
        }
        Ok((first, _)) => Ok(first),
    }
}

/// The profiles of `names` (the region's columns), in one pass over their data rows.
pub(super) fn profile(
    call: &BookCall<'_>,
    cells: &TableCells<'_>,
    names: &[String],
) -> Result<Vec<Map<String, Value>>, ToolError> {
    let region = &cells.region;
    let offsets: Vec<usize> = names
        .iter()
        .map(|n| region.column_index(n).map_err(|e| read_error(call, e)))
        .collect::<Result<_, _>>()?;
    let mut tallies: Vec<Tally<'_>> = names.iter().map(|_| Tally::new(call.settings)).collect();
    if let (Some(data), Some(left), Some(right)) = (region.data(), offsets.iter().min(), offsets.iter().max()) {
        let window = window(cells, data, (*left, *right));
        for position in 1..=region.rows() {
            for (tally, offset) in tallies.iter_mut().zip(&offsets) {
                let value = match cells.cell(position, *offset) {
                    Some(cell) => {
                        let place = cells
                            .place(position, *offset)
                            .map_or_else(|| (String::new(), cell.cell), |(sheet, _)| (sheet, cell.cell));
                        ReadValue::of(
                            cell,
                            place,
                            false,
                            cells.cleaned(position, *offset),
                            call.settings,
                            None,
                        )
                        .confined(&window)
                    }
                    None => ReadValue::blank(
                        cells
                            .place(position, *offset)
                            .unwrap_or_else(|| (String::new(), Cell { row: 1, column: 1 })),
                    ),
                };
                tally.add(&value);
            }
        }
    }
    names
        .iter()
        .zip(&offsets)
        .zip(&tallies)
        .map(|((name, offset), tally)| column_stats(call, region, (name, *offset), tally))
        .collect()
}

/// The profile of `region`'s column `name` (at `offset`) from its `tally`.
fn column_stats(
    call: &BookCall<'_>,
    region: &Region,
    (name, offset): (&String, usize),
    tally: &Tally<'_>,
) -> Result<Map<String, Value>, ToolError> {
    let area = region.data().map(|d| {
        let column = d.first.column + u32::try_from(offset).unwrap_or(0);
        Area {
            first: Cell {
                row: d.first.row,
                column,
            },
            last: Cell {
                row: d.last.row,
                column,
            },
        }
    });
    let mut head = Map::new();
    head.insert(
        "address".into(),
        Value::from(region.at(None, Some(Column::Name(name.clone())))),
    );
    head.insert("column".into(), Value::from(name.as_str()));
    head.insert(
        "range".into(),
        area.map_or(Value::Null, |a| Value::from(region.located(a))),
    );
    head.insert("rows".into(), Value::from(region.rows()));
    let mut tail = Map::new();
    let header = region.headers.get(offset).filter(|h| *h != name);
    let note = region.notes.get(offset).cloned().flatten();
    if header.is_some() || note.is_some() {
        if let Some(header) = header {
            tail.insert("header".into(), Value::from(header.as_str()));
        }
        if let Some(note) = note {
            tail.insert("description".into(), Value::from(note));
        }
    }
    if let Some(from) = region.derived.get(offset).cloned().flatten() {
        tail.insert("derived_from".into(), Value::from(from));
    }
    let allowed = call
        .regions
        .column_lists(call.book, call.sources, call.settings, (region, offset))
        .map_err(|e| read_error(call, e))?;
    Ok(tally.stats(
        head,
        tail,
        allowed.iter().map(list_json).collect(),
        call.book.date1904(),
    ))
}

/// The pass's window: the data rows of the columns from `left` to `right` (the region's
/// own), as each sheet's written name and its cells.
fn window(cells: &TableCells<'_>, data: Area, (left, right): (usize, usize)) -> Vec<(String, Area)> {
    let at = |offset: usize| data.first.column + u32::try_from(offset).unwrap_or(0);
    let own = Area {
        first: Cell {
            row: data.first.row,
            column: at(left),
        },
        last: Cell {
            row: data.last.row,
            column: at(right),
        },
    };
    let written = |sheet: &str| quote_sheet(sheet).unwrap_or_else(|_| sheet.to_owned());
    match &cells.region.span {
        None => vec![(written(&cells.region.sheet), own)],
        Some(span) => span
            .located(own)
            .into_iter()
            .map(|(sheet, area)| (written(sheet), area))
            .collect(),
    }
}

/// A validation list as a profile gives it (0.1's `AllowedList.as_dict`).
fn list_json(list: &AllowedList) -> Value {
    let mut out = Map::new();
    out.insert(
        "values".into(),
        list.values
            .as_ref()
            .map_or(Value::Null, |values| values.iter().map(data).collect()),
    );
    out.insert("cells".into(), Value::from(list.cells));
    if let Some(source) = &list.source {
        out.insert("source".into(), Value::from(source.as_str()));
    }
    if let Some(reason) = &list.reason {
        out.insert("reason".into(), Value::from(reason.as_str()));
    }
    if list.cut {
        out.insert("cut".into(), Value::Bool(true));
    }
    Value::Object(out)
}

/// A text cut at [`PROFILE_TEXT`] characters, counted in `cut`.
fn shown(value: &mut Value, cut: &mut usize) {
    if let Value::String(text) = value {
        if text.chars().count() > PROFILE_TEXT {
            *cut += 1;
            let mut short: String = text.chars().take(PROFILE_TEXT).collect();
            short.push('\u{2026}');
            *text = short;
        }
    }
}

/// A column's profile with its texts and lists cut (`compact`: a column too big for a page by
/// itself, its values and allowed values left out, counted); how many texts and allowed
/// values were cut (0.1's `_profile`).
fn shape(mut stats: Map<String, Value>, compact: bool) -> (Value, (usize, usize)) {
    let (mut text, mut allowed) = (0usize, 0usize);
    for name in ["min", "max"] {
        if let Some(value) = stats.get_mut(name) {
            shown(value, &mut text);
        }
    }
    if let Some(values) = stats.get_mut("values") {
        if compact {
            let count = values.as_array().map_or(0, Vec::len);
            text += count;
            *values = Value::from(count);
        } else if let Some(items) = values.as_array_mut() {
            for item in items {
                if let Some(v) = item.get_mut("v") {
                    shown(v, &mut text);
                }
            }
        }
    }
    if let Some(Value::Array(rules)) = stats.get_mut("validation") {
        for rule in rules.iter_mut().filter_map(Value::as_object_mut) {
            let Some(Value::Array(values)) = rule.get("values").cloned() else {
                continue;
            };
            let keep = if compact { 0 } else { ALLOWED_SHOWN };
            if values.len() > keep {
                allowed += values.len() - keep;
                rule.insert("more".into(), Value::from(values.len() - keep));
            }
            let kept = values
                .into_iter()
                .take(keep)
                .map(|mut v| {
                    shown(&mut v, &mut text);
                    v
                })
                .collect();
            rule.insert("values".into(), Value::Array(kept));
        }
    }
    (Value::Object(stats), (text, allowed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_cut_their_texts_and_lists() {
        let long = "x".repeat(201);
        let stats: Map<String, Value> = serde_json::from_value(serde_json::json!({
            "min": long, "values": [{"v": "a", "t": "text", "count": 1}],
            "validation": [{"values": [1, 2, 3], "cells": 4}]
        }))
        .unwrap_or_default();
        let (shaped, cut) = shape(stats.clone(), false);
        assert_eq!(cut, (1, 0));
        assert_eq!(shaped["min"].as_str().map(|s| s.chars().count()), Some(201));
        let (shaped, cut) = shape(stats, true);
        assert_eq!(cut, (2, 3));
        assert_eq!(shaped["values"], Value::from(1));
        assert_eq!(shaped["validation"][0]["more"], Value::from(3));
        assert_eq!(summary("t:P", 1, 0, 0, false), "t:P: no columns");
    }
}
