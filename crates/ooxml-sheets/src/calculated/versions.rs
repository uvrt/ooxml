//! Owns: what the versions of one workbook keep of their calculations together
//! ([`Versions`]): within a limit and the session's budget, the versions read longest ago let
//! go first, each whole; and what a sheet's cells are found by ([`Index`]), for every version that
//! holds the same cells. And the workbook as opened, which its edits are told by.
//!
//! Must not: keep a version alive but the one the workbook was opened with, or hold a lock while a sheet is read.

use super::grid::{Grid, Index};
use super::{CalculateError, Values};
use crate::source::{KeptRows, SourceCache};
use crate::store::SheetStore;
use crate::Workbook;
use ooxml_base::held::{Charge, CALCULATED_VALUES};
use ooxml_base::{CacheBudget, Cancel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

/// The most bytes one workbook's versions keep of their calculations.
const LIMIT: usize = 128 << 20;

/// What one workbook's versions keep of their calculations. What is let go is made again by
/// the next read of the version, the same.
pub struct Versions {
    budget: Option<Arc<dyn CacheBudget>>,
    limit: usize,
    /// The versions that keep something, the one read last at the end.
    kept: Mutex<Vec<Weak<Values>>>,
    sheets: Mutex<Sheets>,
    opened: OnceLock<(Arc<Workbook>, KeptRows)>,
}

/// Each sheet read, as long as a version holds it, and what its cells are found by.
#[derive(Default)]
struct Sheets {
    read: Vec<(Weak<SheetStore>, Arc<Index>)>,
    room: Option<Room>,
}

impl Default for Versions {
    /// Within the limit alone, no session's budget.
    fn default() -> Versions {
        Versions {
            budget: None,
            limit: LIMIT,
            kept: Mutex::default(),
            sheets: Mutex::default(),
            opened: OnceLock::new(),
        }
    }
}

impl std::fmt::Debug for Versions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Versions")
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

impl Versions {
    /// Those of a workbook of a session with this `budget`.
    #[must_use]
    pub fn within(budget: Arc<dyn CacheBudget>) -> Versions {
        Versions {
            budget: Some(budget),
            ..Versions::default()
        }
    }

    /// These keeping `limit` bytes at most.
    #[must_use]
    pub fn at_most(self, limit: usize) -> Versions {
        Versions { limit, ..self }
    }

    /// Says that they are of `workbook` edited since it was opened, once: a saved value that an
    /// edit may have outdated is told from the others only then. `sources`: what its first
    /// version keeps, for the rows its edits begin from.
    pub fn opened_as(&self, workbook: &Arc<Workbook>, sources: &SourceCache) {
        let _ = self.opened.set((Arc::clone(workbook), sources.rows().clone()));
    }

    /// The workbook as opened, where it was said.
    pub(super) fn opened(&self) -> Option<&Arc<Workbook>> {
        self.opened.get().map(|(workbook, _)| workbook)
    }

    /// The store of the sheet `part` of the workbook as opened, which `edited` holds with other
    /// rows; `None` where there is none, or it cannot be read.
    pub(super) fn opened_store(&self, part: &str, edited: &Workbook) -> Option<Arc<SheetStore>> {
        let (opened, rows) = self.opened.get()?;
        let store = match rows.of(opened.package(), part) {
            Some(rows) => opened.store_before(part, edited, &rows),
            None => opened.store(part),
        };
        store.ok().flatten()
    }

    pub(super) fn room(&self) -> Room {
        Room {
            budget: self.budget.clone(),
            charge: Charge::new(&CALCULATED_VALUES, 0),
        }
    }

    /// `values` were read just now: they are kept as far as there is room, others let go for
    /// them first, the one read longest ago before the rest.
    pub(super) fn keep(&self, values: &Arc<Values>) {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|v| v.strong_count() > 0 && !std::ptr::eq(v.as_ptr(), Arc::as_ptr(values)));
        kept.push(Arc::downgrade(values));
        loop {
            let held: usize = kept.iter().filter_map(Weak::upgrade).map(|v| v.bytes()).sum();
            let sheets = self.sheets_kept();
            if sheets.is_some_and(|bytes| held + bytes <= self.limit) && values.reserve(self) {
                return;
            }
            if kept.len() == 1 {
                // the last one, too large with what its sheets' cells are found by
                *self.sheets() = Sheets::default();
            }
            let Some(oldest) = (!kept.is_empty()).then(|| kept.remove(0)) else {
                return;
            };
            if let Some(oldest) = oldest.upgrade() {
                oldest.let_go();
            }
        }
    }

    fn sheets(&self) -> MutexGuard<'_, Sheets> {
        self.sheets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The bytes of what the sheets' cells are found by, taken from the budget; `None` where it
    /// has no room for them.
    fn sheets_kept(&self) -> Option<usize> {
        let mut sheets = self.sheets();
        sheets.read.retain(|(store, _)| store.strong_count() > 0);
        let bytes = sheets.read.iter().map(|(_, index)| index.bytes()).sum();
        let taken = sheets.room.get_or_insert_with(|| self.room()).take(bytes);
        taken.then_some(bytes)
    }

    /// The cells of `store`, found as another version that holds them found them.
    pub(super) fn grid(&self, store: &Arc<SheetStore>, cancel: &dyn Cancel) -> Result<Grid, CalculateError> {
        let is_it = |(known, _): &&(Weak<SheetStore>, _)| std::ptr::eq(known.as_ptr(), Arc::as_ptr(store));
        let known = self
            .sheets()
            .read
            .iter()
            .find(is_it)
            .map(|(_, index)| Arc::clone(index));
        if let Some(index) = known {
            return Grid::with(store, index);
        }
        let grid = Grid::new(store, cancel)?;
        let read = (Arc::downgrade(store), Arc::clone(&grid.index));
        self.sheets().read.push(read);
        Ok(grid)
    }
}

/// Bytes taken of a session's budget, given back as it drops.
pub(super) struct Room {
    budget: Option<Arc<dyn CacheBudget>>,
    charge: Charge,
}

impl Room {
    /// Takes `bytes` in all, or what it took before where the budget has no more.
    pub(super) fn take(&mut self, bytes: usize) -> bool {
        let before = self.charge.bytes();
        if let Some(budget) = &self.budget {
            if bytes < before {
                budget.release(before - bytes);
            } else if !budget.reserve(bytes - before) {
                return false;
            }
        }
        self.charge.set(bytes);
        true
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        if let Some(budget) = &self.budget {
            budget.release(self.charge.bytes());
        }
    }
}
