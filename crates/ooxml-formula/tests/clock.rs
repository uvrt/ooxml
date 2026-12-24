//! `TODAY` and `NOW`: Excel's values (crates/ooxml-oracle/excel/observations/today-excel.json:
//! Excel for Mac 16.106, en_US, probes/today_probe.py), what is kept from one moment to the
//! next, and which saved values stay ([`Setup::keeps`]).
//!
//! Not measured: whether Excel cuts or rounds the machine's time to a hundredth of a second.
//! The host cuts it, and gives the serial here.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{at, number, Never, Sheets, SETUP};
use ooxml_formula::{Calculation, Cell, Clock, Reason, Rests, Results, Setup, Value};
use serde_json::Value as Json;
use std::sync::atomic::Ordering::Relaxed;

const DAY: Clock = Clock {
    today: 46_380.0,
    now: 46_380.5,
};
const LATER: Clock = Clock { now: 46_380.75, ..DAY };
const NEXT: Clock = Clock {
    today: 46_381.0,
    now: 46_381.25,
};

fn on(clock: Clock) -> Setup {
    Setup {
        clock: Some(clock),
        ..SETUP
    }
}

fn reason(value: &Value) -> (Reason, &str) {
    match value {
        Value::NotCalculated(cause) => (cause.reason, &cause.name),
        other => panic!("calculated: {other:?}"),
    }
}

/// `R!A1` ... holding `formulas`, one below the other.
fn sheet(formulas: &[&str]) -> Sheets {
    let mut sheets = Sheets::default();
    for (row, text) in (1..).zip(formulas) {
        sheets.formula(at(1, row, 1), text);
    }
    sheets
}

/// The values of rows 1 to `rows` of `R!A`, and the results kept.
fn read(sheets: &Sheets, setup: Setup, kept: Results, rows: u32) -> (Vec<Value>, Vec<Rests>, Results) {
    let mut run = Calculation::new(sheets, &Never, setup).with(kept);
    let cells: Vec<Cell> = (1..=rows).map(|row| at(1, row, 1)).collect();
    let values = cells.iter().map(|cell| run.value(*cell).unwrap()).collect();
    let rests = cells.iter().map(|cell| run.rests(*cell).1).collect();
    (values, rests, run.into_results())
}

#[test]
fn every_measured_formula_of_the_clock_gives_what_excel_saved() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../ooxml-oracle/excel/observations/today-excel.json"
    );
    let measured: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut equal = 0;
    for (question, moment) in [("in_arrays", "B8"), ("from_1904", "A2"), ("resolution", "A1")] {
        let saved = measured["questions"][question]["saved"].as_object().unwrap();
        let inside = |cell: &str, open: &str, close: &str| {
            let xml = saved[cell].as_str().unwrap();
            let text = xml.split_once(open).unwrap().1.split_once(close).unwrap().0;
            text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
        };
        let now: f64 = inside(moment, "<v>", "</v>").parse().unwrap();
        let clock = Clock {
            today: now.floor(),
            now,
        };
        let mut sheets = Sheets::default();
        if question == "in_arrays" {
            for (row, n) in (1..).zip([43_831.0, 2.0, 73_050.0]) {
                sheets.put(at(1, row, 1), number(n));
            }
        }
        for name in saved.keys() {
            let column = ooxml_formula::grid::column_number(&name[..1]);
            sheets.formula(
                at(1, name[1..].parse().unwrap(), column),
                &inside(name, "<f ca=\"1\">", "</f>"),
            );
        }
        for name in saved.keys() {
            // each cell of `resolution` was given a moment of its own
            if question == "resolution" && ["A2", "A3"].contains(&name.as_str()) {
                continue;
            }
            let cell = at(
                1,
                name[1..].parse().unwrap(),
                ooxml_formula::grid::column_number(&name[..1]),
            );
            let value = Calculation::new(&sheets, &Never, on(clock)).value(cell).unwrap();
            let excel = inside(name, "<v>", "</v>");
            let right = match &value {
                Value::Number(n) => n.to_bits() == excel.parse::<f64>().unwrap().to_bits(),
                Value::Bool(b) => excel == if *b { "1" } else { "0" },
                Value::Text(text) => **text == *excel,
                _ => false,
            };
            assert!(right, "{question} {name}: {value:?}, Excel {excel}");
            equal += 1;
        }
    }
    assert_eq!(equal, 22);
}

#[test]
fn without_a_clock_the_cause_names_the_function() {
    let sheets = sheet(&[
        "TODAY()",
        "A1+1",
        "NOW()*2",
        "IFERROR(A3,0)",
        "IF(TRUE,1,TODAY())",
        "TODAY(1)",
    ]);
    let (values, ..) = read(&sheets, SETUP, Results::default(), 6);
    assert_eq!(reason(&values[1]), (Reason::TimeZone, "TODAY"));
    assert_eq!(reason(&values[3]), (Reason::TimeZone, "NOW"));
    assert_eq!(values[4], Value::Number(1.0));
    assert_ne!(reason(&values[5]).0, Reason::TimeZone);
}

