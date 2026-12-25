//! Owns: where a text is in a workbook (xlsx-agent 0.1.43's `find.py`): each match's kind,
//! address, the text it was found in and where, and whether it is hidden ([`Found`]), sheet
//! by sheet in the workbook's order ([`find`]).
//!
//! What is searched: text cells (shared, inline and formula strings, as the reader types
//! them; no number, date, boolean or error; a formula's text as every read gives it, calculated
//! where it has no saved value a read keeps, [`ByPlace`]), Excel tables' and declared tables' names, an
//! Excel table's column names (its header cells not again as cells), comments, and defined
//! names (those that are not a range last, when no `within` narrows the search). Never a
//! cell, comment or name a declared table withholds, nor a table a declared one replaces.
//!
//! Order: on a sheet whose cells come in reading order, at one cell a table's or name's name
//! first, then a header, the cell, its comment; on any other sheet its cells in the file's
//! order, then the rest in that order.
//!
//! Must not: page, or give a match's text anywhere but its context.

use super::super::calculate::{ByPlace, BATCH, WHOLE_WORKBOOK};
use crate::call::BookCall;
use ooxml_sheets::address::{format_cell, Column, RangeAddress};
use ooxml_sheets::book::{Cache, DefinedName, SheetEntry};
use ooxml_sheets::calculated::Serving;
use ooxml_sheets::cells::{read_cells_hiding, CellData, Filled, Hiding, TypedCell, ValueType};
use ooxml_sheets::source::{Region, RegionKind, SourceError, Uncalculated};
use ooxml_sheets::{Area, Cell};
use serde_json::{Map, Value};

use super::super::catalogue::name_text;

/// The kinds of match, in the order a result counts them.
pub(super) const KINDS: [&str; 6] = ["table", "region", "name", "header", "cell", "comment"];

/// Characters of context on either side of a match, and the most of a match shown.
const CONTEXT: usize = 40;
const MATCH_SHOWN: usize = 80;

/// Where a kind comes among the matches at one cell.
fn order(kind: &str) -> u8 {
    match kind {
        "table" | "region" => 0,
        "name" => 1,
        "header" => 2,
        "cell" => 3,
        _ => 4,
    }
}

/// One match.
#[derive(Debug, Clone)]
pub(super) struct Found {
    pub(super) kind: &'static str,
    /// Where it is: a cell, `t:Products`, `t:Products[Price]`; `None` for a defined name an
    /// address cannot hold (`name` then gives it).
    pub(super) address: Option<String>,
    /// The text it was found in, as characters.
    text: Vec<char>,
    start: usize,
    end: usize,
    hidden: bool,
    /// A header's cell.
    pub(super) cell: Option<String>,
    /// The cells a table, region or name covers.
    pub(super) range: Option<String>,
    name: Option<String>,
}

impl Found {
    /// The match with 40 characters either side, `…` where the text goes on; a match longer
    /// than 80 characters cut there.
    fn context(&self) -> String {
        let (text, start, end) = (&self.text, self.start, self.end);
        let left = start.saturating_sub(CONTEXT);
        let lead = if left > 0 { "…" } else { "" };
        let slice = |a: usize, b: usize| -> String { text.get(a..b.min(text.len())).unwrap_or(&[]).iter().collect() };
        if end - start > MATCH_SHOWN {
            return format!("{lead}{}…", slice(left, start + MATCH_SHOWN));
        }
        let right = (end + CONTEXT).min(text.len());
        let tail = if right < text.len() { "…" } else { "" };
        format!("{lead}{}{tail}", slice(left, right))
    }

    /// `{"address", "kind", "context"}` and whichever of the rest are set (0.1's `as_dict`).
    pub(super) fn as_value(&self) -> Value {
        let mut out = Map::new();
        out.insert("address".into(), self.address.clone().map_or(Value::Null, Value::from));
        out.insert("kind".into(), Value::from(self.kind));
        for (key, value) in [("name", &self.name), ("cell", &self.cell), ("range", &self.range)] {
            if let Some(value) = value {
                out.insert(key.into(), Value::from(value.as_str()));
            }
        }
        out.insert("context".into(), Value::from(self.context()));
        if self.hidden {
            out.insert("hidden".into(), Value::Bool(true));
        }
        Value::Object(out)
    }
}

