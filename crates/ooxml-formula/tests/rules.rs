//! The calculator's own rules over made-up sheets: what "not calculated" does, circles,
//! limits, long chains, and the same results whatever is asked first.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{at, number, Never, Sheets, SETUP};
use ooxml_formula::{tokens, Calculation, Cell, Content, Reason, Setup, Stopped, TokenKind, Value};
use std::sync::atomic::{AtomicU32, Ordering};

fn cause(value: &Value) -> (Reason, &str, Cell) {
    match value {
        Value::NotCalculated(cause) => (cause.reason, &cause.name, cause.at),
        other => panic!("calculated: {other:?}"),
    }
}

#[test]
fn not_calculated_wins_over_errors_and_is_never_swallowed() {
    let mut sheets = Sheets::default();
    sheets.formula(at(2, 1, 1), "FILTER(B1:B9)");
    sheets.put(at(2, 2, 1), number(1.0));
    sheets.error(at(2, 3, 1), "#N/A");
    for text in [
        "D!A1+1",
        "1/0+D!A1",
        "D!A1+1/0",
        "IFERROR(D!A1,0)",
        "IFERROR(1/0,D!A1)",
        "IF(D!A1,1,2)",
        "IF(TRUE,D!A1)",
        "AND(D!A1:A3)",
        "OR(TRUE,D!A1:A3)",
        "AND(FALSE,D!A1)",
        "MIN(D!A1:A3)",
        "MAX(D!A1:A3)",
        "SUM(1/0,D!A1:A3)",
        "COUNT(D!A1:A3)",
        "COUNTA(D!A1)",
        "AVERAGE(D!A2,D!A1)",
        "NOT(D!A1)",
        "ROUND(1,D!A1)",
        "D!A1",
        "D!A1:A3",
        "SUM(D!A:A)",
        "-D!A1%",
        "D!A1&\"x\"",
        "D!A1=D!A1",
    ] {
        let row = if text == "D!A1:A3" { 1 } else { 100 };
        sheets.formula(at(1, row, 1), text);
        assert_eq!(
            cause(&sheets.value(at(1, row, 1))),
            (Reason::UnknownFunction, "FILTER", at(2, 1, 1)),
            "{text}"
        );
    }
    // a branch not taken does not matter
    assert_eq!(sheets.of("IF(FALSE,D!A1,3)"), Value::Number(3.0));
    assert_eq!(sheets.of("IFERROR(4,D!A1)"), Value::Number(4.0));
    assert_eq!(sheets.of("IF(TRUE,5,{1,2})+IF(FALSE,NOSUCH(1),1)"), Value::Number(6.0));
}

#[test]
fn what_is_not_supported_is_named() {
    let mut sheets = Sheets::default();
    let here = at(1, 100, 1);
    for (text, reason, name) in [
        ("{1,2}", Reason::Unsupported, "array"),
        ("SUM((A1,B1))", Reason::Unsupported, "union"),
        ("SUM(A1:B2 B2:C3)", Reason::Unsupported, "intersection"),
        ("A1#", Reason::Unsupported, "spill"),
        ("SUM(A1:IF(TRUE,B2))", Reason::Unsupported, "range_operator"),
        ("@A1:A3", Reason::Unsupported, "implicit_intersection_operator"),
        ("[1]!Rate", Reason::Unsupported, "external_name"),
        ("#SPILL!", Reason::Unsupported, "#SPILL!"),
        ("[1]Prices!A1", Reason::Reference, "[1]Prices"),
        ("'Q3 sales'!A1", Reason::Reference, "'Q3 sales'"),
        ("Markup*2", Reason::Reference, "Markup"),
        ("Stock!Markup*2", Reason::Reference, "Stock!Markup"),
        ("Stock!(1)", Reason::Unreadable, "formula"),
        ("Sales[Price]", Reason::Reference, "Sales[Price]"),
        ("_xlfn.Xlookup(1,2,3)", Reason::UnknownFunction, "_xlfn.Xlookup"),
        ("\"1.5\"+0", Reason::Unmeasured, "text_number"),
        ("1+", Reason::Unreadable, "formula"),
        ("SUM(1", Reason::Unreadable, "formula"),
        ("\"open", Reason::Unreadable, "formula"),
        ("NOT(1,2)", Reason::Unreadable, "arguments"),
        ("1E+308", Reason::Unreadable, "number"),
        ("", Reason::Unreadable, "formula"),
    ] {
        assert_eq!(cause(&sheets.of(text)), (reason, name, here), "{text}");
    }
    assert_eq!(sheets.of("SUM(Rates)"), Value::Number(0.0));
    let long = "F".repeat(300);
    assert_eq!(cause(&sheets.of(&format!("{long}(1)"))).1.len(), 64);
    let nested = |depth| format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
    assert_eq!(sheets.of(&nested(128)), Value::Number(1.0));
    assert_eq!(cause(&sheets.of(&nested(129))).1, "depth");
    assert_eq!(sheets.of(&format!("{}1", "-".repeat(8191))), Value::Number(-1.0));
    assert_eq!(cause(&sheets.of(&format!("{}1", "-".repeat(8192)))).1, "formula_length");
    let mut elsewhere = SETUP;
    elsewhere.en_us = false;
    sheets.formula(here, "1.5&\"\"");
    let value = Calculation::new(&sheets, &Never, elsewhere).value(here).unwrap();
    assert_eq!(cause(&value).1, "number_text");
}

