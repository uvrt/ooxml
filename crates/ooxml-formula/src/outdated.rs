//! Owns: whether what a formula cell comes to may be another than before some of the host's
//! cells changed ([`Outdated`]): whether one of the cells it refers to did, or one of those
//! behind them. The references of a formula say it, not its calculation, so it is known of a
//! formula that cannot be calculated too, and nothing is asked of those nobody asks about.
//!
//! It errs on the side of changed: a reference that cannot be placed, one a formula works out
//! (`INDIRECT`), a circle and the end of what may be read count as one.
//!
//! Must not: calculate, or recurse.

use crate::evaluate::Stopped;
use crate::parse::{area, Formula, Node};
use crate::value::{Area, Cell};
use foldhash::fast::RandomState;
use ooxml_base::Cancel;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// How many cells are passed between two looks at the cancellation.
const CANCEL_EVERY: u64 = 1024;
/// How many formulas one word of [`Known`] holds.
const A_WORD: u64 = 32;

/// How many names, one behind another, are followed for one formula.
const MOST_NAMES: usize = 64;

/// What a defined name or a structured reference stands for.
#[derive(Debug, Clone)]
pub enum Refers {
    /// No cell of the host's: another workbook's name, a part of the formula itself.
    Nowhere,
    /// These cells, as before.
    Cells(Area),
    /// What this formula, the same as before, refers to from the cell that names it.
    Formula(Arc<Formula>),
    /// Not known, or another thing than before.
    Unknown,
}

/// A host's cells as they are now, and which of them changed.
pub trait Changes {
    /// Whether a cell of `area` holds another value or formula than before, or none any more;
    /// so too where the host does not tell.
    fn changed(&self, area: &Area) -> bool;

    /// Whether a row of `area` was hidden or shown since.
    fn hidden(&self, area: &Area) -> bool;

    /// The formula of the cell `at`; `None` where it cannot be read.
    fn formula(&self, at: Cell) -> Option<Arc<Formula>>;

    /// The first stored cell of `area` after `after` (from its start for `None`), row by row,
    /// with the host's number for its formula where it holds one.
    ///
    /// # Errors
    /// [`Stopped::Cancelled`].
    fn next(&self, area: &Area, after: Option<Cell>) -> Result<Option<(Cell, Option<u64>)>, Stopped>;

    /// The cells whose formulas fill cells of `area` beside their own.
    fn filling(&self, area: &Area) -> Vec<Cell>;

    /// The sheets a reference's prefix names, as written without its `!`: none for another
    /// workbook's; `None` where they are not known, or others than before.
    fn sheets(&self, prefix: &str) -> Option<Range<u32>>;

    /// What a defined name or a structured reference stands for in a formula at `at`.
    fn named(&self, text: &str, at: Cell) -> Refers;
}

/// What is known of a formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Known {
    Not,
    /// Nothing behind it changed.
    Same,
    Changed,
    /// It is being looked into.
    Open,
}

impl Known {
    fn bits(self) -> u64 {
        match self {
            Known::Not => 0,
            Known::Same => 1,
            Known::Changed => 2,
            Known::Open => 3,
        }
    }
}

/// A formula looked into: the cells it refers to, and how far they were.
struct Looked {
    number: u64,
    areas: Vec<Area>,
    seen: Option<Cell>,
}

/// What a formula goes on with.
enum Next {
    /// Nothing behind it changed.
    Same,
    Changed,
    /// This formula first.
    Into(Cell, u64),
}

/// What was found of a host's formulas, kept between the questions of one version of its cells.
#[derive(Debug, Default)]
pub struct Outdated {
    /// Two bits a formula, by its number.
    known: HashMap<u64, u64, RandomState>,
    /// How far down the ranges read hold nothing that changed, by first cell and last column.
    same: HashMap<(Cell, u32), u32, RandomState>,
}

