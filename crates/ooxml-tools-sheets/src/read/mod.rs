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
//! (24,000 at most), `text_chars` a text (2,000; one cell's whole); `cut` says what a page
//! left out and `next_cursor` gives the next. A page ends at a row's end; a row alone wider
//! than a page is split between its cells (`cut.cells`), and a text alone longer than a page
//! comes in parts, the cursor continuing inside it (`cut.continues`, [`page`]).
//!
//! A sheet's cells that one table's data rows hold are read as those rows (`held_by` says
//! which; the first such read in the workbook's session says so once), or alone with
//! `cells_only`. `key` names the column a row by key is looked up in, or, where it cannot be
//! that, is read as what it was meant as (a column to read, the row's key), with a note.
//!
//! A formula whose text reaches a cell hidden from the model is given without its text
//! (`formula_withheld`, [`withheld`]). With `comments` and `hyperlinks`, each cell gives its
//! comment and link, their texts cut as a value's ([`annotate`]); with `merges`, the merged
//! areas over the rows given, beside the array blocks; with `validations`, the first page
//! gives the data-validation rules over the whole target ([`rules`]).
//!
//! A formula cell with no saved value Excel would keep is given its calculated value (`cache`:
//! `calculated`; `inputs` where it rests on a saved value Excel would not vouch for); one not
//! calculated is given as saved, and `not_calculated` says why once for each reason
//! ([`calculate`]).
//!
//! A dataset (`d:`) is read as a table is, no workbook needed ([`dataset`]).
//!
//! A workbook is checked against a schema by [`validate`].
//!
//! Must not: change the workbook; give cell content in a summary or an error.

mod annotate;
mod beyond;
mod calculate;
pub(crate) mod catalogue;
mod compare;
mod dataset;
mod derive;
mod find;
mod found;
mod kept;
mod page;
mod profile;
mod query;
mod record;
mod rows;
mod rules;
mod size;
mod tally;
mod trace;
mod validate;
mod withheld;

pub(crate) use calculate::list_said;
use calculate::Calculating;
pub(crate) use catalogue::describe as describe_workbook;
pub(crate) use compare::xlsx_compare;
pub(crate) use dataset::read_dataset;
pub(crate) use derive::{derive_alone, xlsx_derive};
pub(crate) use find::find_text;
pub(crate) use profile::xlsx_profile;
pub(crate) use query::{query_dataset, xlsx_query};
pub(crate) use record::xlsx_record_values;
pub use rows::rows_page;
pub(crate) use trace::xlsx_trace;
pub(crate) use validate::xlsx_validate_data;

use crate::args::XlsxRead;
use crate::call::{Asked, BookCall};
use crate::refusals::source_error_or;
use annotate::Annotations;
use beyond::Beyond;
use found::Found;
use ooxml_base::Cancel;
use ooxml_sheets::address::{parse_address, Address, InvalidAddress, Row, Selection, Span, TableAddress};
use ooxml_sheets::clean::{unmatched_warning, UNMATCHED};
use ooxml_sheets::source::{read_table, SourceErrorKind};
use ooxml_sheets::{Area, Cell};
use ooxml_tools::{Done, Failure, Refusal, ToolError, TryCall, WayOut};
use page::{counted, cut_room, text_cut, Filler, Giving, Shown, MARGIN};
use serde_json::{Map, Value};
use size::{cursor_at, parse_cursor_at, size, At, BadCursor};

/// The most rows a page holds.
const READ_ROWS: usize = 500;
/// Text longer than this, in a read of more than one cell, is cut, with its length.
const TEXT_SHOWN: usize = 2000;
/// The fewest characters a page may be held to: room for the envelope and one cell.
pub(super) const MIN_CHARS: usize = 1000;

