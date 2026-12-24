//! Owns: one declared table checked against the workbook ([`Built::build`], 0.1's `build`):
//! its sheets, its columns, its header row on each sheet (given, or found by its text), its
//! data rows, and its capacity; its columns are [`super::columns`]', its keys
//! [`super::keys`]'.
//!
//! Must not: keep the table (the caller keeps every table once all are checked).

use super::cells::{Reader, SheetCells};
use super::columns::{header_names, Columns};
use super::{is_glob, refused, sheet_globbed, shown_sheets, written, DeclareError};
use crate::book::{pick_sheet, SheetEntry};
use crate::cells::{CellData, ValueType};
use crate::config::{words, TableSpec, TableType};
use crate::source::{named, Part, Region, Regions};
use crate::{column_letters, Area, Workbook, MAX_ROW};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use std::collections::{BTreeMap, HashMap};

/// The names a key-value table's first two columns take without a header row.
pub(crate) const KEY_VALUE_COLUMNS: [&str; 2] = ["field", "value"];

/// One table being declared.
pub(crate) struct Built<'a> {
    pub(crate) workbook: &'a Workbook,
    pub(crate) regions: &'a Regions,
    pub(crate) spec: &'a TableSpec,
    /// The last row of the tables declared before it, by sheet folded.
    pub(crate) after: &'a HashMap<String, u32>,
}

/// A header row found by its text, and the next row below that matches too (where the data
/// rows stop).
type Found = (u32, Option<u32>);

/// Where one sheet's part of a table is looked for.
struct Place<'s> {
    sheet: &'s SheetEntry,
    first_sheet: &'s SheetEntry,
    /// The header row the first sheet's texts found, on the first sheet.
    found: Option<Found>,
    left: u32,
    right: u32,
    /// How many sheets the table lies on.
    sheets: usize,
}

/// The header found so far: the first sheet's texts, the columns' names, and what is odd
/// about them.
#[derive(Default)]
struct Header {
    texts: Option<Vec<String>>,
    names: Option<Vec<String>>,
    flags: Vec<(String, String)>,
}

/// What the rows below a table's data hold: each column's first cell holding something,
/// its row and address.
pub(crate) type Below = BTreeMap<u32, (u32, String)>;

