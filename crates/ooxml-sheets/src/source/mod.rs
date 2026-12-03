//! Owns: the rows a `t:` address names in a workbook, as a document's or deck's `from`
//! takes them ([`read_source`] into [`SourceRows`]): xlsx-agent 0.1's `table_dataset` -- the
//! columns (the table's, or the one named), the data rows selected in the address's order,
//! each value typed as 0.1's reader types it, its source (its cell by key where the table's
//! key column names every row once, else its cell's address), whether the key column comes
//! first, each column's one type and one number format, and the formula caches read --
//! with, beside 0.1, each value's number format and its text as Excel shows it
//! (`ooxml_numfmt::cell_text`).
//!
//! Saved values only, never evaluated: a formula value Excel would not keep as saved
//! ([`crate::book::Cache`]: recalculated on open, manual calculation, asked to recalculate,
//! edited since, or no saved value) refuses the source, naming the first cells and how
//! many (`stale-saved-values-refused-2026-12-02`; Excel measured in
//! crates/ooxml-oracle/excel/observations/saved-values-excel.json).
//!
//! The tables are one version's [`Regions`]: its Excel tables, the tables the application
//! declares and the sheets it withholds.
//!
//! Must not: evaluate a formula, change the workbook, or read a defined name, a detected
//! region (E2: `workbook-regions-wait-for-e2-2026-12-02`) or a declared table (e2a-1b).

mod error;
mod external;
mod keys;
mod merge;
mod region;
mod regions;
mod span;

pub use error::{SourceError, SourceErrorKind};
pub use keys::{is_dotted_key, key_text};
pub use merge::merge_sources;
pub use region::{Region, RegionKind, Selected, Shape};
pub use regions::Regions;
pub(crate) use regions::{covered, meet, named};
pub use span::{Part, Run, Span};

use crate::address::{Column, Row, TableAddress};
use crate::book::Cache;
use crate::cells::{read_cells, CellData, ReadSettings, TypedCell, ValueType};
use crate::{Area, Workbook};
use external::External;
use keys::{as_row, KeyFinder, KeyIndex};
use ooxml_numfmt::{CellFormat, CellValue};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// The most cells a refusal names before counting the rest.
pub const FIRST_CELLS: usize = 3;

/// One value of a source.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceValue {
    /// The value as 0.1 reads it: a number as stored, a date or time its ISO 8601 text,
    /// text, a logical value, an error's code; `Blank` for an empty cell.
    pub v: CellData,
    /// Its type, as 0.1 names it.
    pub t: ValueType,
    /// Its number format's code, as the cell's style gives it.
    pub format: Option<String>,
    /// What Excel shows of it through that format (`None` for a blank, or where Excel shows
    /// `####`).
    pub shown: Option<String>,
}

/// The rows a source names.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceRows {
    /// The address, canonical.
    pub address: String,
    /// The columns, as the table spells them.
    pub columns: Vec<String>,
    /// The rows, each a value per column.
    pub rows: Vec<Vec<SourceValue>>,
    /// Each value's source: its cell by key, or its cell's address.
    pub sources: Vec<Vec<String>>,
    /// Whether the first column is the table's key column (every row's key unique).
    pub key_first: bool,
    /// Each column's one type, `None` when its values have several.
    pub types: Vec<Option<&'static str>>,
    /// Each column's one number format for its numbers, `None` for General or several.
    pub formats: Vec<Option<String>>,
    /// How many formula cells were read by cache status (`cached_unverified`), and how
    /// many refer to another workbook (`external`), in the order first met.
    pub cache: Vec<(&'static str, usize)>,
    /// The formula values whose saved value Excel would not keep, if any were read.
    pub stale: Option<Stale>,
}

/// Formula values whose saved value Excel would not keep: why (the first such cell's
/// cache), the first cells and how many.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stale {
    /// `Cache::Stale` with its reason, or `Cache::Absent`.
    pub cache: Cache,
    /// The first [`FIRST_CELLS`] cells, by address.
    pub cells: Vec<String>,
    /// How many cells.
    pub count: usize,
}