#[test]
fn a_circle_has_one_first_cause_whichever_cell_is_asked() {
    let mut sheets = Sheets::default();
    sheets.formula(at(1, 1, 3), "B2+1"); // C1, B2, D4: a circle
    sheets.formula(at(1, 2, 2), "SUM(D4:D9)");
    sheets.formula(at(1, 4, 4), "IFERROR(C1,NOSUCH())");
    sheets.formula(at(1, 9, 9), "D4&\"x\""); // depends on it
    sheets.formula(at(1, 5, 5), "E5"); // on itself
    sheets.formula(at(1, 1, 5), "E5"); // before it, outside its circle
    sheets.formula(at(1, 6, 6), "NOSUCH()+G6"); // its first cause is not the circle
    sheets.formula(at(1, 6, 7), "F6");
    for cell in [at(1, 1, 3), at(1, 2, 2), at(1, 4, 4), at(1, 9, 9)] {
        assert_eq!(cause(&sheets.value(cell)), (Reason::Circular, "", at(1, 1, 3)));
    }
    for cell in [at(1, 5, 5), at(1, 1, 5)] {
        assert_eq!(cause(&sheets.value(cell)), (Reason::Circular, "", at(1, 5, 5)));
    }
    for cell in [at(1, 6, 6), at(1, 6, 7)] {
        assert_eq!(
            cause(&sheets.value(cell)),
            (Reason::UnknownFunction, "NOSUCH", at(1, 6, 6))
        );
    }
    sheets.formula(at(1, 7, 1), "IF(FALSE,A7,1)"); // never reached: no circle
    assert_eq!(sheets.value(at(1, 7, 1)), Value::Number(1.0));
}

#[test]
fn long_chains_and_wide_sums_use_no_thread_stack() {
    const LENGTH: u32 = 100_000;
    let mut sheets = Sheets::default();
    sheets.put(at(1, 1, 1), number(1.0));
    for row in 2..=LENGTH {
        sheets.formula(at(1, row, 1), &format!("A{}+1", row - 1));
        sheets.formula(at(1, row, 2), &format!("IF(TRUE,SUM(B{}:B{},1))", row - 1, row - 1));
        sheets.formula(at(1, row, 3), &format!("A{row}+B{row}"));
    }
    assert_eq!(sheets.formulas.len(), 3, "each different relative formula is read once");
    sheets.formula(at(2, 1, 1), "SUM(R!C:C)");
    let cells = std::thread::Builder::new().stack_size(256 * 1024);
    let total = cells
        .spawn(move || (sheets.value(at(1, LENGTH, 1)), sheets.value(at(2, 1, 1))))
        .unwrap()
        .join()
        .unwrap();
    let n = f64::from(LENGTH);
    assert_eq!(total, (Value::Number(n), Value::Number(n * n - 1.0)));
}

#[test]
fn a_stopped_calculation_keeps_nothing_half_done() {
    struct After(AtomicU32);
    impl ooxml_base::Cancel for After {
        fn is_cancelled(&self) -> bool {
            self.0.fetch_add(1, Ordering::Relaxed) >= 2
        }
    }
    let mut sheets = Sheets::default();
    for row in 1..=5000 {
        sheets.formula(at(1, row, 1), &format!("A{}+1", row + 1));
    }
    let limit = Setup { cells: 100, ..SETUP };
    let mut short = Calculation::new(&sheets, &Never, limit);
    assert_eq!(short.value(at(1, 1, 1)), Err(Stopped::Limit));
    let cancel = After(AtomicU32::new(0));
    let mut calculation = Calculation::new(&sheets, &cancel, SETUP);
    assert_eq!(calculation.value(at(1, 1, 1)), Err(Stopped::Cancelled));
    assert_eq!(
        calculation.value(at(1, 4990, 1)),
        Ok(Value::Number(11.0)),
        "no cell was left open"
    );
}

/// Numbers made from a seed: the same on every run.
struct Made(u64);

impl Made {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from((self.0 >> 33) % n as u64).unwrap()
    }

    fn cell(&mut self) -> String {
        format!("{}{}", ["A", "B", "$C", "D"][self.below(4)], self.below(6) + 1)
    }

    fn formula(&mut self, depth: usize) -> String {
        if depth == 0 || self.below(4) == 0 {
            return match self.below(9) {
                0 => "\"x\"".into(),
                1 => "TRUE".into(),
                2 => format!("{}", self.below(5)),
                3 => format!("{}:{}", self.cell(), self.cell()),
                _ => self.cell(),
            };
        }
        let (a, b) = (self.formula(depth - 1), self.formula(depth - 1));
        match self.below(9) {
            0 => format!("IF({a},{b},{})", self.formula(depth - 1)),
            1 => format!("IFERROR({a},{b})"),
            2 => format!("SUM({a},{b})"),
            3 => format!("AND({a},{b})"),
            4 => format!("COUNT({a},{b})"),
            5 => format!("({a})&({b})"),
            6 => format!("({a})<=({b})"),
            7 => format!("({a})/({b})"),
            _ => format!("({a})-({b})"),
        }
    }
}

