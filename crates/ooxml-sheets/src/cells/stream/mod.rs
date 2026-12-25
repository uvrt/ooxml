//! Owns: an area's cells read a row at a time ([`read_area_rows`]), for a reader that stops
//! as soon as it has the rows it needs (`xlsx_read`'s page, cut by its character budget).
//!
//! Must not: give a row other than the one [`read_area`] gives in its place.

mod sheet;
pub use sheet::{SheetPiece, SheetReader, TypedRow};

use super::{blank, hidden_by, read_area, Pass, ReadSettings, SharedGroups, SheetFacts, TypedCell};
use crate::book::SheetEntry;
use crate::store::Item;
use crate::{Area, Cell, SheetsError, Workbook};
use std::sync::Arc;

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
        Some(store) if store.in_order(area.last.row)? => Some(store),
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
    // The pass starts at the area's first row: the rows before it hold no cell of the area
    // (they are in order), and what a pass over them would keep is taken without passing
    // them: the root's other children before it noted, a shared formula group a cell
    // names found when it names it, and the blocks that go on into the area.
    let start = store.first_numbered(area.first.row);
    store.index_masters(start)?;
    let mut pass = Pass::new(workbook, sheet, settings)?;
    for (_, element) in store.others().iter().take_while(|(at, _)| *at < start) {
        pass.note(element, &mut SheetFacts::default());
    }
    if let Some(fills) = &mut pass.fills {
        store.blocks_into(area).into_iter().for_each(|block| fills.add(block));
    }
    pass.before = Some((Arc::clone(&store), start));
    let mut rows = Rows::new(sheet, area);
    let mut stopped = false;
    store.items_from(start, true, &mut |item| match item {
        Item::Other(element) => {
            pass.note(element, &mut SheetFacts::default());
            true
        }
        Item::Row(view) => {
            #[cfg(test)]
            tests::PASSED.with(|passed| passed.set(passed.get() + 1));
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
