//! Owns: `xlsx_format`'s layout parts, as xlsx-agent 0.1.43's `edit/layout.py` makes them:
//! the columns' widths (characters as Excel stores them, or fitted: [`super::fit`]), the
//! rows' heights (points, `customHeight`), a sheet's frozen panes and gridlines, and a whole
//! column's format (`col style`, with the sheet's default width where it has none), the
//! width `like`'s column gives it (round 61), and whole rows and columns hidden or shown
//! ([`hidden`]). On a
//! protected sheet, as Excel allows (measured by 0.1): panes and gridlines always; widths
//! only where `formatColumns` is `0`, heights only where `formatRows` is.
//!
//! Must not: change a cell's value.

use super::{fit, guard, internal, label, targets, LikeColumn, Made, Part, Problems, Target};
use crate::call::BookCall;
use crate::edit::Head;
use ooxml_base::pyfmt::repr_str;
use ooxml_sheets::address::{column_letters, Span};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::widths::{
    digit_known, digit_width, stored_width, Face, BASE_COLUMN_WIDTH, BASE_COLUMN_WIDTH_ABSENT, MAX_WIDTH,
    MEASURED_FONTS,
};
use ooxml_sheets::write::{number_text, ColumnRuns, Edges};
use ooxml_sheets::{Area, Cell, WorkbookWriter, MAX_COLUMN, MAX_ROW};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};

/// The most rows one call gives a height.
const MAX_HEIGHT_ROWS: u64 = 100_000;
/// The tallest a row is, in points.
const MAX_HEIGHT: f64 = 409.0;

/// The columns `given` names (whole columns, or a range's) given `width` characters, or
/// with `None` fitted (0.1's `set_column_widths`).
pub(super) fn widths(
    head: &Head<'_>,
    call: &BookCall<'_>,
    writer: &mut WorkbookWriter,
    given: &[String],
    width: Option<f64>,
) -> Result<Part, ToolError> {
    let mut problems = Problems::default();
    let found = targets(head, given, &[Span::Cells, Span::Columns], &mut problems);
    if let Some(width) = width.filter(|w| !(w.is_finite() && (0.0..=MAX_WIDTH).contains(w))) {
        problems.add(
            "bad_format",
            "width",
            format!(
                "characters, 0 to 255, \"fit\", or None (the sheet's default), not {}",
                repr(width)
            ),
        );
    }
    for item in &found {
        guard(head, call, item, Some(&["formatColumns"]), false, &mut problems)?;
    }
    let face = writer.default_face().map_err(internal)?;
    let mut digit = 1;
    match &face {
        None => problems.add(
            "bad_format",
            "width",
            "the workbook has no stylesheet: its default font, which widths are measured in, is not known",
        ),
        Some(face) if digit_known(face) => digit = digit_width(face),
        Some(face) => problems.add(
            "unmeasured_font",
            "width",
            format!(
                "the workbook's default font, {}, has no measured widths: its widest digit, the unit a column's \
                 width is counted in, is not known; fonts that are: {MEASURED_FONTS}",
                face.name
            ),
        ),
    }
    let mut fitted = fit::Fitted::default();
    if width.is_none() && problems.0.is_empty() {
        fitted = fit::fit_columns(head, writer, &found, digit, &mut problems)?;
    }
    problems.refuse_any(call)?;
    let mut widths = Map::new();
    let mut changed = 0u64;
    for item in &found {
        let name = item.sheet.stored_name();
        let mut columns = writer.columns(name).map_err(internal)?;
        let part = item.sheet.part.clone().unwrap_or_default();
        for number in item.area.first.column..=item.area.last.column {
            let Some((value, done)) = set_width(&mut columns, number, width, digit, &fitted, &part) else {
                continue;
            };
            changed += u64::from(done);
            let letters = column_letters(number).map_err(|e| ToolError::internal(e.to_string(), super::WHERE))?;
            widths.insert(format!("{}!{letters}", label(item.sheet)), Value::from(value));
        }
        writer.put_columns(name, &columns).map_err(internal)?;
    }
    let mut notes = Vec::new();
    if width.is_none() && widths.is_empty() {
        notes.push("no cell in these columns could be measured; their widths are as they were".to_owned());
    }
    if changed == 0 {
        notes.push("the columns already have these widths".to_owned());
    }
    let mut out = Map::new();
    out.insert("widths".into(), Value::Object(widths));
    if !fitted.skipped.is_empty() {
        out.insert("skipped".into(), Value::Object(fitted.skipped));
    }
    Ok(Part { out, changed, notes })
}