/// `xlsx_read`'s handler (see the module's notes).
///
/// # Errors
/// What the address names that cannot be read (as 0.1 refused it), a cursor no page of this
/// target gave, and the forms not ported yet (not supported).
pub(crate) fn xlsx_read(args: &XlsxRead, call: &BookCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    if args.target.starts_with(ooxml_sheets::address::DATASET_PREFIX) {
        let access = call.datasets.ok_or_else(|| no_datasets(call.tool))?;
        return read_dataset(args, call.asked(), access);
    }
    if args.sources == Some(true) {
        return Err(again(
            call.asked(),
            Refusal::InvalidArguments,
            "sources works on a dataset (d:) only, where each value lists the cells it came from; a t: or cell read gives each cell its own address (a), its source: read it without sources",
            "sources",
        ));
    }
    let address = parse_address(&args.target).map_err(address_error)?;
    let cells_only = args.cells_only == Some(true);
    let held = held(call, &address).map(|(table, rows)| Held {
        table,
        rows,
        cells: (!cells_only).then(|| args.target.clone()),
    });
    let address = match &held {
        Some(held) if !cells_only => Address::Table(held.rows.clone()),
        _ => address,
    };
    let found = Found::of(call, &address, args)?.calculating(Calculating::new(call));
    read(call, args, &found, held.as_ref())
}

/// A sheet's cells that one table's data rows hold, as the read says it (`held_by`).
struct Held {
    /// The table, as an address.
    table: String,
    /// Its rows that hold the cells.
    rows: TableAddress,
    /// The cells asked for, as given, when the rows were read in their place.
    cells: Option<String>,
}

/// The table rows a sheet's cell or range lies in, as 0.1's `rows_holding` named them: the
/// table's address and one row by key where the table's key column has every key unique
/// (`t:Items/I-17`), else by position (`t:Items/#17`), several rows as a row range
/// (`t:Items/#12:#20`); `None` for any other target, or when no one table's data rows hold
/// every cell.
pub(super) fn held(call: &BookCall<'_>, address: &Address) -> Option<(String, TableAddress)> {
    let Address::Range(range) = address else { return None };
    if range.span() != Span::Cells {
        return None;
    }
    let sheet = call.regions.sheet_of(call.book, range.sheet()).ok()?;
    let (region, first, last) = call.regions.holding(&sheet.name, range.area())?;
    let whole = TableAddress::parse(&region.whole_text()).ok()?;
    let at = |n: usize| u32::try_from(n).ok();
    let row = if first == last {
        let key = read_table(call.tables(), &whole, None)
            .ok()
            .and_then(|table| table.unique_key(first).ok().flatten());
        match key {
            Some(key) => Row::Key(key),
            None => Row::Position(at(first)?),
        }
    } else {
        Row::Range {
            first: at(first)?,
            last: Some(at(last)?),
        }
    };
    let rows = Selection::new(Some(row), None)
        .and_then(|selection| TableAddress::new(whole.base().clone(), selection))
        .ok()?;
    Some((whole.to_string(), rows))
}