/// Where a pattern is found in a text: each match's start and end in characters, matches of
/// no length left out.
pub(super) type Occurrences<'p> = dyn Fn(&str) -> Result<Vec<(usize, usize)>, ooxml_tools::ToolError> + 'p;

/// A match as found, its kind and place aside.
struct Hit {
    address: Option<String>,
    text: String,
    cell: Option<String>,
    range: Option<String>,
    name: Option<String>,
}

/// Every match in `call`'s workbook, in order: on each sheet `within` names (each with the
/// cells it narrows to; `None`: every sheet, whole), then the names that are on no sheet; and
/// why formula cells searched are not calculated.
///
/// # Errors
/// A part that cannot be read; a search the pattern gives up on.
pub(super) fn find(
    call: &BookCall<'_>,
    occurrences: &Occurrences<'_>,
    within: Option<&[(&SheetEntry, Option<Area>)]>,
) -> Result<(Vec<Found>, Uncalculated), Failure> {
    let names = call.regions.names(call.book).map_err(Failure::sheets)?;
    let mut out = Vec::new();
    let room = if within.is_none() { WHOLE_WORKBOOK } else { usize::MAX };
    let calculated = &mut ByPlace::new(call, room);
    for sheet in call.book.sheets() {
        if call.regions.sheet_withheld(&sheet.name) || sheet.part.is_none() || !sheet.holds_cells() {
            continue;
        }
        match within {
            None => on_sheet(call, sheet, occurrences, None, &names, (calculated, &mut out))?,
            Some(limits) => {
                for (found, area) in limits {
                    if std::ptr::eq(*found, sheet) {
                        on_sheet(call, sheet, occurrences, *area, &names, (calculated, &mut out))?;
                    }
                }
            }
        }
    }
    if within.is_none() {
        for name in &names {
            let on = name.range.as_ref().ok().and_then(|r| cell_sheet_of(call, r));
            if on.is_none() {
                out.extend(name_matches(name, occurrences, false)?);
            }
        }
    }
    Ok((out, std::mem::take(&mut calculated.why)))
}

/// Why a search stopped: a part not read, or the pattern.
#[derive(Debug)]
pub(super) enum Failure {
    Source(SourceError),
    Tool(ooxml_tools::ToolError),
}

impl Failure {
    fn sheets(error: ooxml_sheets::SheetsError) -> Failure {
        Failure::Source(SourceError::from(error))
    }
}

impl From<ooxml_tools::ToolError> for Failure {
    fn from(error: ooxml_tools::ToolError) -> Failure {
        Failure::Tool(error)
    }
}

/// The sheet holding cells that `range` is on (`None`: none such shown).
pub(super) fn cell_sheet_of<'w>(call: &BookCall<'w>, range: &RangeAddress) -> Option<&'w SheetEntry> {
    call.regions
        .sheet_of(call.book, range.sheet())
        .ok()
        .filter(|s| s.holds_cells())
}

/// A defined name's matches; hidden when the name is or `sheet_hidden`.
fn name_matches(name: &DefinedName, occurrences: &Occurrences<'_>, sheet_hidden: bool) -> Result<Vec<Found>, Failure> {
    let address = (ooxml_sheets::address::is_address_name(&name.name) && name.bad_scope.is_none())
        .then(|| name_text(&name.name, name.scope.as_deref()));
    let hit = Hit {
        name: address.is_none().then(|| name.name.clone()),
        address,
        text: name.name.clone(),
        cell: None,
        range: name.range.as_ref().ok().map(ToString::to_string),
    };
    made("name", &hit, occurrences, name.hidden || sheet_hidden)
}

