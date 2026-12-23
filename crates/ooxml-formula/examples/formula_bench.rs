//! A million made-up formulas read and calculated on one thread, and powers one by one:
//! `cargo run --release -p ooxml-formula --example formula_bench [rows]`. Prints, asserts
//! nothing: elapsed time on a busy machine only says roughly.

use ooxml_formula::{Area, Calculation, Cell, Cells, Content, Formula, Formulas, Reason, Setup, Value};
use std::sync::Arc;
use std::time::Instant;

const COLUMNS: u32 = 7;

/// Two columns of numbers, then five of formulas over them.
struct Grid(Vec<Option<Arc<Formula>>>);

struct Never;
impl ooxml_base::Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

impl Cells for Grid {
    fn cell(&self, at: Cell) -> Content {
        match self.0.get(((at.row - 1) * COLUMNS + at.column - 1) as usize) {
            Some(Some(_)) if at.column <= COLUMNS => {
                Content::Formula(u64::from((at.row - 1) * (COLUMNS - 2) + at.column - 3))
            }
            Some(None) => Content::Value(Value::Number(f64::from(at.row % 97 + at.column) / 4.0)),
            _ => Content::Value(Value::Blank),
        }
    }

    fn formula(&self, at: Cell) -> Arc<Formula> {
        let formula = self.0.get(((at.row - 1) * COLUMNS + at.column - 1) as usize);
        formula.cloned().flatten().unwrap_or_default()
    }

    fn next(&self, area: &Area, after: Option<Cell>) -> Option<(Cell, Content)> {
        let cell = match after {
            None => area.first,
            Some(c) if c.column < area.last.column => Cell {
                column: c.column + 1,
                ..c
            },
            Some(c) => Cell {
                row: c.row + 1,
                column: area.first.column,
                ..c
            },
        };
        (cell.row <= area.last.row).then(|| (cell, self.cell(cell)))
    }

    fn sheet(&self, _: &str) -> Result<u32, Reason> {
        Err(Reason::Reference)
    }

    fn named(&self, _: &str, _: Cell) -> Result<Area, Reason> {
        Err(Reason::Reference)
    }
}

fn each(name: &str, count: u32, start: Instant) {
    println!(
        "{name}: {:.0} ns each",
        start.elapsed().as_secs_f64() * 1e9 / f64::from(count)
    );
}

fn main() {
    let rows: u32 = std::env::args().nth(1).and_then(|n| n.parse().ok()).unwrap_or(200_000);
    let count = rows * (COLUMNS - 2);
    let mut texts = Vec::new();
    for r in 1..=rows {
        texts.push(format!("A{r}*B{r}+1"));
        texts.push(format!("C{r}/$B$1-A{r}"));
        texts.push(format!("IF(D{r}>10,ROUND(D{r},2),0)"));
        texts.push(format!("SUM(A{r}:E{r})"));
        texts.push(format!("IFERROR(F{r}/(A{r}-1),0)"));
    }
    let (mut formulas, mut texts, mut cells) = (Formulas::default(), texts.iter(), Vec::new());
    let start = Instant::now();
    for row in 1..=rows {
        cells.extend([None, None]);
        cells.extend(
            (3..=COLUMNS)
                .zip(&mut texts)
                .map(|(column, text)| Some(formulas.read(text, Cell { sheet: 1, row, column }))),
        );
    }
    each(
        &format!("{count} formulas read, {} different", formulas.len()),
        count,
        start,
    );
    let trees = cells.iter().take(COLUMNS as usize).flatten();
    println!("bytes a tree: {:?}", trees.map(|f| f.bytes()).collect::<Vec<_>>());
    let grid = Grid(cells);
    let mut calculation = Calculation::new(
        &grid,
        &Never,
        Setup {
            cells: u64::MAX,
            bytes: usize::MAX,
            en_us: true,
        },
    );
    let start = Instant::now();
    let mut errors = 0;
    for row in 1..=rows {
        for column in (3..=COLUMNS).rev() {
            errors += u32::from(!matches!(
                calculation.value(Cell { sheet: 1, row, column }),
                Ok(Value::Number(_))
            ));
        }
    }
    each("calculated", count, start);
    println!(
        "bytes a result: {:.1}; not numbers: {errors}",
        calculation.into_results().bytes() as f64 / f64::from(count)
    );
    powers();
}

type Power = fn(f64, f64) -> f64;

/// `^` as a formula of numbers alone, and the two libraries' functions alone.
fn powers() {
    const TIMES: u32 = 1_000_000;
    let mut formulas = Formulas::default();
    for exponent in ["1", "2", "30", "360", "0.5", "2.5"] {
        let at = Cell {
            sheet: 1,
            row: 1,
            column: 3,
        };
        let grid = Grid(vec![None, None, Some(formulas.read(&format!("A1^{exponent}"), at))]);
        let start = Instant::now();
        for _ in 0..TIMES {
            let setup = Setup {
                cells: 9,
                bytes: usize::MAX,
                en_us: true,
            };
            let _ = std::hint::black_box(Calculation::new(&grid, &Never, setup).value(at));
        }
        each(&format!("a whole calculation of A1^{exponent}"), TIMES, start);
    }
    #[allow(clippy::disallowed_methods)] // what the calculator does not use, to compare
    let functions: [(&str, Power); 3] = [
        ("libm pow", libm::pow),
        ("std powf", f64::powf),
        ("sqrt", |base, _| base.sqrt()),
    ];
    for (name, function) in functions {
        let start = Instant::now();
        for n in 0..TIMES {
            std::hint::black_box(function(
                std::hint::black_box(1.0 + f64::from(n) * 1e-6),
                std::hint::black_box(2.5),
            ));
        }
        each(name, TIMES, start);
    }
}