/// The page `found` gives for `args`.
fn read(call: &BookCall<'_>, args: &XlsxRead, found: &Found<'_>, held: Option<&Held>) -> Result<Done, ToolError> {
    let limits = call.limits;
    let wanted = |n: Option<i64>| n.and_then(|n| usize::try_from(n).ok()).filter(|n| *n > 0);
    let rows_limit = wanted(args.limit).unwrap_or(limits.list_items).min(READ_ROWS);
    let chars = wanted(args.max_chars)
        .unwrap_or(limits.result_chars)
        .min(limits.result_chars)
        .max(MIN_CHARS);
    let (total, width) = found.extent();
    let at = start(call, args, found, total, width)?;
    let mut notes: Vec<String> = found.notes.clone();
    notes.extend(held.and_then(|held| rows_for_cells(call, held)));
    let first = at == At::default();
    let (mut data, names_cut) = head(call, args, found, (chars, first), held)?;
    let annotations = annotations(call, args, found)?;
    let merges = args.merges == Some(true);
    let beyond = past_values(call, args, found, &annotations, first)?;
    if found.area.is_none() && found.rows.as_ref().is_none_or(Vec::is_empty) {
        let mut done = Done::new(format!("{}: no cells to read", found.label));
        beyond.give(&mut data);
        done.data = Some(Value::Object(data).into());
        done.total = Some(0);
        done.warnings = notes;
        return Ok(done);
    }
    let page = Page::of(found, at.row, rows_limit);
    let arguments = given(call.asked());
    let mut room = data.clone();
    room.extend(found.extras(call, &page.areas, merges)?);
    room.insert("cut".into(), cut_room(&arguments));
    beyond.room(&mut room);
    let budget = big(chars)
        - big(MARGIN)
        - big(size(&Value::Object(room)))
        - big(summary(&found.label, 1, total, total, true).chars().count());
    let cap = wanted(args.text_chars).or(if page.single { None } else { Some(TEXT_SHOWN) });
    let withheld = found.withheld(call);
    let giving = Giving {
        withheld: &withheld,
        formulas: args.formulas == Some(true),
        annotations: &annotations,
    };
    let mut filler = Filler::new(at, budget, &giving, cap);
    page.each_row(call, args, found, &mut |row| filler.push(&row))?;
    let filled = filler.filled();
    let (next, areas) = (page.next, page.areas);
    let stop = filled.stop.or(next.map(|n| At::row(at.row + n)));
    // The rows' place in the page, their cells moved in once the cut no longer reads them.
    data.insert("rows".into(), Value::Null);
    if !filled.cleaned.is_empty() {
        data.insert("cleaned".into(), counted(&filled.cleaned));
    }
    if let Some(first) = filled.unmatched.first() {
        data.insert(UNMATCHED.into(), counted(&filled.unmatched));
        notes.push(unmatched_warning(filled.unmatched.len(), first, None));
    }
    data.extend(filled.not_calculated.clone().map(|c| ("not_calculated".to_owned(), c)));
    data.extend(found.extras(call, &covered(found, &areas, filled.shown.len()), merges)?);
    let shape = (total, width, names_cut);
    let (cut, next_cursor) = cut_of(found, &filled, stop, shape, &arguments);
    if let Some(cut) = cut {
        data.insert("cut".into(), cut);
    }
    beyond.give(&mut data);
    let shown = filled.shown.len();
    data.insert(
        "rows".into(),
        Value::Array(filled.shown.into_iter().map(Value::Array).collect()),
    );
    let mut done = Done::new(summary(
        &found.label,
        at.row + 1,
        at.row + shown,
        total,
        next_cursor.is_some(),
    ));
    done.data = Some(Value::Object(data).into());
    done.total = Some(u64::try_from(total).unwrap_or(u64::MAX));
    done.next_cursor = next_cursor;
    done.warnings = notes;
    Ok(done)
}

/// What a first page gives past the values of a sheet's range ([`beyond`]); nothing on a
/// later page.
fn past_values(
    call: &BookCall<'_>,
    args: &XlsxRead,
    found: &Found<'_>,
    annotations: &Annotations,
    first: bool,
) -> Result<Beyond, ToolError> {
    if !first {
        return Ok(Beyond::default());
    }
    let cap = args
        .text_chars
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > 0)
        .or(Some(TEXT_SHOWN));
    Beyond::of(call, found, annotations, (args.merges == Some(true), cap))
}