/// `hit`'s matches as `kind`.
fn made(kind: &'static str, hit: &Hit, occurrences: &Occurrences<'_>, hidden: bool) -> Result<Vec<Found>, Failure> {
    let places = occurrences(&hit.text)?;
    if places.is_empty() {
        return Ok(Vec::new());
    }
    let text: Vec<char> = hit.text.chars().collect();
    Ok(places
        .into_iter()
        .filter(|(start, end)| end > start)
        .map(|(start, end)| Found {
            kind,
            address: hit.address.clone(),
            text: text.clone(),
            start,
            end,
            hidden,
            cell: hit.cell.clone(),
            range: hit.range.clone(),
            name: hit.name.clone(),
        })
        .collect())
}

/// What lies at a cell besides the cell itself, its matches found, its hiding decided once
/// the sheet's hidden rows and columns are known.
struct Extra {
    at: Cell,
    order: u8,
    /// Hidden whatever the cell's row and column (`Some`); else as they are.
    fixed: Option<()>,
    found: Vec<Found>,
}

/// One sheet's matches (in `area`, `None`: all of it) added to `out`: its cells read, the
/// rest (tables, regions, names, headers, comments) merged in at their cells.
fn on_sheet(
    call: &BookCall<'_>,
    sheet: &SheetEntry,
    occurrences: &Occurrences<'_>,
    area: Option<Area>,
    names: &[DefinedName],
    (calculated, out): (&mut ByPlace<'_>, &mut Vec<Found>),
) -> Result<(), Failure> {
    let hidden_sheet = !sheet.visible();
    let withheld = if sheet.name.is_empty() {
        Vec::new()
    } else {
        call.regions.withheld(&sheet.name)
    };
    let (mut extras, headers) = regions_at(call, sheet, occurrences, area, hidden_sheet)?;
    let on = Place {
        sheet,
        area,
        withheld: &withheld,
    };
    names_at(call, &on, names, occurrences, hidden_sheet, &mut extras)?;
    comments_at(call, &on, occurrences, &mut extras)?;
    // stable: at one place and order, in the order added
    extras.sort_by_key(|e| (e.at.row, e.at.column, e.order));
    let (cells, ordered, hiding) = cells_of(call, &on, &headers, occurrences, calculated)?;
    let settle = |extra: Extra| -> Vec<Found> {
        let hidden = extra.fixed.is_none() && (hidden_sheet || hiding.hides(extra.at));
        extra
            .found
            .into_iter()
            .map(|mut f| {
                f.hidden = f.hidden || hidden;
                f
            })
            .collect()
    };
    let mut extras = extras.into_iter().peekable();
    if ordered {
        for (at, found) in cells {
            let before = (at.row, at.column, order("cell"));
            while let Some(extra) = extras.next_if(|e| (e.at.row, e.at.column, e.order) < before) {
                out.extend(settle(extra));
            }
            out.extend(found);
        }
    } else {
        out.extend(cells.into_iter().flat_map(|(_, found)| found));
    }
    out.extend(extras.flat_map(settle));
    Ok(())
}

/// A sheet searched: the cells searched (`None`: all), and those a declared table withholds.
struct Place<'a> {
    sheet: &'a SheetEntry,
    area: Option<Area>,
    withheld: &'a [Area],
}

impl Place<'_> {
    fn withholds(&self, cell: Cell) -> bool {
        self.withheld.iter().any(|w| inside(cell, *w))
    }
}

/// The defined names over the place's cells, as extras.
fn names_at(
    call: &BookCall<'_>,
    on: &Place<'_>,
    names: &[DefinedName],
    occurrences: &Occurrences<'_>,
    hidden_sheet: bool,
    extras: &mut Vec<Extra>,
) -> Result<(), Failure> {
    for defined in names {
        let Ok(range) = &defined.range else { continue };
        if on.area.is_some_and(|a| !overlaps(range.area(), a))
            || !cell_sheet_of(call, range).is_some_and(|s| std::ptr::eq(s, on.sheet))
            || on.withheld.iter().any(|w| overlaps(range.area(), *w))
        {
            continue;
        }
        extras.push(Extra {
            at: range.area().first,
            order: order("name"),
            fixed: Some(()),
            found: name_matches(defined, occurrences, hidden_sheet)?,
        });
    }
    Ok(())
}

