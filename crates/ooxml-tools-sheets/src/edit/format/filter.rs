//! Owns: `xlsx_format`'s AutoFilter (round 61, r61-filter): `autofilter` on a header row
//! target (a sheet's filter, or a table's own where the row is a table's header) or `none`,
//! and `filter`'s criteria per column, written as Excel writes them and applied as Excel
//! applies them (measured, Excel for Mac 16.106 en_US: excel/observations/filter-excel.json,
//! [`ooxml_sheets::filter`]).
//!
//! A sheet's filter: `autoFilter` over the header row and the rows below it down to the
//! region's last (Excel's own extent for a header row), `sheetPr filterMode` while it has
//! criteria, the hidden name `_xlnm._FilterDatabase`; a table's: its part's `autoFilter`, no
//! name. Excel does not apply saved criteria when it opens a file (measured), so the rows
//! the criteria exclude are hidden here and the reply lists them (hidden and shown rows, as
//! runs, bounded with counts: never cut silently). `none` takes a sheet's filter away
//! (its rows shown; the name stays, as Excel leaves it) or clears a table's criteria (a table
//! keeps its buttons). Hiding or showing rows asks for a calculation on open where a formula
//! reads hidden rows (`SUBTOTAL`, `AGGREGATE`, a totals row).
//!
//! What a cell shows the filter: its formatted text, a date its day, a boolean `TRUE` or
//! `FALSE` (Excel in en_US: a value list `TRUE` keeps the TRUE cells, measured; a comparison
//! of a boolean is not measured and is refused, the value list its way out).
//!
//! Accepting intent (rule 1): `filter` given alone turns the filter on; a column is named by
//! its header (case aside) or letters; a date in a value list, or a lone equality, on a date
//! column filters its whole day (`2026-01-05` or month first `1/5/2026`), where Excel's
//! object model writes the text and matches no date (decision xlsx-filter-autofilter-2026-12-11). A no-op is no error (rule 3). Every refusal names the
//! way out (rule 2): the header row as a target, the columns there are, the cells that are
//! not measured.
//!
//! Must not: change a cell's value.

use super::{guard, internal, label, targets, Part, Problems, TablePick, Target};
use crate::args::{FilterOp, FormatAutofilter, FormatFilter, XlsxFormat};
use crate::call::BookCall;
use crate::edit::Head;
use ooxml_base::pystr::casefold;
use ooxml_numfmt::{CellFormat, CellValue};
use ooxml_sheets::address::{column_index, column_letters, format_range, Span};
use ooxml_sheets::book::{BuiltinFormats, Cache, FormatKind, Styles, Table};
use ooxml_sheets::filter::{
    bool_text, parse_day, same, serial_day, Condition, Criterion, Day, Doubt, Letters, Op, Shown,
};
use ooxml_sheets::{Area, Cell, Value as CellData, WorkbookWriter, MAX_ROW};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};

/// What a reply says of the rows `hide_rows: false` left as they were.
const LEFT_SHOWN: &str = "the criteria are saved and no row was hidden: Excel shows the rows as they are until \
                          Data > Reapply, which hides the would_hide rows (measured)";
/// The most runs of rows, values or cells a reply or refusal lists; the rest are counted.
const MAX_LISTED: usize = 50;
/// The most cells a refusal of a comparison names.
const MAX_NAMED: usize = 3;
/// The most rows one filter reads.
const MAX_FILTER_ROWS: u32 = 1_000_000;
/// What a reply says hid the rows.
const NOT_APPLIED: &str = "Excel does not apply saved criteria when it opens a file (measured): the rows they exclude \
                           were hidden here";

/// Where the filter goes: a sheet's own, or a table's.
struct Place<'h> {
    target: Target<'h>,
    /// The filter's area: the header row and the rows below it.
    area: Area,
    /// The table whose filter it is.
    table: Option<Table>,
    /// Each column's header text, by place in the area.
    headers: Vec<String>,
}

