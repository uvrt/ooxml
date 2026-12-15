//! Owns: a table's columns named after their header cells (ooxml-edit's `Table.sync_names`,
//! which a write runs on every table of its sheet): each column takes its header's text (a
//! number as Excel writes it), keeps its own name where the header is empty or not text, and
//! is made unique, ignoring case, with a number after it.
//!
//! Also a table grown over rows appended below it ([`grown`], xlsx-agent 0.1.43's
//! `edit/tables.py` `_grow`): its `ref` set to the area, its AutoFilter's to the same less
//! the totals rows.
//!
//! Must not: move a table, or name a column of a table without a header row.

use super::nodes::{places, replace_child, with_attr};
use super::sheet::SheetEdit;
use super::strings::Strings;
use crate::{Area, Cell, SheetsError, Value};
use ooxml_base::pyfmt::number_text;
use ooxml_xml::{Element, Node};
use std::collections::HashSet;
use std::sync::Arc;

/// The table whose root is `root` with its columns named after `sheet`'s header cells, and
/// its `ref` (and its AutoFilter's) written back clean where junk followed the area
/// (`A1:D4'`, read leniently as ooxml-edit reads it); `None` where nothing changes, a `ref`
/// that is no area at all among it (0.1 left that table alone).
///
/// # Errors
/// [`SheetsError::Unsupported`] for a header cell that cannot be read, or a header row count
/// that is not a number.
pub(crate) fn synced(
    root: &Element,
    sheet: &SheetEdit,
    strings: Option<&Strings>,
) -> Result<Option<Element>, SheetsError> {
    let Ok(area) = Area::parse_lenient(root.attribute(None, "ref").unwrap_or("")) else {
        return Ok(None);
    };
    let clean = with_ref(root, &area.reference()?);
    let table = clean.as_ref().unwrap_or(root);
    let headers = match table.attribute(None, "headerRowCount") {
        None => 1,
        Some(raw) => ooxml_base::pystr::py_int(raw)
            .ok_or_else(|| SheetsError::Unsupported(format!("a table's header row count {raw:?}")))?,
    };
    let Some((at, container)) = table.children().iter().enumerate().find_map(|(i, n)| {
        n.as_element()
            .filter(|e| crate::items::is(e, "tableColumns"))
            .map(|e| (i, e))
    }) else {
        return Ok(clean);
    };
    if headers == 0 {
        return Ok(clean);
    }
    let mut taken: HashSet<String> = HashSet::new();
    let mut columns = (**container).clone();
    let mut changed = false;
    let places: Vec<usize> = columns
        .children()
        .iter()
        .enumerate()
        .filter(|(_, n)| n.as_element().is_some_and(|e| crate::items::is(e, "tableColumn")))
        .map(|(i, _)| i)
        .collect();
    for (offset, place) in places.into_iter().enumerate() {
        let Some(column) = columns.children().get(place).and_then(Node::as_element).cloned() else {
            continue;
        };
        let header_cell = Cell {
            row: area.first.row,
            column: area.first.column + u32::try_from(offset).unwrap_or(u32::MAX - area.first.column),
        };
        let header = match sheet.value(header_cell, strings)? {
            Some(Value::Text(text)) => Some(text),
            Some(Value::Number(n) | Value::Integer(n)) => Some(number_text(n)),
            _ => None,
        };
        let own = column.attribute(None, "name").map(str::to_owned);
        let mut name = match header {
            Some(text) if !text.trim_matches(ooxml_base::pystr::py_space).is_empty() => Some(text),
            _ => own.clone().filter(|n| !n.is_empty()),
        };
        if name.as_ref().is_none_or(|n| taken.contains(&n.to_lowercase())) {
            let base = name.unwrap_or_else(|| "Column".to_owned());
            let mut number = 1;
            while taken.contains(&format!("{base}{number}").to_lowercase()) {
                number += 1;
            }
            name = Some(format!("{base}{number}"));
        }
        let name = name.unwrap_or_default();
        taken.insert(name.to_lowercase());
        if own.as_deref() != Some(name.as_str()) {
            columns = replace_child(
                &columns,
                place,
                Node::Element(Arc::new(with_attr(&column, "name", &name))),
            );
            changed = true;
        }
    }
    Ok(if changed {
        Some(replace_child(table, at, Node::Element(Arc::new(columns))))
    } else {
        clean
    })
}

/// The table whose root is `root` with its `ref` and its AutoFilter's `reference`
/// (ooxml-edit's `Table._set_area`), each set only where it differs; `None` where neither does.
pub(crate) fn with_ref(root: &Element, reference: &str) -> Option<Element> {
    let mut table = None;
    if root.attribute(None, "ref") != Some(reference) {
        table = Some(with_attr(root, "ref", reference));
    }
    let current = table.as_ref().unwrap_or(root);
    let filter = places(current, "autoFilter")
        .next()
        .filter(|(_, f)| f.attribute(None, "ref") != Some(reference))
        .map(|(at, f)| (at, with_attr(f, "ref", reference)));
    if let Some((at, filter)) = filter {
        table = Some(replace_child(current, at, Node::Element(Arc::new(filter))));
    }
    table
}

/// The table whose root is `root` grown to `area` (0.1's `_grow`): its `ref`, and its
/// AutoFilter's `ref` the area less the last `totals` rows (a filter never holds a totals
/// row), each set whatever it was.
///
/// # Errors
/// [`SheetsError::Unsupported`] for an area off the grid.
pub(crate) fn grown(root: &Element, area: Area, totals: u32) -> Result<Element, SheetsError> {
    let mut table = with_attr(root, "ref", &area.reference()?);
    let filter = places(&table, "autoFilter").next().map(|(at, f)| (at, Arc::clone(f)));
    if let Some((at, filter)) = filter {
        let rows = Area {
            first: area.first,
            last: Cell {
                row: area.last.row.saturating_sub(totals),
                column: area.last.column,
            },
        };
        let filter = with_attr(&filter, "ref", &rows.reference()?);
        table = replace_child(&table, at, Node::Element(Arc::new(filter)));
    }
    Ok(table)
}