/// Column `number` given `width` characters (in the default widest `digit`), or with `None`
/// its fitted width (`fitted`, by sheet `part`): the width written and whether it changed;
/// `None` for a column no cell of which was measured.
fn set_width(
    columns: &mut ColumnRuns,
    number: u32,
    width: Option<f64>,
    digit: u32,
    fitted: &fit::Fitted,
    part: &str,
) -> Option<(f64, bool)> {
    let (value, fit) = match width {
        None => (fitted.widths.get(&(part.to_owned(), number)).copied()?, true),
        Some(width) => (stored_width(width, digit), false),
    };
    let text = number_text(value);
    let set = [
        ("width", Some(text.as_str())),
        ("customWidth", Some("1")),
        ("bestFit", fit.then_some("1")),
    ];
    Some((value, columns.set(number, number, &set, None)))
}

/// The rows `given` names (whole rows, or a range's) given `height` points (0.1's
/// `set_row_heights`).
pub(super) fn heights(
    head: &Head<'_>,
    call: &BookCall<'_>,
    writer: &mut WorkbookWriter,
    given: &[String],
    height: f64,
) -> Result<Part, ToolError> {
    let mut problems = Problems::default();
    let found = targets(head, given, &[Span::Cells, Span::Rows], &mut problems);
    if !(height.is_finite() && (0.0..=MAX_HEIGHT).contains(&height)) {
        problems.add(
            "bad_format",
            "height",
            format!(
                "points, 0 to 409, or None (the row fits its text), not {}",
                repr(height)
            ),
        );
    }
    for item in &found {
        guard(head, call, item, Some(&["formatRows"]), false, &mut problems)?;
    }
    let total: u64 = found.iter().map(|t| u64::from(t.area.rows())).sum();
    if total > MAX_HEIGHT_ROWS {
        let at = found.first().map_or("target", |t| t.text.as_str()).to_owned();
        problems.add(
            "too_many_cells",
            &at,
            format!("{} rows; at most 100,000 in one call", super::thousands(total)),
        );
    }
    problems.refuse_any(call)?;
    let mut heights = Map::new();
    let mut changed = 0u64;
    for item in &found {
        for row in item.area.first.row..=item.area.last.row {
            changed += u64::from(
                writer
                    .set_row_height(item.sheet.stored_name(), row, Some(height))
                    .map_err(internal)?,
            );
            heights.insert(format!("{}!{row}", label(item.sheet)), Value::from(height));
        }
    }
    let mut out = Map::new();
    out.insert("heights".into(), Value::Object(heights));
    Ok(Part {
        out,
        changed,
        notes: Vec::new(),
    })
}

