//! Owns: the facts of the sheets an edit wrote, carried from the version it was worked out on
//! to the package it made ([`CarriedFacts`]), so that the next version's reads (the next
//! edit's plan among them) do not pass over every row of a sheet again for what the cells
//! written could change; and, the same way, the writer's layout of each such sheet
//! ([`SheetLayout`]: its rows by number, the area its cells take), so that the next edit's
//! writer neither indexes nor measures every row.
//!
//! **The invariant.** A version's [`SourceCache`] holds facts of that version's package
//! only, each equal to what a whole pass over it finds ([`SourceCache::facts`]). A carry
//! keeps it: the facts are those the edit's version held (so equal to a pass over it), taken
//! on by the plain writes the writer logged ([`crate::write::SheetWrites`],
//! [`SheetFacts::after`]), and kept by the next version only when its package is the one
//! the edit made, part for part ([`SourceCache::take_carried`]). A layout is the writer's own
//! as it finished the sheet, for that sheet's root by identity, and it is given to a writer
//! only for that root ([`crate::WorkbookWriter::with_layouts`]). The shared-string index
//! the writer left ([`SharedStrings`]) is carried alike, for the table's root by identity,
//! and taken by one writer only ([`SourceCache::take_strings`]: the writer adds to it), any
//! other writer of the version indexing the table afresh. The formulas that refer to cells by
//! address are carried alike ([`AddressFormulas`]): a sheet's as they were where its root is
//! the same, a written sheet's taking on its plain writes. The facts of a sheet whose part is the
//! same are the version's before it ([`ReadFacts`]). Nothing else
//! carries anything: a version made any other way (a sheet moved or deleted, a merge, an undo,
//! a format) reads what it is asked for of the sheets it changed.
//!
//! Must not: read a row, or keep facts for a package other than the one they were made for.

use super::{AddressFormulas, KeptFacts, KeptRows, SourceCache};
use crate::book::{SharedStrings as Strings, Workbook};
use crate::cells::SheetFacts;
use crate::write::{BookWrites, SharedStrings, SheetLayout};
use crate::Area;
use ooxml_base::held::{Charge, SHEET_FACTS};
use ooxml_opc::{Package, PartIdentity};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The facts of the sheets an edit wrote, by part, valid for the package it made only.
#[derive(Debug, Clone)]
pub struct CarriedFacts {
    package: Package,
    sheets: Vec<(String, Arc<SheetFacts>)>,
    layouts: Vec<Arc<SheetLayout>>,
    strings: Option<SharedStrings>,
    formulas: Vec<(String, Arc<AddressFormulas>)>,
    /// The array blocks of the sheets written whose other facts were not held.
    arrays: Vec<(String, Arc<[Area]>)>,
}

/// The facts a version found of its sheets, for the versions made from it: true of a sheet
/// whose part is the same in a version whose shared strings begin with this one's
/// ([`SourceCache::keeping`]). Nothing else is in a pass over a sheet for its facts.
#[derive(Debug, Clone, Default)]
pub struct ReadFacts {
    sheets: HashMap<String, (PartIdentity, Arc<KeptFacts>)>,
    strings: Option<Arc<Table>>,
    /// The rows kept of the workbook's sheets, which every version adds to.
    rows: KeptRows,
}

/// The shared strings facts were found with, charged with them.
#[derive(Debug)]
struct Table {
    strings: Arc<Strings>,
    _charge: Charge,
}

impl Table {
    fn of(strings: &Arc<Strings>) -> Table {
        let bytes = strings.items().map(|text| size_of::<String>() + text.len()).sum();
        Table {
            strings: Arc::clone(strings),
            _charge: Charge::new(&SHEET_FACTS, bytes),
        }
    }
}

impl CarriedFacts {
    /// The parts whose facts are carried.
    pub fn parts(&self) -> impl Iterator<Item = &str> {
        self.sheets.iter().map(|(part, _)| part.as_str())
    }

