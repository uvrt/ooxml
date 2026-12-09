//! Owns: the application's write policies resolved against one version of a workbook
//! ([`Allowed`]), as xlsx-agent 0.1.43's `edit/policy.py` resolves them: by sheet part, the
//! areas each policy lets be written -- its cells and ranges on their sheets, and each table's
//! data cells by column on every sheet it spans, with the rows of its capacity a new row by
//! key may take -- and whether a cell may be written ([`Allowed::allows`]: every policy must
//! let it), with 0.1's refusals word for word (`bad_policy`, naming the entry) for a sheet,
//! table or column the workbook does not have.
//!
//! Must not: write a cell, or check a policy's form (the tools' configuration does).

use crate::address::{parse_address, Address, SheetRef, TableAddress};
use crate::book::pick_sheet;
use crate::cells::ReadSettings;
use crate::config::{ConfigError, WritePolicy};
use crate::source::{Region, Regions, SourceCache};
use crate::{Area, Cell, SheetsError, Workbook};
use std::borrow::Cow;
use std::collections::HashMap;

/// Why policies could not be resolved against a workbook.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PolicyError {
    /// A policy names what the workbook does not have (`bad_policy`).
    #[error(transparent)]
    Refused(#[from] ConfigError),
    /// The workbook's parts could not be read.
    #[error("{0}")]
    Unreadable(String),
}

impl From<SheetsError> for PolicyError {
    fn from(error: SheetsError) -> Self {
        PolicyError::Unreadable(error.to_string())
    }
}

fn refused(path: &str, message: impl AsRef<str>, valid_options: Vec<String>) -> PolicyError {
    PolicyError::Refused(ConfigError {
        code: "bad_policy".to_owned(),
        path: path.to_owned(),
        message: format!("write policy {path}: {}", message.as_ref()),
        valid_options: valid_options.into_iter().take(50).collect(),
    })
}

/// A workbook's policies resolved against it as it is now: by sheet part, the areas each
/// lets be written.
#[derive(Debug, Clone, PartialEq)]
pub struct Allowed {
    /// Each policy's areas, by sheet part.
    areas: Vec<HashMap<String, Vec<Area>>>,
    /// Every policy lets a formula be written.
    pub formulas: bool,
    /// Every policy lets a cell holding a formula be written over.
    pub replace_formulas: bool,
}

impl Allowed {
    /// `policies` resolved against `workbook` and its `regions`: a table, declared table,
    /// defined name or detected region named, its cells read through `cache` (this
    /// version's) with `settings`.
    ///
    /// # Errors
    /// [`PolicyError::Refused`] for the first entry naming a sheet, table or column the
    /// workbook does not have, or asking new rows of a table that cannot take them.
    pub fn resolve(
        workbook: &Workbook,
        (regions, cache, settings): (&Regions, &SourceCache, &ReadSettings),
        policies: &[WritePolicy],
    ) -> Result<Allowed, PolicyError> {
        let book = Book {
            workbook,
            regions,
            cache,
            settings,
        };
        Ok(Allowed {
            areas: policies.iter().map(|p| areas(&book, p)).collect::<Result<_, _>>()?,
            formulas: policies.iter().all(|p| p.formulas),
            replace_formulas: policies.iter().all(|p| p.replace_formulas),
        })
    }

    /// Whether every policy lets the sheet part `part` be written whole (one of its areas is
    /// the whole grid): what a sheet's deletion, rename, clear or hiding asks (0.1's `_whole`).
    #[must_use]
    pub fn covers(&self, part: &str) -> bool {
        let every = Area {
            first: Cell { row: 1, column: 1 },
            last: Cell {
                row: crate::MAX_ROW,
                column: crate::MAX_COLUMN,
            },
        };
        self.areas
            .iter()
            .all(|areas| areas.get(part).is_some_and(|a| a.contains(&every)))
    }

    /// Whether every policy lets every cell of `area` of the sheet part `part` be written: one
    /// of its areas holds the whole area, or (for an area of at most 100,000 cells) each cell
    /// is held (0.1's `format._covered`).
    #[must_use]
    pub fn allows_area(&self, part: &str, area: Area) -> bool {
        self.areas.iter().all(|areas| {
            let held = areas.get(part).map_or(&[][..], Vec::as_slice);
            if held.iter().any(|a| a.contains(area.first) && a.contains(area.last)) {
                return true;
            }
            if u64::from(area.rows()) * u64::from(area.columns()) > 100_000 {
                return false;
            }
            area.cells().all(|cell| held.iter().any(|a| a.contains(cell)))
        })
    }

    /// Whether every policy lets `cell` of the sheet part `part` be written.
    #[must_use]
    pub fn allows(&self, part: &str, cell: Cell) -> bool {
        self.areas.iter().all(|areas| {
            areas
                .get(part)
                .is_some_and(|a| a.iter().any(|area| area.contains(cell)))
        })
    }
}

/// The workbook version policies are resolved against.
struct Book<'a> {
    workbook: &'a Workbook,
    regions: &'a Regions,
    cache: &'a SourceCache,
    settings: &'a ReadSettings,
}

