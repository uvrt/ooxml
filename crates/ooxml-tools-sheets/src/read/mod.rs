//! Owns: `xlsx_read`'s handler (xlsx-agent 0.1.43's `tools/read.py`): cells by address,
//! typed, row by row, each with its address, paged within the reply's budget ([`xlsx_read`]).
//!
//! What it reads ([`found`]): a sheet's cell or range (a rectangle, whole columns or rows,
//! or a whole sheet, clipped to the used range, outside which every cell is blank), or a
//! table's, name's or region's data rows, a column, rows by position, range or key, or one
//! value; `columns` picks a table's columns. Each cell as 0.1 gives it ([`page`]): its
//! number format with `formats`, its formula's text with `formulas`, a declared column's
//! cleaned values marked and counted, a cell a declared table hides given as withheld; the
//! array blocks over the rows listed.
//!
//! Bounded as 0.1 bounded it: `limit` rows a page (50, at most 500), `max_chars` a page
//! (24,000 at most), `text_chars` a text (2,000; one cell as far as the page holds); `cut`
//! says what a page left out and `next_cursor` gives the next.
//!
//! Not ported yet, refused as not supported (their own PRs): a dataset (`d:`, with
//! `xlsx_derive`), comments, hyperlinks, merged areas, validations and Markdown (e2b-3), a
//! sheet's cells inside a table's data rows (read as the table's rows), `key`, and formulas
//! where the workbook hides cells from the model (whose text may reach them).
//!
//! Must not: change the workbook; give cell content in a summary or an error.

mod found;
mod page;
mod size;

use crate::args::XlsxRead;
use crate::call::{refusal, BookCall};
use crate::refusals::source_error_or;
use found::Found;
use ooxml_base::Cancel;
use ooxml_sheets::address::{parse_address, Address, InvalidAddress, Span};
use ooxml_sheets::clean::{unmatched_warning, UNMATCHED};
use ooxml_sheets::{Area, Cell};
use ooxml_tools::{Done, Refusal, ToolError, TryCall, WayOut};
use page::{counted, cut_room, fill, text_cut, Giving, MARGIN};
use serde_json::{Map, Value};
use size::{cursor as cursor_of, parse_cursor, size, BadCursor};

/// The most rows a page holds.
const READ_ROWS: usize = 500;
/// Text longer than this, in a read of more than one cell, is cut, with its length.
const TEXT_SHOWN: usize = 2000;
/// The fewest characters a page may be held to: room for the envelope and one cell.
const MIN_CHARS: usize = 1000;

/// `xlsx_read`'s handler (see the module's notes).
///
/// # Errors
/// What the address names that cannot be read (as 0.1 refused it), a cursor no page of this
/// target gave, and the forms not ported yet (not supported).
pub(crate) fn xlsx_read(args: &XlsxRead, call: &BookCall<'_>, _: &dyn Cancel) -> Result<Done<Value>, ToolError> {
    if args.target.starts_with(ooxml_sheets::address::DATASET_PREFIX) {
        return Err(refusal("xlsx_read of a dataset"));
    }
    if args.sources == Some(true) {
        return Err(again(
            call,
            Refusal::InvalidArguments,
            "sources works on a dataset (d:) only, where each value lists the cells it came from; a t: or cell read gives each cell its own address (a), its source: read it without sources",
            "sources",
        ));
    }
    let annotations = [
        ("comments", args.comments),
        ("hyperlinks", args.hyperlinks),
        ("merges", args.merges),
        ("validations", args.validations),
        ("markdown", args.markdown),
    ];
    if let Some((name, _)) = annotations.iter().find(|(_, on)| *on == Some(true)) {
        return Err(refusal(&format!("xlsx_read with {name}")));
    }
    let address = parse_address(&args.target).map_err(address_error)?;
    if held(call, &address) {
        return Err(refusal("xlsx_read of cells in a table's data rows"));
    }
    if args.formulas == Some(true) && call.regions.withholds() {
        return Err(refusal(
            "xlsx_read with formulas where the workbook hides cells from the model",
        ));
    }
    let found = Found::of(call, &address, args)?;
    read(call, args, &found)
}