/// The call's arguments given (none null): what `cut.text.call` repeats.
fn given(asked: Asked<'_>) -> Map<String, Value> {
    asked
        .arguments
        .iter()
        .filter(|(_, v)| !v.is_null())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// The comments and hyperlinks of the sheets `found` reads, as `args` asks for them.
fn annotations(call: &BookCall<'_>, args: &XlsxRead, found: &Found<'_>) -> Result<Annotations, ToolError> {
    Annotations::read(
        call,
        &found.sheets(),
        args.comments == Some(true),
        args.hyperlinks == Some(true),
    )
    .map_err(|e| read_error(call, e))
}

/// What the page left out (`cut`: rows not given, cells of a split row, the cell whose text
/// continues, whether the page was full, the texts cut, the column names left out), and the
/// next page's cursor.
fn cut_of(
    found: &Found<'_>,
    filled: &page::Filled,
    stop: Option<At>,
    (total, width, names_cut): (usize, usize, usize),
    arguments: &Map<String, Value>,
) -> (Option<Value>, Option<String>) {
    let mut cut = page::stopped(filled, stop, (total, width));
    let next_cursor = stop.map(|at| cursor_at(&found.token, at));
    if !filled.cut_text.is_empty() {
        cut.insert("text".into(), text_cut(&filled.cut_text, &filled.shown, arguments));
    }
    if filled.not_said > 0 {
        cut.insert("not_calculated".into(), Value::from(filled.not_said));
    }
    if names_cut > 0 {
        cut.insert("column_names".into(), Value::from(names_cut));
    }
    ((!cut.is_empty()).then_some(Value::Object(cut)), next_cursor)
}

/// The note the first read in the workbook's session of a sheet's cells as the table rows
/// that hold them gives; none after, and none with `cells_only`.
fn rows_for_cells(call: &BookCall<'_>, held: &Held) -> Option<String> {
    (held.cells.is_some() && call.noted.first_rows_for_cells()).then(|| {
        format!(
            "the cell lies in a data row of {}: its whole table row was read instead of the cell (target, held_by); cells_only: true reads the cell alone",
            held.table
        )
    })
}

/// What a page says before its rows: the target, the cells asked for and `held_by` for a
/// sheet's cells, the sheet,
/// the range, the range asked for, on the first page (`first`) the validation rules asked
/// for, the columns (unless their names would take more than a quarter of the page, `chars`:
/// how many were left out), and no rows yet.
fn head(
    call: &BookCall<'_>,
    args: &XlsxRead,
    found: &Found<'_>,
    (chars, first): (usize, bool),
    held: Option<&Held>,
) -> Result<(Map<String, Value>, usize), ToolError> {
    let mut data = Map::new();
    data.insert("target".into(), Value::from(found.text.as_str()));
    match held {
        Some(held) => {
            if let Some(cells) = &held.cells {
                data.insert("cells".into(), Value::from(cells.as_str()));
            }
            let mut by = Map::new();
            by.insert("table".into(), Value::from(held.table.as_str()));
            by.insert("rows".into(), Value::from(held.rows.to_string()));
            let read = if held.cells.is_some() { "rows" } else { "cells" };
            by.insert("read".into(), Value::from(read));
            data.insert("held_by".into(), Value::Object(by));
        }
        None if found.on_sheet() => {
            data.insert("held_by".into(), Value::Null);
        }
        None => {}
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
    if args.validations == Some(true) && first {
        let formulas = args.formulas == Some(true);
        data.extend(rules::validations(call, found, formulas, call.limits.list_items)?);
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
    Ok((data, names_cut))
}

/// A page of a target: which of its rows it reads, before they are read and fitted to its
/// budget.
struct Page {
    /// The areas read (the table's own): a key set's rows, or the area's rows.
    areas: Vec<Area>,
    /// What the rows are read from.
    rows: PageRows,
    /// The rows after the page's first that the next page starts at, when there are more.
    next: Option<usize>,
    /// Whether the target is one cell (its text cut only as far as the page needs).
    single: bool,
}

/// What a page's rows are read from.
enum PageRows {
    /// A key set's rows, by position.
    Positions(Vec<usize>),
    /// An area's rows.
    Area(Area),
    /// None.
    Nothing,
}

impl Page {
    /// The page from row `first` of the target: `limit` rows at most.
    fn of(found: &Found<'_>, first: usize, limit: usize) -> Page {
        let (total, _) = found.extent();
        let mut page = match (&found.rows, found.area) {
            (Some(positions), _) => {
                let end = (first + limit).min(positions.len());
                let chosen = positions.get(first..end).unwrap_or_default();
                Page {
                    areas: chosen.iter().filter_map(|p| found.row_area(*p)).collect(),
                    rows: PageRows::Positions(chosen.to_vec()),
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
                    rows: PageRows::Area(read),
                    next: (bottom < area.last.row).then(|| as_usize(bottom - top + 1)),
                    single: area.first == area.last,
                }
            }
            (None, None) => Page {
                areas: Vec::new(),
                rows: PageRows::Nothing,
                next: None,
                single: false,
            },
        };
        if let Some(pick) = &found.pick {
            page.single = pick.len() == 1 && total == 1;
        }
        page
    }

    /// The page's rows, the columns asked for picked, each handed to `take` as it is read
    /// until `take` returns false: an area's rows after that are not read.
    fn each_row(
        &self,
        call: &BookCall<'_>,
        args: &XlsxRead,
        found: &Found<'_>,
        take: &mut dyn FnMut(Vec<page::ReadValue>) -> bool,
    ) -> Result<(), ToolError> {
        let shown = Shown {
            formats: args.formats == Some(true),
            markdown: args.markdown == Some(true),
        };
        let mut picked = |row: Vec<page::ReadValue>| match &found.pick {
            Some(pick) => take(pick.iter().filter_map(|p| row.get(*p).cloned()).collect()),
            None => take(row),
        };
        match &self.rows {
            PageRows::Positions(chosen) => {
                for row in found.read_positions(call, chosen, shown)? {
                    if !picked(row) {
                        break;
                    }
                }
                Ok(())
            }
            PageRows::Area(area) => found.read_area_rows(call, *area, shown, &mut picked),
            PageRows::Nothing => Ok(()),
        }
    }

    /// The page's rows, every one read.
    fn rows(
        &self,
        call: &BookCall<'_>,
        args: &XlsxRead,
        found: &Found<'_>,
    ) -> Result<Vec<Vec<page::ReadValue>>, ToolError> {
        let mut rows = Vec::new();
        self.each_row(call, args, found, &mut |row| {
            rows.push(row);
            true
        })?;
        Ok(rows)
    }
}

/// The first `most` values of the cells `text` names that are not blank, by address, as a
/// read gives them (0.1's `Workbook.read` as a trace reads a source outside every table):
/// none for an address that does not parse or that a read refuses.
pub(super) fn first_values(call: &BookCall<'_>, text: &str, most: usize) -> Map<String, Value> {
    let mut out = Map::new();
    let Ok(address) = parse_address(text) else {
        return out;
    };
    let args = XlsxRead {
        target: text.to_owned(),
        ..XlsxRead::default()
    };
    let Ok(found) = Found::of(call, &address, &args) else {
        return out;
    };
    let mut first = 0;
    while out.len() < most {
        let page = Page::of(&found, first, READ_ROWS);
        let Ok(rows) = page.rows(call, &args, &found) else {
            break;
        };
        for value in rows.iter().flatten() {
            if out.len() >= most {
                break;
            }
            let json = &value.json;
            let blank = json.get("t").and_then(Value::as_str) == Some("blank");
            match (json.get("a").and_then(Value::as_str), json.get("v")) {
                (Some(a), Some(v)) if !blank && !v.is_null() => {
                    out.insert(a.to_owned(), v.clone());
                }
                _ => {}
            }
        }
        match page.next {
            Some(next) => first += next,
            None => break,
        }
    }
    out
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

/// Where the page starts: the cursor's row, cell and character, refused unless a page of
/// this target gave it.
fn start(call: &BookCall<'_>, args: &XlsxRead, found: &Found<'_>, rows: usize, width: usize) -> Result<At, ToolError> {
    let Some(given) = args.cursor.as_deref().filter(|c| !c.is_empty()) else {
        return Ok(At::default());
    };
    let refused =
        |message: String| ToolError::refusal(Refusal::InvalidArguments, message, first_page(call.asked())).at("cursor");
    match parse_cursor_at(given, &found.token) {
        Err(BadCursor::Form) => Err(refused("cursor is not one this tool gave".into())),
        Err(BadCursor::Other) => Err(refused(format!(
            "cursor belongs to another target than {}",
            found.token
        ))),
        Ok(At { row, column, .. }) if row >= rows || column >= width.max(1) => {
            Err(refused("cursor is past the end of the target".into()))
        }
        Ok(at) => Ok(at),
    }
}

/// A dataset named where the host handed the call none: an internal fault of the host.
pub(crate) fn no_datasets(tool: &str) -> ToolError {
    ToolError::internal(
        format!("{tool} names a dataset, and the host handed the call none"),
        "tools-sheets:datasets",
    )
}

/// The way out of a cursor refused: the call for the first page.
pub(super) fn first_page(asked: Asked<'_>) -> WayOut {
    let mut arguments = asked.arguments.clone();
    arguments.remove("cursor");
    WayOut::call(TryCall {
        tool: asked.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    })
}

/// A refusal where 0.1 offered no options: its way out the call made again without
/// `field` (tool design rule 2).
pub(super) fn again(asked: Asked<'_>, code: Refusal, message: &str, field: &str) -> ToolError {
    let mut arguments = asked.arguments.clone();
    arguments.remove(field);
    let way_out = WayOut::call(TryCall {
        tool: asked.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    });
    ToolError::refusal(code, message, way_out).at(field)
}

/// An address that does not parse, as 0.1's `tool_error` gave it: its corrected form or the
/// forms the place takes, and where it is wrong.
pub(super) fn address_error(error: InvalidAddress) -> ToolError {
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
    if error.kind == SourceErrorKind::Stopped {
        return ToolError::failure(Failure::Timeout, format!("{} {}", call.tool, error.message));
    }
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