impl Outdated {
    /// The bytes it takes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.known.capacity() * (size_of::<(u64, u64)>() + 1)
            + self.same.capacity() * (size_of::<((Cell, u32), u32)>() + 1)
    }

    fn get(&self, number: u64) -> Known {
        let word = self.known.get(&(number / A_WORD)).copied().unwrap_or_default();
        match word >> (number % A_WORD * 2) & 3 {
            1 => Known::Same,
            2 => Known::Changed,
            3 => Known::Open,
            _ => Known::Not,
        }
    }

    fn set(&mut self, number: u64, known: Known) {
        let (word, at) = (self.known.entry(number / A_WORD).or_default(), number % A_WORD * 2);
        *word = *word & !(3 << at) | known.bits() << at;
    }

    /// Whether what the formula `number` in the cell `at` comes to may be another than before;
    /// `most` is how many cells may still be passed, and is lowered by those that are.
    ///
    /// # Errors
    /// [`Stopped::Cancelled`].
    pub fn is(
        &mut self,
        host: &(impl Changes + ?Sized),
        (at, number): (Cell, u64),
        cancel: &dyn Cancel,
        most: &mut u64,
    ) -> Result<bool, Stopped> {
        let mut open = Vec::new();
        let found = self.look(host, (at, number), cancel, most, &mut open);
        // all that is open rests on the one that changed; where it ended before, none is known
        let known = match found {
            Ok(Some(true)) => Known::Changed,
            _ => Known::Not,
        };
        for formula in open {
            self.set(formula.number, known);
        }
        Ok(found?.unwrap_or(true))
    }

    /// [`Outdated::is`]; `None` where `most` came first. What it leaves in `open` is not settled.
    fn look(
        &mut self,
        host: &(impl Changes + ?Sized),
        (at, number): (Cell, u64),
        cancel: &dyn Cancel,
        most: &mut u64,
        open: &mut Vec<Looked>,
    ) -> Result<Option<bool>, Stopped> {
        let mut into = Some((at, number));
        loop {
            if let Some((at, number)) = into.take() {
                match self.get(number) {
                    Known::Changed | Known::Open => return Ok(Some(true)),
                    Known::Same => {}
                    Known::Not => {
                        self.set(number, Known::Open);
                        let areas = areas(host, at);
                        let changed = areas.is_none();
                        open.push(Looked {
                            number,
                            areas: areas.unwrap_or_default(),
                            seen: None,
                        });
                        if changed {
                            return Ok(Some(true));
                        }
                    }
                }
            }
            let Some(formula) = open.last_mut() else {
                return Ok(Some(false));
            };
            match self.go_on(host, formula, cancel, most)? {
                None => return Ok(None),
                Some(Next::Changed) => return Ok(Some(true)),
                Some(Next::Into(at, number)) => into = Some((at, number)),
                Some(Next::Same) => {
                    if let Some(formula) = open.pop() {
                        self.set(formula.number, Known::Same);
                    }
                }
            }
        }
    }

    /// The cells `formula` refers to passed on, to the first formula not known yet.
    fn go_on(
        &mut self,
        host: &(impl Changes + ?Sized),
        formula: &mut Looked,
        cancel: &dyn Cancel,
        most: &mut u64,
    ) -> Result<Option<Next>, Stopped> {
        while let Some(area) = formula.areas.last().copied() {
            let name = (area.first, area.last.column);
            let known = self.same.get(&name).copied().unwrap_or_default();
            if known < area.last.row {
                let from = (known >= area.first.row).then_some(Cell {
                    row: known,
                    ..area.last
                });
                let mut seen = formula.seen.max(from);
                while let Some((cell, number)) = host.next(&area, seen)? {
                    if *most == 0 {
                        return Ok(None);
                    }
                    *most -= 1;
                    if most.is_multiple_of(CANCEL_EVERY) && cancel.is_cancelled() {
                        return Err(Stopped::Cancelled);
                    }
                    match number.map_or(Known::Same, |number| self.get(number)) {
                        Known::Same => seen = Some(cell),
                        Known::Changed | Known::Open => return Ok(Some(Next::Changed)),
                        Known::Not => {
                            formula.seen = seen;
                            return Ok(number.map(|number| Next::Into(cell, number)));
                        }
                    }
                }
                // one cell is found as fast as it is known
                if area.first != area.last {
                    self.same.insert(name, area.last.row);
                }
            }
            formula.areas.pop();
            formula.seen = None;
        }
        Ok(Some(Next::Same))
    }
}