/// Whether `address` is a sheet's cells that one table's data rows hold (read as its rows).
fn held(call: &BookCall<'_>, address: &Address) -> bool {
    let Address::Range(range) = address else { return false };
    if range.span() != Span::Cells {
        return false;
    }
    call.regions
        .sheet_of(call.book, range.sheet())
        .is_ok_and(|sheet| call.regions.holding(&sheet.name, range.area()).is_some())
}

/// The page `found` gives for `args`.
fn read(call: &BookCall<'_>, args: &XlsxRead, found: &Found<'_>) -> Result<Done<Value>, ToolError> {
    let limits = call.limits;
    let wanted = |n: Option<i64>| n.and_then(|n| usize::try_from(n).ok()).filter(|n| *n > 0);
    let rows_limit = wanted(args.limit).unwrap_or(limits.list_items).min(READ_ROWS);
    let chars = wanted(args.max_chars)
        .unwrap_or(limits.result_chars)
        .min(limits.result_chars)
        .max(MIN_CHARS);
    let (total, width) = found.extent();
    let at = start(call, args, found, total, width)?;
    let (mut data, names_cut) = head(found, chars);
    if found.area.is_none() && found.rows.as_ref().is_none_or(Vec::is_empty) {
        let mut done = Done::new(format!("{}: no cells to read", found.label));
        done.data = Some(Value::Object(data));
        done.total = Some(0);
        return Ok(done);
    }
    let page = Page::read(call, args, found, at.0, rows_limit)?;
    let arguments: Map<String, Value> = call
        .arguments
        .iter()
        .filter(|(_, v)| !v.is_null())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut room = data.clone();
    room.extend(found.arrays(call, &page.areas)?);
    room.insert("cut".into(), cut_room(&arguments));
    let budget = big(chars)
        - big(MARGIN)
        - big(size(&Value::Object(room)))
        - big(summary(&found.label, 1, total, total, true).chars().count());
    let cap = wanted(args.text_chars).or(if page.single { None } else { Some(TEXT_SHOWN) });
    let withheld = found.withheld(call);
    let giving = Giving {
        withheld: &withheld,
        formulas: args.formulas == Some(true),
    };
    let next = page.next;
    let areas = page.areas.clone();
    let filled = fill(page.rows, at, budget, &giving, cap);
    let stop = filled.stop.or(next.map(|n| (at.0 + n, 0)));
    let mut notes: Vec<String> = Vec::new();
    data.insert(
        "rows".into(),
        Value::Array(filled.shown.iter().cloned().map(Value::Array).collect()),
    );
    if !filled.cleaned.is_empty() {
        data.insert("cleaned".into(), counted(&filled.cleaned));
    }
    if let Some(first) = filled.unmatched.first() {
        data.insert(UNMATCHED.into(), counted(&filled.unmatched));
        notes.push(unmatched_warning(filled.unmatched.len(), first, None));
    }
    data.extend(found.arrays(call, &covered(found, &areas, filled.shown.len()))?);
    let shape = (total, width, names_cut);
    let (cut, next_cursor) = cut_of(
        found,
        &filled,
        stop,
        shape,
        (&arguments, limits.result_chars, &mut notes),
    );
    if let Some(cut) = cut {
        data.insert("cut".into(), cut);
    }
    let shown = filled.shown.len();
    let mut done = Done::new(summary(
        &found.label,
        at.0 + 1,
        at.0 + shown,
        total,
        next_cursor.is_some(),
    ));
    done.data = Some(Value::Object(data));
    done.total = Some(u64::try_from(total).unwrap_or(u64::MAX));
    done.next_cursor = next_cursor;
    done.warnings = notes;
    Ok(done)
}

