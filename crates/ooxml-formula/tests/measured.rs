//! Every case Excel was measured with (crates/ooxml-oracle/excel/observations/
//! formulas-excel.json: Excel for Mac 16.106, en_US, probes/formulas_probe.py): the value is
//! Excel's, or the case is not calculated and is listed here with why.
//!
//! The rule for numbers: to the bit, but the cases that reach a maths library
//! ([`LIBRARY`]: `^` with an exponent neither whole nor a half), at 15 significant digits.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{at, number, Never, Sheets, SETUP};
use ooxml_formula::{Calculation, Content, Reason, Setup, Value};
use serde_json::Value as Json;
use std::collections::BTreeMap;

const LIBRARY: [&str; 9] = [
    "1.1^1.1",
    "3^0.3",
    "8^(1/3)",
    "27^(1/3)",
    "1.07^2.5",
    "1.0525^(30/12)",
    "1.03^-0.5",
    "1.1^(0.1+0.2)",
    "1.1^(1+1E-15)",
];

fn sheets(measured: &Json) -> Sheets {
    let mut sheets = Sheets::default();
    let on = |sheet, key: &str| measured[key].as_object().unwrap().iter().map(move |c| (sheet, c));
    for (sheet, (name, value)) in on(2, "cells").chain(on(3, "more")).chain(on(4, "common")) {
        let digits = name.find(|c: char| c.is_ascii_digit()).unwrap();
        let column = ooxml_formula::grid::column_number(&name[..digits]);
        let cell = at(sheet, name[digits..].parse().unwrap(), column);
        match value {
            Json::Bool(b) => sheets.put(cell, Content::Value(Value::Bool(*b))),
            Json::Number(n) => sheets.put(cell, number(n.as_f64().unwrap())),
            Json::String(t) if t.len() > 1 && t.starts_with('=') => sheets.formula(cell, t),
            Json::String(t) if t.len() > 1 && t.starts_with('#') => sheets.error(cell, t),
            Json::String(t) => sheets.text(cell, t),
            other => panic!("{other}"),
        }
    }
    sheets
}

fn digits(value: f64) -> String {
    format!("{value:.14e}")
}

/// How many cells of a column compare as `SUMPRODUCT(--(D!K$1:K$95<D!K1))` counts them, each
/// asked by a formula of its own, and how many are not calculated; `None` for another formula.
fn compared(sheets: &mut Sheets, formula: &str) -> Option<(u32, u32)> {
    let inside = formula.strip_prefix("SUMPRODUCT(--(")?.strip_suffix("))")?;
    let (range, one) = inside.split_once(['<', '='])?;
    let (first, last) = range.strip_prefix("D!")?.split_once("$1:")?;
    let last: u32 = last.strip_prefix(first)?.strip_prefix('$')?.parse().ok()?;
    let (mut count, mut not) = (0, 0);
    for row in 1..=last {
        match sheets.of(&format!("D!{first}{row}{}{one}", &inside[range.len()..=range.len()])) {
            Value::Bool(b) => count += u32::from(b),
            _ => not += 1,
        }
    }
    Some((count, not))
}

/// Whether a formula reaches a maths library: one of [`LIBRARY`], or the same as `POWER`.
fn by_library(formula: &str) -> bool {
    let power = formula.strip_prefix("POWER(").and_then(|rest| rest.strip_suffix(')'));
    let as_operator = power.and_then(|rest| rest.split_once(',')).map(|(base, exponent)| {
        if exponent.contains('/') {
            format!("{base}^({exponent})")
        } else {
            format!("{base}^{exponent}")
        }
    });
    LIBRARY.contains(&as_operator.as_deref().unwrap_or(formula))
}

/// The functions of `logs`, whose result may be the double beside Excel's (where: its own test).
const NEAREST: [&str; 3] = ["EXP(", "LN(", "LOG10("];

/// Of each of [`NEAREST`], how many values have another last bit than Excel's, and how many of
/// those another 15th digit.
#[derive(Default)]
struct Beside([[u32; 2]; NEAREST.len()]);

impl Beside {
    fn add(&mut self, formula: &str, value: &Value, expected: &str) {
        let name = NEAREST.iter().position(|name| formula.starts_with(name));
        if let (Some(name), Value::Number(n)) = (name, value) {
            let excel: f64 = expected.parse().unwrap();
            self.0[name][0] += u32::from(*n != excel);
            self.0[name][1] += u32::from(digits(*n) != digits(excel));
        }
    }