#[test]
fn another_moment_calculates_again_only_what_rests_on_it() {
    let mut sheets = sheet(&[
        "TODAY()",
        "NOW()",
        "D!A1*2",
        "A1+A3",
        "IF(D!A1=7,D!A1,NOW())", // never reads the clock
        "SUM(A1:A3)",
        "SUM(A3:A3)",
        "COUNTIF(A2:A2,\">0\")",
    ]);
    sheets.put(at(2, 1, 1), number(7.0));
    use Rests::{Day, Moment, Neither};
    let (first, rests, kept) = read(&sheets, on(DAY), Results::default(), 8);
    assert_eq!(rests, [Day, Moment, Neither, Day, Neither, Moment, Neither, Moment]);
    assert_eq!(first[5], Value::Number(46_380.0 + 46_380.5 + 14.0));
    let again = |clock: Clock, before: Clock, kept: Results| {
        sheets.calculated.store(0, Relaxed);
        let (values, _, kept) = read(&sheets, on(clock), kept.at(Some(before), Some(clock)), 8);
        let calculated = sheets.calculated.load(Relaxed);
        assert_eq!(values, read(&sheets, on(clock), Results::default(), 8).0);
        (calculated, kept)
    };
    let (same, kept) = again(DAY, DAY, kept);
    let (later, kept) = again(LATER, DAY, kept);
    let (next, kept) = again(NEXT, LATER, kept);
    assert_eq!((same, later, next), (0, 3, 5));
    // letting go and calculating again counts the same bytes
    let bytes = kept.bytes();
    let (_, _, kept) = read(&sheets, on(DAY), kept.at(Some(NEXT), Some(DAY)), 8);
    assert_eq!(kept.bytes(), bytes);
}

#[test]
fn a_circle_the_clock_closes_or_opens_is_found_again() {
    let sheets = sheet(&["IF(TODAY()>46380,1,A2)", "A3", "A1"]);
    let (values, _, kept) = read(&sheets, on(DAY), Results::default(), 3);
    assert!(values.iter().all(|value| reason(value).0 == Reason::Circular));
    for first in 1..=3 {
        let mut run = Calculation::new(&sheets, &Never, on(DAY));
        run.value(at(1, first, 1)).unwrap();
        let kept = run.into_results().at(Some(DAY), Some(NEXT));
        assert_eq!(read(&sheets, on(NEXT), kept, 3).0, vec![Value::Number(1.0); 3]);
    }
    assert_eq!(
        read(&sheets, on(NEXT), kept.at(Some(DAY), Some(NEXT)), 3).0[1],
        Value::Number(1.0)
    );
}

#[test]
fn a_saved_value_stays_unless_the_clock_is_behind_its_formula() {
    let formulas = [
        "TODAY()",
        "A1+1",
        "OFFSET(D!A1,0,0)", // rests on neither, and is not calculated
        "A3+1",             // reads only that one
        "A3+A1",            // rests on both
        "OFFSET(A1,0,0)",   // refers to a cell that rests on the day
        "D!A1*2",           // calculated, on neither
        "FILTER(NOW(),1)",  // calls it where nothing is calculated
        "A8",               // reads that one
        "IF(D!A1=7,D!A1,TODAY())",
        "A12+OFFSET(D!A1,0,0)", // a circle, were it calculated
        "A11",
    ];
    let mut sheets = sheet(&formulas);
    sheets.put(at(2, 1, 1), number(7.0));
    for row in 1..=12 {
        sheets
            .saved
            .insert(at(1, row, 1), Value::Number(f64::from(row) * 100.0));
    }
    let keeping = |clock| Setup {
        clock,
        keeps: true,
        ..SETUP
    };
    let saved = |row: u32| Value::Number(f64::from(row) * 100.0);
    let (values, rests, _) = read(&sheets, keeping(Some(DAY)), Results::default(), 12);
    assert_eq!(values[0], Value::Number(46_380.0));
    assert_eq!(values[1], Value::Number(46_381.0));
    for row in [3, 4, 7, 10] {
        assert_eq!(
            (&values[row - 1], rests[row - 1]),
            (&saved(row as u32), Rests::Neither),
            "{row}"
        );
    }
    assert_eq!(values[4], Value::Number(300.0 + 46_380.0));
    let mut run = Calculation::new(&sheets, &Never, keeping(Some(DAY)));
    run.value(at(1, 5, 1)).unwrap();
    assert_eq!(run.rests(at(1, 5, 1)), (true, Rests::Day));
    assert_eq!(reason(&values[5]), (Reason::UnknownFunction, "OFFSET"));
    assert_eq!(reason(&values[7]), (Reason::UnknownFunction, "FILTER"));
    assert_eq!(reason(&values[8]), (Reason::UnknownFunction, "FILTER"));
    // the reason the ordinary calculation gives, not that of the search for the clock
    for row in [11, 12] {
        assert_eq!(reason(&values[row - 1]), (Reason::UnknownFunction, "OFFSET"));
        assert_eq!(rests[row - 1], Rests::Moment);
    }
    // one value for each cell, whatever is asked first
    for row in 1..=12 {
        let mut run = Calculation::new(&sheets, &Never, keeping(Some(DAY)));
        assert_eq!(run.value(at(1, row, 1)).unwrap(), values[row as usize - 1], "{row}");
    }
    let (values, ..) = read(&sheets, keeping(None), Results::default(), 12);
    for row in [1, 2, 5] {
        assert_eq!(reason(&values[row - 1]), (Reason::TimeZone, "TODAY"));
    }
    assert_eq!(values[2], saved(3));
}