/// The AutoFilter part of a call: on (with `filter`'s criteria) or `none`.
pub(super) fn autofilter(
    head: &Head<'_>,
    call: &BookCall<'_>,
    writer: &mut WorkbookWriter,
    args: &XlsxFormat,
) -> Result<Part, ToolError> {
    let (given, mode, asked) = (&args.target, args.autofilter, args.filter.as_deref());
    let mut problems = Problems::default();
    let off = mode == Some(FormatAutofilter::None);
    if off && asked.is_some_and(|c| !c.is_empty()) {
        problems.add(
            "bad_filter",
            "filter",
            "autofilter none takes the filter away: leave filter out, or give autofilter on",
        );
    }
    if given.len() != 1 {
        problems.add(
            "filter_range",
            "target",
            "an AutoFilter takes one target: its header row, as Stock!A1:F1 (a table's header row for its own filter)",
        );
    }
    let found = targets(head, given.get(..1).unwrap_or_default(), &[Span::Cells], &mut problems);
    problems.refuse_any(call)?;
    let Some(mut target) = found.into_iter().next() else {
        return Ok(Part::default());
    };
    if let Some((TablePick::Whole, area, header_rows)) = target.table.filter(|t| t.2 > 0) {
        // a whole table's filter is its header row's (round 63, R3.2)
        target.area = Area {
            first: area.first,
            last: Cell {
                row: area.first.row + header_rows - 1,
                column: area.last.column,
            },
        };
    }
    let place = locate(head, writer, target, off, &mut problems)?;
    let Some(place) = place else {
        problems.refuse_any(call)?;
        return Ok(Part::default());
    };
    guard(head, call, &place.target, Some(&["autoFilter"]), false, &mut problems)?;
    let wanted = if off {
        Vec::new()
    } else {
        parsed(asked.unwrap_or_default(), &place, &mut problems)
    };
    problems.refuse_any(call)?;
    let name = place.target.sheet.stored_name().to_owned();
    let unused = (args.hide_rows == Some(false) && wanted.is_empty())
        .then(|| "hide_rows is for filter's criteria: no criteria given, so it changed nothing".to_owned());
    if off {
        let mut part = turn_off(writer, &place, &name)?;
        part.notes.extend(unused);
        return Ok(part);
    }
    let reading = read_columns(head, writer, &place, &name, &wanted, &mut problems)?;
    problems.refuse_any(call)?;
    let (columns, unmatched) = criteria(&wanted, &reading);
    let kept = judged(
        &place,
        &columns,
        &reading,
        Letters::of(head.settings.locale.primary_language()),
        &mut problems,
    );
    problems.refuse_any(call)?;
    let judged = Judged {
        columns,
        unmatched,
        kept,
    };
    let mut part = turn_on(writer, &place, &name, judged, args.hide_rows != Some(false))?;
    part.notes.extend(unused);
    Ok(part)
}

/// The criteria to write, and what they keep.
struct Judged {
    columns: Vec<(u32, Criterion)>,
    /// The values given that no cell shows, by header.
    unmatched: Map<String, Value>,
    /// Whether each row below the header passes.
    kept: Vec<bool>,
}

/// Which rows the criteria keep. A row is in doubt only where a criterion Excel is not known to
/// answer one way decides it, not where another column's leaves it out: those are refused
/// together, with how many there are and the way that works.
fn judged(
    place: &Place<'_>,
    columns: &[(u32, Criterion)],
    reading: &Reading,
    letters: Letters,
    problems: &mut Problems,
) -> Vec<bool> {
    let rows = place.area.rows().saturating_sub(1) as usize;
    let mut kept = Vec::with_capacity(rows);
    let mut unsure: Vec<(u32, usize)> = Vec::new();
    let mut first = None;
    for (row, at) in (place.area.first.row + 1..).zip(0..rows) {
        let mut passes = true;
        let mut doubt = None;
        for ((column, criterion), read) in columns.iter().zip(&reading.columns) {
            match read
                .cells
                .get(at)
                .map_or(Ok(false), |cell| criterion.passes(cell, letters))
            {
                Ok(true) => {}
                Ok(false) => {
                    passes = false;
                    break;
                }
                Err(why) => doubt = doubt.or(Some((*column, why))),
            }
        }
        if let Some((column, why)) = doubt.filter(|_| passes) {
            unsure.push((row, column as usize));
            first = first.or(Some((column, why)));
        }
        kept.push(passes);
    }
    if let Some((column, why)) = first {
        let sheet = label(place.target.sheet);
        let named: Vec<String> = unsure
            .iter()
            .take(MAX_NAMED)
            .map(|(row, at)| {
                let column = place.area.first.column + u32::try_from(*at).unwrap_or(0);
                ooxml_sheets::address::format_cell(&sheet, *row, column)
            })
            .collect();
        let header = header_of_column(place, column);
        problems.add(
            "filter_unmeasured",
            named.first().map_or("target", String::as_str),
            format!(
                "{} of {rows} rows ({}{}) are not known to be kept or hidden alike in every Excel: {}. Give the texts to keep as the cells hold them: {}",
                unsure.len(),
                named.join(", "),
                if unsure.len() > named.len() { ", ..." } else { "" },
                doubted(why),
                serde_json::json!({"column": header, "values": ["...", "..."]})
            ),
        );
    }
    kept
}

/// Why a comparison is in doubt, as a refusal says it.
fn doubted(why: Doubt) -> String {
    match why {
        Doubt::Character(c) => format!("Excel's order for the character {c:?} is not measured"),
        Doubt::Marks => "two different marks decide, which Excel for Windows and for Mac order differently".into(),
        Doubt::Hyphen => "a hyphen, dash or apostrophe decides, which Excel for Windows passes over".into(),
        Doubt::Accents => {
            "an accented letter decides, whose place in the order depends on the language and the system Excel runs in"
                .into()
        }
        Doubt::Alike => {
            "the texts are alike but for two letters written as one (ae, th, aa), or a no-break space".into()
        }
    }
}