    /// The parts whose layouts are carried.
    pub fn layout_parts(&self) -> impl Iterator<Item = &str> {
        self.layouts.iter().map(|l| l.part())
    }

    /// The parts whose formulas that refer to cells by address are carried.
    pub fn formula_parts(&self) -> impl Iterator<Item = &str> {
        self.formulas.iter().map(|(part, _)| part.as_str())
    }

    /// The parts whose array blocks alone are carried.
    pub fn array_parts(&self) -> impl Iterator<Item = &str> {
        self.arrays.iter().map(|(part, _)| part.as_str())
    }

    /// Whether the shared-string index is carried.
    pub fn carries_strings(&self) -> bool {
        self.strings.is_some()
    }
}

impl SourceCache {
    /// What this version, which holds `workbook`, found of its sheets or was given to keep.
    #[must_use]
    pub fn read_facts(&self, workbook: &Workbook) -> ReadFacts {
        // without its strings read, which are not read for this, only what it was given
        let Some(strings) = workbook.strings_read() else {
            return self.given();
        };
        self.settle(workbook, &strings);
        let held = self.sheets.lock().unwrap_or_else(PoisonError::into_inner);
        let sheets: HashMap<_, _> = held
            .iter()
            .filter_map(|(part, kept)| {
                let content = workbook.package().part(part)?.identity();
                Some((part.clone(), (content, Arc::clone(kept))))
            })
            .collect();
        let strings = (!sheets.is_empty()).then(|| Arc::new(Table::of(&strings)));
        let rows = self.rows.clone();
        ReadFacts { sheets, strings, rows }
    }

    /// An empty cache but for what another version `read`, kept where it is true of this
    /// cache's own once its shared strings are read.
    #[must_use]
    pub fn keeping(read: ReadFacts) -> SourceCache {
        SourceCache {
            rows: read.rows.clone(),
            before: Mutex::new(read),
            ..SourceCache::default()
        }
    }

    /// What it was given of another version and has not settled yet.
    #[must_use]
    pub fn given(&self) -> ReadFacts {
        ReadFacts {
            rows: self.rows.clone(),
            ..self.before().clone()
        }
    }

    fn before(&self) -> MutexGuard<'_, ReadFacts> {
        self.before.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps the facts it was given of the sheets that are the same in this version's
    /// `workbook`, where its shared `strings` begin with those they were found with; lets the
    /// others go.
    pub(super) fn settle(&self, workbook: &Workbook, strings: &Strings) {
        let given = std::mem::take(&mut *self.before());
        let Some(table) = given.strings else { return };
        if table.strings.len() > strings.len() || !table.strings.items().eq(strings.items().take(table.strings.len())) {
            return;
        }
        // a string added gives a cell that named none a value
        let same = table.strings.len() == strings.len();
        let unchanged = |part: &str, content: &PartIdentity| {
            let own = workbook.package().part(part);
            own.is_some_and(|own| own.identity() == *content)
        };
        let whole = given
            .sheets
            .into_iter()
            .filter(|(part, (content, kept))| unchanged(part, content) && (same || !kept.facts.strings_missing));
        let mut held = self.sheets.lock().unwrap_or_else(PoisonError::into_inner);
        for (part, (_, kept)) in whole {
            held.entry(part).or_insert(kept);
        }
    }

