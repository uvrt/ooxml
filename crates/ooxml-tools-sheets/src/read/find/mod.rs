//! Owns: the shared `find_text`'s workbook handler (xlsx-agent 0.1.43's `tools/shared.py`
//! `find_text`): every match of a text, or a Python regular expression
//! (`ooxml_tools::pyre`), in the workbook or `within` a sheet, range or table ([`search`]),
//! paged by the list limit and the reply's budget, each page naming the sheets its matches
//! are on, counting the matches of each kind, and saying which formula cells were searched by an
//! old text, or not at all, and why (`not_calculated`).
//!
//! Must not: change the workbook; give the text searched for in a summary or an error.

mod search;

use super::calculate;
use super::found::{forms, near_note, selected_area};
use super::size::{cursor, parse_cursor, size, BadCursor};
use super::{address_error, again, describe, first_page, read_error};
use crate::call::BookCall;
use ooxml_base::Cancel;
use ooxml_sheets::address::{parse_address, Address, Row, SheetRef, TableAddress};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::source::{read_table, Region};
use ooxml_sheets::{Area, Cell};
use ooxml_tools::pyre::PyRegex;
use ooxml_tools::{Done, Refusal, ToolError, TryCall, WayOut};
use ooxml_tools_shared::FindText;
use search::{Failure, Found, KINDS};
use serde_json::{json, Map, Value};

/// What `within` takes, offered when it is something else.
const WITHIN_FORMS: [&str; 3] = ["Stock!", "Stock!A1:H40", "t:Products"];
/// Characters kept back from a page's budget, as 0.1's read tools keep them.
const MARGIN: usize = 400;

/// `find_text` on a workbook.
///
/// # Errors
/// `invalid_arguments` for a deck's or document's argument, an empty text, a text that is
/// not a Python regular expression (where Python says), a cursor this search did not give
/// or past its matches, and a `range` that is not a sheet, range or table; `refused` for a
/// regular expression not matched here as Python matches it; what reading `range` refuses.
pub(crate) fn find_text(args: &FindText, call: &BookCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    if args.slides.is_some() {
        let message = "slides is for decks; a workbook takes range (a sheet, range or table)";
        return Err(again(call.asked(), Refusal::InvalidArguments, message, "slides"));
    }
    if args.stories.is_some() {
        let message = "stories is for decks and documents; a workbook takes range (a sheet, range or table)";
        return Err(again(call.asked(), Refusal::InvalidArguments, message, "stories"));
    }
    if args.text.is_empty() {
        return Err(ToolError::refusal(Refusal::InvalidArguments, "text is empty", describe(call)).at("text"));
    }
    let regex = args.regex == Some(true);
    let pattern = if regex { Some(compiled(args, call)?) } else { None };
    let needle: Vec<char> = args.text.chars().collect();
    let occurrences = |text: &str| -> Result<Vec<(usize, usize)>, ToolError> {
        match &pattern {
            Some(pattern) => pattern.find(text).map_err(|why| regex_refusal(call, &why.why)),
            None if !text.contains(args.text.as_str()) => Ok(Vec::new()),
            None => Ok(literal(&text.chars().collect::<Vec<_>>(), &needle)),
        }
    };
    let key = format!(
        "[{}, {}, {}]",
        Value::from(args.text.as_str()),
        regex,
        args.range.as_deref().map_or(Value::Null, Value::from)
    );
    let start = match args.cursor.as_deref().filter(|c| !c.is_empty()) {
        None => 0,
        Some(given) => {
            let refused = |message: &str| {
                ToolError::refusal(Refusal::InvalidArguments, message, first_page(call.asked())).at("cursor")
            };
            match parse_cursor(given, &key) {
                Err(BadCursor::Form) | Ok((_, 1..)) => return Err(refused("cursor is not one this tool gave")),
                Err(BadCursor::Other) => {
                    return Err(refused("cursor belongs to another query than this one of find_text"))
                }
                Ok((row, _)) => row,
            }
        }
    };
    let mut notes = Vec::new();
    let limits = match args.range.as_deref() {
        Some(text) => Some(within(call, text, &mut notes)?),
        None => None,
    };
    let (found, why) = search::find(call, &occurrences, limits.as_deref()).map_err(|failure| match failure {
        Failure::Source(error) => read_error(call, error),
        Failure::Tool(error) => error,
    })?;
    let mut told = Map::new();
    calculate::said(&mut told, &why, call.limits.result_chars);
    let page = page(call, &found, start, size(&Value::Object(told.clone())));
    if start > 0 && start >= found.len() {
        let message = "cursor is past the end of the matches";
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, first_page(call.asked())).at("cursor"));
    }
    let total = found.len();
    let mut data = Map::new();
    data.insert("sheets".into(), Value::Array(page.sheets));
    data.insert("matches".into(), Value::Array(page.matches.clone()));
    data.insert("kinds".into(), Value::Object(counts(&found)));
    if let Some(range) = &args.range {
        data.insert("range".into(), Value::from(range.as_str()));
    }
    data.extend(told);
    let next_cursor = page.stop.map(|stop| cursor(&key, stop, 0));
    let said = summary(start, page.matches.len(), total, next_cursor.is_some());
    let mut done = Done::new(said + &not_calculated(why.cells()));
    done.data = Some(Value::Object(data).into());
    done.total = Some(u64::try_from(total).unwrap_or(u64::MAX));
    done.next_cursor = next_cursor;
    done.warnings = notes;
    Ok(done)
}