/// The header of the area's column `at`, or its letters.
fn header_of_column(place: &Place<'_>, at: u32) -> String {
    let given = place.headers.get(at as usize).filter(|h| !h.is_empty());
    given
        .cloned()
        .unwrap_or_else(|| column_letters(place.area.first.column + at).unwrap_or_default())
}

/// The filter set with the criteria over the cells read, and the rows it excludes
/// hidden (the others shown); with `hide` false (`hide_rows: false`) every row's hidden state
/// left as it is and the rows the criteria exclude listed as `would_hide`: Excel shows every
/// row of such a file until Data > Reapply hides them (measured, filter-excel.json
/// `criteria_not_applied_on_open`, `reapply_not_applied`; decision xlsx-filter-hide-rows-2026-12-12).
fn turn_on(
    writer: &mut WorkbookWriter,
    place: &Place<'_>,
    name: &str,
    judged: Judged,
    hide: bool,
) -> Result<Part, ToolError> {
    let Judged {
        columns,
        unmatched,
        kept,
    } = judged;
    let mut out = Map::new();
    let mut notes = Vec::new();
    let mut changed = 0u64;
    let mut shown_rows = Vec::new();
    let mut hidden_rows = Vec::new();
    let first = place.area.first.row + 1;
    match &place.table {
        Some(table) => {
            changed += u64::from(
                writer
                    .put_table_auto_filter(&table.part, place.area, &columns)
                    .map_err(internal)?,
            );
        }
        None => {
            if let Some(old) = old_area(writer, name)?.filter(|a| *a != place.area) {
                // a sheet holds one filter: the old one's rows shown again, as turning it off shows them
                for row in old.first.row + 1..=old.last.row {
                    if hide
                        && !(first..=place.area.last.row).contains(&row)
                        && writer.set_row_hidden(name, row, false).map_err(internal)?
                    {
                        shown_rows.push(row);
                    }
                }
                notes.push(format!(
                    "the filter over {} was replaced: a sheet has one",
                    format_range(&label(place.target.sheet), Some(old), Span::Cells)
                ));
            }
            let set = writer
                .put_auto_filter(name, Some((place.area, &columns)))
                .map_err(internal)?;
            let named = writer.put_filter_database(name, place.area).map_err(internal)?;
            changed += u64::from(set || named);
        }
    }
    let mut rows_changed = !shown_rows.is_empty();
    for (row, passes) in (first..=place.area.last.row).zip(kept) {
        if !passes {
            hidden_rows.push(row);
        }
        if hide && writer.set_row_hidden(name, row, !passes).map_err(internal)? {
            rows_changed = true;
            if passes {
                shown_rows.push(row);
            }
        }
    }
    if rows_changed {
        changed += 1;
        if writer.reads_hidden_rows().map_err(internal)? && writer.request_full_calculation() {
            notes.push("a formula reads which rows are hidden (SUBTOTAL, AGGREGATE or a totals row): Excel recalculates on open".into());
        }
    }
    let mut filter = reply(
        place,
        &columns,
        hide.then_some(&hidden_rows[..]),
        &shown_rows,
        unmatched,
    );
    if !hide {
        filter.insert("would_hide_rows".into(), Value::from(hidden_rows.len()));
        listed(&mut filter, "would_hide", &hidden_rows);
        if !hidden_rows.is_empty() {
            notes.push(LEFT_SHOWN.into());
        }
    } else if !hidden_rows.is_empty() {
        notes.push(NOT_APPLIED.into());
    }
    out.insert("autofilter".into(), Value::Object(filter));
    if changed == 0 {
        notes.push("the AutoFilter is already so".into());
    }
    Ok(Part { out, changed, notes })
}

/// Each column's criterion as written, and the values given that no cell of it shows (by
/// header).
fn criteria(wanted: &[Wanted], reading: &Reading) -> (Vec<(u32, Criterion)>, Map<String, Value>) {
    let mut columns = Vec::new();
    let mut unmatched = Map::new();
    for (want, read) in wanted.iter().zip(&reading.columns) {
        let (criterion, missing) = written(want, read);
        if !missing.is_empty() {
            unmatched.insert(want.header.clone(), Value::from(missing));
        }
        columns.push((want.at, criterion));
    }
    (columns, unmatched)
}

/// The sheet `name`'s filter's area, if it has one.
fn old_area(writer: &mut WorkbookWriter, name: &str) -> Result<Option<Area>, ToolError> {
    Ok(writer
        .auto_filter(name)
        .map_err(internal)?
        .and_then(|f| f.attribute(None, "ref").and_then(|r| Area::parse_lenient(r).ok())))
}