/// The areas `policy` lets be written, by sheet part.
fn areas(book: &Book<'_>, policy: &WritePolicy) -> Result<HashMap<String, Vec<Area>>, PolicyError> {
    let (workbook, regions) = (book.workbook, book.regions);
    let mut out: HashMap<String, Vec<Area>> = HashMap::new();
    for (n, text) in policy.cells.iter().enumerate() {
        let (part, area) = cell_area(workbook, regions, text, &format!("cells[{n}]"))?;
        out.entry(part).or_default().push(area);
    }
    for (n, entry) in policy.tables.iter().enumerate() {
        let path = format!("tables[{n}]");
        let region = table(book, &entry.table, &path)?;
        let region: &Region = &region;
        let derived = |index: usize| region.derived.get(index).cloned().flatten();
        let columns: Vec<String> = match &entry.columns {
            Some(columns) => columns.clone(),
            None => (0..region.columns.len())
                .filter(|i| derived(*i).is_none())
                .filter_map(|i| region.columns.get(i).cloned())
                .collect(),
        };
        let mut own: Vec<usize> = Vec::new();
        for (m, column) in columns.iter().enumerate() {
            let at = format!("{path}.columns[{m}]");
            let Ok(index) = region.column_index(column) else {
                return Err(refused(
                    &at,
                    format!("{} has no column {}", entry.table, ooxml_base::pyfmt::repr_str(column)),
                    region.columns.clone(),
                ));
            };
            if let Some(source) = derived(index) {
                let (column, quoted) = (
                    ooxml_base::pyfmt::repr_str(column),
                    ooxml_base::pyfmt::repr_str(&source),
                );
                return Err(refused(
                    &at,
                    format!("{column} is read from column {quoted} by the table's own rules, and is never written: name {quoted}"),
                    vec![source],
                ));
            }
            own.push(index);
        }
        if let Some(data) = region.data() {
            for index in &own {
                let at = region.area.first.column + u32::try_from(*index).unwrap_or(0);
                let cells = Area {
                    first: Cell {
                        row: data.first.row,
                        column: at,
                    },
                    last: Cell {
                        row: data.last.row,
                        column: at,
                    },
                };
                for (sheet, area) in located(region, cells) {
                    out.entry(part_of(workbook, &sheet)).or_default().push(area);
                }
            }
        }
        if entry.new_rows {
            new_rows(workbook, region, &entry.table, &path, &own, &mut out)?;
        }
    }
    Ok(out)
}

/// A policy's cell or range `text` (at `path`) as its sheet's part and area.
fn cell_area(workbook: &Workbook, regions: &Regions, text: &str, path: &str) -> Result<(String, Area), PolicyError> {
    let Ok(Address::Range(address)) = parse_address(text) else {
        return Err(refused(path, "names no sheet of the workbook", Vec::new()));
    };
    let shown = crate::declare::shown_sheets(workbook, regions);
    let index = match address.sheet() {
        SheetRef::Name(name) => {
            let names: Vec<&str> = shown.iter().map(|s| s.name.as_str()).collect();
            match pick_sheet(&names, name).as_slice() {
                [one] => Some(*one),
                _ => None,
            }
        }
        SheetRef::Id(id) => shown.iter().position(|s| s.id == Some(i64::from(*id))),
    };
    let Some(sheet) = index.and_then(|i| shown.get(i)) else {
        return Err(refused(path, "names no sheet of the workbook", Vec::new()));
    };
    let Some(part) = &sheet.part else {
        return Err(refused(path, "names a sheet that holds no cells", Vec::new()));
    };
    Ok((part.clone(), address.area()))
}

/// The table, declared table, defined name or region `name` names; `bad_policy` when there
/// is none.
fn table<'r>(book: &Book<'r>, name: &str, path: &str) -> Result<Cow<'r, Region>, PolicyError> {
    let no_table = || {
        refused(
            &format!("{path}.table"),
            format!("{name} is no table, name or region of the workbook"),
            book.regions.known_names(book.workbook).unwrap_or_default(),
        )
    };
    let address = TableAddress::parse(name).map_err(|_| no_table())?;
    book.regions
        .find(book.workbook, &address, book.cache, book.settings)
        .map_err(|_| no_table())
}

/// The rows of `region`'s capacity below its data rows, in its key column and `own` columns.
fn new_rows(
    workbook: &Workbook,
    region: &Region,
    name: &str,
    path: &str,
    own: &[usize],
    out: &mut HashMap<String, Vec<Area>>,
) -> Result<(), PolicyError> {
    let at = format!("{path}.new_rows");
    if region.capacity.is_none() {
        return Err(refused(
            &at,
            format!("{name} has no capacity to take new rows: declare one (capacity)"),
            Vec::new(),
        ));
    }
    let Some(key) = region.key.as_deref() else {
        return Err(refused(
            &at,
            format!("{name} has no key column: new rows are written by key"),
            Vec::new(),
        ));
    };
    let key = region
        .column_index(key)
        .map_err(|e| PolicyError::Unreadable(e.message))?;
    let Some(room) = region.capacity_rows() else {
        return Ok(());
    };
    if room.last >= room.end {
        return Ok(());
    }
    let mut wanted: Vec<usize> = own.to_vec();
    wanted.push(key);
    wanted.sort_unstable();
    wanted.dedup();
    let part = part_of(workbook, &room.sheet);
    for index in wanted {
        let Some(column) = room.columns.get(index).copied() else {
            continue;
        };
        out.entry(part.clone()).or_default().push(Area {
            first: Cell {
                row: room.last + 1,
                column,
            },
            last: Cell { row: room.end, column },
        });
    }
    Ok(())
}

/// Cells of `region`'s own rectangle as the sheets' (name, area).
fn located(region: &Region, area: Area) -> Vec<(String, Area)> {
    match &region.span {
        None => vec![(region.sheet.clone(), area)],
        Some(span) => span
            .located(area)
            .into_iter()
            .map(|(sheet, area)| (sheet.to_owned(), area))
            .collect(),
    }
}

/// The part of the sheet called `name` (a table's sheet always holds cells).
fn part_of(workbook: &Workbook, name: &str) -> String {
    workbook
        .sheets()
        .iter()
        .find(|s| s.name == name)
        .and_then(|s| s.part.clone())
        .unwrap_or_default()
}