/// What the page left out (`cut`: rows not given, cells of a split row, whether the page was
/// full, the texts cut, the column names left out), and the next page's cursor.
fn cut_of(
    found: &Found<'_>,
    filled: &page::Filled,
    stop: Option<(usize, usize)>,
    (total, width, names_cut): (usize, usize, usize),
    (arguments, most, notes): (&Map<String, Value>, usize, &mut Vec<String>),
) -> (Option<Value>, Option<String>) {
    let mut cut = Map::new();
    let mut next_cursor = None;
    if let Some((row, column)) = stop {
        cut.insert("rows".into(), Value::from(total.saturating_sub(row)));
        if column > 0 {
            cut.insert("cells".into(), Value::from(width.saturating_sub(column)));
        }
        if filled.full {
            cut.insert("chars".into(), Value::Bool(true));
        }
        next_cursor = Some(cursor_of(&found.token, row, column));
    }
    if !filled.cut_text.is_empty() {
        cut.insert(
            "text".into(),
            text_cut(&filled.cut_text, &filled.shown, arguments, most, notes),
        );
    }
    if names_cut > 0 {
        cut.insert("column_names".into(), Value::from(names_cut));
    }
    ((!cut.is_empty()).then_some(Value::Object(cut)), next_cursor)
}

/// What a page says before its rows: the target, `held_by` for a sheet's cells, the sheet,
/// the range, the range asked for, the columns (unless their names would take more than a
/// quarter of the page: how many were left out), and no rows yet.
fn head(found: &Found<'_>, chars: usize) -> (Map<String, Value>, usize) {
    let mut data = Map::new();
    data.insert("target".into(), Value::from(found.text.as_str()));
    if found.on_sheet() {
        data.insert("held_by".into(), Value::Null);
    }
    if let Some(sheet) = &found.sheet {
        data.insert("sheet".into(), sheet.clone());
    }
    data.insert(
        "range".into(),
        found.area.map_or(Value::Null, |a| Value::from(found.located(a))),
    );
    if let Some(requested) = &found.requested {
        data.insert("requested".into(), Value::from(requested.as_str()));
    }
    let mut names_cut = 0;
    if let Some(columns) = &found.columns {
        let names: Value = columns.iter().map(|c| Value::from(c.as_str())).collect();
        if size(&names) <= chars / 4 {
            data.insert("columns".into(), names);
        } else {
            names_cut = columns.len();
        }
    }
    data.insert("rows".into(), Value::Array(Vec::new()));
    (data, names_cut)
}

/// A page's rows as read, before they are fitted to its budget.
struct Page {
    /// The areas read (the table's own): a key set's rows, or the area's rows.
    areas: Vec<Area>,
    /// The rows, the columns asked for picked.
    rows: Vec<Vec<page::ReadValue>>,
    /// The rows after the page's first that the next page starts at, when there are more.
    next: Option<usize>,
    /// Whether the target is one cell (its text cut only as far as the page needs).
    single: bool,
}

impl Page {
    /// The page from row `first` of the target: `limit` rows at most.
    fn read(
        call: &BookCall<'_>,
        args: &XlsxRead,
        found: &Found<'_>,
        first: usize,
        limit: usize,
    ) -> Result<Page, ToolError> {
        let formats = args.formats == Some(true);
        let (total, _) = found.extent();
        let mut page = match (&found.rows, found.area) {
            (Some(positions), _) => {
                let end = (first + limit).min(positions.len());
                let chosen = positions.get(first..end).unwrap_or_default();
                Page {
                    areas: chosen.iter().filter_map(|p| found.row_area(*p)).collect(),
                    rows: found.read_positions(call, chosen, formats)?,
                    next: (end < total).then_some(chosen.len()),
                    single: false,
                }
            }
            (None, Some(area)) => {
                let top = area.first.row + as_u32(first);
                let bottom = area.last.row.min(top + as_u32(limit) - 1);
                let read = Area {
                    first: Cell {
                        row: top,
                        column: area.first.column,
                    },
                    last: Cell {
                        row: bottom,
                        column: area.last.column,
                    },
                };
                Page {
                    areas: vec![read],
                    rows: found.read_area(call, read, formats)?,
                    next: (bottom < area.last.row).then(|| as_usize(bottom - top + 1)),
                    single: area.first == area.last,
                }
            }
            (None, None) => Page {
                areas: Vec::new(),
                rows: Vec::new(),
                next: None,
                single: false,
            },
        };
        if let Some(pick) = &found.pick {
            page.rows = std::mem::take(&mut page.rows)
                .into_iter()
                .map(|row| pick.iter().filter_map(|p| row.get(*p).cloned()).collect())
                .collect();
            page.single = pick.len() == 1 && total == 1;
        }
        Ok(page)
    }
}

