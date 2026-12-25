//! Owns: detecting a region at its header's first cell (`t:Stock!A1`) and finding a sheet's
//! blocks ([`Block`]), as xlsx-agent 0.1's `Regions.detect` and `Regions.find` do: a simple
//! single-row header over rows of data, down to the first row holding nothing in its columns; a
//! key-value block of two columns; a banner or caption above a region as its title; merged
//! areas of one column in the data rows filled; and every other header refused as unclear,
//! with its reason (`merged_header`, `rows_above`, `header_not_text`, `multi_row_header`).
//!
//! Must not: guess a merged or multi-row header (the application declares one), or read the
//! sheet more than once per version (its store holds its cells, [`super::SourceCache`] what a
//! pass found of it).

use super::region::{Region, RegionKind, Shape};
use super::regions::{covered, meet};
use super::{SourceCache, SourceError};
use crate::address::format_cell;
use crate::book::SheetEntry;
use crate::cells::{cells_at, CellData, CellsAt, ReadSettings, ValueType};
use crate::declare::header_names;
use crate::{column_letters, Area, Cell, Workbook, MAX_COLUMN};
use ooxml_base::pystr::casefold;
use std::collections::HashSet;
use std::sync::Arc;

/// The names of a key-value region's columns, its key the first.
pub const KEY_VALUE_COLUMNS: [&str; 2] = ["field", "value"];
/// How wide a block detected as key-value is: a field and a value.
const KEY_VALUE_WIDTH: u32 = 2;
/// The most rows a block detected as key-value has.
const KEY_VALUE_ROWS: usize = 200;

/// A block of a sheet outside its tables: a region detected, or one whose header is not
/// simple, with why.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// Detected.
    Region(Arc<Region>),
    /// Not detected: where its header would start (`t:Stock!A9`) and why
    /// (`header_unclear`'s reason).
    Unclear {
        /// Its header's first cell, as a `t:` address.
        address: String,
        /// Why its header is not simple.
        reason: &'static str,
    },
}

/// What detecting regions on one workbook version reads with.
pub(crate) struct Detecting<'a> {
    pub(crate) workbook: &'a Workbook,
    pub(crate) regions: &'a super::Regions,
    pub(crate) cache: &'a SourceCache,
    pub(crate) settings: &'a ReadSettings,
}

/// A refusal of the header at `address` as not simple, for `reason`.
fn unclear(address: &str, reason: &'static str) -> SourceError {
    SourceError::region(
        "header_unclear",
        format!(
            "{address}: the header is not a simple single row ({reason}); declare the region with declare_region and its header names"
        ),
        Vec::new(),
    )
    .because(reason)
}

fn no_header(address: &str) -> SourceError {
    SourceError::region(
        "no_header",
        format!("{address}: nothing is at the header cell"),
        Vec::new(),
    )
}

