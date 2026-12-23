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
//! edited since, or no saved value) is read as saved, a missing one blank, and counted by
//! its cache with the first cells ([`Unverified`]), as `xlsx_read` serves them marked
//! (`stale-saved-values-served-2026-12-12`; Excel measured in
//! crates/ooxml-oracle/excel/observations/saved-values-excel.json).
//!
//! The tables are one version's [`Regions`]: its Excel tables, the tables the application
//! declares and the sheets it withholds.
//!
//! A declared table is read as 0.1 read one ([`grid`]): over several sheets, its hidden
//! columns left out, a field derived from another reading that column's cells, and each
//! column's rules applied ([`crate::clean`]): a value they changed is placed cleaned (a list
//! as its items, one per line, typed `text`), counted, and said in [`SourceRows::warnings`].
//!
//! A defined name over a range and a region detected at a header cell are read as tables
//! are ([`Regions::find`]; [`detect`]): a name with no header row, its columns by letter; a
//! detected region's merged cells of one column in its data rows filled.
//!
//! Must not: evaluate a formula, or change the workbook.

mod allowed;
mod carried;
mod detect;
mod error;
mod external;
mod grid;
mod keys;
mod links;
mod merge;
mod reach;
mod reaching;
mod referring;
mod region;
mod regions;
mod span;
mod spec;
mod table;
mod validations;

pub use allowed::AllowedList;
pub use carried::{CarriedFacts, ReadFacts};
pub use detect::{Block, KEY_VALUE_COLUMNS};
pub use error::{SourceError, SourceErrorKind};
pub use keys::{is_dotted_key, key_text, KeyIndex};
pub use links::Link;
pub use merge::{cut_sources, join_units, merge_sources, source_units, SourceUnit};
pub(crate) use referring::AddressFormulas;
pub use referring::{by_address, referring};
pub use region::{shape, Capacity, NamesRows, Region, RegionKind, Selected, Shape};
pub use regions::Regions;
pub(crate) use regions::{covered, meet, named};
pub use span::{Part, Run, Span};
pub use spec::RegionSpec;
pub use table::{read_region, read_table, CleanedValue, RowKeys, TableCells};
pub use validations::{ListSource, ValidationRule, ALLOWED_CAP};

use crate::address::{Column, Row, TableAddress};
use crate::book::Cache;
use crate::book::SheetEntry;
use crate::cells::{CellData, ReadSettings, SheetFacts, TypedCell, ValueType};
use crate::clean::{unmatched_warning, Cleaned};
use crate::store::rows::SheetRows;
use crate::{Area, Cell, Workbook};
pub(crate) use external::External;
use grid::{CleanedCell, Grid};
use keys::{as_row, KeyFinder};
use ooxml_numfmt::CellFormat;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// The most cells a refusal names before counting the rest.
pub const FIRST_CELLS: usize = 3;
/// The most unverified formula cells [`Unverified`] names before counting the rest.
pub const UNVERIFIED_LISTED: usize = 10;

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
    pub unverified: Option<Unverified>,
    /// The values a declared column's rules changed (placed cleaned, a list as its items
    /// joined by [`LIST_JOIN`]), if any were read.
    pub cleaned: Option<Counted>,
    /// Of those, the cells that hold a declared extract's label but no value its pattern
    /// found (placed blank, [`crate::clean::UNMATCHED`]).
    pub unmatched: Option<Counted>,
    /// What a tool's result says of them, as 0.1's `CleanedWarning`s said it.
    pub warnings: Vec<String>,
}

/// How many values, and the first [`FIRST_CELLS`] cells by address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counted {
    /// How many.
    pub count: usize,
    /// The first cells.
    pub cells: Vec<String>,
}

impl Counted {
    fn add(&mut self, address: &str) {
        self.count += 1;
        if self.cells.len() < FIRST_CELLS {
            self.cells.push(address.to_owned());
        }
    }

    fn some(self) -> Option<Counted> {
        (self.count > 0).then_some(self)
    }
}

/// How a list's items are placed in one cell of a deck's or document's table: a line each.
pub const LIST_JOIN: &str = "\n";