    /// The facts this version holds of each sheet `writes` wrote, carried to `package`, the
    /// package the writes made from this version's. A sheet whose facts this version does
    /// not hold, or that only a whole pass can tell ([`SheetFacts::after`]), carries none.
    #[must_use]
    pub fn carried(&self, writes: BookWrites, package: &Package) -> CarriedFacts {
        let sheets = writes
            .sheets
            .iter()
            .filter_map(|written| {
                let before = self.facts_held(&written.part)?;
                // the root's children other than `sheetData`: a held sheet's without its rows
                let root = crate::store::rows::outline_root(package, &written.part)?;
                let after = before.after(written, &root)?;
                Some((written.part.clone(), Arc::new(after)))
            })
            .collect();
        let layouts = writes
            .sheets
            .iter()
            .filter_map(|written| {
                let layout = written.layout.as_ref()?;
                let tree = package.tree(&written.part).ok()??;
                layout.is_for(&written.part, tree.root()).then(|| Arc::clone(layout))
            })
            .collect();
        let formulas = self
            .formulas_held()
            .into_iter()
            .filter_map(|(part, held)| match writes.sheets.iter().find(|w| w.part == part) {
                Some(written) => {
                    let layout = written.layout.as_ref()?;
                    let tree = package.tree(&part).ok()??;
                    if !layout.is_for(&part, tree.root()) {
                        return None;
                    }
                    Some((part, Arc::new(held.after(written, layout)?)))
                }
                None => {
                    let tree = package.tree(&part).ok()??;
                    held.is_for(tree.root()).then_some((part, held))
                }
            })
            .collect();
        // a sheet's array blocks without its other facts: as they were, where no write named a
        // cell of one (a write never makes one)
        let arrays = writes
            .sheets
            .iter()
            .filter_map(|written| {
                let held = self.arrays_kept(&written.part)?;
                let cells = written.cells.as_ref()?;
                let untouched = !cells.iter().any(|(cell, _)| held.iter().any(|a| a.contains(*cell)));
                untouched.then(|| (written.part.clone(), held))
            })
            .collect();
        CarriedFacts {
            package: package.clone(),
            arrays,
            sheets,
            layouts,
            strings: writes.strings.filter(|s| s.is_for(package)),
            formulas,
        }
    }

    /// Keep the facts `carried` holds, where they were made for `package` (this cache's
    /// version's, part for part); whether they were kept.
    pub fn take_carried(&self, package: &Package, carried: CarriedFacts) -> bool {
        if !carried.package.same_parts(package) {
            return false;
        }
        let mut held = self.sheets.lock().unwrap_or_else(PoisonError::into_inner);
        for (part, facts) in carried.sheets {
            held.entry(part).or_insert_with(|| Arc::new(KeptFacts::new(facts)));
        }
        let mut layouts = self.layouts.lock().unwrap_or_else(PoisonError::into_inner);
        for layout in carried.layouts {
            layouts.entry(layout.part().to_owned()).or_insert(layout);
        }
        drop(layouts);
        let mut formulas = self.formulas.lock().unwrap_or_else(PoisonError::into_inner);
        for (part, held) in carried.formulas {
            formulas.entry(part).or_insert(held);
        }
        drop(formulas);
        let mut arrays = self.arrays.lock().unwrap_or_else(PoisonError::into_inner);
        for (part, held) in carried.arrays {
            arrays.entry(part).or_insert(held);
        }
        drop(arrays);
        let mut strings = self.strings.lock().unwrap_or_else(PoisonError::into_inner);
        if strings.is_none() {
            *strings = carried.strings;
        }
        true
    }

    /// The shared-string index carried to this version, left in place (tests).
    #[cfg(test)]
    pub(crate) fn strings_held(&self) -> Option<SharedStrings> {
        self.strings.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The shared-string index carried to this version, taken: the writer that takes it adds
    /// to it, so the next takes none and indexes the table afresh.
    #[must_use]
    pub fn take_strings(&self) -> Option<SharedStrings> {
        self.strings.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// The writer's layouts carried to this version, for its writer
    /// ([`crate::WorkbookWriter::with_layouts`]).
    #[must_use]
    pub fn layouts(&self) -> Vec<Arc<SheetLayout>> {
        self.layouts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }

    /// The writer's layout of the sheet `part` carried to this version.
    #[must_use]
    pub fn layout(&self, part: &str) -> Option<Arc<SheetLayout>> {
        self.layouts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(part)
            .cloned()
    }

    /// The facts of the sheet `part` this version holds, without reading them.
    #[must_use]
    pub fn facts_held(&self, part: &str) -> Option<Arc<SheetFacts>> {
        self.sheets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(part)
            .map(|kept| Arc::clone(&kept.facts))
    }
}