/// `none`: a sheet's filter taken away and its rows shown; a table's criteria cleared and
/// its rows shown.
fn turn_off(writer: &mut WorkbookWriter, place: &Place<'_>, name: &str) -> Result<Part, ToolError> {
    let mut changed = 0u64;
    let area = match &place.table {
        Some(table) => {
            changed += u64::from(
                writer
                    .put_table_auto_filter(&table.part, place.area, &[])
                    .map_err(internal)?,
            );
            Some(place.area)
        }
        None => {
            let area = old_area(writer, name)?;
            changed += u64::from(writer.put_auto_filter(name, None).map_err(internal)?);
            area
        }
    };
    let mut shown = Vec::new();
    if let Some(area) = area {
        for row in area.first.row + 1..=area.last.row {
            if writer.set_row_hidden(name, row, false).map_err(internal)? {
                shown.push(row);
            }
        }
    }
    if !shown.is_empty() {
        changed += 1;
        if writer.reads_hidden_rows().map_err(internal)? {
            writer.request_full_calculation();
        }
    }
    let mut filter = Map::new();
    let sheet = label(place.target.sheet);
    filter.insert("autofilter".into(), Value::from("none"));
    match (&place.table, area) {
        (Some(table), _) => {
            filter.insert("table".into(), Value::from(table.name.as_str()));
        }
        (None, Some(area)) => {
            filter.insert(
                "range".into(),
                Value::from(format_range(&sheet, Some(area), Span::Cells)),
            );
        }
        (None, None) => {}
    }
    listed(&mut filter, "shown", &shown);
    let mut notes = Vec::new();
    if place.table.is_some() {
        notes.push("a table keeps its filter buttons: its criteria were cleared".to_owned());
    }
    if changed == 0 {
        notes.push(
            if place.table.is_some() {
                "the table's filter has no criteria"
            } else {
                "the sheet has no AutoFilter"
            }
            .to_owned(),
        );
    }
    let mut out = Map::new();
    out.insert("autofilter".into(), Value::Object(filter));
    Ok(Part { out, changed, notes })
}

/// Where the filter goes (see the module); `None`, its problem noted, where the target is
/// no header row.
fn locate<'h>(
    head: &Head<'h>,
    writer: &mut WorkbookWriter,
    target: Target<'h>,
    off: bool,
    problems: &mut Problems,
) -> Result<Option<Place<'h>>, ToolError> {
    let tables = head.book.tables().map_err(internal)?;
    let on_sheet: Vec<&Table> = tables.iter().filter(|t| t.sheet == target.sheet.name).collect();
    let meets = |a: Area, b: Area| {
        a.first.row <= b.last.row
            && b.first.row <= a.last.row
            && a.first.column <= b.last.column
            && b.first.column <= a.last.column
    };
    if let Some(table) = on_sheet.iter().find(|t| t.area.is_some_and(|a| meets(a, target.area))) {
        return Ok(table_place(target, table, off, problems));
    }
    let name = target.sheet.stored_name().to_owned();
    if off {
        return Ok(Some(Place {
            area: target.area,
            target,
            table: None,
            headers: Vec::new(),
        }));
    }
    let area = sheet_area(writer, &name, target.area)?;
    if area.last.row <= area.first.row {
        problems.add(
            "filter_range",
            &target.text,
            "no rows below the header row: a filter is its header row and at least one row below it",
        );
        return Ok(None);
    }
    if area.rows() > MAX_FILTER_ROWS {
        problems.add(
            "filter_range",
            &target.text,
            "more than 1,000,000 rows under one filter",
        );
        return Ok(None);
    }
    if let Some(table) = on_sheet.iter().find(|t| t.area.is_some_and(|a| meets(a, area))) {
        problems.add(
            "filter_table",
            &target.text,
            format!(
                "the range meets table {}, which has its own filter: target the table's header row",
                table.name
            ),
        );
        return Ok(None);
    }
    let headers = header_texts(head, writer, &name, area)?;
    Ok(Some(Place {
        target,
        area,
        table: None,
        headers,
    }))
}

/// A sheet filter's area for `wanted`: the existing filter where `wanted` is in its header
/// row, a range as given, else the header row and the region below it.
fn sheet_area(writer: &mut WorkbookWriter, name: &str, wanted: Area) -> Result<Area, ToolError> {
    let existing = old_area(writer, name)?.filter(|o| {
        wanted.rows() == 1
            && wanted.first.row == o.first.row
            && o.first.column <= wanted.first.column
            && wanted.last.column <= o.last.column
    });
    Ok(match existing {
        // a target in the filter's header row is that filter (Excel's object model, measured)
        Some(old) => old,
        None if wanted.rows() > 1 => wanted,
        None => {
            let header = if wanted.columns() == 1 {
                header_of(writer, name, wanted.first)?
            } else {
                wanted
            };
            Area {
                first: header.first,
                last: Cell {
                    row: region_end(writer, name, header)?,
                    column: header.last.column,
                },
            }
        }
    })
}