/// Formula values read whose saved value Excel would not keep (recalculated on open, manual
/// calculation, asked to recalculate, edited since: read as saved), or that have none
/// (`Cache::Absent`: read blank): how many by cache, in the order first met, and the first
/// [`UNVERIFIED_LISTED`] cells with theirs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unverified {
    /// How many cells by cache (`Cache::Stale` with its reason, or `Cache::Absent`).
    pub states: Vec<(Cache, usize)>,
    /// The first cells by address, with their cache.
    pub cells: Vec<(String, Cache)>,
    /// How many cells.
    pub count: usize,
}

impl Unverified {
    fn add(&mut self, address: &str, cache: Cache) {
        match self.states.iter_mut().find(|(c, _)| *c == cache) {
            Some((_, n)) => *n += 1,
            None => self.states.push((cache, 1)),
        }
        if self.cells.len() < UNVERIFIED_LISTED {
            self.cells.push((address.to_owned(), cache));
        }
        self.count += 1;
    }
}

/// The table's key column: the one declared, else as 0.1 finds one when none is named: the
/// one column whose every data cell is a key and no two the same.
fn key_index(region: &Region, grid: &Grid) -> Result<KeyIndex, SourceError> {
    if let Some(key) = &region.key {
        let offset = region.column_index(key)?;
        let keys = (1..=region.rows()).map(|p| grid.key(p, offset)).collect();
        return Ok(KeyIndex::new(
            region.columns.get(offset).cloned().unwrap_or_default(),
            keys,
        ));
    }
    let candidates = key_candidates(region, grid);
    if let [only] = candidates.as_slice() {
        let keys = (1..=region.rows()).map(|p| grid.key(p, *only)).collect();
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

/// The columns that can be the table's key, by place: every data cell a key, no two the same
/// (0.1's `key_columns`).
fn key_candidates(region: &Region, grid: &Grid) -> Vec<usize> {
    let width = region.columns.len();
    let mut finder = KeyFinder::new(width);
    for position in 1..=region.rows() {
        finder.add((0..width).map(|offset| grid.key(position, offset)));
    }
    finder.keys()
}

/// What reading a workbook's sources keeps for the next source read of the same workbook
/// (one version of it) with the same settings: each table's data cells, read in one pass of
/// its sheet, and its key column, found once. A session keeps one per version it serves
/// sources from; [`read_source`] makes a fresh one. A reader built over the whole version (a
/// tool's index of every table row) is kept here too, one of each type ([`SourceCache::kept`]).
#[derive(Default)]
pub struct SourceCache {
    regions: Mutex<HashMap<RegionKey, Arc<RegionCells>>>,
    /// What a whole pass finds of each sheet (its used range, merged areas, array blocks,
    /// rules, protection: no cell), found once a version or carried to it, each charged to
    /// `ooxml_base::held::SHEET_FACTS` while kept. Bounded by the sheets' own sections, never
    /// by their cells.
    sheets: Mutex<HashMap<String, Arc<KeptFacts>>>,
    /// The facts of the version before, until this one's shared strings are read.
    before: Mutex<ReadFacts>,
    /// Each region detected, or why not, by its sheet's part and header cell.
    detected: Mutex<HashMap<(String, Cell), Detected>>,
    /// Whether each formula judged reaches a cell hidden from the model.
    reach: Mutex<HashMap<reaching::Judged, bool>>,
    /// What a reader built over the whole version, one of each type ([`SourceCache::kept`]).
    kept: Mutex<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
    /// The writer's layout of each sheet the edit that made this version wrote, carried to it
    /// ([`CarriedFacts`]).
    layouts: Mutex<HashMap<String, Arc<crate::write::SheetLayout>>>,
    /// The shared-string index the edit that made this version left, carried to it, until a
    /// writer takes it ([`SourceCache::take_strings`]).
    strings: Mutex<Option<crate::write::SharedStrings>>,
    /// The formulas of each sheet that refer to cells by address ([`referring`]), for its
    /// root by identity: found by a scan, or carried ([`CarriedFacts`]).
    formulas: Mutex<HashMap<String, Arc<referring::AddressFormulas>>>,
    /// Each sheet's rows as a writer holds them, by part, found by a pass over this version
    /// as it was opened (not an edit's pieces, which are the version's own): a writer of the
    /// version opens the sheet from them rather than passing over it again (a call refused
    /// after the pass, the next call). Charged to `memory_held`'s `sheet_rows` (the index).
    rows: Mutex<HashMap<String, SheetRows>>,
    /// The blocks each sheet's array formulas fill, by part, where a pass for its rows read
    /// them or a carry kept them, without its other facts ([`crate::write::WriteFacts`]).
    arrays: Mutex<HashMap<String, Arc<[Area]>>>,
}

/// A sheet's facts as a cache keeps them: charged to `ooxml_base::held::SHEET_FACTS` while
/// kept.
#[derive(Debug)]
struct KeptFacts {
    facts: Arc<SheetFacts>,
    _charge: ooxml_base::held::Charge,
}

impl KeptFacts {
    fn new(facts: Arc<SheetFacts>) -> KeptFacts {
        let charge = ooxml_base::held::Charge::new(&ooxml_base::held::SHEET_FACTS, facts.held_bytes());
        KeptFacts { facts, _charge: charge }
    }
}

/// What a sheet's facts are kept by: its part (its name, without one).
fn facts_key(sheet: &SheetEntry) -> String {
    sheet.part.clone().unwrap_or_else(|| sheet.name.clone())
}

/// A region's cells by its sheet, data rows and filled merged areas.
type RegionKey = (String, Area, Vec<Area>);

/// A region detected, or why not.
type Detected = Result<Arc<Region>, SourceError>;

impl std::fmt::Debug for SourceCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let held = self.regions.lock().unwrap_or_else(PoisonError::into_inner).len();
        let sheets = self.sheets.lock().unwrap_or_else(PoisonError::into_inner).len();
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner).len();
        f.debug_struct("SourceCache")
            .field("regions", &held)
            .field("sheets", &sheets)
            .field("kept", &kept)
            .finish_non_exhaustive()
    }
}