/// How many matches of each kind there are.
fn counts(found: &[Found]) -> Map<String, Value> {
    let count = |kind: &str| found.iter().filter(|f| f.kind == kind).count();
    let counted = KINDS.iter().map(|kind| (*kind, count(kind)));
    let some = counted.filter(|(_, n)| *n > 0);
    some.map(|(kind, n)| (kind.to_owned(), Value::from(n))).collect()
}

/// `text` as a Python pattern: one Python refuses is refused where Python says; one Python
/// takes but not matched here as Python matches it, refused as that.
fn compiled(args: &FindText, call: &BookCall<'_>) -> Result<PyRegex, ToolError> {
    PyRegex::new(&args.text, false).map_err(|why| match why.python_pos {
        Some(at) => {
            // where only: a pattern is content, never in a message
            let message = format!("text is not a Python regular expression (at character {})", at + 1);
            let mut arguments = call.arguments.clone();
            arguments.remove("regex");
            arguments.remove("cursor");
            let way_out = WayOut::call(TryCall {
                tool: call.tool.to_owned(),
                arguments,
                fill: Vec::new(),
            });
            ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("text")
        }
        None => regex_refusal(call, &why.why),
    })
}

/// The regular expression refused for `why`, with the call that finds the text as written.
fn regex_refusal(call: &BookCall<'_>, why: &str) -> ToolError {
    let message =
        format!("regex: this pattern is not matched here as Python matches it ({why}); find the text as it is written");
    again(call.asked(), Refusal::Refused, &message, "regex")
}

/// Where `needle` occurs in `text`, left to right and not overlapping, as `re.finditer`
/// finds an escaped literal.
fn literal(text: &[char], needle: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let mut at = 0;
    while at + needle.len() <= text.len() {
        if text.get(at..at + needle.len()) == Some(needle) {
            out.push((at, at + needle.len()));
            at += needle.len();
        } else {
            at += 1;
        }
    }
    out
}

/// A page of matches.
struct Page {
    sheets: Vec<Value>,
    matches: Vec<Value>,
    /// Where the next page starts.
    stop: Option<usize>,
}

/// The matches from `start` that the list limit and the reply's budget hold, the sheets they
/// are on named the first time; `taken`: the characters the reply takes besides.
fn page(call: &BookCall<'_>, found: &[Found], start: usize, taken: usize) -> Page {
    let room = json!({
        "sheets": [], "matches": [],
        "kinds": KINDS.iter().map(|k| ((*k).to_owned(), Value::from(1_048_576_u64 * 16_384))).collect::<Map<_, _>>(),
        "range": format!("'{}'!A1:XFD1048576", "x".repeat(31)),
    });
    let budget = call.limits.result_chars.saturating_sub(MARGIN + size(&room) + taken);
    let mut out = Page {
        sheets: Vec::new(),
        matches: Vec::new(),
        stop: None,
    };
    let mut named: Vec<String> = Vec::new();
    let mut used = 0;
    for (index, one) in found.iter().enumerate().skip(start) {
        if out.matches.len() == call.limits.list_items {
            out.stop = Some(index);
            break;
        }
        let item = one.as_value();
        let sheet = sheet_of(call, one).filter(|s| !named.contains(&s.name));
        let sheet_forms = sheet.map(forms);
        let size = size(&item) + 1 + sheet_forms.as_ref().map_or(0, |f| size(f) + 1);
        if used + size > budget && !out.matches.is_empty() {
            out.stop = Some(index);
            break;
        }
        if let (Some(sheet), Some(sheet_forms)) = (sheet, sheet_forms) {
            named.push(sheet.name.clone());
            out.sheets.push(sheet_forms);
        }
        out.matches.push(item);
        used += size;
    }
    out
}

/// The sheet a match is on, for the page's `sheets`; `None` for a name on none.
fn sheet_of<'w>(call: &BookCall<'w>, found: &Found) -> Option<&'w SheetEntry> {
    let on_cell = matches!(found.kind, "cell" | "comment");
    let place = found
        .cell
        .as_ref()
        .or(found.range.as_ref())
        .or(found.address.as_ref().filter(|_| on_cell))?;
    // a place over several sheets (a table across them) is none
    match parse_address(place).ok()? {
        Address::Range(range) => call.regions.sheet_of(call.book, range.sheet()).ok(),
        _ => None,
    }
}