/// The header row's shown texts, one per column of `area`.
fn header_texts(
    head: &Head<'_>,
    writer: &mut WorkbookWriter,
    name: &str,
    area: Area,
) -> Result<Vec<String>, ToolError> {
    let mut headers = Vec::new();
    let formats = writer
        .number_formats(BuiltinFormats::for_locale(&head.settings.locale))
        .map_err(internal)?;
    for column in area.first.column..=area.last.column {
        let cell = Cell {
            row: area.first.row,
            column,
        };
        headers.push(match shown(head, writer, &formats, name, cell)? {
            Read::Shown(Shown::Text(t)) => t,
            Read::Shown(Shown::Number { text, .. }) => text,
            _ => String::new(),
        });
    }
    Ok(headers)
}

/// A table's own filter, where the target is its header row; `None`, its problem noted,
/// otherwise.
fn table_place<'h>(target: Target<'h>, table: &Table, off: bool, problems: &mut Problems) -> Option<Place<'h>> {
    let sheet_label = label(target.sheet);
    let area = table.area?;
    let header = Area {
        first: area.first,
        last: Cell {
            row: area.first.row,
            column: area.last.column,
        },
    };
    if table.header_rows < 1 || target.area.first.row != area.first.row || target.area.last.row != area.first.row {
        let way = if table.header_rows < 1 {
            format!("table {} has no header row, so no filter", table.name)
        } else {
            format!(
                "the target meets table {}: target its header row, {}, for the table's own filter",
                table.name,
                format_range(&sheet_label, Some(header), Span::Cells)
            )
        };
        problems.add("filter_table", &target.text, way);
        return None;
    }
    let last = area
        .last
        .row
        .saturating_sub(u32::try_from(table.totals_rows).unwrap_or(0));
    if last <= area.first.row && !off {
        problems.add(
            "filter_range",
            &target.text,
            format!("table {} has no data rows to filter", table.name),
        );
        return None;
    }
    let headers = table.columns.clone();
    Some(Place {
        target,
        area: Area {
            first: area.first,
            last: Cell {
                row: last.max(area.first.row),
                column: area.last.column,
            },
        },
        table: Some(table.clone()),
        headers,
    })
}

/// The header row a one-cell target is in: the cells beside it that hold a value, left and
/// right (Excel's own extent for one cell, measured).
fn header_of(writer: &mut WorkbookWriter, name: &str, cell: Cell) -> Result<Area, ToolError> {
    let (mut first, mut last) = (cell.column, cell.column);
    while first > 1
        && !writer
            .is_empty(
                name,
                Cell {
                    row: cell.row,
                    column: first - 1,
                },
            )
            .map_err(internal)?
    {
        first -= 1;
    }
    while last < ooxml_sheets::MAX_COLUMN
        && !writer
            .is_empty(
                name,
                Cell {
                    row: cell.row,
                    column: last + 1,
                },
            )
            .map_err(internal)?
    {
        last += 1;
    }
    Ok(Area {
        first: Cell {
            row: cell.row,
            column: first,
        },
        last: Cell {
            row: cell.row,
            column: last,
        },
    })
}

/// The last row of the region below a header row `header`: rows down while one holds a value
/// in the header's columns (Excel's own extent, measured).
fn region_end(writer: &mut WorkbookWriter, name: &str, header: Area) -> Result<u32, ToolError> {
    let mut row = header.first.row;
    while row < MAX_ROW && row - header.first.row < MAX_FILTER_ROWS {
        let next = row + 1;
        let mut filled = false;
        for column in header.first.column..=header.last.column {
            if !writer.is_empty(name, Cell { row: next, column }).map_err(internal)? {
                filled = true;
                break;
            }
        }
        if !filled {
            break;
        }
        row = next;
    }
    Ok(row)
}

/// One column's wanted criteria, as given.
struct Wanted {
    /// The column's place in the area, from 0.
    at: u32,
    /// Its header (or letters).
    header: String,
    /// A value list's values; `None` for a comparison.
    values: Option<Vec<String>>,
    /// A comparison.
    custom: Option<(Condition, Option<Condition>, bool)>,
}

/// `filter`'s items checked: each column found, each item a value list or a comparison.
fn parsed(given: &[FormatFilter], place: &Place<'_>, problems: &mut Problems) -> Vec<Wanted> {
    let mut out: Vec<Wanted> = Vec::new();
    for item in given {
        if let Some(wanted) = parsed_item(item, place, &out, problems) {
            out.push(wanted);
        }
    }
    out
}