impl Built<'_> {
    /// The table, checked; `None` for an optional one whose sheets are not there.
    pub(crate) fn build(&self, reader: &mut Reader<'_>) -> Result<Option<Region>, DeclareError> {
        let spec = self.spec;
        self.check_name()?;
        let sheets = self.sheets()?;
        let Some(first_sheet) = sheets.first().copied() else {
            return Ok(None);
        };
        let used = reader.sheet(first_sheet)?.used;
        let mut found = None;
        if !spec.header_match.is_empty() {
            if let Some(used) = used {
                let across = spec.columns.unwrap_or((used.first.column, used.last.column));
                found = Some(self.find_header(reader.sheet(first_sheet)?, first_sheet, used, across)?);
            }
        }
        let header_row = found.map_or_else(|| row_of(spec.header_row), |(header, _)| header);
        let (left, right) = self.extent(reader.sheet(first_sheet)?, first_sheet, used, header_row)?;
        let mut header = Header::default();
        let mut parts: Vec<Part> = Vec::new();
        let mut belows: Vec<Below> = Vec::new();
        for (n, sheet) in sheets.iter().enumerate() {
            let at = Place {
                sheet,
                first_sheet,
                found: found.filter(|_| n == 0),
                left,
                right,
                sheets: sheets.len(),
            };
            let (part, below) = self.part(reader.sheet(sheet)?, &at, &mut header)?;
            parts.push(part);
            belows.push(below);
        }
        let mut names = header.names.unwrap_or_else(|| {
            (left..=right)
                .map(|c| format!("Column {}", column_letters(c).unwrap_or_default()))
                .collect()
        });
        if spec.kind == TableType::KeyValue {
            if right - left < 1 {
                return Err(refused(
                    "bad_columns",
                    &format!("{}.columns", spec.path),
                    "a key-value table has two columns at least: a field and a value",
                    Vec::new(),
                ));
            }
            if spec.header_row == 0 {
                for (name, fixed) in names.iter_mut().zip(KEY_VALUE_COLUMNS) {
                    fixed.clone_into(name);
                }
            }
        }
        Columns {
            spec,
            left,
            right,
            names,
        }
        .region(parts, header.flags, &belows, reader, self.workbook)
        .map(Some)
    }

    /// One sheet's part of the table: its header row (checked against the first sheet's),
    /// its data rows and what lies below them, its capacity.
    fn part(&self, cells: &SheetCells, at: &Place<'_>, header: &mut Header) -> Result<(Part, Below), DeclareError> {
        let spec = self.spec;
        let path = &spec.path;
        let (sheet, left, right) = (at.sheet, at.left, at.right);
        let Some(used) = cells.used else {
            return Err(empty_sheet(path, sheet));
        };
        let mut row = (spec.header_row > 0).then(|| row_of(spec.header_row));
        let mut stop = None;
        if !spec.header_match.is_empty() {
            let (h, s) = match at.found {
                Some(found) => found,
                None => self.find_header(cells, sheet, used, (left, right))?,
            };
            row = Some(h);
            stop = s;
        }
        let shown = written(&sheet.name);
        if let Some(row) = row {
            if row > used.last.row {
                return Err(refused(
                    "no_header",
                    &format!("{path}.header_row"),
                    format!("row {row} of sheet {shown} is below its last cell"),
                    Vec::new(),
                ));
            }
            let texts = row_texts(cells, row, left, right);
            match &header.texts {
                None => {
                    header.names = Some(header_names(&texts, row, left, &mut header.flags, &shown));
                    header.texts = Some(texts);
                }
                Some(first) if *first != texts => {
                    let offset = first.iter().zip(&texts).position(|(a, b)| a != b).unwrap_or(0);
                    let column = left + u32::try_from(offset).unwrap_or(0);
                    let cell = format!("{}{row}", column_letters(column).unwrap_or_default());
                    let first_shown = written(&at.first_sheet.name);
                    return Err(refused(
                        "header_mismatch",
                        &format!("{path}.sheets"),
                        format!(
                            "the header of sheet {shown} differs from sheet {first_shown}'s at {cell}: a table over several sheets has one header"
                        ),
                        vec![format!("{shown}!{cell}"), format!("{first_shown}!{cell}")],
                    ));
                }
                Some(_) => {}
            }
        }
        let first = spec
            .first_row
            .map_or_else(|| row.map_or(used.first.row, |h| h + 1), row_of);
        let (last, below) = self.last_row(cells, used, first, (left, right), stop);
        if spec.capacity.is_some() {
            check_capacity(spec, at, cells, (first, last), stop)?;
        }
        let part = Part {
            sheet: sheet.name.clone(),
            sheet_id: sheet.id,
            header: row,
            first,
            last,
            end: None,
        };
        Ok((part, below))
    }

    /// The table's name is no Excel table's or workbook-wide defined name.
    fn check_name(&self) -> Result<(), DeclareError> {
        let folded = casefold(&self.spec.name);
        let mut taken: Vec<String> = self
            .regions
            .excel_tables()
            .filter(|t| casefold(&t.name) == folded)
            .map(|t| named(&t.name, None))
            .collect();
        taken.extend(
            self.regions
                .names(self.workbook)?
                .iter()
                .filter(|n| n.scope.is_none() && crate::address::is_address_name(&n.name))
                .filter(|n| casefold(&n.name) == folded)
                .map(|n| named(&n.name, None)),
        );
        match taken.first() {
            Some(first) => Err(refused(
                "name_taken",
                &format!("{}.name", self.spec.path),
                format!("{first} is already a table or defined name; a declared table takes a name of its own"),
                Vec::new(),
            )),
            None => Ok(()),
        }
    }

    /// The sheets it lies on, in the workbook's order.
    fn sheets(&self) -> Result<Vec<&SheetEntry>, DeclareError> {
        let spec = self.spec;
        let path = format!("{}.sheets", spec.path);
        let every = shown_sheets(self.workbook, self.regions);
        let mut chosen: Vec<usize> = Vec::new();
        for (n, wanted) in spec.sheets.iter().enumerate() {
            let at = if spec.sheets.len() == 1 {
                path.clone()
            } else {
                format!("{path}[{n}]")
            };
            if is_glob(wanted) {
                let pattern = casefold(wanted);
                let found: Vec<usize> = every
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.part.is_some() && s.holds_cells() && sheet_globbed(s, &pattern))
                    .map(|(i, _)| i)
                    .collect();
                if found.is_empty() {
                    if spec.optional {
                        continue;
                    }
                    return Err(refused(
                        "no_sheets",
                        &at,
                        "the glob matches no sheet that holds cells",
                        every.iter().take(50).map(|s| s.name.clone()).collect(),
                    ));
                }
                chosen.extend(found);
                continue;
            }
            let names: Vec<&str> = every.iter().map(|s| s.name.as_str()).collect();
            let picked = pick_sheet(&names, wanted);
            // A sheet a redaction shows by another name is found by the name the file stores.
            let stored = || {
                let folded = casefold(wanted);
                every
                    .iter()
                    .position(|s| s.stored.is_some() && casefold(s.stored_name()) == folded)
            };
            let index = match (picked.as_slice(), stored()) {
                ([one], _) => *one,
                (_, Some(one)) => one,
                _ if spec.optional => continue,
                _ => {
                    let shown = self.workbook.redacted(wanted);
                    return Err(unknown_sheet(&at, wanted, &shown, &every, &picked));
                }
            };
            let Some(sheet) = every.get(index).copied() else {
                continue;
            };
            if sheet.part.is_none() || !sheet.holds_cells() {
                let kind = sheet.kind.as_deref().unwrap_or("sheet of no known type");
                return Err(refused(
                    "not_cells",
                    &at,
                    format!("sheet {} is a {kind}: it holds no cells", written(&sheet.name)),
                    Vec::new(),
                ));
            }
            chosen.push(index);
        }
        chosen.sort_unstable();
        chosen.dedup();
        Ok(chosen.into_iter().filter_map(|i| every.get(i).copied()).collect())
    }

    /// The table's sheet columns: declared, or the first sheet's header's (its first cell
    /// holding something to its last), or its used range's.
    fn extent(
        &self,
        cells: &SheetCells,
        sheet: &SheetEntry,
        used: Option<Area>,
        header_row: u32,
    ) -> Result<(u32, u32), DeclareError> {
        let Some(used) = used else {
            return Err(empty_sheet(&self.spec.path, sheet));
        };
        if let Some(columns) = self.spec.columns {
            return Ok(columns);
        }
        if header_row > 0 && header_row <= used.last.row {
            let filled: Vec<u32> = cells
                .in_row(header_row, used.first.column, used.last.column)
                .map(|c| c.cell.column)
                .collect();
            let (Some(low), Some(high)) = (filled.iter().min(), filled.iter().max()) else {
                return Err(refused(
                    "no_header",
                    &format!("{}.header_row", self.spec.path),
                    format!(
                        "row {header_row} of sheet {} is blank; give the row of the header, or columns",
                        written(&sheet.name)
                    ),
                    Vec::new(),
                ));
            };
            return Ok((*low, *high));
        }
        Ok((used.first.column, used.last.column))
    }

    /// The header row the declaration's texts find on `sheet`: the one row, within
    /// `header_within` (else below the tables declared before it on the sheet), whose text
    /// cells in columns `left` to `right` hold every text (each a cell's whole text, case
    /// and runs of white space aside); with it, the next row below that matches too.
    fn find_header(
        &self,
        cells: &SheetCells,
        sheet: &SheetEntry,
        used: Area,
        (left, right): (u32, u32),
    ) -> Result<Found, DeclareError> {
        let spec = self.spec;
        let path = format!("{}.header_row", spec.path);
        let shown = written(&sheet.name);
        let (top, bottom, place) = match spec.header_within {
            Some((top, bottom)) => (row_of(top), row_of(bottom), format!("rows {top}:{bottom}")),
            None => {
                let top = self.after.get(&casefold(&sheet.name)).copied().unwrap_or(0) + 1;
                let place = if top > 1 {
                    format!("rows {top}:{}", used.last.row)
                } else {
                    "any row".to_owned()
                };
                (top, MAX_ROW, place)
            }
        };
        let wanted: Vec<String> = spec.header_match.iter().map(|t| folded(t)).collect();
        let start = top.max(used.first.row);
        let mut matches: Vec<u32> = Vec::new();
        if start <= used.last.row {
            for row in cells.rows(start, used.last.row) {
                let held: Vec<String> = cells
                    .in_row(row, left, right)
                    .filter(|c| c.t == ValueType::Text)
                    .filter_map(|c| match &c.v {
                        CellData::Text(text) => Some(folded(text)),
                        _ => None,
                    })
                    .collect();
                if wanted.iter().all(|w| held.contains(w)) {
                    matches.push(row);
                }
            }
        }
        let inside: Vec<u32> = matches.iter().copied().filter(|r| *r <= bottom).collect();
        match inside.as_slice() {
            [] => Err(refused(
                "no_header",
                &path,
                format!(
                    "no row of sheet {shown} ({place}) holds every text of header_row.match, each a cell's whole text; check the texts, or header_row.rows"
                ),
                Vec::new(),
            )),
            [header] => Ok((*header, matches.iter().copied().find(|r| r > header))),
            several => {
                let listed: Vec<String> = several.iter().take(10).map(u32::to_string).collect();
                Err(refused(
                    "ambiguous_header",
                    &path,
                    format!(
                        "{} rows of sheet {shown} ({place}) hold every text of header_row.match: {}; give header_row.rows, or more of the header's texts",
                        several.len(),
                        listed.join(", ")
                    ),
                    several.iter().take(50).map(u32::to_string).collect(),
                ))
            }
        }
    }

    /// The last data row of a sheet, and in each column the first cell holding something
    /// below the row holding nothing that ended the rows (none: nothing there, or `last_row`
    /// declared). `stop`: a row the rows end before.
    fn last_row(
        &self,
        cells: &SheetCells,
        used: Area,
        first: u32,
        (left, right): (u32, u32),
        stop: Option<u32>,
    ) -> (u32, Below) {
        if let Some(last) = self.spec.last_row {
            return (row_of(last).min(used.last.row.max(first - 1)), Below::new());
        }
        let end = stop.map_or(used.last.row, |s| used.last.row.min(s - 1));
        if first > end {
            return (first - 1, Below::new());
        }
        let mut last = first - 1;
        let mut blank = None;
        for row in first..=end {
            if cells.ends_at(row, left, right) {
                blank = Some(row);
                break;
            }
            last = row;
        }
        let mut below = Below::new();
        if let Some(blank) = blank {
            for row in cells.rows(blank + 1, end) {
                for cell in cells.held(row, left, right) {
                    below
                        .entry(cell.cell.column)
                        .or_insert_with(|| (row, cell.address.clone()));
                }
            }
        }
        (last, below)
    }
}

