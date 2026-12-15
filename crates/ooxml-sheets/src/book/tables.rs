//! Owns: Excel tables (ListObjects) as xlsx-agent 0.1's `read/tables.py` reads a table part
//! ([`Table`]): where it lies (`ref`, header and totals rows included), its header and totals
//! row counts, its columns in order with their unique names (the header cells' text is never
//! used), its AutoFilter, and what is odd about it, by code (`bad_ref`, `columns_mismatch`,
//! `duplicate_column`).
//!
//! Must not: read the table's cells.

use super::strings::decode_xstring;
use crate::address::{column_letters, format_range, Span};
use crate::cells::area_of;
use crate::items::{is, leading_text, local};
use crate::redact::Redaction;
use crate::Area;
use ooxml_base::pystr::casefold;
use ooxml_base::pystr::{py_int, py_space};
use ooxml_xml::Element;
use std::collections::HashMap;

/// One table part as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The `displayName` (the `name` when there is none): what an address uses.
    pub name: String,
    /// The `name`.
    pub object_name: String,
    /// The `id`.
    pub id: Option<i64>,
    /// The sheet's name.
    pub sheet: String,
    /// The table part.
    pub part: String,
    /// The `ref`; `None` when it is not a range.
    pub area: Option<Area>,
    /// `headerRowCount` (1 when absent).
    pub header_rows: i64,
    /// `totalsRowCount` (0 when absent).
    pub totals_rows: i64,
    /// The column names, one per column of `area` (a blank or repeated one as its letter).
    pub columns: Vec<String>,
    /// Each column's `totalsRowFunction`, `None` when absent or `none`.
    pub totals: Vec<Option<String>>,
    /// The AutoFilter's `ref`.
    pub auto_filter: Option<Area>,
    /// The AutoFilter has criteria (round 63).
    pub filtering: bool,
    /// The `tableType` (`worksheet` when absent).
    pub kind: String,
    /// What is odd, by code and address, each once, in the order met.
    pub flags: Vec<(String, String)>,
}

fn count(value: Option<&str>, default: i64) -> i64 {
    value.and_then(py_int).filter(|n| *n >= 0).unwrap_or(default)
}

fn flag(flags: &mut Vec<(String, String)>, code: &str, at: &str) {
    let entry = (code.to_owned(), at.to_owned());
    if !flags.contains(&entry) {
        flags.push(entry);
    }
}

/// The table part whose root is `root` (`None` when it is not a `table`); `sheet` the
/// sheet's name, `written_sheet` the sheet as an address writes it.
pub(crate) fn read_table(
    root: &Element,
    sheet: &str,
    written_sheet: &str,
    part: &str,
    redaction: Option<&Redaction>,
) -> Option<Table> {
    if local(root) != "table" {
        return None;
    }
    let object_name = decode_xstring(root.attribute(None, "name").unwrap_or_default());
    let display = decode_xstring(root.attribute(None, "displayName").unwrap_or_default());
    let name = if display.is_empty() {
        object_name.clone()
    } else {
        display
    };
    let area = root.attribute(None, "ref").and_then(area_of);
    let header_rows = count(root.attribute(None, "headerRowCount"), 1);
    let totals_rows = count(root.attribute(None, "totalsRowCount"), 0);
    let mut flags = Vec::new();
    let place = area.map_or_else(
        || written_sheet.to_owned(),
        |a| format_range(written_sheet, Some(a), Span::Cells),
    );
    if area.is_none() {
        flag(&mut flags, "bad_ref", written_sheet);
    }
    let (mut names, mut totals, mut auto_filter, mut filtering) = (Vec::new(), Vec::new(), None, false);
    for child in root.child_elements() {
        match local(child) {
            "autoFilter" => {
                auto_filter = child.attribute(None, "ref").and_then(area_of);
                filtering = crate::cells::has_criteria(child);
            }
            "tableColumns" => {
                for column in child.child_elements().filter(|c| local(c) == "tableColumn") {
                    let text = decode_xstring(column.attribute(None, "name").unwrap_or_default());
                    // Redacted before the names are checked: two that read alike are then
                    // named by their letters.
                    names.push(match redaction {
                        Some(redaction) if !text.is_empty() => redaction.text(&text).into_owned(),
                        _ => text,
                    });
                    let function = column
                        .attribute(None, "totalsRowFunction")
                        .unwrap_or_default()
                        .trim_matches(py_space);
                    totals.push((!matches!(function, "" | "none")).then(|| function.to_owned()));
                }
            }
            _ => {}
        }
    }
    let mut columns = Vec::new();
    if let Some(area) = area {
        let width = area.columns() as usize;
        if names.len() != width {
            flag(&mut flags, "columns_mismatch", &place);
        }
        names.resize(width, String::new());
        totals.resize(width, None);
        columns = name_columns(&names, area.first.column, &mut flags, &place);
        if header_rows + totals_rows > i64::from(area.rows()) {
            flag(&mut flags, "bad_ref", &place);
        }
    }
    let kind = root
        .attribute(None, "tableType")
        .filter(|k| !k.is_empty())
        .unwrap_or("worksheet");
    Some(Table {
        name,
        object_name,
        id: root.attribute(None, "id").and_then(py_int),
        sheet: sheet.to_owned(),
        part: part.to_owned(),
        area,
        header_rows,
        totals_rows,
        columns,
        totals,
        auto_filter,
        filtering,
        kind: kind.to_owned(),
        flags,
    })
}

/// Column names as a region uses them: a blank name, or one two columns share (case aside),
/// becomes the column's letter (`Column F`), with a flag at `place`.
/// The calculated columns of the table part whose root is `root`: each `tableColumn`'s place
/// and its `calculatedColumnFormula`'s text (lxml's `.text`), where it has one that is not an
/// array formula (`array` `1` or `true`).
pub(crate) fn calculated(root: &Element) -> Vec<(usize, String)> {
    let Some(columns) = root.child_elements().find(|e| is(e, "tableColumns")) else {
        return Vec::new();
    };
    columns
        .child_elements()
        .filter(|c| is(c, "tableColumn"))
        .enumerate()
        .filter_map(|(n, column)| {
            let formula = column.child_elements().find(|e| is(e, "calculatedColumnFormula"))?;
            let text = leading_text(formula)?;
            (!matches!(formula.attribute(None, "array"), Some("1" | "true"))).then_some((n, text))
        })
        .collect()
}

fn name_columns(names: &[String], first_column: u32, flags: &mut Vec<(String, String)>, place: &str) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for name in names.iter().filter(|n| !n.is_empty()) {
        *seen.entry(casefold(name)).or_default() += 1;
    }
    let mut out = Vec::with_capacity(names.len());
    for (offset, name) in names.iter().enumerate() {
        if name.is_empty() {
            flag(flags, "columns_mismatch", place);
        } else if seen.get(&casefold(name)).copied().unwrap_or(0) > 1 {
            flag(flags, "duplicate_column", place);
        } else {
            out.push(name.clone());
            continue;
        }
        let column = first_column + u32::try_from(offset).unwrap_or(0);
        out.push(format!("Column {}", column_letters(column).unwrap_or_default()));
    }
    out
}
