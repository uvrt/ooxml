//! Made-up sheets in memory: the `Cells` port the tests, the bench and the examples share.
#![allow(dead_code)] // each test program uses its part

use ooxml_formula::collate::Letters;
use ooxml_formula::{
    Area, Calculation, Cell, Cells, Content, ExcelError, Formula, Formulas, Named, Reason, Setup, Value,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Sheets 1 (`R`), 2 (`D`), 3 (`E`) and 4 (`F`), and one name (`Rates`, over `D!C1:C6`).
#[derive(Default)]
pub struct Sheets {
    pub cells: BTreeMap<Cell, Content>,
    pub formulas: Formulas,
    pub read: Vec<Arc<Formula>>,
    /// The text no value may hold; empty for none.
    pub secret: &'static str,
    /// The cell whose reading stops the calculation.
    pub stops: Option<Cell>,
    /// A cell hidden from the reader: a range that holds it says so at its start.
    pub hidden: Option<Cell>,
    /// The saved values kept unless the clock is behind them ([`Setup::keeps`]).
    pub saved: BTreeMap<Cell, Value>,
    /// How often a formula was asked for: once for each calculated.
    pub calculated: std::sync::atomic::AtomicU32,
}

pub const SETUP: Setup = Setup {
    cells: 50_000_000,
    bytes: usize::MAX,
    en_us: true,
    letters: Letters::Plain,
    english: true,
    from_1904: false,
    clock: None,
    keeps: false,
};

pub struct Never;
impl ooxml_base::Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

pub fn at(sheet: u32, row: u32, column: u32) -> Cell {
    Cell { sheet, row, column }
}

pub fn number(n: f64) -> Content {
    Content::Value(Value::Number(n))
}

impl Sheets {
    pub fn put(&mut self, at: Cell, content: Content) {
        self.cells.insert(at, content);
    }

    pub fn formula(&mut self, at: Cell, text: &str) {
        let formula = self.formulas.read(text, at);
        self.read.push(formula);
        self.put(at, Content::Formula(self.read.len() as u64 - 1));
    }

    pub fn text(&mut self, at: Cell, text: &str) {
        self.put(at, Content::Value(Value::Text(text.into())));
    }

    pub fn error(&mut self, at: Cell, code: &str) {
        self.put(at, Content::Value(Value::Error(ExcelError::from_code(code).unwrap())));
    }

    pub fn value(&self, at: Cell) -> Value {
        Calculation::new(self, &Never, SETUP).value(at).unwrap()
    }

    /// A formula's value in `R!A100`.
    pub fn of(&mut self, text: &str) -> Value {
        self.formula(at(1, 100, 1), text);
        self.value(at(1, 100, 1))
    }
}

impl Cells for Sheets {
    fn cell(&self, at: Cell) -> Content {
        if self.stops == Some(at) {
            return Content::Stopped;
        }
        self.cells.get(&at).cloned().unwrap_or(Content::Value(Value::Blank))
    }

    fn formula(&self, at: Cell) -> Arc<Formula> {
        self.calculated.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match self.cells.get(&at) {
            Some(Content::Formula(number)) => Arc::clone(&self.read[usize::try_from(*number).unwrap()]),
            _ => unreachable!("asked for a cell without a formula"),
        }
    }

    fn next(&self, area: &Area, after: Option<Cell>) -> Option<(Cell, Content)> {
        let (first, last) = (area.first, area.last);
        let inside = |c: Cell| (first..=last).contains(&c) && (first.column..=last.column).contains(&c.column);
        if after.is_none() && self.hidden.is_some_and(inside) {
            return Some((first, Content::Withheld));
        }
        let mut from = match after {
            None => first,
            Some(cell) if cell.column < last.column => at(cell.sheet, cell.row, cell.column + 1),
            Some(cell) => at(cell.sheet, cell.row + 1, first.column),
        };
        while from <= last {
            let (cell, _) = self.cells.range(from..=last).next()?;
            if cell.column < first.column {
                from = at(cell.sheet, cell.row, first.column);
            } else if cell.column > last.column {
                from = at(cell.sheet, cell.row + 1, first.column);
            } else {
                return Some((*cell, Cells::cell(self, *cell)));
            }
        }
        None
    }

    fn sheet(&self, prefix: &str) -> Result<u32, Reason> {
        match prefix.trim_matches('\'') {
            "R" => Ok(1),
            "D" | "d" => Ok(2),
            "E" => Ok(3),
            "F" => Ok(4),
            _ => Err(Reason::Reference),
        }
    }

    fn named(&self, text: &str, _: Cell) -> Result<Named, Reason> {
        match text {
            "Rates" | "D!Rates" => Ok(Named::Cells(Area {
                first: at(2, 1, 3),
                last: at(2, 6, 3),
            })),
            _ => Err(Reason::Reference),
        }
    }

    /// A table is one it does not know, but for `Sales[a!b]`, which is `Rates`.
    fn written(&self, text: &str, at: Cell) -> Result<Option<Area>, Reason> {
        let text = if text == "Sales[a!b]" { "Rates" } else { text };
        if text.contains('[') {
            return Err(Reason::Unsupported);
        }
        Ok(match self.named(text, at) {
            Ok(Named::Cells(area)) => Some(area),
            _ => None,
        })
    }

    fn saved(&self, at: Cell) -> Option<Value> {
        self.saved.get(&at).cloned()
    }

    fn withholds(&self, text: &str) -> bool {
        !self.secret.is_empty() && text.contains(self.secret)
    }
}