/// A table's `capacity` against its sheet: one sheet; its data rows within it; and every row
/// below them, to the capacity's end, empty in the table's columns, and before the next
/// section's header.
fn check_capacity(
    spec: &TableSpec,
    place: &Place<'_>,
    cells: &SheetCells,
    (first, last): (u32, u32),
    stop: Option<u32>,
) -> Result<(), DeclareError> {
    let (sheets, sheet, left, right) = (place.sheets, place.sheet, place.left, place.right);
    let capacity = spec.capacity.unwrap_or_default();
    let at = format!("{}.capacity", spec.path);
    if sheets != 1 {
        return Err(refused(
            "bad_capacity",
            &at,
            format!("the table lies on {sheets} sheets; a table with a capacity lies on one, where its new rows go"),
            Vec::new(),
        ));
    }
    let end = i64::from(first) + capacity - 1;
    if i64::from(last) > end {
        return Err(refused(
            "bad_capacity",
            &at,
            format!(
                "the table has {} data rows, more than its capacity of {capacity}",
                last + 1 - first
            ),
            Vec::new(),
        ));
    }
    if end > i64::from(MAX_ROW) {
        return Err(refused(
            "bad_capacity",
            &at,
            "the capacity runs past the sheet's last row",
            Vec::new(),
        ));
    }
    let end = row_of(end);
    if let Some(stop) = stop.filter(|s| end >= *s) {
        return Err(refused(
            "bad_capacity",
            &at,
            format!("the capacity runs into row {stop}, the next section's header"),
            Vec::new(),
        ));
    }
    for row in cells.rows(last + 1, end) {
        if let Some(cell) = cells.held(row, left, right).next() {
            let column = column_letters(cell.cell.column).unwrap_or_default();
            return Err(refused(
                "capacity_not_empty",
                &at,
                format!(
                    "cell {column}{row} of sheet {}, below the data rows, holds a value or a formula: the rows a table grows into are empty",
                    written(&sheet.name)
                ),
                Vec::new(),
            ));
        }
    }
    Ok(())
}

