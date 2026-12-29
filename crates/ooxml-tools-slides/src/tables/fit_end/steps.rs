//! Owns: how the rows of a table share its room ([`share`]), and how small its text has to be for them to fit
//! it ([`fit`]). Several tables count as one, side by side: their rows and their text size are the same.
//!
//! Must not: know where the room comes from, or write anything.

use crate::checks::row_heights;
use ooxml_drawingml::layout::table::TableNeeds;
use ooxml_slides_layout::fit::{Less, OneTable};

/// What text is made smaller by at a time, points.
const STEP: f64 = 0.5;
/// How far past its room a table may run and still fit it, EMU: a tenth of a point, by which an `end` read
/// from a reply can be short.
const TOLERANCE: i64 = 1270;

/// Each row's height, EMU, where the cells need `needs` and there is `room`: a row has at least its height in
/// `rows` (0: its text's); those that have none there share what is left, alike but for one whose text needs
/// more.
///
/// # Errors
/// The rows as low as their texts allow, where that is more than the room.
pub(super) fn share(needs: &TableNeeds, rows: &[Option<i64>], room: i64) -> Result<Vec<i64>, Vec<i64>> {
    let at = |level: i64| row_heights(needs, &rows.iter().map(|row| row.unwrap_or(level)).collect::<Vec<_>>());
    let lowest = at(0);
    if lowest.iter().sum::<i64>() > room + TOLERANCE {
        return Err(lowest);
    }
    // the highest level that fits: the higher it is, the taller the table
    let (mut fits, mut past) = (0, room.max(0) + 1);
    while past - fits > 1 {
        let level = fits + (past - fits) / 2;
        if at(level).iter().sum::<i64>() <= room {
            fits = level;
        } else {
            past = level;
        }
    }
    Ok(at(fits))
}

/// Tables made to fit their room.
pub(super) struct Found<'f> {
    /// Each with its text made smaller, and how; `None`: as it was.
    pub smaller: Vec<Option<(Less, OneTable<'f>)>>,
    /// Their rows' heights, EMU.
    pub heights: Vec<i64>,
    /// By how much they are too tall, EMU: their text is then as small as it may be.
    pub past: i64,
}

/// What the cells of `tables` need, as those of one table.
pub(super) fn needs<'t, 'f: 't>(tables: impl Iterator<Item = &'t OneTable<'f>>) -> TableNeeds {
    TableNeeds {
        cells: tables.flat_map(|table| table.fit.needs.cells.clone()).collect(),
    }
}

/// `tables` with their text as `less` says, their `rows` sharing the `room` (`None`: each its text's height).
fn tried<'f>(tables: &[OneTable<'f>], less: Vec<Option<Less>>, rows: &[Option<i64>], room: Option<i64>) -> Found<'f> {
    let smaller: Vec<Option<(Less, OneTable<'f>)>> = (tables.iter().zip(less))
        .map(|(table, less)| less.map(|less| (less, table.smaller(less))))
        .collect();
    let now = tables.iter().zip(&smaller);
    let needs = needs(now.map(|(table, smaller)| smaller.as_ref().map_or(table, |(_, smaller)| smaller)));
    let shared = share(&needs, rows, room.unwrap_or(0));
    let past = match (&shared, room) {
        (Err(lowest), Some(room)) => lowest.iter().sum::<i64>() - room,
        _ => 0,
    };
    Found {
        smaller,
        heights: shared.unwrap_or_else(|lowest| lowest),
        past,
    }
}