/// The columns a key index was found over, and the key declared.
type KeyColumns = (Vec<String>, Option<String>);

/// A table's data cells, read once, and its key column, found once for each set of columns
/// and declared key read over them (a defined name and a region over the same cells name
/// their columns apart).
struct RegionCells {
    grid: Grid,
    keys: Mutex<HashMap<KeyColumns, Result<Arc<KeyIndex>, SourceError>>>,
}

impl RegionCells {
    fn key(&self, region: &Region) -> Result<Arc<KeyIndex>, SourceError> {
        let wanted = (region.columns.clone(), region.key.clone());
        let mut keys = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        keys.entry(wanted)
            .or_insert_with(|| key_index(region, &self.grid).map(Arc::new))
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
        let key = region
            .data()
            .map(|data| (region.sheet.clone(), data, region.fills.clone()));
        if let Some(found) = key.as_ref().and_then(|k| self.held().get(k).cloned()) {
            return Ok(found);
        }
        let read = Arc::new(RegionCells {
            grid: Grid::read(workbook, region, settings)?,
            keys: Mutex::new(HashMap::new()),
        });
        if let Some(key) = key {
            self.held().insert(key, Arc::clone(&read));
        }
        Ok(read)
    }

    /// The `T` this version keeps, made by `make` now unless kept: what a reader builds over
    /// the whole version with the cache's settings (`xlsx_trace`'s index of every table row),
    /// made once a version. A failure is not kept: the next call makes it again. Two callers
    /// making it at once both make it, and the first kept is the one every later call gets.
    ///
    /// # Errors
    /// What `make` returns.
    pub fn kept<T, E>(&self, make: impl FnOnce() -> Result<T, E>) -> Result<Arc<T>, E>
    where
        T: Any + Send + Sync,
    {
        let held = |s: &Self| {
            s.kept
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&TypeId::of::<T>())
                .cloned()
        };
        if let Some(found) = held(self).and_then(|a| a.downcast::<T>().ok()) {
            return Ok(found);
        }
        let made = Arc::new(make()?);
        let kept = Arc::clone(
            self.kept
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(TypeId::of::<T>())
                .or_insert_with(|| Arc::clone(&made) as Arc<dyn Any + Send + Sync>),
        );
        Ok(kept.downcast::<T>().unwrap_or(made))
    }

    fn held(&self) -> std::sync::MutexGuard<'_, HashMap<RegionKey, Arc<RegionCells>>> {
        self.regions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a whole pass finds of `sheet` (its used range, merged areas and array blocks),
    /// found now unless kept: by one scan of the sheet that types no cell and keeps none
    /// ([`crate::cells::sheet_facts`]), so a first page or a first write does not read every
    /// cell into the sheet's store.
    ///
    /// # Errors
    /// The sheet's parts unreadable.
    pub fn facts(
        &self,
        workbook: &Workbook,
        sheet: &SheetEntry,
        settings: &ReadSettings,
    ) -> Result<Arc<SheetFacts>, SourceError> {
        if let Some(found) = self.facts_kept(sheet) {
            return Ok(found);
        }
        // the errors of what a pass reads before the sheet are given all the same
        self.settle(workbook, &*crate::cells::before_the_sheet(workbook, settings)?);
        if let Some(found) = self.facts_kept(sheet) {
            return Ok(found);
        }
        Ok(self.keep_facts(sheet, crate::cells::sheet_facts(workbook, sheet, settings)?))
    }

    /// What a whole pass finds of `sheet` outside `sheetData` (its merged areas, data
    /// validations, protection...; [`SheetFacts::outline`]), read from its skeleton where this
    /// version holds the sheet as its rows (kept here, or an edit's pieces): no cell read. Its
    /// whole facts where they are kept, or where the sheet is not held so ([`Self::facts`]).
    /// Only the facts outside `sheetData` are to be read from the answer (no used range, array
    /// block or missing string where the skeleton gave it).
    ///
    /// # Errors
    /// The sheet's parts unreadable.
    pub(crate) fn facts_outside(
        &self,
        workbook: &Workbook,
        sheet: &SheetEntry,
        settings: &ReadSettings,
    ) -> Result<Arc<SheetFacts>, SourceError> {
        if let Some(found) = self.facts_kept(sheet) {
            return Ok(found);
        }
        let package = workbook.package();
        let held = sheet.part.as_deref().and_then(|part| match self.rows_kept(part) {
            Some(rows) => Some(rows),
            None if matches!(package.part(part), Some(ooxml_opc::PartVersion::Pieces(_))) => {
                SheetRows::of(package, part).ok()?.ok()
            }
            None => None,
        });
        match held {
            Some(rows) => Ok(Arc::new(SheetFacts::outline(rows.skeleton.root()))),
            None => self.facts(workbook, sheet, settings),
        }
    }

    /// The facts of `sheet` kept, when they are.
    pub(crate) fn facts_kept(&self, sheet: &SheetEntry) -> Option<Arc<SheetFacts>> {
        self.sheets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&facts_key(sheet))
            .map(|kept| Arc::clone(&kept.facts))
    }

    /// `facts`, found of `sheet` by a whole pass over this version of it, kept (charged).
    pub(crate) fn keep_facts(&self, sheet: &SheetEntry, facts: SheetFacts) -> Arc<SheetFacts> {
        let facts = Arc::new(facts);
        self.sheets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(facts_key(sheet), Arc::new(KeptFacts::new(Arc::clone(&facts))));
        facts
    }

    /// The rows of the sheet `part` kept for this version.
    pub(crate) fn rows_kept(&self, part: &str) -> Option<SheetRows> {
        self.rows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(part)
            .cloned()
    }

    /// `rows`, found of the sheet `part` by a pass over this version as it was opened, kept.
    pub(crate) fn keep_rows(&self, part: &str, rows: SheetRows) {
        self.rows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(part.to_owned(), rows);
    }

    /// The array blocks of the sheet `part` kept for this version.
    pub(crate) fn arrays_kept(&self, part: &str) -> Option<Arc<[Area]>> {
        self.arrays
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(part)
            .cloned()
    }

    /// `arrays`, the array blocks of the sheet `part` in this version, kept.
    pub(crate) fn keep_arrays(&self, part: &str, arrays: Arc<[Area]>) {
        self.arrays
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(part.to_owned(), arrays);
    }

    /// The region detected at `key`, or why not, when detected before.
    fn detected(&self, key: &(String, Cell)) -> Option<Detected> {
        self.detected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    fn keep_detected(&self, key: (String, Cell), found: Detected) {
        self.detected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, found);
    }
}