/// One `filter` item checked; `None`, its problem noted, where it is no criterion.
fn parsed_item(item: &FormatFilter, place: &Place<'_>, out: &[Wanted], problems: &mut Problems) -> Option<Wanted> {
    let shown: String = item.column.chars().take(40).collect();
    let Some(at) = column_of(&item.column, place) else {
        problems.add("filter_column", &shown, unknown_column(place));
        return None;
    };
    if out.iter().any(|w| w.at == at) {
        problems.add(
            "bad_filter",
            &shown,
            "this column is named twice: give its criteria in one item",
        );
        return None;
    }
    let header = header_of_column(place, at);
    let (Some(custom), Some(second)) = (condition(item.op, &item.value), condition(item.op2, &item.value2)) else {
        problems.add(
            "bad_filter",
            &shown,
            "a comparison is op with value, as {\"op\": \"gte\", \"value\": \"10\"}; a second one op2 with value2",
        );
        return None;
    };
    let values = item.values.clone();
    if let Some(way) = kind_problem(values.as_deref(), custom.is_some(), second.is_some()) {
        problems.add("bad_filter", &shown, way);
        return None;
    }
    // a lone equality without wildcards is a one-value list, as Excel writes it (measured)
    let (values, custom) = match (values, custom, &second) {
        (None, Some(c), None) if c.is_value() => (Some(vec![c.value]), None),
        (values, custom, _) => (values, custom),
    };
    Some(Wanted {
        at,
        header,
        values,
        custom: custom.map(|c| (c, second, item.or.unwrap_or(false))),
    })
}

/// The way out for a column not found: the filter's columns, by header and letters.
fn unknown_column(place: &Place<'_>) -> String {
    let columns: Vec<String> = place
        .headers
        .iter()
        .enumerate()
        .take(MAX_LISTED)
        .map(|(i, h)| {
            let letters = column_letters(place.area.first.column + u32::try_from(i).unwrap_or(0)).unwrap_or_default();
            if h.is_empty() {
                format!("(no header) ({letters})")
            } else {
                format!("{h} ({letters})")
            }
        })
        .collect();
    format!(
        "a column is its header or letters; the filter's columns: {}",
        columns.join(", ")
    )
}

/// A comparison from its op and value: `Some(None)` where neither is given, `None` where
/// only one is.
fn condition(op: Option<FilterOp>, value: &Option<String>) -> Option<Option<Condition>> {
    match (op, value) {
        (Some(op), Some(value)) => Some(Some(Condition {
            op: op_of(op),
            value: value.clone(),
        })),
        (None, None) => Some(None),
        _ => None,
    }
}

/// What is wrong with an item's kinds of criteria, if anything: one kind per column, a value
/// list not empty, a second comparison only after a first.
fn kind_problem(values: Option<&[String]>, custom: bool, second: bool) -> Option<&'static str> {
    match (values, custom, second) {
        (Some(_), true, _) => {
            Some("give values or a comparison (op, value) for a column, not both: Excel keeps one kind")
        }
        (Some([]), false, _) => Some("values lists the values shown, as [\"Open\", \"\"] (\"\" the blank cells)"),
        (None, false, true) => Some("op2 and value2 are a second condition: give op and value first"),
        (None, false, false) => {
            Some("give values, as [\"Open\"], or a comparison, as {\"op\": \"gte\", \"value\": \"10\"}")
        }
        _ => None,
    }
}

/// The column of the place `key` names: a header (case aside), else letters inside it.
fn column_of(key: &str, place: &Place<'_>) -> Option<u32> {
    let wanted = casefold(key.trim());
    if wanted.is_empty() {
        return None;
    }
    if let Some(at) = place.headers.iter().position(|h| casefold(h.trim()) == wanted) {
        return u32::try_from(at).ok();
    }
    let letters = key.trim().to_ascii_uppercase();
    if letters.len() <= 3 && letters.bytes().all(|b| b.is_ascii_alphabetic()) {
        let number = column_index(&letters).ok()?;
        if (place.area.first.column..=place.area.last.column).contains(&number) {
            return Some(number - place.area.first.column);
        }
    }
    None
}

fn op_of(op: FilterOp) -> Op {
    match op {
        FilterOp::Eq => Op::Eq,
        FilterOp::Ne => Op::Ne,
        FilterOp::Gt => Op::Gt,
        FilterOp::Gte => Op::Gte,
        FilterOp::Lt => Op::Lt,
        FilterOp::Lte => Op::Lte,
        FilterOp::Begins => Op::Begins,
        FilterOp::NotBegins => Op::NotBegins,
        FilterOp::Ends => Op::Ends,
        FilterOp::NotEnds => Op::NotEnds,
        FilterOp::Contains => Op::Contains,
        FilterOp::NotContains => Op::NotContains,
    }
}

/// What one filtered column's cells show, row by row below the header.
struct Column {
    cells: Vec<Shown>,
}

/// The filtered columns read.
struct Reading {
    columns: Vec<Column>,
}