impl SourceRows {
    /// The rows, when every formula value read is one Excel keeps as saved.
    ///
    /// # Errors
    /// [`SourceErrorKind::Stale`]: values are never recalculated here; the way out is to
    /// open and save the workbook in Excel.
    pub fn trusted(self) -> Result<SourceRows, SourceError> {
        match self.stale {
            Some(Stale { cache, cells, count }) => Err(stale(&self.address, cache, cells, count)),
            None => Ok(self),
        }
    }
}

/// The data rows of a table, read in one pass of its sheet: a cell (or `None`) per column.
struct Grid {
    rows: Vec<Vec<Option<TypedCell>>>,
}

impl Grid {
    fn read(workbook: &Workbook, region: &Region, settings: &ReadSettings) -> Result<Grid, SourceError> {
        let Some(data) = region.data() else {
            return Ok(Grid { rows: Vec::new() });
        };
        let width = usize::try_from(data.last.column - data.first.column + 1).unwrap_or(0);
        let height = region.rows();
        let mut rows: Vec<Vec<Option<TypedCell>>> = (0..height).map(|_| vec![None; width]).collect();
        let Some(sheet) = workbook.sheets().iter().find(|s| s.name == region.sheet) else {
            return Ok(Grid { rows });
        };
        read_cells(workbook, sheet, settings, &mut |cell| {
            let go_on = cell_row_before(data, &cell);
            if inside(data, cell.cell.row, cell.cell.column) {
                let row = usize::try_from(cell.cell.row - data.first.row).unwrap_or(usize::MAX);
                let column = usize::try_from(cell.cell.column - data.first.column).unwrap_or(usize::MAX);
                if let Some(slot) = rows.get_mut(row).and_then(|r| r.get_mut(column)) {
                    *slot = Some(cell);
                }
            }
            go_on
        })?;
        Ok(Grid { rows })
    }

    fn cell(&self, position: usize, offset: usize) -> Option<&TypedCell> {
        self.rows.get(position.checked_sub(1)?)?.get(offset)?.as_ref()
    }
}

fn inside(area: Area, row: u32, column: u32) -> bool {
    (area.first.row..=area.last.row).contains(&row) && (area.first.column..=area.last.column).contains(&column)
}

/// Whether the pass goes on: until a row past the data.
fn cell_row_before(data: Area, cell: &TypedCell) -> bool {
    cell.cell.row <= data.last.row
}

/// The table's key column, as 0.1 finds one when none is named: the one column whose
/// every data cell is a key and no two the same.
fn key_index(region: &Region, grid: &Grid) -> Result<KeyIndex, SourceError> {
    let mut finder = KeyFinder::new(region.columns.len());
    for row in &grid.rows {
        finder.add(row);
    }
    let candidates = finder.keys();
    if let [only] = candidates.as_slice() {
        let keys = (1..=region.rows()).map(|p| key_text(grid.cell(p, *only))).collect();
        return Ok(KeyIndex::new(
            region.columns.get(*only).cloned().unwrap_or_default(),
            keys,
        ));
    }
    let why = if candidates.is_empty() {
        "no column is".to_owned()
    } else {
        format!("{} columns are", candidates.len())
    };
    Err(SourceError::region(
        "no_key_column",
        format!(
            "{} has no key column named, and {why} unique, never blank, text or whole numbers; name one with key= where the tool takes it, or the application declares the table's key (a declared table's key, Workbook.declare_key){}",
            region.whole_text(),
            region::shape(region, region.rows())
        ),
        candidates.iter().filter_map(|i| region.columns.get(*i).cloned()).collect(),
    ))
}

/// A cell's value as `ooxml_numfmt::cell_text` takes it.
fn cell_value(cell: &TypedCell) -> Option<CellValue<'_>> {
    Some(match (&cell.v, cell.t) {
        (_, ValueType::Blank) | (CellData::Blank, _) => return None,
        (CellData::Text(code), ValueType::Error) => CellValue::Error(code),
        (_, ValueType::Date | ValueType::Time | ValueType::DateTime) => CellValue::Number(cell.serial?),
        (CellData::Text(text), _) => CellValue::Text(text),
        (CellData::Bool(b), _) => CellValue::Bool(*b),
        #[allow(clippy::cast_precision_loss)]
        (CellData::Integer(n), _) => CellValue::Number(*n as f64),
        (CellData::Float(f), _) => CellValue::Number(*f),
    })
}