/// The comments at the place's cells, as extras.
fn comments_at(
    call: &BookCall<'_>,
    on: &Place<'_>,
    occurrences: &Occurrences<'_>,
    extras: &mut Vec<Extra>,
) -> Result<(), Failure> {
    let written = on.sheet.written();
    for comment in call.book.comments(on.sheet).map_err(Failure::sheets)? {
        if on.area.is_some_and(|a| !inside(comment.cell, a)) || on.withholds(comment.cell) {
            continue;
        }
        let hit = Hit {
            address: Some(format_cell(&written, comment.cell.row, comment.cell.column)),
            text: comment.text,
            cell: None,
            range: None,
            name: None,
        };
        extras.push(Extra {
            at: comment.cell,
            order: order("comment"),
            fixed: None,
            found: made("comment", &hit, occurrences, false)?,
        });
    }
    Ok(())
}

/// A sheet's text cells' matches, each at its cell; whether its cells come in reading
/// order; its hidden rows and columns.
type Cells = (Vec<(Cell, Vec<Found>)>, bool, Hiding);

/// The place's text cells' matches, each at its cell in the file's order; whether the
/// sheet's cells come in reading order; and its hidden rows and columns.
fn cells_of(
    call: &BookCall<'_>,
    on: &Place<'_>,
    headers: &[Area],
    occurrences: &Occurrences<'_>,
    calculated: &mut ByPlace<'_>,
) -> Result<Cells, Failure> {
    let mut cells: Vec<(usize, Cell, Vec<Found>)> = Vec::new();
    let (mut order, mut asking) = (0, Vec::new());
    let mut last: Option<Cell> = None;
    let mut ordered = true;
    let mut failed: Option<Failure> = None;
    let (_, hiding) = read_cells_hiding(call.book, on.sheet, call.settings, &mut |cell: TypedCell| {
        let at = cell.cell;
        if last.is_some_and(|l| (at.row, at.column) <= (l.row, l.column)) {
            ordered = false;
        }
        last = Some(at);
        let asks = Serving::wants(&cell).then(|| (cell.formula.as_ref().map(|f| f.cache), cell.filled));
        if on.area.is_some_and(|a| !inside(at, a)) || (cell.t != ValueType::Text && asks.is_none()) {
            return true;
        }
        if headers.iter().any(|h| inside(at, *h)) || on.withholds(at) {
            return true;
        }
        order += 1;
        let hidden = cell.hidden;
        let found = in_cell(cell, occurrences, hidden);
        if let Some(of) = asks {
            asking.push(Asking {
                order,
                at,
                hidden,
                of,
                old: found,
            });
            return true;
        }
        match found {
            Ok(found) => {
                if !found.is_empty() {
                    cells.push((order, at, found));
                }
                true
            }
            Err(error) => {
                failed = Some(error);
                false
            }
        }
    })
    .map_err(Failure::sheets)?;
    if let Some(error) = failed {
        return Err(error);
    }
    let (written, mut asking) = (on.sheet.written(), asking.into_iter());
    loop {
        let batch: Vec<Asking> = asking.by_ref().take(BATCH).collect();
        if batch.is_empty() {
            break;
        }
        let bare = batch.iter().map(|a| match a.of {
            (None, Some(Filled::By(first))) => TypedCell::filled_at(&written, a.at, first),
            (cache, _) => TypedCell::formula_at(&written, a.at, cache.unwrap_or(Cache::Absent)),
        });
        let mut given: Vec<TypedCell> = bare.collect();
        calculated.serve(call, &mut given)?;
        for (asked, cell) in batch.into_iter().zip(given) {
            let found = if Serving::wants(&cell) {
                asked.old?
            } else {
                in_cell(cell, occurrences, asked.hidden)?
            };
            if !found.is_empty() {
                cells.push((asked.order, asked.at, found));
            }
        }
    }
    cells.sort_by_key(|(order, ..)| *order);
    let cells = cells.into_iter().map(|(_, at, found)| (at, found)).collect();
    Ok((cells, ordered, hiding))
}