/// A page's one line.
fn summary(start: usize, shown: usize, total: usize, more: bool) -> String {
    if total == 0 {
        return "0 matches".to_owned();
    }
    if shown == 0 {
        return format!("{total} match(es)");
    }
    let text = format!("{total} match(es); {}-{} given", start + 1, start + shown);
    if more {
        text + "; more with next_cursor"
    } else {
        text
    }
}

/// What a summary says of the `cells` searched that are not calculated.
fn not_calculated(cells: usize) -> String {
    if cells == 0 {
        return String::new();
    }
    format!("; {cells} formula cell(s) not calculated, searched by an old text or not at all")
}

/// The sheets `text` names and the cells of each (`None`: the whole sheet).
fn within<'w>(
    call: &BookCall<'w>,
    text: &str,
    notes: &mut Vec<String>,
) -> Result<Vec<(&'w SheetEntry, Option<Area>)>, ToolError> {
    let refused = |message: String| {
        let options = WITHIN_FORMS.iter().map(|f| Value::from(*f)).collect();
        let way_out = WayOut::options(options).unwrap_or_else(|| describe(call));
        ToolError::refusal(Refusal::InvalidArguments, message, way_out)
    };
    match parse_address(text).map_err(address_error)? {
        Address::Range(range) => {
            let sheet = call
                .regions
                .cell_sheet(call.book, range.sheet())
                .map_err(|e| read_error(call, e))?;
            Ok(vec![(sheet, Some(range.area()))])
        }
        Address::Table(table) => {
            if matches!(table.selection().row(), Some(Row::Keys(_))) {
                return Err(refused(
                    "find_text looks within a sheet, range or table; a key set is rows apart".to_owned(),
                ));
            }
            within_table(call, &table, notes)
        }
        other => Err(refused(format!(
            "find_text looks within a sheet, range or table, not a {}",
            other.kind().as_str()
        ))),
    }
}

/// The sheets and cells a table address names: all of the table (header and totals rows
/// too), or the data cells of a part of it; a table over several sheets sheet by sheet.
fn within_table<'w>(
    call: &BookCall<'w>,
    table: &TableAddress,
    notes: &mut Vec<String>,
) -> Result<Vec<(&'w SheetEntry, Option<Area>)>, ToolError> {
    let read = |e| read_error(call, e);
    if table.selection().is_whole() {
        let region = call
            .regions
            .find(call.book, table, call.sources, call.settings)
            .map_err(read)?;
        if let Some(span) = &region.span {
            return span
                .extent()
                .into_iter()
                .map(|(sheet, area)| Ok((named_sheet(call, sheet)?, Some(area))))
                .collect();
        }
        let sheet = call.regions.cell_sheet(call.book, &sheet_ref(&region)).map_err(read)?;
        return Ok(vec![(sheet, Some(region.area))]);
    }
    let cells = read_table(call.tables(), table, None).map_err(read)?;
    let region = &cells.region;
    notes.extend(near_note(&**region, &cells.selected.near));
    let area = selected_area(
        call,
        region,
        &cells.selected.positions,
        cells.selected.column.as_deref(),
    )?;
    if let Some(span) = &region.span {
        let Some(area) = area else { return Ok(Vec::new()) };
        let mut spread: Vec<(&str, Area)> = Vec::new();
        for (sheet, cells) in span.located(area) {
            match spread.iter_mut().find(|(s, _)| *s == sheet) {
                Some((_, bounds)) => *bounds = bounds_of(*bounds, cells),
                None => spread.push((sheet, cells)),
            }
        }
        return spread
            .into_iter()
            .map(|(sheet, area)| Ok((named_sheet(call, sheet)?, Some(area))))
            .collect();
    }
    let sheet = call.regions.cell_sheet(call.book, &sheet_ref(region)).map_err(read)?;
    // a part with no data rows: 0.1 searched the whole sheet
    Ok(vec![(sheet, area)])
}

/// The sheet called `name`.
fn named_sheet<'w>(call: &BookCall<'w>, name: &str) -> Result<&'w SheetEntry, ToolError> {
    call.regions
        .sheet_of(call.book, &SheetRef::Name(name.to_owned()))
        .map_err(|e| read_error(call, e))
}

/// The sheet a region lies on: by its name, else its id.
fn sheet_ref(region: &Region) -> SheetRef {
    if region.sheet.is_empty() {
        SheetRef::Id(region.sheet_id.and_then(|i| u32::try_from(i).ok()).unwrap_or(0))
    } else {
        SheetRef::Name(region.sheet.clone())
    }
}

fn bounds_of(one: Area, two: Area) -> Area {
    Area {
        first: Cell {
            row: one.first.row.min(two.first.row),
            column: one.first.column.min(two.first.column),
        },
        last: Cell {
            row: one.last.row.max(two.last.row),
            column: one.last.column.max(two.last.column),
        },
    }
}

#[cfg(test)]
mod tests;