/// What reading a workbook's sources keeps for the next source read of the same workbook
/// (one version of it) with the same settings: each table's data cells, read in one pass of
/// its sheet, and its key column, found once. A session keeps one per version it serves
/// sources from; [`read_source`] makes a fresh one.
#[derive(Default)]
pub struct SourceCache {
    regions: Mutex<HashMap<(String, Area), Arc<RegionCells>>>,
}

impl std::fmt::Debug for SourceCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let held = self.regions.lock().unwrap_or_else(PoisonError::into_inner).len();
        f.debug_struct("SourceCache").field("regions", &held).finish()
    }
}

/// A table's data cells and its key column, read once.
struct RegionCells {
    grid: Grid,
    key: OnceLock<Result<Arc<KeyIndex>, SourceError>>,
}

impl RegionCells {
    fn key(&self, region: &Region) -> Result<Arc<KeyIndex>, SourceError> {
        self.key
            .get_or_init(|| key_index(region, &self.grid).map(Arc::new))
            .clone()
    }
}

impl SourceCache {
    /// `region`'s cells, read now unless kept.
    fn cells(
        &self,
        workbook: &Workbook,
        region: &Region,
        settings: &ReadSettings,
    ) -> Result<Arc<RegionCells>, SourceError> {
        let key = region.data().map(|data| (region.sheet.clone(), data));
        if let Some(found) = key.as_ref().and_then(|k| self.held().get(k).cloned()) {
            return Ok(found);
        }
        let read = Arc::new(RegionCells {
            grid: Grid::read(workbook, region, settings)?,
            key: OnceLock::new(),
        });
        if let Some(key) = key {
            self.held().insert(key, Arc::clone(&read));
        }
        Ok(read)
    }