impl Detecting<'_> {
    /// `sheet`'s cells, read by their place (what a whole pass found of the sheet kept for
    /// this version).
    pub(crate) fn cells(&self, sheet: &SheetEntry) -> Result<CellsAt<'_>, SourceError> {
        let facts = self.cache.facts(self.workbook, sheet, self.settings)?;
        let cells = cells_at(self.workbook, sheet, self.settings, (*facts).clone())?;
        // A column a declared table hides reads blank (0.1's `Workbook.read`).
        Ok(cells
            .unwrap_or_else(CellsAt::empty)
            .hiding(self.regions.withheld(&sheet.name)))
    }

    /// The region whose header starts at `cell` of `sheet` (`written`: the cell as the
    /// address gave it, for a refusal), detected once per version.
    ///
    /// # Errors
    /// A cell in a declared table (`declared`), nothing at the cell (`no_header`), a header
    /// that is not simple (`header_unclear`, with why).
    pub(crate) fn detect(&self, sheet: &SheetEntry, cell: Cell, written: &str) -> Result<Arc<Region>, SourceError> {
        let folded = casefold(&sheet.name);
        for region in self.regions.declared() {
            let holds = covered(region)
                .iter()
                .any(|(s, area)| casefold(s) == folded && area.contains(cell));
            if holds {
                let text = region.whole_text();
                return Err(SourceError::region(
                    "declared",
                    format!("{written} lies in {text}, a declared table: address it as {text}"),
                    vec![text],
                ));
            }
        }
        let key = (sheet.part.clone().unwrap_or_else(|| sheet.name.clone()), cell);
        if let Some(found) = self.cache.detected(&key) {
            return found;
        }
        let cells = self.cells(sheet)?;
        let found = self.detect_now(sheet, cell, &cells).map(Arc::new);
        self.cache.keep_detected(key, found.clone());
        found
    }

    fn detect_now(&self, sheet: &SheetEntry, cell: Cell, cells: &CellsAt<'_>) -> Result<Region, SourceError> {
        let written = sheet.written();
        let address = format!("t:{}", format_cell(&written, cell.row, cell.column));
        let Some(used) = cells.used().filter(|u| u.contains(cell)) else {
            return Err(no_header(&address));
        };
        let kind = |row: u32, column: u32| cells.cell(row, column).map_or(ValueType::Blank, |c| c.t);
        let (row, left) = (cell.row, cell.column);
        let bottom = used.last.row.max(row);
        let last_column = used.last.column;
        if kind(row, left) == ValueType::Blank {
            return Err(no_header(&address));
        }
        let merges = cells.merges();
        let place = (sheet.name.clone(), sheet.id);
        if merges.iter().any(|m| m.first == cell) && banner(cells, cell).is_some() {
            // A banner: a title, read as a caption (one cell, no data rows).
            let columns = header_names(&[header_text(cells, row, left)], row, left, &mut Vec::new(), &written);
            return Ok(Region::new(
                RegionKind::Detected,
                String::new(),
                place,
                Area {
                    first: cell,
                    last: cell,
                },
                columns,
            ));
        }
        let below_exists = row < bottom;
        let Header { right, downward, title } = header(cells, cell, (below_exists, last_column), &address)?;
        let width = right - left + 1;
        let header_kinds: Vec<ValueType> = (left..=right).map(|c| kind(row, c)).collect();
        if header_kinds
            .iter()
            .any(|t| !matches!(t, ValueType::Text | ValueType::Blank))
        {
            let pairs =
                key_value(cells, row, left, width, bottom).ok_or_else(|| unclear(&address, "header_not_text"))?;
            return self.titled(sheet, cells, key_value_region(place, cell, pairs, right));
        }
        let mut data = if below_exists {
            data_rows(cells, (row + 1, bottom), (left, right), &downward)
        } else {
            Vec::new()
        };
        let last_row = row + u32::try_from(data.len()).unwrap_or(0);
        let fills = filled_to(&downward, last_row);
        fill_kinds(cells, &mut data, &fills, row + 1, left);
        if data.len() > 1 && second_header(&data) {
            return Err(unclear(&address, "multi_row_header"));
        }
        let texts: Vec<String> = (left..=right).map(|c| header_text(cells, row, c)).collect();
        let mut flags = Vec::new();
        let columns = header_names(&texts, row, left, &mut flags, &written);
        let mut region = Region::new(
            RegionKind::Detected,
            String::new(),
            place,
            Area {
                first: cell,
                last: Cell {
                    row: last_row,
                    column: right,
                },
            },
            columns,
        );
        region.flags = flags;
        region.fills = fills;
        if title.is_some() {
            region.title = title;
            return Ok(region);
        }
        self.titled(sheet, cells, region)
    }

    /// `region` with its title: the one text cell over its columns two rows above its first
    /// row, the row between blank across them, when that cell is a caption; or a banner
    /// there over all its columns.
    fn titled(&self, sheet: &SheetEntry, cells: &CellsAt<'_>, mut region: Region) -> Result<Region, SourceError> {
        let (first, last) = (region.area.first, region.area.last);
        if region.caption() || first.row < 3 {
            return Ok(region);
        }
        let (two, one) = (first.row - 2, first.row - 1);
        let one_blank = cells.blank_across(one, first.column, last.column);
        if one_blank {
            let over = cells.merges().iter().find(|m| {
                m.first.row == two
                    && m.last.row == two
                    && m.first.column <= first.column
                    && m.last.column >= last.column
            });
            if let Some(text) = over.and_then(|m| banner(cells, m.first)) {
                region.title = Some(text);
                return Ok(region);
            }
        }
        let held: Vec<u32> = (first.column..=last.column).filter(|c| !cells.blank(two, *c)).collect();
        let [column] = held.as_slice() else {
            return Ok(region);
        };
        let text = match cells.cell(two, *column) {
            Some(c) if c.t == ValueType::Text => match &c.v {
                CellData::Text(text) => text.clone(),
                _ => return Ok(region),
            },
            _ => return Ok(region),
        };
        if !one_blank {
            return Ok(region);
        }
        let at = Cell {
            row: two,
            column: *column,
        };
        let written = format_cell(&sheet.written(), at.row, at.column);
        match self.detect(sheet, at, &written) {
            Ok(above) if above.caption() => region.title = Some(text),
            Ok(_) => {}
            Err(error) if matches!(error.kind, super::SourceErrorKind::Region(_)) => {}
            Err(error) => return Err(error),
        }
        Ok(region)
    }

    /// The blocks of `sheet` outside its tables, from the top, each detected or not: a
    /// block's header is the first row holding something outside the tables and the blocks
    /// found above it, starting at its first such cell; further blocks in that row start after
    /// a blank column. A block whose header is unclear runs to the next row holding nothing in the
    /// used range. A title or caption, or a lone cell holding a number or date, is no block.
    pub(crate) fn blocks(&self, sheet: &SheetEntry) -> Result<Vec<Block>, SourceError> {
        let cells = self.cells(sheet)?;
        let Some(used) = cells.used() else {
            return Ok(Vec::new());
        };
        let folded = casefold(&sheet.name);
        let mut taken: Vec<Area> = self
            .regions
            .excel_tables()
            .filter(|t| casefold(&t.sheet) == folded)
            .map(|t| t.area)
            .collect();
        for region in self.regions.declared() {
            taken.extend(
                covered(region)
                    .into_iter()
                    .filter(|(s, _)| casefold(s) == folded)
                    .map(|(_, a)| a),
            );
        }
        let mut finding = Finding {
            sheet,
            cells: &cells,
            used,
            written: sheet.written(),
            taken,
            out: Vec::new(),
        };
        let mut from = used.first.row;
        'rows: loop {
            let rows: Vec<u32> = cells.rows(from, used.last.row);
            for row in rows {
                let bottom = finding.row(self, row)?;
                if bottom > row {
                    from = bottom + 1;
                    continue 'rows;
                }
            }
            break;
        }
        Ok(finding.out)
    }
}