/// A row number a declaration gave, checked for its form already (1 to the sheet's last).
fn row_of(row: i64) -> u32 {
    u32::try_from(row.clamp(0, i64::from(MAX_ROW))).unwrap_or(0)
}

/// A header's text as it is matched: white space runs as one space, none at the ends, case
/// aside.
pub(crate) fn folded(text: &str) -> String {
    casefold(&words(text).join(" "))
}

/// Each cell's text in `row` from `left` to `right` ("" for a cell that is not text).
fn row_texts(cells: &SheetCells, row: u32, left: u32, right: u32) -> Vec<String> {
    (left..=right)
        .map(|column| match cells.cell(row, column) {
            Some(cell) if cell.t == ValueType::Text => match &cell.v {
                CellData::Text(text) => text.clone(),
                _ => String::new(),
            },
            _ => String::new(),
        })
        .collect()
}

fn empty_sheet(path: &str, sheet: &SheetEntry) -> DeclareError {
    refused(
        "empty_sheet",
        &format!("{path}.sheets"),
        format!("sheet {} holds no cells", written(&sheet.name)),
        Vec::new(),
    )
}

/// No sheet `wanted`: 0.1's `NameNotFound` of `Workbook.sheet`, its options as the
/// declaration's.
fn unknown_sheet(at: &str, wanted: &str, shown: &str, every: &[&SheetEntry], picked: &[usize]) -> DeclareError {
    let written_names: Vec<String> = every
        .iter()
        .filter(|s| !s.name.is_empty())
        .map(|s| written(&s.name))
        .collect();
    let options = if picked.is_empty() {
        let candidates: Vec<&str> = written_names.iter().map(String::as_str).collect();
        let quoted = if wanted.is_empty() {
            String::new()
        } else {
            written(wanted)
        };
        crate::address::nearest(&quoted, &candidates)
    } else {
        picked
            .iter()
            .filter_map(|i| every.get(*i))
            .map(|s| written(&s.name))
            .collect()
    };
    refused("unknown_sheet", at, format!("no sheet {}", repr_str(shown)), options)
}
