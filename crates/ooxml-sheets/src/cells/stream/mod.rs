//! Owns: an area's cells read a row at a time ([`read_area_rows`]), for a reader that stops
//! as soon as it has the rows it needs (`xlsx_read`'s page, cut by its character budget).
//!
//! Must not: give a row other than the one [`read_area`] gives in its place.

use super::{blank, hidden_by, read_area, Pass, ReadSettings, SharedGroups, SheetFacts, TypedCell};
use crate::book::SheetEntry;
use crate::items::local;
use crate::store::{Item, SheetStore};
use crate::{Area, Cell, SheetsError, Workbook};

/// The rows of `area` that [`read_area`] then [`super::AreaCells::filled`] give, each handed to
/// `take` with the shared formula groups the pass has passed so far, until `take` returns
/// false.
///
/// A row is handed as soon as the pass is past it. That gives the row [`read_area`] gives
/// only when nothing the pass meets later lands in it, so a sheet whose pass over `area` is
/// not in order (a row's number not past the one before, a cell outside its own row, a
/// `cols` after the rows) is read whole with [`read_area`] first, and its rows handed then.
///
/// # Errors
/// The sheet's, the shared strings' or the styles' XML error.
pub fn read_area_rows(
    workbook: &Workbook,
    sheet: &SheetEntry,
    area: Area,
    settings: &ReadSettings,
    take: &mut dyn FnMut(Vec<TypedCell>, &SharedGroups) -> bool,
) -> Result<(), SheetsError> {
    let store = match sheet.part.as_deref().filter(|p| workbook.package().has_part(p)) {
        Some(part) => workbook.store(part)?,
        None => None,
    };
    let store = match store {
        Some(store) if in_order(&store, area)? => Some(store),
        _ => None,
    };
    let Some(store) = store else {
        let mut read = read_area(workbook, sheet, area, settings)?;
        let groups = std::mem::take(&mut read.groups);
        for row in read.filled() {
            if !take(row, &groups) {
                break;
            }
        }
        return Ok(());
    };
    let mut pass = Pass::new(workbook, sheet, settings)?;
    let mut rows = Rows::new(sheet, area);
    let mut stopped = false;
    store.items_from(0, true, &mut |item| match item {
        Item::Other(element) => {
            pass.note(element, &mut SheetFacts::default());
            true
        }
        Item::Row(view) => {
            if !rows.hand_before(view.entry.number(), &pass, take) {
                stopped = true;
                return false;
            }
            let current = &mut rows.current;
            let first = area.first.column;
            pass.row_within(view, area, &mut |cell| {
                let at = usize::try_from(cell.cell.column - first).ok();
                if let Some(slot) = at.and_then(|c| current.get_mut(c)) {
                    *slot = Some(cell);
                }
            })
        }
    })?;
    if !stopped {
        rows.hand_before(area.last.row.saturating_add(1), &pass, take);
    }
    Ok(())
}

/// Whether the pass [`read_area`] makes over `area` meets the rows in order: each row's
/// number past the one before, each cell in its own row, no `cols` after the first row, up
/// to the cell after the area's last row where that pass stops.
fn in_order(store: &SheetStore, area: Area) -> Result<bool, SheetsError> {
    let mut last: Option<u32> = None;
    let mut ordered = true;
    store.items_from(0, true, &mut |item| match item {
        Item::Other(element) => {
            ordered = last.is_none() || local(element) != "cols";
            ordered
        }
        Item::Row(view) => {
            let number = view.entry.number();
            if last.is_some_and(|before| before >= number) {
                ordered = false;
                return false;
            }
            last = Some(number);
            for node in view.cells().filter(|node| !node.off_grid()) {
                let row = node.row(view.entry);
                if row > area.last.row {
                    return false;
                }
                if row != number {
                    ordered = false;
                    return false;
                }
            }
            true
        }
    })?;
    Ok(ordered)
}

/// The area's rows as the pass gathers them: the row being gathered, and the next to hand.
struct Rows {
    area: Area,
    sheet: String,
    sheet_hidden: bool,
    /// The row `next` as gathered so far, a cell per column (`None`: none stored yet).
    current: Vec<Option<TypedCell>>,
    next: u32,
}

impl Rows {
    fn new(sheet: &SheetEntry, area: Area) -> Rows {
        let width = usize::try_from(area.last.column - area.first.column + 1).unwrap_or(0);
        Rows {
            area,
            sheet: sheet.written(),
            sheet_hidden: !sheet.visible(),
            current: vec![None; width],
            next: area.first.row,
        }
    }

    /// Every row of the area before `row` not handed yet, handed to `take`, filled as
    /// [`super::AreaCells::filled`] fills it; whether `take` wants more.
    fn hand_before(
        &mut self,
        row: u32,
        pass: &Pass<'_>,
        take: &mut dyn FnMut(Vec<TypedCell>, &SharedGroups) -> bool,
    ) -> bool {
        let end = row.min(self.area.last.row.saturating_add(1));
        while self.next < end {
            let number = self.next;
            let hidden_row = self.sheet_hidden || pass.hidden_rows.contains(&number);
            let width = self.current.len();
            let cells = std::mem::replace(&mut self.current, vec![None; width])
                .into_iter()
                .zip(self.area.first.column..)
                .map(|(cell, column)| {
                    cell.unwrap_or_else(|| {
                        let hidden = hidden_row || hidden_by(&pass.hidden_columns, column);
                        blank(&self.sheet, Cell { row: number, column }, hidden)
                    })
                })
                .collect();
            self.next += 1;
            if !take(cells, &pass.groups) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests;