/// A sheet's blocks as they are found, row by row: what the tables and the blocks found so
/// far take.
struct Finding<'a> {
    sheet: &'a SheetEntry,
    cells: &'a CellsAt<'a>,
    used: Area,
    written: String,
    taken: Vec<Area>,
    out: Vec<Block>,
}

impl Finding<'_> {
    /// The blocks whose headers start in `row`, from its first cell holding something
    /// outside what is taken, each after the one before; the last row they reach.
    fn row(&mut self, detecting: &Detecting<'_>, row: u32) -> Result<u32, SourceError> {
        let cells = self.cells;
        let starts: Vec<u32> = (self.used.first.column..=self.used.last.column)
            .filter(|c| !cells.blank(row, *c))
            .filter(|c| !self.taken.iter().any(|a| a.contains(Cell { row, column: *c })))
            .collect();
        let mut bottom = row;
        let mut column = 0;
        for start in starts {
            if start <= column {
                continue;
            }
            let at = Cell { row, column: start };
            let place = format_cell(&self.written, at.row, at.column);
            let region = match detecting.detect(self.sheet, at, &place) {
                Ok(region) => region,
                Err(error) if error.reason.is_some() => {
                    let reason = error.reason.unwrap_or_default();
                    if reason == "header_not_text" && lone(cells, at) {
                        column = start; // a lone number or date: no region either
                        continue;
                    }
                    self.out.push(Block::Unclear {
                        address: format!("t:{place}"),
                        reason,
                    });
                    column = block_end(cells, row, start, self.used.last.column);
                    bottom = bottom.max(blank_after(cells, self.used, row));
                    continue;
                }
                Err(error) => return Err(error),
            };
            if region.caption() {
                column = start;
                continue;
            }
            self.taken.push(region.area);
            column = region.area.last.column;
            bottom = bottom.max(region.area.last.row);
            self.out.push(Block::Region(region));
        }
        Ok(bottom)
    }
}

/// What a header row's analysis finds: its last column, the merged areas of one column in
/// its data rows, and the banner over it.
struct Header {
    right: u32,
    downward: Vec<Area>,
    title: Option<String>,
}