/// The whole rows or columns `given` names hidden, or with `hidden` false shown again (round
/// 61: Excel's Hide and Unhide, measured in excel/observations/merge-excel.json: a row
/// `hidden="1"`, a column `width="0" hidden="1" customWidth="1"`). A row or column shown that
/// had no size gets its default size again.
pub(super) fn hidden(
    head: &Head<'_>,
    call: &BookCall<'_>,
    writer: &mut WorkbookWriter,
    given: &[String],
    hidden: bool,
) -> Result<Part, ToolError> {
    let mut problems = Problems::default();
    let found = targets(head, given, &[Span::Rows, Span::Columns], &mut problems);
    for item in &found {
        let needs: &[&str] = if item.span == Span::Rows {
            &["formatRows"]
        } else {
            &["formatColumns"]
        };
        guard(head, call, item, Some(needs), false, &mut problems)?;
    }
    let total: u64 = found
        .iter()
        .filter(|t| t.span == Span::Rows)
        .map(|t| u64::from(t.area.rows()))
        .sum();
    if total > MAX_HEIGHT_ROWS {
        let at = found.first().map_or("target", |t| t.text.as_str()).to_owned();
        problems.add(
            "too_many_cells",
            &at,
            format!("{} rows; at most 100,000 in one call", super::thousands(total)),
        );
    }
    problems.refuse_any(call)?;
    let mut changed = 0u64;
    let mut listed = Vec::new();
    for item in &found {
        let name = item.sheet.stored_name();
        if item.span == Span::Rows {
            for row in item.area.first.row..=item.area.last.row {
                changed += u64::from(writer.set_row_hidden(name, row, hidden).map_err(internal)?);
            }
        } else {
            let mut columns = writer.columns(name).map_err(internal)?;
            for number in item.area.first.column..=item.area.last.column {
                let attrs = columns.get(number);
                let held = |n: &str| attrs.iter().find(|(a, _)| a == n).map(|(_, v)| v.trim().to_owned());
                let shown = !held("hidden").is_some_and(|v| v == "1" || v == "true");
                let zero = held("width").and_then(|w| w.parse::<f64>().ok()) == Some(0.0);
                let set: &[(&str, Option<&str>)] = match (hidden, shown, zero) {
                    (true, true, _) => &[("width", Some("0")), ("hidden", Some("1")), ("customWidth", Some("1"))],
                    (false, false, true) => &[("width", None), ("hidden", None), ("customWidth", None)],
                    (false, false, false) => &[("hidden", None)],
                    _ => &[],
                };
                changed += u64::from(columns.set(number, number, set, None));
            }
            writer.put_columns(name, &columns).map_err(internal)?;
        }
        listed.push(Value::from(item.text.as_str()));
    }
    let mut out = Map::new();
    out.insert((if hidden { "hidden" } else { "shown" }).into(), Value::Array(listed));
    let mut notes = Vec::new();
    if changed == 0 {
        let state = if hidden { "hidden" } else { "shown" };
        notes.push(format!("these rows and columns are {state} already"));
    }
    Ok(Part { out, changed, notes })
}

/// The whole sheet `sheet`, as a sheet's settings are guarded.
fn whole(sheet: &SheetEntry) -> Target<'_> {
    Target {
        sheet,
        area: Area {
            first: Cell { row: 1, column: 1 },
            last: Cell {
                row: MAX_ROW,
                column: MAX_COLUMN,
            },
        },
        span: Span::Sheet,
        text: format!("{}!", label(sheet)),
    }
}

/// `sheet`'s panes frozen above and left of the cell `at` names (`none`, `A1` or nothing:
/// unfrozen; 0.1's `freeze_panes`).
pub(super) fn freeze(
    head: &Head<'_>,
    call: &BookCall<'_>,
    writer: &mut WorkbookWriter,
    sheet: &SheetEntry,
    at: &str,
) -> Result<Part, ToolError> {
    let mut problems = Problems::default();
    let stripped = at.trim_matches(ooxml_xml::view::py_space);
    let (mut rows, mut columns) = (0, 0);
    if !matches!(stripped.to_lowercase().as_str(), "none" | "" | "a1") {
        match Cell::parse(&stripped.replace('$', "").to_uppercase()) {
            Ok(cell) => (rows, columns) = (cell.row - 1, cell.column - 1),
            Err(_) => problems.add("bad_format", "at", format!("a cell, as B2, not {}", repr_str(stripped))),
        }
    }
    guard(head, call, &whole(sheet), Some(&["view"]), true, &mut problems)?;
    problems.refuse_any(call)?;
    let changed = writer.freeze(sheet.stored_name(), rows, columns).map_err(internal)?;
    Ok(Part {
        changed: u64::from(changed),
        ..Part::default()
    })
}

/// `sheet`'s gridlines shown or hidden (0.1's `set_gridlines`).
pub(super) fn gridlines(
    head: &Head<'_>,
    call: &BookCall<'_>,
    writer: &mut WorkbookWriter,
    sheet: &SheetEntry,
    shown: bool,
) -> Result<Part, ToolError> {
    let mut problems = Problems::default();
    guard(head, call, &whole(sheet), Some(&["view"]), true, &mut problems)?;
    problems.refuse_any(call)?;
    let changed = writer.set_gridlines(sheet.stored_name(), shown).map_err(internal)?;
    Ok(Part {
        changed: u64::from(changed),
        ..Part::default()
    })
}

