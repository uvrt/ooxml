//! Formulas read and calculated on a tiny sheet: for any text, one to a line and each in a
//! cell of its own (A1, A2, ...), no panic and no endless work, the tokens joined give the
//! text back, and every cell has the same value whether the first or the last is asked first, in
//! a workbook whose saved values stay unless the clock is behind them (every second cell has one)
//! too.
//! Seeded with the formulas Excel was measured with (tools/fuzz_seeds.py).
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_formula::collate::Letters;
use ooxml_formula::{tokens, Area, Calculation, Cell, Cells, Clock, Content, ExcelError, Formula, Formulas, Named, Reason, Setup, Value};
use std::sync::Arc;

struct Column(Vec<Arc<Formula>>);

struct Never;
impl ooxml_base::Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

impl Cells for Column {
    fn cell(&self, at: Cell) -> Content {
        match (at.column, self.0.get(at.row as usize - 1)) {
            (1, Some(_)) => Content::Formula(u64::from(at.row)),
            (2, _) if at.row < 9 => Content::Value(Value::Number(f64::from(at.row) / 8.0)),
            (3, _) if at.row < 9 => Content::Value(Value::Text("12".into())),
            _ => Content::Value(Value::Blank),
        }
    }

    fn formula(&self, at: Cell) -> Arc<Formula> {
        Arc::clone(&self.0[at.row as usize - 1])
    }

    fn left_out(&self, at: Cell, by_hand: bool) -> bool {
        at.row % 3 == 0 && (by_hand || at.row % 2 == 0)
    }

    fn saved(&self, at: Cell) -> Option<Value> {
        (at.row % 2 == 0).then(|| Value::Number(f64::from(at.row)))
    }

    fn next(&self, area: &Area, after: Option<Cell>) -> Option<(Cell, Content)> {
        let rows = u32::try_from(self.0.len()).unwrap().max(8).min(area.last.row);
        let start = after.map_or((area.first.row, 0), |cell| (cell.row, cell.column));
        (start.0..=rows)
            .flat_map(|row| (area.first.column..=area.last.column.min(3)).map(move |column| (row, column)))
            .find(|place| *place > start)
            .map(|(row, column)| Cell { row, column, ..area.first })
            .map(|cell| (cell, self.cell(cell)))
    }

    fn sheet(&self, prefix: &str) -> Result<u32, Reason> {
        if prefix == "D" || prefix == "E" { Ok(1) } else { Err(Reason::Reference) }
    }

    fn named(&self, text: &str, at: Cell) -> Result<Named, Reason> {
        match text.len() {
            0..=2 => Ok(Named::Cells(Area { first: Cell { row: 1, column: 1, ..at }, last: at })),
            3 => Ok(Named::Error(ExcelError::Value)),
            _ => Err(Reason::Reference),
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut formulas = Formulas::default();
    let at = |row: usize| Cell { sheet: 1, row: u32::try_from(row).unwrap() + 1, column: 1 };
    let lines: Vec<&str> = text.split('\n').take(12).collect();
    for line in &lines {
        if let Ok(found) = tokens(line) {
            assert_eq!(found.iter().map(|t| t.text.as_str()).collect::<String>(), *line);
        }
    }
    let sheet = Column(lines.iter().enumerate().map(|(row, line)| formulas.read(line, at(row))).collect());
    let setup = Setup {
        cells: 100_000,
        bytes: 1 << 26,
        en_us: data.len() % 5 != 0,
        letters: Letters::Plain,
        english: data.len() % 11 != 0,
        from_1904: data.len() % 7 == 0,
        clock: (data.len() % 3 != 0).then_some(Clock { today: 46_380.0, now: 46_380.25 }),
        keeps: data.len() % 2 == 0,
    };
    let all = |rows: &mut dyn Iterator<Item = usize>| -> Option<Vec<(usize, Value)>> {
        let mut calculation = Calculation::new(&sheet, &Never, setup);
        let mut values = rows.map(|row| Some((row, calculation.value(at(row)).ok()?))).collect::<Option<Vec<_>>>()?;
        values.sort_by_key(|(row, _)| *row);
        Some(values)
    };
    if let (Some(down), Some(up)) = (all(&mut (0..lines.len())), all(&mut (0..lines.len()).rev())) {
        assert_eq!(down, up);
        for (_, value) in down {
            assert!(!matches!(value, Value::Number(n) if !n.is_finite()));
        }
    }
});