/// The cells the formula at `at` rests on; `None` where it, or one of them, changed or may have.
fn areas(host: &(impl Changes + ?Sized), at: Cell) -> Option<Vec<Area>> {
    if host.changed(&Area { first: at, last: at }) {
        return None;
    }
    let (mut out, mut formulas, mut read) = (Vec::new(), vec![host.formula(at)?], 0);
    let mut shown = false;
    while let Some(formula) = formulas.pop() {
        read += 1;
        shown |= formula.shown;
        if formula.elsewhere || read > MOST_NAMES {
            return None;
        }
        for node in formula.nodes.iter().chain(&formula.lost) {
            let (sheet, first, last) = match *node {
                Node::Cell { sheet, at } => (sheet, at, at),
                Node::Area { sheet, first, last } => (sheet, first, last),
                Node::Named(name) => {
                    match host.named(&formula.text(name), at) {
                        Refers::Nowhere => {}
                        Refers::Cells(area) => out.push(area),
                        Refers::Formula(named) => formulas.push(named),
                        Refers::Unknown => return None,
                    }
                    continue;
                }
                _ => continue,
            };
            let sheets = match sheet {
                None => at.sheet..at.sheet + 1,
                Some(prefix) => host.sheets(&formula.text(prefix))?,
            };
            out.extend(sheets.map(|sheet| area(first.on(sheet, at), last.on(sheet, at))));
        }
    }
    if out
        .iter()
        .any(|area| host.changed(area) || (shown && host.hidden(area)))
    {
        return None;
    }
    let filling = |area| host.filling(area).into_iter().filter(|cell| *cell != at);
    let fill: Vec<Cell> = out.iter().flat_map(filling).collect();
    out.extend(fill.into_iter().map(|cell| Area {
        first: cell,
        last: cell,
    }));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Formulas;
    use ooxml_base::NeverCancel;
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};

    /// A sheet of formulas by row and column, and the cells of it that changed.
    #[derive(Default)]
    struct Host {
        cells: BTreeMap<(u32, u32), &'static str>,
        changed: BTreeSet<(u32, u32)>,
        parsed: RefCell<Formulas>,
    }

    fn on(row: u32, column: u32) -> Cell {
        Cell { sheet: 0, row, column }
    }

    fn within(area: &Area, (row, column): (u32, u32)) -> bool {
        (area.first.row..=area.last.row).contains(&row) && (area.first.column..=area.last.column).contains(&column)
    }

    fn number((row, column): (u32, u32)) -> u64 {
        u64::from(row) * 100 + u64::from(column)
    }

    impl Changes for Host {
        fn changed(&self, area: &Area) -> bool {
            area.first.sheet == 0 && self.changed.iter().any(|at| within(area, *at))
        }

        fn hidden(&self, area: &Area) -> bool {
            within(area, (8, 1))
        }

        fn formula(&self, at: Cell) -> Option<Arc<Formula>> {
            let text = self.cells.get(&(at.row, at.column))?;
            Some(self.parsed.borrow_mut().read(text, at))
        }

        fn next(&self, area: &Area, after: Option<Cell>) -> Result<Option<(Cell, Option<u64>)>, Stopped> {
            let after = after.map(|c| (c.row, c.column));
            let here = |at: &(u32, u32)| area.first.sheet == 0 && within(area, *at) && Some(*at) > after;
            let mut cells = self.cells.iter().filter(|(at, _)| here(at));
            Ok(cells.next().map(|(at, text)| {
                let formula = text.starts_with('=').then(|| number(*at));
                (on(at.0, at.1), formula)
            }))
        }

        fn filling(&self, _: &Area) -> Vec<Cell> {
            Vec::new()
        }

        fn sheets(&self, prefix: &str) -> Option<Range<u32>> {
            match prefix {
                "[1]Prices" => Some(0..0),
                "Jan:Mar" => Some(1..4),
                _ => None,
            }
        }

        fn named(&self, text: &str, _: Cell) -> Refers {
            match text {
                "part" => Refers::Nowhere,
                "First" | "Rate" | "Round" => {
                    let text = match text {
                        "First" => "$A$1",
                        "Rate" => "0.21",
                        _ => "Round+1",
                    };
                    Refers::Formula(self.parsed.borrow_mut().read(text, on(1, 1)))
                }
                "A[x]" | "A[y]" | "B[x]" | "A[#All]" => Refers::Cells(Area {
                    first: on(1, 1),
                    last: on(2, 1),
                }),
                _ => Refers::Unknown,
            }
        }
    }

    /// Whether each formula of column B is outdated once the cells `changed` have, asked for
    /// from the first and from the last.
    fn asked(column_a: &[&'static str], column_b: &[&'static str], changed: &[(u32, u32)]) -> Vec<bool> {
        let mut host = Host::default();
        for (column, cells) in [(1, column_a), (2, column_b)] {
            host.cells
                .extend((1..).zip(cells).map(|(row, text)| ((row, column), *text)));
        }
        host.changed.extend(changed);
        let rows: Vec<u32> = (1..).zip(column_b).map(|(row, _)| row).collect();
        let is = |outdated: &mut Outdated, row: &u32| {
            let formula = (on(*row, 2), number((*row, 2)));
            outdated.is(&host, formula, &NeverCancel, &mut 1_000_000).unwrap()
        };
        let mut outdated = Outdated::default();
        let found: Vec<bool> = rows.iter().map(|row| is(&mut outdated, row)).collect();
        let mut outdated = Outdated::default();
        let mut back: Vec<bool> = rows.iter().rev().map(|row| is(&mut outdated, row)).collect();
        back.reverse();
        assert_eq!(found, back);
        found
    }

    #[test]
    fn a_formula_is_outdated_by_what_is_behind_it_alone() {
        let a = ["1", "=A1", "=NOPE(A2)", "4", "=SUM(A3:A4)"];
        let b = [
            "=NOPE(A3)",
            "=NOPE(A4)",
            "=NOPE(A5)",
            "=[1]Prices!A1+NOPE(Rate,part)",
            "=TODAY()",
            "=NOPE(First)",
            "=NOPE(SUMIF(A1:A2,1,A3:A4))+SUM(Jan:Mar!A1)",
        ];
        assert_eq!(asked(&a, &b, &[(1, 1)]), [true, false, true, false, false, true, true]);
        assert_eq!(asked(&a, &b, &[(4, 1)]), [false, true, true, false, false, false, true]);
        assert_eq!(asked(&a, &b, &[(9, 9)]), [false; 7]);
        // the formula itself written
        let itself = [false, false, false, true, false, false, false];
        assert_eq!(asked(&a, &b, &[(4, 2)]), itself);
    }

    #[test]
    fn what_cannot_be_placed_counts_as_changed() {
        let b = [
            "=INDIRECT(\"A1\")",
            "=OFFSET(A1,1,0)",
            "=NOPE(SUMIF(A1:A2,1,A1))",
            "=Gone!A1",
            "=Unknown",
            "=Round",
            "=A1:INDEX(A1:A2,2)",
            "=NOPE(",
            "=NOPE(A1,A8)",
            "=SUBTOTAL(9,A1:A7)",
            "=SUBTOTAL(9,A1:A8)",
            "=NOPE(LOOKUP(1,A1:A2,H8:H9))",
            "=NOPE(LOOKUP(1,A1:A2,A1))",
        ];
        let expected = [
            true, true, true, true, true, true, true, true, false, false, true, false, true,
        ];
        assert_eq!(asked(&["1", "2"], &b, &[(9, 9)]), expected);
    }

    /// Of a table shorter than the other, `SUMIF` goes on below the column it is given.
    #[test]
    fn only_one_tables_columns_are_of_one_size() {
        let b = [
            "=NOPE(SUMIF(A[x],1,A[y]))",
            "=NOPE(SUMIF(A[x],1,B[x]))",
            "=NOPE(SUMIF(A[x],1,A[#All]))",
        ];
        assert_eq!(asked(&["1", "2"], &b, &[(9, 9)]), [false, true, true]);
    }

    #[test]
    fn a_circle_counts_as_changed_from_wherever_it_is_entered() {
        let b = ["=B2", "=B3+A1", "=B1", "=B1", "=A1"];
        assert_eq!(asked(&["1"], &b, &[(9, 9)]), [true, true, true, true, false]);
    }

    #[test]
    fn a_range_read_before_is_read_on_and_the_end_of_what_may_be_read_counts_as_changed() {
        let a = ["=1", "=1", "=1", "=1"];
        let b = ["=NOPE(A$1:A2)", "=NOPE(A$1:A4)", "=NOPE(A$1:A3)"];
        assert_eq!(asked(&a, &b, &[(4, 1)]), [false, true, false]);

        let mut host = Host::default();
        host.cells.extend((1..=50).map(|row| ((row, 1), "1")));
        host.cells.insert((1, 2), "=NOPE(A1:A50)");
        let formula = (on(1, 2), number((1, 2)));
        let mut outdated = Outdated::default();
        assert!(outdated.is(&host, formula, &NeverCancel, &mut 49).unwrap());
        // nothing is kept of it
        let mut most = 50;
        assert!(!outdated.is(&host, formula, &NeverCancel, &mut most).unwrap());
        assert_eq!(most, 0);
        assert!(!outdated.is(&host, formula, &NeverCancel, &mut most).unwrap());
    }

    #[test]
    fn a_long_chain_is_followed_without_recursion() {
        let mut host = Host::default();
        host.cells.insert((1, 1), "1");
        host.cells.extend((2..=50_000).map(|row| ((row, 1), "=NOPE(A1)")));
        for (row, changed) in [(50_000, false), (50_000, true)] {
            // each its own row's formula is read relative to it: the one above
            let chain = Chain(&host, changed);
            let formula = (on(row, 1), number((row, 1)));
            let found = Outdated::default().is(&chain, formula, &NeverCancel, &mut 1_000_000);
            assert_eq!(found, Ok(changed));
        }
    }

    /// Each cell of column A resting on the one above, the first changed or not.
    struct Chain<'h>(&'h Host, bool);

    impl Changes for Chain<'_> {
        fn changed(&self, area: &Area) -> bool {
            self.1 && within(area, (1, 1))
        }

        fn hidden(&self, _: &Area) -> bool {
            false
        }

        fn formula(&self, at: Cell) -> Option<Arc<Formula>> {
            let text = format!("NOPE(A{})", at.row - 1);
            Some(self.0.parsed.borrow_mut().read(&text, at))
        }

        fn next(&self, area: &Area, after: Option<Cell>) -> Result<Option<(Cell, Option<u64>)>, Stopped> {
            let cell = Some(area.first).filter(|cell| after.is_none_or(|a| a < *cell));
            Ok(cell.map(|c| (c, (c.row > 1).then(|| number((c.row, 1))))))
        }

        fn filling(&self, _: &Area) -> Vec<Cell> {
            Vec::new()
        }

        fn sheets(&self, _: &str) -> Option<Range<u32>> {
            None
        }

        fn named(&self, _: &str, _: Cell) -> Refers {
            Refers::Unknown
        }
    }
}