/// The rows `address` names in `workbook`: every data row of the table, a column, a key
/// set's rows in its order, a row range's, or one row; each value read with `settings`
/// (its text shown in their locale). `max_cells` refuses more values before reading any.
/// Saved values Excel would not keep are read as saved, and said in
/// [`SourceRows::unverified`]. Nothing is kept for another read ([`read_cached`] keeps it).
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
    let region = regions.find(workbook, address, cache, settings)?;
    let region: &Region = &region;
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
    let empty = Grid::empty();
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
    unverified: Unverified,
    date1904: bool,
    cleaned: Counted,
    unmatched: Counted,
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
            unverified: Unverified::default(),
            date1904: workbook.date1904(),
            cleaned: Counted::default(),
            unmatched: Counted::default(),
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
        if formula.written().is_some_and(|t| self.external.holds(t)) {
            self.count("external");
        }
        if formula.cache != Cache::Saved {
            self.unverified.add(&cell.address, formula.cache);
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
                values.push(self.value(n, cell, grid.cleaned(position, offset), settings));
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
            unverified: (self.unverified.count > 0).then_some(self.unverified),
            warnings: cleaned_warnings(&self.region.whole_text(), &self.cleaned, &self.unmatched),
            cleaned: self.cleaned.some(),
            unmatched: self.unmatched.some(),
        })
    }

    fn value(
        &mut self,
        n: usize,
        cell: Option<&TypedCell>,
        cleaned: Option<&CleanedCell>,
        settings: &ReadSettings,
    ) -> SourceValue {
        if let (Some(cleaned), Some(cell)) = (cleaned, cell) {
            return self.cleaned_value(n, cell, cleaned);
        }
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
        let shown = cell.shown_value().and_then(|v| format.text(v, self.date1904));
        SourceValue {
            v: cell.v.clone(),
            t: cell.t,
            format: cell.format.as_deref().map(str::to_owned),
            shown,
        }
    }

    /// A value a declared column's rules changed, counted: its text, or a list's items one
    /// per line, typed `text`; blank when nothing was left.
    fn cleaned_value(&mut self, n: usize, cell: &TypedCell, cleaned: &CleanedCell) -> SourceValue {
        if cleaned.changed {
            self.cleaned.add(&cell.address);
        }
        if cleaned.changed && cleaned.unmatched {
            self.unmatched.add(&cell.address);
        }
        let text = match &cleaned.value {
            None => {
                return SourceValue {
                    v: CellData::Blank,
                    t: ValueType::Blank,
                    format: None,
                    shown: None,
                }
            }
            Some(Cleaned::Text(text)) => text.clone(),
            Some(Cleaned::List(items)) => items.join(LIST_JOIN),
        };
        if let Some(seen) = self.seen.get_mut(n) {
            if !seen.contains(&"text") {
                seen.push("text");
            }
        }
        SourceValue {
            v: CellData::Text(text.clone()),
            t: ValueType::Text,
            format: None,
            shown: Some(text),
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
        if self.region.span.is_some() {
            // A span's own cell, as its sheet's.
            let cell = crate::Cell { row, column };
            return self.region.located(Area {
                first: cell,
                last: cell,
            });
        }
        crate::address::format_cell(&sheet_written(&self.region.sheet), row, column)
    }
}

/// 0.1's warnings of values cleaned, and of extracts that found no value, in `whole`.
fn cleaned_warnings(whole: &str, cleaned: &Counted, unmatched: &Counted) -> Vec<String> {
    let mut out = Vec::new();
    if cleaned.count > 0 {
        out.push(format!(
            "{whole}: {} values were cleaned by the table's declared rules, the first at {}; a list is placed as its items, one line each",
            cleaned.count,
            cleaned.cells.join(", ")
        ));
    }
    if let Some(first) = unmatched.cells.first() {
        out.push(format!("{whole}: {}", unmatched_warning(unmatched.count, first, None)));
    }
    out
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
