#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_drawingml::layout::table::CellNeed;

/// The numbers a seed gives, each below the bound asked for.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % bound
    }
}

fn cell(row_span: usize) -> TableCell {
    TableCell {
        row_span: i64::try_from(row_span).unwrap(),
        grid_span: 1,
        text: None,
        fill: None,
        border_top: None,
        border_bottom: None,
        border_left: None,
        border_right: None,
        h_merge: false,
        v_merge: false,
        margin_left: None,
        margin_right: None,
        margin_top: None,
        margin_bottom: None,
        anchor: None,
    }
}

/// Over made-up tables with cells over several rows: the cells reached give the same rows
/// changed, from and to the same heights set by the same cells, as all of them do.
#[test]
fn the_cells_reached_are_all_that_a_changed_row_needs() {
    let mut numbers = Numbers(7);
    let (mut fewer, mut changes, mut handed_over, mut spanning) = (0, 0, 0, 0);
    for _ in 0..3000 {
        let (rows, columns) = (1 + numbers.below(9), 1 + numbers.below(4));
        let mut spans = || match numbers.below(4) {
            0 => 1 + numbers.below(4),
            _ => 1,
        };
        let table = Table {
            rows: (0..rows)
                .map(|_| ooxml_drawingml::tree::TableRow {
                    height: 20.0,
                    cells: (0..columns).map(|_| cell(spans())).collect(),
                })
                .collect(),
            ..Table::default()
        };
        let written = HashSet::from([(numbers.below(rows), numbers.below(columns))]);
        let reached = reached(&table, &written);
        let mut before = Vec::new();
        let mut after = Vec::new();
        for (r, row) in table.rows.iter().enumerate() {
            for (c, cell) in row.cells.iter().enumerate() {
                let need = |height: usize| CellNeed {
                    row: r,
                    column: c,
                    rows: usize::try_from(cell.row_span).unwrap(),
                    height: height as f64,
                    words: Vec::new(),
                };
                let height = numbers.below(90);
                before.push(need(height));
                let new = if written.contains(&(r, c)) {
                    numbers.below(90)
                } else {
                    height
                };
                after.push(need(new));
            }
        }
        let stated = vec![20.0; rows];
        let changed = |only: bool| -> Vec<(usize, [RowHeight; 2])> {
            let kept = |cells: &[CellNeed]| {
                let kept = cells.iter().filter(|c| !only || reached.contains(&(c.row, c.column)));
                TableNeeds {
                    cells: kept.cloned().collect(),
                }
                .heights(&stated)
            };
            let (was, now) = (kept(&before), kept(&after));
            let rows = now.iter().zip(&was).enumerate();
            let rows = rows.filter(|(_, (now, was))| now.height != was.height);
            rows.map(|(r, (now, was))| (r, [*was, *now])).collect()
        };
        assert_eq!(changed(true), changed(false), "{table:?} {written:?}");
        fewer += usize::from(reached.len() < rows * columns);
        changes += changed(false).len();
        for (_, [was, now]) in changed(false) {
            let by = |row: RowHeight| row.set_by.is_some_and(|at| written.contains(&at));
            handed_over += usize::from(now.height < was.height && by(was) && now.set_by.is_some() && !by(now));
        }
        let long = |at: &(usize, usize)| table.rows[at.0].cells[at.1].row_span > 1;
        spanning += usize::from(written.iter().any(long) && !changed(false).is_empty());
    }
    // among them: a written cell that set its row and then leaves it to another, and one that is
    // itself merged over rows
    assert!(fewer > 1000 && changes > 1000, "{fewer} {changes}");
    assert!(handed_over > 100 && spanning > 100, "{handed_over} {spanning}");
}