/// Every formula whose cells are all known calculated from their values alone, over and over:
/// the naive way. What is left refers to itself somewhere, taken or not.
fn naive(sheets: &Sheets, texts: &[(Cell, String)]) -> Vec<(Cell, Value)> {
    let given = sheets
        .cells
        .iter()
        .filter(|(_, c)| matches!(c, Content::Value(_)))
        .map(|(a, c)| (*a, c.clone()));
    let mut known = Sheets {
        cells: given.collect(),
        ..Sheets::default()
    };
    let mut left: Vec<_> = texts.to_vec();
    let mut done = Vec::new();
    loop {
        let before = left.len();
        left.retain(|(cell, text)| {
            let waits = |c: &Cell| texts.iter().any(|(other, _)| other == c) && !known.cells.contains_key(c);
            let refs = tokens(text).unwrap().into_iter().filter(|t| t.kind == TokenKind::Ref);
            let mut reached = refs.flat_map(|t| {
                let ends: Vec<(u32, u32)> = t
                    .body()
                    .replace('$', "")
                    .split(':')
                    .map(|part| (part[1..].parse().unwrap(), u32::from(part.as_bytes()[0] - b'A') + 1))
                    .collect();
                let (a, b) = (ends[0], *ends.last().unwrap());
                let rows = a.0.min(b.0)..=a.0.max(b.0);
                rows.flat_map(move |r| (a.1.min(b.1)..=a.1.max(b.1)).map(move |c| at(1, r, c)))
            });
            if reached.any(|c| waits(&c)) {
                return true;
            }
            known.formula(*cell, text);
            let value = known.value(*cell);
            known.put(*cell, Content::Value(value.clone()));
            done.push((*cell, value));
            false
        });
        if left.len() == before {
            return done;
        }
    }
}

#[test]
fn on_demand_is_the_naive_full_calculation_in_any_order_and_thread() {
    let (mut compared, mut not) = (0, 0);
    for seed in 0..400 {
        let mut made = Made(seed);
        let mut sheets = Sheets::default();
        let mut texts = Vec::new();
        for row in 1..=6 {
            for column in 1..=4 {
                let cell = at(1, row, column);
                match made.below(8) {
                    0 => {}
                    1 => sheets.put(cell, number(made.below(9) as f64 / 4.0)),
                    2 => sheets.text(cell, ["12", "x", "TRUE", "1.5"][made.below(4)]),
                    3 => sheets.error(cell, "#N/A"),
                    _ => {
                        let text = made.formula(2);
                        sheets.formula(cell, &text);
                        texts.push((cell, text));
                    }
                }
            }
        }
        let all: Vec<Cell> = texts.iter().map(|(cell, _)| *cell).collect();
        let alone: Vec<Value> = all.iter().map(|cell| sheets.value(*cell)).collect();
        let run = |order: Vec<usize>| {
            let mut calculation = Calculation::new(&sheets, &Never, SETUP);
            for i in order {
                assert_eq!(
                    calculation.value(all[i]).unwrap(),
                    alone[i],
                    "seed {seed}: {:?} {texts:?}",
                    all[i]
                );
                assert_eq!(calculation.value(all[i]).unwrap(), alone[i], "asked again");
            }
        };
        std::thread::scope(|scope| {
            scope.spawn(|| run((0..all.len()).collect()));
            scope.spawn(|| run((0..all.len()).rev().collect()));
        });
        for (cell, value) in naive(&sheets, &texts) {
            // a cause carried as a value names the same cell
            assert_eq!(value, sheets.value(cell), "seed {seed}: {cell:?} {texts:?}");
            compared += 1;
            not += usize::from(matches!(value, Value::NotCalculated(_)));
        }
    }
    assert!(
        compared > 1500 && not > 50 && not < compared / 2,
        "{compared} compared, {not} not calculated"
    );
}

#[test]
fn powers_from_the_library_are_the_same_bits_on_every_platform() {
    let mut found = String::new();
    let mut sheets = Sheets::default();
    for (base, exponent) in [
        (1.07, 2.5),
        (1.0525, 2.75),
        (8.0, 1.0 / 3.0),
        (1.1, 1.1),
        (3.0, 0.3),
        (0.5, 1.7),
        (1e-5, 0.123),
        (123.456, -1.5),
        (1.000_001, 12_345.678),
        (2.0, 1023.5),
        (2.0, -1021.5),
        (0.999_999, 1e6 + 0.5),
        (7.7e200, 1.25),
        (9.9e-200, 1.1),
    ] {
        sheets.put(at(2, 1, 1), number(base));
        sheets.put(at(2, 1, 2), number(exponent));
        let Value::Number(power) = sheets.of("D!A1^D!B1") else {
            panic!("{base}^{exponent}")
        };
        found += &format!("{:016x}\n", power.to_bits());
    }
    assert_eq!(found, include_str!("data/power-bits.txt"));
}