#[test]
fn a_hidden_cell_a_kept_formula_refers_to_is_all_it_says() {
    let mut sheets = sheet(&["OFFSET(D!A1,0,0)", "OFFSET(D!A1,0,0)+TODAY()", "D!A1+1"]);
    for row in 1..=3 {
        sheets.saved.insert(at(1, row, 1), Value::Number(1.0));
    }
    sheets.hidden = Some(at(2, 1, 1));
    for hidden in ["TODAY()", "1", "OFFSET(D!B1,0,0)"] {
        sheets.formula(at(2, 1, 1), hidden);
        let setup = Setup { keeps: true, ..SETUP };
        let (values, rests, _) = read(&sheets, setup, Results::default(), 3);
        assert_eq!(reason(&values[0]), (Reason::Withheld, ""), "{hidden}");
        assert_eq!(rests[0], Rests::Neither);
    }
}

/// Whatever is asked first, and whatever was kept of another moment, a cell of a workbook whose
/// saved values stay is worth what it is worth alone.
#[test]
fn a_kept_value_does_not_depend_on_the_order_or_on_what_was_kept() {
    const ROWS: u32 = 9;
    let mut resting = [0; 3];
    for seed in 0..3_000_u64 {
        let mut state = seed;
        let mut below = |n: u32| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            u32::try_from((state >> 33) % u64::from(n)).unwrap()
        };
        let (mut sheets, mut texts) = (Sheets::default(), Vec::new());
        for row in 1..=ROWS {
            let (a, b) = (below(ROWS) + 1, below(ROWS) + 1);
            let text = match below(12) {
                0 => "TODAY()".to_owned(),
                1 => "NOW()".to_owned(),
                2 => format!("OFFSET(A{a},0,0)"),
                3 => format!("SUM(A{}:A{})", a.min(b), a.max(b)),
                4 => format!("IF(A{a}>5,A{b},TODAY())"),
                5 => format!("IFERROR(A{a},NOPE(A{b}))"),
                6 => format!("NOPE(A{a})"),
                7 => format!("A{a}*2+OFFSET(A{b},0,0)"),
                8 => "7".to_owned(),
                _ => format!("A{a}+A{b}"),
            };
            sheets.formula(at(1, row, 1), &text);
            texts.push(text);
            if below(4) > 0 {
                sheets.saved.insert(at(1, row, 1), Value::Number(f64::from(row)));
            }
        }
        let setup = |clock| Setup {
            keeps: true,
            ..on(clock)
        };
        let alone = |clock, row| {
            let mut run = Calculation::new(&sheets, &Never, setup(clock));
            let value = run.value(at(1, row, 1)).unwrap();
            (value, run.rests(at(1, row, 1)))
        };
        let expected = [DAY, LATER, NEXT].map(|clock| (1..=ROWS).map(|row| alone(clock, row)).collect::<Vec<_>>());
        for (_, rests) in &expected[0] {
            resting[rests.1 as usize] += 1;
        }
        for up in [true, false] {
            let mut kept = (Results::default(), DAY);
            for (clock, expected_at) in [(DAY, 0), (LATER, 1), (NEXT, 2), (DAY, 0)] {
                let mut run =
                    Calculation::new(&sheets, &Never, setup(clock)).with(kept.0.at(Some(kept.1), Some(clock)));
                for step in 1..=ROWS {
                    let row = if up { step } else { ROWS + 1 - step };
                    let value = run.value(at(1, row, 1)).unwrap();
                    let found = (value, run.rests(at(1, row, 1)));
                    let alone = &expected[expected_at][row as usize - 1];
                    assert_eq!(
                        &found, alone,
                        "seed {seed} A{row}, up {up}: {texts:?} {:?}",
                        sheets.saved
                    );
                }
                kept = (run.into_results(), clock);
            }
        }
    }
    assert!(resting.iter().all(|n| *n > 1_000), "{resting:?}");
}