/// The header at `cell`: as wide as its cells or the cells under them hold something
/// (`below`: whether a row is under it; `last`: the used range's last column); refused
/// unclear for a merged area across it, the row above it or the row below it (but a banner
/// over it, or a merged area of one column down its data rows), or a row above it holding
/// something.
fn header(cells: &CellsAt<'_>, cell: Cell, (below, last): (bool, u32), address: &str) -> Result<Header, SourceError> {
    let (row, left) = (cell.row, cell.column);
    let mut width = 0;
    for column in left..=last {
        let under_blank = !below || cells.ends_at(row + 1, column, column);
        if cells.blank(row, column) && under_blank {
            break;
        }
        width = column - left + 1;
    }
    let right = left + width - 1;
    let span = Area {
        first: Cell {
            row: row.saturating_sub(1).max(1),
            column: left,
        },
        last: Cell {
            row: row + 1,
            column: right,
        },
    };
    let merges = cells.merges();
    // Merged areas of one column starting in the data rows: filled, not unclear.
    let downward: Vec<Area> = merges
        .iter()
        .filter(|m| {
            m.first.column == m.last.column
                && (left..=right).contains(&m.first.column)
                && row < m.first.row
                && m.first.row < m.last.row
        })
        .copied()
        .collect();
    let mut title: Option<String> = None;
    for merge in merges {
        if !meet(*merge, span) || downward.contains(merge) {
            continue;
        }
        if title.is_none()
            && merge.first.row + 1 == row
            && merge.last.row + 1 == row
            && merge.first.column <= left
            && merge.last.column >= right
        {
            title = banner(cells, merge.first);
            if title.is_some() {
                continue;
            }
        }
        return Err(unclear(address, "merged_header"));
    }
    if title.is_none() && row > 1 && !cells.blank_across(row - 1, left, right) {
        return Err(unclear(address, "rows_above"));
    }
    Ok(Header { right, downward, title })
}

/// The kinds of the data rows from `top` (the row under the header) down to the first row
/// holding nothing from `left` to `right` that no merged area of `downward` runs through, and no
/// further than `bottom`; none when the first holds nothing.
fn data_rows(
    cells: &CellsAt<'_>,
    (top, bottom): (u32, u32),
    (left, right): (u32, u32),
    downward: &[Area],
) -> Vec<Vec<ValueType>> {
    let mut data = Vec::new();
    if cells.ends_at(top, left, right) {
        return data;
    }
    for at in top..=bottom {
        let ends = cells.ends_at(at, left, right);
        if at > top && ends && !downward.iter().any(|m| m.first.row < at && at <= m.last.row) {
            break;
        }
        let kind = |c: u32| cells.cell(at, c).map_or(ValueType::Blank, |v| v.t);
        data.push((left..=right).map(kind).collect());
    }
    data
}

/// The merged areas of `downward` that start by `last_row`, each cut there.
fn filled_to(downward: &[Area], last_row: u32) -> Vec<Area> {
    downward
        .iter()
        .filter(|m| m.first.row <= last_row)
        .map(|m| Area {
            first: m.first,
            last: Cell {
                row: m.last.row.min(last_row),
                column: m.last.column,
            },
        })
        .collect()
}

/// The key-value region at `cell` of `place` (its sheet's name and id), `pairs` rows deep,
/// its last column `right`.
fn key_value_region(place: (String, Option<i64>), cell: Cell, pairs: u32, right: u32) -> Region {
    let width = usize::try_from(right - cell.column + 1).unwrap_or(0);
    let mut columns: Vec<String> = KEY_VALUE_COLUMNS.iter().map(|c| (*c).to_owned()).collect();
    columns.truncate(width);
    let area = Area {
        first: cell,
        last: Cell {
            row: cell.row + pairs - 1,
            column: right,
        },
    };
    let mut region = Region::new(RegionKind::Detected, String::new(), place, area, columns);
    region.header_rows = 0;
    region.key = Some(KEY_VALUE_COLUMNS[0].to_owned());
    region.shape = Shape::KeyValue;
    region
}

