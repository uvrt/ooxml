//! A million made-up formulas read and calculated on one thread, and powers one by one:
//! `cargo run --release -p ooxml-formula --example formula_bench [rows]`. Prints, asserts
//! nothing: elapsed time on a busy machine only says roughly.

use ooxml_formula::{Area, Calculation, Cell, Cells, Content, Formula, Formulas, Reason, Setup, Value};
use std::sync::Arc;
use std::time::Instant;

const COLUMNS: u32 = 7;

/// Two columns of numbers, then five of formulas over them; on sheet 2 every number is there
/// once, going up.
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
            Some(None) if at.sheet == 2 => Content::Value(Value::Number(f64::from(at.row))),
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
            from_1904: false,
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
    lookups();
    powers();
}

/// A formula in each of 50,000 rows that looks into all of them.
fn lookups() {
    const ROWS: u32 = 50_000;
    for text in [
        "VLOOKUP(A#,A$1:B$50000,2,FALSE)",
        "VLOOKUP(A#,A$1:B$50000,2)",
        "INDEX(B:B,MATCH(A#,A:A,0))",
        "COUNTIF(A$1:A$50000,A#)",
        "COUNTIF(A$1:A#,A#)",
        "EOMONTH(A#,ROWS(A$1:A#))",
        "SUMIF(A$1:A$50000,A#,B$1:B$50000)",
        "SUMIFS(B$1:B$50000,A$1:A$50000,A#,B$1:B$50000,\">9\")",
    ] {
        let mut formulas = Formulas::default();
        let mut cells = vec![None; (ROWS * COLUMNS) as usize];
        for (row, line) in (1..).zip(cells.chunks_mut(COLUMNS as usize)) {
            let at = Cell {
                sheet: 2,
                row,
                column: COLUMNS,
            };
            if let Some(cell) = line.last_mut() {
                *cell = Some(formulas.read(&text.replace('#', &row.to_string()), at));
            }
        }
        let grid = Grid(cells);
        let setup = Setup {
            cells: u64::MAX,
            bytes: 100_000_000,
            en_us: true,
            from_1904: false,
        };
        let mut calculation = Calculation::new(&grid, &Never, setup);
        let start = Instant::now();
        for row in 1..=ROWS {
            let _ = std::hint::black_box(calculation.value(Cell {
                sheet: 2,
                row,
                column: COLUMNS,
            }));
        }
        let elapsed = start.elapsed().as_secs_f64() * 1e3;
        let bytes = calculation.into_results().bytes() / 1024;
        println!("{ROWS} of {text}: {elapsed:.0} ms, {bytes} KiB");
    }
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
            column: COLUMNS,
        };
        let grid = Grid(vec![None, None, Some(formulas.read(&format!("A1^{exponent}"), at))]);
        let start = Instant::now();
        for _ in 0..TIMES {
            let setup = Setup {
                cells: 9,
                bytes: usize::MAX,
                en_us: true,
                from_1904: false,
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