/// `tables`, their `rows` in the `room`, their text no smaller than `least`: as it is where that fits (of
/// several tables at the smallest of their sizes), else as many steps smaller as it takes, found by halving,
/// for a smaller text never needs more room; else as small as it may be.
pub(super) fn fit<'f>(tables: &[OneTable<'f>], rows: &[Option<i64>], room: Option<i64>, least: f64) -> Found<'f> {
    if room.is_none() {
        return tried(tables, vec![None; tables.len()], rows, room);
    }
    let sizes: Vec<Vec<(f64, usize)>> = tables.iter().map(OneTable::sizes).collect();
    // a table's size is that of most of its text; how much larger each is than the smallest
    let main = |sizes: &Vec<(f64, usize)>| sizes.iter().max_by_key(|size| size.1).map(|size| size.0);
    let smallest = sizes.iter().filter_map(main).fold(f64::INFINITY, f64::min);
    let larger: Vec<f64> = (sizes.iter())
        .map(|sizes| main(sizes).map_or(0.0, |size| size - smallest))
        .collect();
    let spare = sizes.iter().zip(&larger).flat_map(|(sizes, larger)| {
        let sizes = sizes.iter().map(|size| size.0).filter(move |size| *size >= least);
        sizes.map(move |size| size - larger - least)
    });
    let most = spare.reduce(f64::min).unwrap_or(0.0).max(0.0);
    // (step 1 keeps the sizes too, but gives a cell without text that of its row)
    let at = |step: usize| -> Vec<Option<Less>> {
        let by = (step.saturating_sub(1) as f64 * STEP).min(most);
        let less = larger.iter().map(|larger| Less { by: larger + by, least });
        less.map(|less| (step > 0 || less.by > 0.0).then_some(less)).collect()
    };
    let last = 1 + (most / STEP - 1e-9).ceil().max(0.0) as usize;
    let mut found = tried(tables, at(0), rows, room);
    let (mut past, mut fits) = (0, if found.past == 0 { 1 } else { last + 1 });
    while fits - past > 1 {
        let middle = past + (fits - past) / 2;
        let next = tried(tables, at(middle), rows, room);
        if next.past == 0 {
            (fits, found) = (middle, next);
        } else {
            past = middle;
            // (where none fits, the last one tried is the last step)
            if found.past > 0 {
                found = next;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_drawingml::layout::table::CellNeed;

    const PT: f64 = 12_700.0;

    /// What `share` makes, points to a tenth, of cells that need so much (row, rows it spans, height), rows
    /// that have so much or share, and so much room.
    fn shared(cells: &[(usize, usize, f64)], rows: &[Option<f64>], room: f64) -> Result<Vec<f64>, Vec<f64>> {
        let cell = |&(row, rows, height): &(usize, usize, f64)| CellNeed {
            row,
            column: 0,
            rows,
            height: height * PT,
            words: Vec::new(),
        };
        let needs = TableNeeds {
            cells: cells.iter().map(cell).collect(),
        };
        let rows: Vec<Option<i64>> = rows.iter().map(|row| row.map(|h| (h * PT) as i64)).collect();
        let points = |heights: Vec<i64>| heights.iter().map(|h| (*h as f64 / PT * 10.0).round() / 10.0).collect();
        share(&needs, &rows, (room * PT) as i64).map(points).map_err(points)
    }

    #[test]
    fn rows_are_alike_but_for_one_whose_text_needs_more() {
        let texts = [(0, 1, 21.6), (1, 1, 64.8), (2, 1, 21.6), (3, 1, 50.4)];
        let header = [Some(0.0), None, None, None];
        assert_eq!(shared(&texts, &header, 198.2), Ok(vec![21.6, 64.8, 55.9, 55.9]));
        assert_eq!(shared(&texts, &header, 321.6), Ok(vec![21.6, 100.0, 100.0, 100.0]));
        // without a header it takes part; a row that keeps its height does not
        assert_eq!(shared(&texts, &[None; 4], 200.0), Ok(vec![42.4, 64.8, 42.4, 50.4]));
        let kept = [Some(30.0), Some(20.0), None, None];
        assert_eq!(shared(&texts, &kept, 214.8), Ok(vec![30.0, 64.8, 60.0, 60.0]));
        // what does not fit is as low as its texts allow; a tenth of a point is none
        assert_eq!(shared(&texts, &header, 158.0), Err(vec![21.6, 64.8, 21.6, 50.4]));
        assert!(shared(&texts, &header, 158.32).is_ok());
    }

    #[test]
    fn a_cell_over_several_rows_takes_what_they_have_together() {
        // rows 1 and 2 hold a text of 100 pt beside texts of 21.6
        let texts = [(0, 1, 21.6), (1, 2, 100.0), (1, 1, 21.6), (2, 1, 21.6), (3, 1, 21.6)];
        let header = [Some(0.0), None, None, None];
        assert_eq!(shared(&texts, &header, 201.6), Ok(vec![21.6, 60.0, 60.0, 60.0]));
        // with less room the last row it is in takes what is missing
        assert_eq!(shared(&texts, &header, 161.6), Ok(vec![21.6, 40.0, 60.0, 40.0]));
        assert_eq!(shared(&texts, &header, 140.0), Err(vec![21.6, 21.6, 78.4, 21.6]));
    }
}