/// One cell as the filter reads it.
enum Read {
    Shown(Shown),
    /// A formula whose saved value may not be its value now.
    Stale,
    /// What Excel shows is not measured: why.
    Unmeasured(&'static str),
}

/// Each wanted column's cells read; cells whose shown value is not known refused together.
fn read_columns(
    head: &Head<'_>,
    writer: &mut WorkbookWriter,
    place: &Place<'_>,
    name: &str,
    wanted: &[Wanted],
    problems: &mut Problems,
) -> Result<Reading, ToolError> {
    let formats = writer
        .number_formats(BuiltinFormats::for_locale(&head.settings.locale))
        .map_err(internal)?;
    let sheet = label(place.target.sheet);
    let mut columns = Vec::new();
    let mut stale: Vec<String> = Vec::new();
    let mut unmeasured: Vec<(&'static str, Vec<String>)> = Vec::new();
    let cache = head.book.calculation().cache();
    for want in wanted {
        let column = place.area.first.column + want.at;
        let mut cells = Vec::new();
        for row in place.area.first.row + 1..=place.area.last.row {
            let cell = Cell { row, column };
            let address = ooxml_sheets::address::format_cell(&sheet, row, column);
            let read = if cache == Cache::Saved {
                shown(head, writer, &formats, name, cell)?
            } else {
                match writer.content(name, cell).map_err(internal)?.formula {
                    Some(_) => Read::Stale,
                    None => shown(head, writer, &formats, name, cell)?,
                }
            };
            // a value list matches a boolean by its shown TRUE or FALSE (measured); a
            // comparison of one is not measured
            let read = match read {
                Read::Shown(Shown::Bool(_)) if want.custom.is_some() => Read::Unmeasured(COMPARED_BOOLEAN),
                read => read,
            };
            cells.push(match read {
                Read::Shown(s) => s,
                Read::Stale => {
                    stale.push(address);
                    Shown::Blank
                }
                Read::Unmeasured(why) => {
                    match unmeasured.iter_mut().find(|(w, _)| *w == why) {
                        Some((_, list)) => list.push(address),
                        None => unmeasured.push((why, vec![address])),
                    }
                    Shown::Blank
                }
            });
        }
        columns.push(Column { cells });
    }
    if let Some(first) = stale.first() {
        problems.add(
            "filter_formulas",
            first,
            format!(
                "{} formula cell(s) in the filtered columns whose saved values Excel recalculates ({}): filter on a column of values, or have Excel recalculate and save first",
                stale.len(),
                cache.as_str()
            ),
        );
    }
    for (why, cells) in unmeasured {
        let way = if why == COMPARED_BOOLEAN {
            "give the column values instead, as [\"TRUE\"] or [\"FALSE\"]"
        } else {
            "filter on another column"
        };
        problems.add(
            "filter_unmeasured",
            cells.first().map_or("target", String::as_str),
            format!(
                "{} cell(s) hold {why}, whose text Excel's filter compares is not measured here: {way}",
                cells.len()
            ),
        );
    }
    Ok(Reading { columns })
}

/// Why a boolean compared (`gt`, `contains`, ...) is refused: only a value list of one is
/// measured.
const COMPARED_BOOLEAN: &str = "a boolean under a comparison";

/// What `cell` shows the filter (a formula its saved value).
fn shown(
    head: &Head<'_>,
    writer: &mut WorkbookWriter,
    formats: &Styles,
    name: &str,
    cell: Cell,
) -> Result<Read, ToolError> {
    let content = writer.content(name, cell).map_err(internal)?;
    Ok(match content.value {
        None => {
            if content.formula.is_some() {
                Read::Stale
            } else {
                Read::Shown(Shown::Blank)
            }
        }
        Some(CellData::Text(text)) if content.kind == "error" => {
            let _ = text;
            Read::Unmeasured("an error")
        }
        Some(CellData::Text(text)) => Read::Shown(Shown::Text(text)),
        Some(CellData::Bool(value)) => Read::Shown(Shown::Bool(value)),
        Some(CellData::Number(value) | CellData::Integer(value)) => {
            let style = writer.style(name, cell, false).map_err(internal)?;
            let format = formats.format(i64::from(style));
            let day = match format.kind {
                FormatKind::Date | FormatKind::DateTime => match serial_day(value) {
                    Some(day) => Some(day),
                    None => return Ok(Read::Unmeasured("a date before March 1900")),
                },
                FormatKind::Time => return Ok(Read::Unmeasured("a time")),
                _ => None,
            };
            let text = CellFormat::new(format.code.as_deref(), &head.settings.locale)
                .text(CellValue::Number(value), false)
                .unwrap_or_else(|| ooxml_base::pyfmt::repr_float(value));
            Read::Shown(Shown::Number { value, text, day })
        }
    })
}

/// The criterion written for `want` over its column's cells, and the values no cell matched:
/// a value list's texts as given (as Excel writes them), a day where the value is a date and
/// the column holds dates.
fn written(want: &Wanted, read: &Column) -> (Criterion, Vec<Value>) {
    if let Some((first, second, or)) = &want.custom {
        return (
            Criterion::Custom {
                first: first.clone(),
                second: second.clone(),
                or: *or,
            },
            Vec::new(),
        );
    }
    let values = want.values.clone().unwrap_or_default();
    let has_dates = read
        .cells
        .iter()
        .any(|c| matches!(c, Shown::Number { day: Some(_), .. }));
    let mut texts: Vec<String> = Vec::new();
    let mut days: Vec<Day> = Vec::new();
    let mut blanks = false;
    let mut missing = Vec::new();
    for value in values {
        if value.trim().is_empty() {
            blanks = true;
            if !read.cells.iter().any(Shown::is_blank) {
                missing.push(Value::from(value));
            }
            continue;
        }
        if has_dates {
            if let Some(day) = parse_day(&value) {
                if !days.contains(&day) {
                    days.push(day);
                }
                if !read
                    .cells
                    .iter()
                    .any(|c| matches!(c, Shown::Number { day: Some(d), .. } if *d == day))
                {
                    missing.push(Value::from(value));
                }
                continue;
            }
        }
        let seen = read.cells.iter().any(|c| match c {
            Shown::Text(t) => same(t, &value) == Ok(true),
            Shown::Bool(b) => same(bool_text(*b), &value) == Ok(true),
            Shown::Number { text, day: None, .. } => same(text, &value) == Ok(true),
            _ => false,
        });
        if !seen {
            missing.push(Value::from(value.clone()));
        }
        // written as given, as Excel writes a value list (measured)
        if !texts.iter().any(|t| same(t, &value) == Ok(true)) {
            texts.push(value);
        }
    }
    (Criterion::Values { texts, blanks, days }, missing)
}

/// The reply's `autofilter`.
fn reply(
    place: &Place<'_>,
    columns: &[(u32, Criterion)],
    hidden: Option<&[u32]>,
    shown: &[u32],
    unmatched: Map<String, Value>,
) -> Map<String, Value> {
    let mut out = Map::new();
    let sheet = label(place.target.sheet);
    out.insert(
        "range".into(),
        Value::from(format_range(&sheet, Some(place.area), Span::Cells)),
    );
    if let Some(table) = &place.table {
        out.insert("table".into(), Value::from(table.name.as_str()));
    }
    if !columns.is_empty() {
        let mut criteria = Map::new();
        for (at, criterion) in columns {
            criteria.insert(header_of_column(place, *at), describe(criterion));
        }
        out.insert("criteria".into(), Value::Object(criteria));
    }
    let rows = place.area.rows().saturating_sub(1);
    out.insert("rows".into(), Value::from(rows));
    if let Some(hidden) = hidden {
        out.insert("hidden_rows".into(), Value::from(hidden.len()));
        listed(&mut out, "hidden", hidden);
        if !hidden.is_empty() {
            out.insert("hidden_by".into(), Value::from("xlsx_format"));
        }
    }
    listed(&mut out, "shown", shown);
    if !unmatched.is_empty() {
        out.insert("unmatched".into(), Value::Object(unmatched));
    }
    out
}

/// A criterion as the reply gives it back.
fn describe(criterion: &Criterion) -> Value {
    let mut out = Map::new();
    match criterion {
        Criterion::Values { texts, blanks, days } => {
            let mut values: Vec<Value> = texts.iter().map(|t| Value::from(t.as_str())).collect();
            values.extend(
                days.iter()
                    .map(|d| Value::from(format!("{:04}-{:02}-{:02}", d.year, d.month, d.day))),
            );
            if *blanks {
                values.push(Value::from(""));
            }
            let total = values.len();
            values.truncate(MAX_LISTED);
            out.insert("values".into(), Value::Array(values));
            if total > MAX_LISTED {
                out.insert("values_cut".into(), Value::from(total - MAX_LISTED));
            }
        }
        Criterion::Custom { first, second, or } => {
            let (operator, val) = first.written();
            out.insert("operator".into(), Value::from(operator.unwrap_or("equal")));
            out.insert("val".into(), Value::from(val));
            if let Some(second) = second {
                let (operator, val) = second.written();
                out.insert("operator2".into(), Value::from(operator.unwrap_or("equal")));
                out.insert("val2".into(), Value::from(val));
                out.insert("join".into(), Value::from(if *or { "or" } else { "and" }));
            }
        }
    }
    Value::Object(out)
}

/// `rows` put in `out` as runs (`"5"`, `"7:9"`), at most [`MAX_LISTED`], the rest counted in
/// `<key>_cut`.
fn listed(out: &mut Map<String, Value>, key: &str, rows: &[u32]) {
    if rows.is_empty() {
        return;
    }
    let mut sorted = rows.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut runs: Vec<String> = Vec::new();
    let Some((&start_at, rest)) = sorted.split_first() else {
        return;
    };
    let mut start = start_at;
    let mut previous = start;
    for &row in rest {
        if row == previous + 1 {
            previous = row;
            continue;
        }
        runs.push(if start == previous {
            start.to_string()
        } else {
            format!("{start}:{previous}")
        });
        start = row;
        previous = row;
    }
    runs.push(if start == previous {
        start.to_string()
    } else {
        format!("{start}:{previous}")
    });
    let total = runs.len();
    runs.truncate(MAX_LISTED);
    out.insert(key.into(), Value::from(runs));
    if total > MAX_LISTED {
        out.insert(format!("{key}_cut"), Value::from(total - MAX_LISTED));
    }
}