/// A whole column's own format (`col style`) derived for each column of `item`, a column
/// given one also given the sheet's default width where it has none (0.1's
/// `_column_styles`).
pub(super) fn column_styles(
    writer: &mut WorkbookWriter,
    item: &Target<'_>,
    made: &mut Made<'_>,
) -> Result<(), ToolError> {
    let name = item.sheet.stored_name();
    let default = default_width(writer, name)?;
    let mut columns = writer.columns(name).map_err(internal)?;
    for number in item.area.first.column..=item.area.last.column {
        let base = columns
            .get(number)
            .into_iter()
            .find(|(n, _)| n == "style")
            .and_then(|(_, v)| v.parse::<u32>().ok().filter(|_| v.bytes().all(|b| b.is_ascii_digit())))
            .unwrap_or(0);
        let style = made.of(writer, base, Edges::default())?;
        let text = style.to_string();
        let set = [("style", (style != 0).then_some(text.as_str()))];
        columns.set(number, number, &set, Some(&default));
    }
    writer.put_columns(name, &columns).map_err(internal)
}

/// Each column of `item` (whole columns) given the width of `like`'s column: its own
/// (`width`, `customWidth`, `bestFit`), or the target sheet's default where it has none; each
/// width written put in `widths`, as [`widths`] gives them. How many columns changed.
pub(super) fn width_like(
    writer: &mut WorkbookWriter,
    item: &Target<'_>,
    like: &LikeColumn,
    widths: &mut Map<String, Value>,
) -> Result<u64, ToolError> {
    let source = writer.columns(&like.sheet).map_err(internal)?.get(like.column);
    let attribute = |name: &str| source.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
    let on = |name: &str| attribute(name).is_some_and(|v| matches!(v.trim(), "1" | "true"));
    let own = attribute("width").filter(|w| on("customWidth") && w.trim().parse::<f64>().is_ok_and(f64::is_finite));
    let name = item.sheet.stored_name();
    let width = match &own {
        Some(width) => width.trim().to_owned(),
        None => default_width(writer, name)?,
    };
    let fitted = own.is_some() && on("bestFit");
    let set = [
        ("width", Some(width.as_str())),
        ("customWidth", own.is_some().then_some("1")),
        ("bestFit", fitted.then_some("1")),
    ];
    let mut columns = writer.columns(name).map_err(internal)?;
    let mut changed = 0;
    for number in item.area.first.column..=item.area.last.column {
        changed += u64::from(columns.set(number, number, &set, None));
        let letters = column_letters(number).map_err(|e| ToolError::internal(e.to_string(), super::WHERE))?;
        widths.insert(
            format!("{}!{letters}", label(item.sheet)),
            Value::from(width.parse::<f64>().unwrap_or_default()),
        );
    }
    writer.put_columns(name, &columns).map_err(internal)?;
    Ok(changed)
}

/// The sheet's default column width as Excel stores it, written as a `col width`
/// (`defaultColWidth`, else `baseColWidth` in the default font's widest digit).
fn default_width(writer: &mut WorkbookWriter, name: &str) -> Result<String, ToolError> {
    let (given, base, present) = writer.sheet_format(name).map_err(internal)?;
    if let Some(width) = given.and_then(|w| w.trim().parse::<f64>().ok()) {
        return Ok(number_text(width));
    }
    let mut characters = if present {
        BASE_COLUMN_WIDTH
    } else {
        BASE_COLUMN_WIDTH_ABSENT
    };
    if let Some(base) = base.filter(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit())) {
        characters = base.parse().unwrap_or(characters);
    }
    let face = writer
        .default_face()
        .map_err(internal)?
        .unwrap_or_else(|| Face::of(None));
    Ok(number_text(stored_width(f64::from(characters), digit_width(&face))))
}

/// A number as Python's `repr` writes the value given (`12`, `12.5`).
fn repr(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.0}")
    } else {
        ooxml_base::pyfmt::repr_float(value)
    }
}