    fn held(&self) -> std::sync::MutexGuard<'_, HashMap<(String, Area), Arc<RegionCells>>> {
        self.regions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The rows `address` names in `workbook`: every data row of the table, a column, a key
/// set's rows in its order, a row range's, or one row; each value read with `settings`
/// (its text shown in their locale). `max_cells` refuses more values before reading any.
/// A source is served only [`SourceRows::trusted`]: the values read are all saved values
/// Excel keeps. Nothing is kept for another read ([`read_cached`] keeps it).
///
/// # Errors
/// What [`Regions::find`] and [`Region::resolve`] refuse; one value named as rows
/// (`not_rows`); more than `max_cells` values (`too_many_cells`); the workbook's parts
/// unreadable.
pub fn read_source(
    workbook: &Workbook,
    address: &TableAddress,
    settings: &ReadSettings,
    max_cells: Option<usize>,
) -> Result<SourceRows, SourceError> {
    let regions = Regions::of(workbook)?;
    read_cached(
        workbook,
        &regions,
        address,
        settings,
        max_cells,
        &SourceCache::default(),
    )
}

/// [`read_source`] among `regions` (this version of `workbook`'s), each table's cells and
/// key column taken from `cache` where it holds them and kept there where not: `cache` is
/// this version of `workbook`'s, read with these `settings`.
///
/// # Errors
/// As [`read_source`].
pub fn read_cached(
    workbook: &Workbook,
    regions: &Regions,
    address: &TableAddress,
    settings: &ReadSettings,
    max_cells: Option<usize>,
    cache: &SourceCache,
) -> Result<SourceRows, SourceError> {
    let region = regions.find(workbook, address)?;
    if let Some(refused) = regions::declared_not_served(region) {
        return Err(refused);
    }
    let mut read: Option<Arc<RegionCells>> = None;
    let load = |read: &mut Option<Arc<RegionCells>>| -> Result<Arc<RegionCells>, SourceError> {
        if let Some(found) = read {
            return Ok(Arc::clone(found));
        }
        let found = cache.cells(workbook, region, settings)?;
        *read = Some(Arc::clone(&found));
        Ok(found)
    };
    let selected = {
        let mut keys = |r: &Region| load(&mut read)?.key(r);
        region.resolve(address, &mut keys)?
    };
    if selected.kind == "value" {
        let column = selected.column.clone().map(Column::Name);
        return Err(SourceError::region(
            "not_rows",
            format!(
                "{} is one value, not rows: name the table, a column or the rows",
                selected.address
            ),
            vec![region.whole_text(), region.at(None, column)],
        ));
    }
    let columns: Vec<String> = match &selected.column {
        Some(name) => vec![name.clone()],
        None => region.columns.clone(),
    };
    let cells = selected.positions.len() * columns.len();
    if let Some(most) = max_cells.filter(|m| cells > *m) {
        return Err(SourceError::region(
            "too_many_cells",
            format!(
                "{} has {cells} values; at most {most}: name a column or a key set, or derive a smaller dataset",
                selected.address
            ),
            Vec::new(),
        ));
    }
    let offsets = columns
        .iter()
        .map(|c| region.column_index(c))
        .collect::<Result<Vec<_>, _>>()?;
    let empty = Grid { rows: Vec::new() };
    let read = if selected.positions.is_empty() {
        read
    } else {
        Some(load(&mut read)?)
    };
    let grid = read.as_ref().map_or(&empty, |r| &r.grid);
    let index = match &read {
        Some(cells) if region.data().is_some() && !selected.positions.is_empty() => {
            cells.key(region).ok().filter(|k| k.unique())
        }
        _ => None,
    };
    Placing::new(workbook, region, &columns, index.as_deref()).place(grid, &selected, &offsets, settings)
}

/// What reading the selected values gathers.
struct Placing<'a> {
    region: &'a Region,
    columns: &'a [String],
    index: Option<&'a KeyIndex>,
    external: External,
    seen: Vec<Vec<&'static str>>,
    shown: Vec<Vec<Option<String>>>,
    cache: Vec<(&'static str, usize)>,
    stale: Option<Stale>,
    date1904: bool,
    /// Each format code met, read once: how it shows values, and its code as a source
    /// gives it (`None` for General).
    formats: HashMap<Option<Arc<str>>, (CellFormat, Option<String>)>,
}

impl<'a> Placing<'a> {
    fn new(workbook: &Workbook, region: &'a Region, columns: &'a [String], index: Option<&'a KeyIndex>) -> Placing<'a> {
        Placing {
            region,
            columns,
            index,
            external: External::of(workbook),
            seen: vec![Vec::new(); columns.len()],
            shown: vec![Vec::new(); columns.len()],
            cache: Vec::new(),
            stale: None,
            date1904: workbook.date1904(),
            formats: HashMap::new(),
        }
    }

    fn count(&mut self, status: &'static str) {
        match self.cache.iter_mut().find(|(s, _)| *s == status) {
            Some((_, n)) => *n += 1,
            None => self.cache.push((status, 1)),
        }
    }

    /// A formula cell: its cache counted, and a value Excel would not keep noted.
    fn formula(&mut self, cell: &TypedCell) {
        let Some(formula) = &cell.formula else { return };
        self.count(formula.cache.as_str());
        if formula.text.as_deref().is_some_and(|t| self.external.holds(t)) {
            self.count("external");
        }
        if formula.cache != Cache::Saved {
            let stale = self.stale.get_or_insert(Stale {
                cache: formula.cache,
                cells: Vec::new(),
                count: 0,
            });
            if stale.cells.len() < FIRST_CELLS {
                stale.cells.push(cell.address.clone());
            }
            stale.count += 1;
        }
    }

    fn place(
        mut self,
        grid: &Grid,
        selected: &Selected,
        offsets: &[usize],
        settings: &ReadSettings,
    ) -> Result<SourceRows, SourceError> {
        let data = self.region.data();
        let mut rows = Vec::with_capacity(selected.positions.len());
        let mut sources = Vec::with_capacity(selected.positions.len());
        for &position in &selected.positions {
            let mut values = Vec::with_capacity(offsets.len());
            let mut place = Vec::with_capacity(offsets.len());
            for (n, &offset) in offsets.iter().enumerate() {
                let cell = grid.cell(position, offset);
                if let Some(cell) = cell {
                    self.formula(cell);
                }
                values.push(self.value(n, cell, settings));
                place.push(self.source(position, offset, n, cell, data));
            }
            rows.push(values);
            sources.push(place);
        }
        let key_first = self
            .index
            .is_some_and(|i| self.columns.first().is_some_and(|c| *c == i.column));
        let types = self
            .seen
            .iter()
            .map(|t| if let [one] = t.as_slice() { Some(*one) } else { None })
            .collect();
        let formats = self
            .shown
            .iter()
            .map(|f| if let [one] = f.as_slice() { one.clone() } else { None })
            .collect();
        Ok(SourceRows {
            address: selected.address.clone(),
            columns: self.columns.to_vec(),
            rows,
            sources,
            key_first,
            types,
            formats,
            cache: self.cache,
            stale: self.stale,
        })
    }

    fn value(&mut self, n: usize, cell: Option<&TypedCell>, settings: &ReadSettings) -> SourceValue {
        let Some(cell) = cell.filter(|c| c.t != ValueType::Blank) else {
            return SourceValue {
                v: CellData::Blank,
                t: ValueType::Blank,
                format: None,
                shown: None,
            };
        };
        let t = cell.t.as_str();
        if let Some(seen) = self.seen.get_mut(n) {
            if !seen.contains(&t) {
                seen.push(t);
            }
        }
        let (format, code) = self.formats.entry(cell.format.clone()).or_insert_with(|| {
            (
                CellFormat::new(cell.format.as_deref(), &settings.locale),
                format_code(cell.format.as_deref()),
            )
        });
        if matches!(cell.t, ValueType::Number | ValueType::Percent) {
            if let Some(shown) = self.shown.get_mut(n) {
                if !shown.contains(code) {
                    shown.push(code.clone());
                }
            }
        }
        let shown = cell_value(cell).and_then(|v| format.text(v, self.date1904));
        SourceValue {
            v: cell.v.clone(),
            t: cell.t,
            format: cell.format.as_deref().map(str::to_owned),
            shown,
        }
    }

    fn source(&self, position: usize, offset: usize, n: usize, cell: Option<&TypedCell>, data: Option<Area>) -> String {
        if let Some(index) = self.index {
            let key = index.keys.get(position - 1).cloned().flatten().unwrap_or_default();
            let column = self.columns.get(n).cloned().unwrap_or_default();
            return self.region.at(Some(Row::Key(key)), Some(Column::Name(column)));
        }
        if let Some(cell) = cell {
            return cell.address.clone();
        }
        let Some(data) = data else { return String::new() };
        let row = data.first.row + as_row(position) - 1;
        let column = self.region.area.first.column + as_row(offset);
        crate::address::format_cell(&sheet_written(&self.region.sheet), row, column)
    }
}

/// A sheet's name as an address writes it.
fn sheet_written(name: &str) -> String {
    crate::address::quote_sheet(name).unwrap_or_else(|_| name.to_owned())
}

/// A cell's number format code as a source gives it: `None` for General.
fn format_code(code: Option<&str>) -> Option<String> {
    code.filter(|c| !ooxml_base::pystr::casefold(c.trim()).eq("general"))
        .map(str::to_owned)
}

/// The refusal of formula values Excel would not keep as saved.
fn stale(address: &str, cache: Cache, cells: Vec<String>, count: usize) -> SourceError {
    let why = match cache {
        Cache::Absent => "no saved value",
        Cache::Stale(reason) => match reason {
            crate::book::StaleReason::FullCalcOnLoad => {
                "saved values the workbook asks Excel to recalculate when it opens (fullCalcOnLoad)"
            }
            crate::book::StaleReason::ManualCalculation => {
                "saved values from a workbook set to manual calculation, which may be out of date"
            }
            crate::book::StaleReason::EditedSinceCalculation => {
                "saved values from before the workbook was edited in this session"
            }
            crate::book::StaleReason::RecalculatedOnOpen => {
                "saved values Excel recalculates when it opens the workbook (it was last saved by another application or an older Excel)"
            }
        },
        Cache::Saved => "saved values",
    };
    let more = count.saturating_sub(cells.len());
    let listed = if more > 0 {
        format!("{} and {more} more", cells.join(", "))
    } else {
        cells.join(", ")
    };
    let noun = if count == 1 { "formula cell" } else { "formula cells" };
    SourceError {
        kind: SourceErrorKind::Stale { cache, cells, count },
        message: format!(
            "{address} reads {count} {noun} with {why}: {listed}; values are never recalculated here: open and save the workbook in Excel, then try again"
        ),
        valid_options: Vec::new(),
    }
}