/// A text cell's text; empty for any other.
pub(super) fn header_text(cells: &CellsAt<'_>, row: u32, column: u32) -> String {
    match cells.cell(row, column) {
        Some(c) if c.t == ValueType::Text => match &c.v {
            CellData::Text(text) => text.clone(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// The text of the banner whose first cell is `cell`: a merged area of one row and two or
/// more columns, its first cell text, nothing beside it in its row (the cells left and right
/// of it blank, no merged area against it); `None` when there is none.
fn banner(cells: &CellsAt<'_>, cell: Cell) -> Option<String> {
    let merges = cells.merges();
    let (index, merge) = merges.iter().enumerate().find(|(_, m)| m.first == cell)?;
    if merge.first.row != merge.last.row || merge.first.column == merge.last.column {
        return None;
    }
    let row = cell.row;
    let beside = merges.iter().enumerate().any(|(i, m)| {
        i != index
            && m.first.row <= row
            && row <= m.last.row
            && (m.last.column + 1 == merge.first.column || m.first.column == merge.last.column + 1)
    });
    if beside {
        return None;
    }
    let text = match cells.cell(row, merge.first.column) {
        Some(c) if c.t == ValueType::Text => match &c.v {
            CellData::Text(text) => text.clone(),
            _ => return None,
        },
        _ => return None,
    };
    let left = merge.first.column.saturating_sub(1).max(1);
    let right = (merge.last.column + 1).min(MAX_COLUMN);
    if (left < merge.first.column && !cells.blank(row, left)) || (right > merge.last.column && !cells.blank(row, right))
    {
        return None;
    }
    Some(text)
}

/// How many rows a key-value block from `row` has: two columns, at most
/// [`KEY_VALUE_ROWS`] rows, down to the first row holding nothing in them, every row's first cell
/// a text no other row's is (two rows at least); `None` when the block is not one.
fn key_value(cells: &CellsAt<'_>, row: u32, left: u32, width: u32, bottom: u32) -> Option<u32> {
    if width != KEY_VALUE_WIDTH || row >= bottom {
        return None;
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut count = 0usize;
    for at in row..=bottom {
        if cells.ends_at(at, left, left + width - 1) {
            break;
        }
        let key = match cells.cell(at, left) {
            Some(c) if c.t == ValueType::Text => match &c.v {
                CellData::Text(text) if !text.is_empty() => Some(text.clone()),
                _ => None,
            },
            _ => None,
        };
        let key = key?;
        if seen.contains(&key) || count >= KEY_VALUE_ROWS {
            return None;
        }
        seen.insert(key);
        count += 1;
    }
    (count >= 2).then(|| u32::try_from(count).unwrap_or(0))
}

/// Each blank cell (not a formula) of a merged area of `fills` but its first given the
/// first's type, as a region's reading gives it the first's value.
fn fill_kinds(cells: &CellsAt<'_>, data: &mut [Vec<ValueType>], fills: &[Area], top: u32, left: u32) {
    for merge in fills {
        let (Some(k), Some(column)) = (
            merge.first.row.checked_sub(top).and_then(|k| usize::try_from(k).ok()),
            usize::try_from(merge.first.column - left).ok(),
        ) else {
            continue;
        };
        let Some(first) = data.get(k).and_then(|r| r.get(column)).copied() else {
            continue;
        };
        let end = usize::try_from(merge.last.row - top).unwrap_or(0);
        for (offset, row) in data.iter_mut().enumerate().take(end + 1).skip(k + 1) {
            let at_row = top + u32::try_from(offset).unwrap_or(0);
            let formula = cells.cell(at_row, merge.first.column).is_some_and(|c| c.formula);
            if let Some(slot) = row.get_mut(column) {
                if *slot == ValueType::Blank && !formula {
                    *slot = first;
                }
            }
        }
    }
}

/// The first data row looks like a second header row: all of it text (or blank), and some
/// column whose first value is text holds no text further down, yet holds something.
fn second_header(data: &[Vec<ValueType>]) -> bool {
    let Some(first) = data.first() else { return false };
    if first.iter().any(|t| !matches!(t, ValueType::Text | ValueType::Blank)) {
        return false;
    }
    first.iter().enumerate().any(|(index, t)| {
        if *t != ValueType::Text {
            return false;
        }
        let later: Vec<ValueType> = data
            .iter()
            .skip(1)
            .filter_map(|r| r.get(index).copied())
            .filter(|t| *t != ValueType::Blank)
            .collect();
        !later.is_empty() && !later.contains(&ValueType::Text)
    })
}

/// Whether the cell at `at` stands alone: the cell right of it and the two under it blank.
fn lone(cells: &CellsAt<'_>, at: Cell) -> bool {
    cells.blank(at.row, at.column + 1) && cells.blank(at.row + 1, at.column) && cells.blank(at.row + 1, at.column + 1)
}

/// The last column of the run of cells holding something in `row` from `start`.
fn block_end(cells: &CellsAt<'_>, row: u32, start: u32, right: u32) -> u32 {
    let mut end = start;
    for column in start..=right {
        if cells.blank(row, column) {
            break;
        }
        end = column;
    }
    end
}

/// The last row before the first row, after `row`, holding nothing in the used range.
fn blank_after(cells: &CellsAt<'_>, used: Area, row: u32) -> u32 {
    let mut last = row;
    let mut at = row + 1;
    while at <= used.last.row {
        if cells.ends_at(at, used.first.column, used.last.column) {
            break;
        }
        last = at;
        at += 1;
    }
    last
}

/// A column's name by letter (`Column B`), as a defined name's columns are named.
pub(crate) fn lettered(column: u32) -> String {
    format!("Column {}", column_letters(column).unwrap_or_default())
}