/// The areas of the rows given, each with one cell at least: from the page's first, one
/// after another.
fn covered(found: &Found<'_>, areas: &[Area], shown: usize) -> Vec<Area> {
    let given = shown.max(1);
    match found.rows {
        Some(_) => areas.iter().take(given).copied().collect(),
        None => areas
            .first()
            .map(|p| Area {
                first: p.first,
                last: Cell {
                    row: p.first.row + as_u32(given) - 1,
                    column: p.last.column,
                },
            })
            .into_iter()
            .collect(),
    }
}

/// Where the page starts: the cursor's row and column, refused unless a page of this target
/// gave it.
fn start(
    call: &BookCall<'_>,
    args: &XlsxRead,
    found: &Found<'_>,
    rows: usize,
    width: usize,
) -> Result<(usize, usize), ToolError> {
    let Some(given) = args.cursor.as_deref().filter(|c| !c.is_empty()) else {
        return Ok((0, 0));
    };
    let refused =
        |message: String| ToolError::refusal(Refusal::InvalidArguments, message, first_page(call)).at("cursor");
    match parse_cursor(given, &found.token) {
        Err(BadCursor::Form) => Err(refused("cursor is not one this tool gave".into())),
        Err(BadCursor::Other) => Err(refused(format!(
            "cursor belongs to another target than {}",
            found.token
        ))),
        Ok((row, column)) if row >= rows || column >= width.max(1) => {
            Err(refused("cursor is past the end of the target".into()))
        }
        Ok(at) => Ok(at),
    }
}

/// The way out of a cursor refused: the call for the first page.
fn first_page(call: &BookCall<'_>) -> WayOut {
    let mut arguments = call.arguments.clone();
    arguments.remove("cursor");
    WayOut::call(TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    })
}

/// A refusal where 0.1 offered no options: its way out the call made again without
/// `field` (tool design rule 2).
fn again(call: &BookCall<'_>, code: Refusal, message: &str, field: &str) -> ToolError {
    let mut arguments = call.arguments.clone();
    arguments.remove(field);
    let way_out = WayOut::call(TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    });
    ToolError::refusal(code, message, way_out).at(field)
}

/// An address that does not parse, as 0.1's `tool_error` gave it: its corrected form or the
/// forms the place takes, and where it is wrong.
fn address_error(error: InvalidAddress) -> ToolError {
    let options: Vec<Value> = error.valid_options.iter().map(|o| Value::from(o.as_str())).collect();
    let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    let out = ToolError::refusal(Refusal::InvalidArguments, error.message, way_out);
    match error.position {
        Some(position) => out.with_detail("position", Value::from(position)),
        None => out,
    }
}

/// A page's one line: which rows of how many, and whether there are more.
fn summary(target: &str, first: usize, last: usize, total: usize, more: bool) -> String {
    if total == 0 || last < first {
        return format!("{target}: no rows");
    }
    let text = format!("{target}: rows {first}-{last} of {total}");
    if more {
        text + "; more with next_cursor"
    } else {
        text
    }
}

fn as_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn as_usize(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

fn big(n: usize) -> isize {
    isize::try_from(n).unwrap_or(isize::MAX)
}

/// A refused read, as a tool error: 0.1's; where 0.1 offered no options, the way out is
/// `describe` of the workbook (rule 2).
pub(crate) fn read_error(call: &BookCall<'_>, error: ooxml_sheets::source::SourceError) -> ToolError {
    source_error_or(error, || describe(call))
}

/// `describe` of the call's workbook, the way out where nothing else is.
pub(crate) fn describe(call: &BookCall<'_>) -> WayOut {
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(call.doc));
    WayOut::call(TryCall {
        tool: "describe".to_owned(),
        arguments,
        fill: Vec::new(),
    })
}

#[cfg(test)]
mod tests;