    fn told(&self) -> String {
        let one = |(name, [bit, digit]): (&&str, &[u32; 2])| format!("{} {bit} ({digit})", name.trim_end_matches('('));
        NEAREST.iter().zip(&self.0).map(one).collect::<Vec<_>>().join(", ")
    }
}

/// Whether a value is the one Excel saved, a number to the bit.
fn is_excels(value: &Value, kind: &str, expected: &str, formula: &str) -> bool {
    match (value, kind) {
        (Value::Number(n), "n") => {
            let excel: f64 = expected.parse().unwrap();
            let beside =
                NEAREST.iter().any(|name| formula.starts_with(name)) && n.to_bits().abs_diff(excel.to_bits()) == 1;
            n.to_bits() == excel.to_bits() || beside || (by_library(formula) && digits(*n) == digits(excel))
        }
        (Value::Bool(b), "b") => expected == if *b { "1" } else { "0" },
        (Value::Text(t), "str") => **t == *expected,
        (Value::Error(e), "e") => e.code() == expected,
        _ => false,
    }
}

#[test]
fn every_measured_case_is_excels_or_listed_as_not_calculated() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../ooxml-oracle/excel/observations/formulas-excel.json"
    );
    let measured: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (mut wrong, mut not, mut unknown, mut equal) = (Vec::new(), BTreeMap::new(), BTreeMap::new(), 0);
    let mut columns = [0, 0];
    let mut beside = Beside::default();
    for (group, cases) in measured["groups"].as_object().unwrap() {
        let mut sheets = sheets(&measured);
        let cases = cases.as_array().unwrap();
        for (row, case) in (1..).zip(cases) {
            sheets.formula(at(1, row, 1), case[0].as_str().unwrap());
        }
        for (row, case) in (1..).zip(cases) {
            let [formula, kind, expected] = [0, 1, 2].map(|i| case[i].as_str().unwrap());
            let by_cell = compared(&mut sheets, formula);
            if let Some((count, not)) = by_cell {
                let excel: u32 = expected.parse().unwrap();
                assert!(
                    (count..=count + not).contains(&excel),
                    "{group} {row}: {formula}: {count}, {not} not"
                );
                columns[usize::from(not > 0)] += 1;
            }
            sheets.formula(at(1, row, 1), formula); // `compared` may have used its cell
            let setup = Setup {
                from_1904: group.starts_with("from-1904"),
                ..SETUP
            };
            let value = Calculation::new(&sheets, &Never, setup).value(at(1, row, 1)).unwrap();
            if let Some((_, not)) = by_cell {
                let left = matches!(value, Value::NotCalculated(_));
                assert_eq!(left, not > 0, "{group} {row}: {formula}");
                if left {
                    continue; // counted above, by its cells
                }
            }
            let right = match (&value, kind) {
                (Value::NotCalculated(cause), _) => {
                    if cause.reason == Reason::UnknownFunction {
                        *unknown.entry(cause.name.clone()).or_insert(0) += 1;
                    } else {
                        let cases: &mut Vec<String> =
                            not.entry(format!("{:?} {}", cause.reason, cause.name)).or_default();
                        cases.push(formula.into());
                    }
                    continue;
                }
                _ => is_excels(&value, kind, expected, formula),
            };
            equal += usize::from(right);
            beside.add(formula, &value, expected);
            if !right {
                wrong.push(format!(
                    "{group} {row}: {formula} is {value:?}, Excel {kind} {expected}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{} equal, wrong:\n{}", equal, wrong.join("\n"));
    let listed = not
        .iter()
        .map(|(why, cases)| format!("{why}: {}", cases.join(" | ")))
        .collect::<Vec<_>>();
    let unknown = unknown
        .iter()
        .map(|(name, n)| format!("{name} {n}"))
        .collect::<Vec<_>>();
    let found = format!(
        "{equal} equal, and of the counts of a column compared {} calculated, {} with a cell that is not\n{}\nof the equal, the last bit another (and the 15th digit): {}\nfunctions: {}\n",
        columns[0], columns[1], listed.join("\n"), beside.told(),
        unknown.join(", ")
    );
    let expected = include_str!("data/not-calculated.txt");
    assert!(
        found == expected,
        "tests/data/not-calculated.txt is out of date; found:\n{found}"
    );
}