/// A formula cell, or one a block fills, searched once it is known what value it has.
struct Asking {
    /// Its place among the cells searched.
    order: usize,
    at: Cell,
    hidden: bool,
    /// What its formula's value is worth; or the block that fills it.
    of: (Option<Cache>, Option<Filled>),
    /// The matches in its old text: its own where it is not calculated.
    old: Result<Vec<Found>, Failure>,
}

/// The matches in a cell's text; none in another value.
fn in_cell(cell: TypedCell, occurrences: &Occurrences<'_>, hidden: bool) -> Result<Vec<Found>, Failure> {
    let (ValueType::Text, CellData::Text(text)) = (cell.t, cell.v) else {
        return Ok(Vec::new());
    };
    let hit = Hit {
        address: Some(cell.address),
        text,
        cell: None,
        range: None,
        name: None,
    };
    made("cell", &hit, occurrences, hidden)
}

/// The tables' and regions' names and the Excel tables' headers on `sheet` (in `area`) as
/// extras, and the tables' header rows (whose cells are searched as headers only).
fn regions_at(
    call: &BookCall<'_>,
    sheet: &SheetEntry,
    occurrences: &Occurrences<'_>,
    area: Option<Area>,
    hidden_sheet: bool,
) -> Result<(Vec<Extra>, Vec<Area>), Failure> {
    let mut extras = Vec::new();
    let mut headers = Vec::new();
    let written = sheet.written();
    let regions: Vec<&Region> = call.regions.tables().chain(call.regions.declared()).collect();
    for region in regions {
        let first = match &region.span {
            Some(span) => match span.extent().first() {
                Some((name, first)) if *name == sheet.name => *first,
                _ => continue,
            },
            None if region.sheet == sheet.name => region.area,
            None => continue,
        };
        if area.is_some_and(|a| !overlaps(first, a)) {
            continue;
        }
        let excel = region.kind == RegionKind::Table;
        let kind = if excel { "table" } else { "region" };
        let hit = Hit {
            address: Some(region.whole_text()),
            text: region.name.clone(),
            cell: None,
            range: Some(region.whereabouts()),
            name: None,
        };
        extras.push(Extra {
            at: first.first,
            order: order(kind),
            fixed: Some(()),
            found: made(kind, &hit, occurrences, hidden_sheet)?,
        });
        if !excel {
            continue;
        }
        let header = (region.header_rows > 0).then(|| Area {
            first: region.area.first,
            last: Cell {
                row: region.area.first.row + region.header_rows - 1,
                column: region.area.last.column,
            },
        });
        headers.extend(header);
        let row = header.map_or(region.area.first.row, |h| h.first.row);
        for (index, column) in region.columns.iter().enumerate() {
            let cell = Cell {
                row,
                column: region.area.first.column + u32::try_from(index).unwrap_or(u32::MAX),
            };
            if area.is_some_and(|a| !inside(cell, a)) {
                continue;
            }
            let hit = Hit {
                address: Some(region.at(None, Some(Column::Name(column.clone())))),
                text: column.clone(),
                cell: header.map(|_| format_cell(&written, cell.row, cell.column)),
                range: None,
                name: None,
            };
            extras.push(Extra {
                at: cell,
                order: order("header"),
                fixed: None,
                found: made("header", &hit, occurrences, false)?,
            });
        }
    }
    Ok((extras, headers))
}

fn inside(cell: Cell, area: Area) -> bool {
    (area.first.row..=area.last.row).contains(&cell.row)
        && (area.first.column..=area.last.column).contains(&cell.column)
}

fn overlaps(one: Area, two: Area) -> bool {
    !(one.last.row < two.first.row
        || two.last.row < one.first.row
        || one.last.column < two.first.column
        || two.last.column < one.first.column)
}
