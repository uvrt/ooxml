//! References a formula works out (`INDIRECT`, `OFFSET`, `:`): what a text spells is what the
//! reference written out is, wherever it stands; and what is told of one not calculated.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{at, number, Never, Sheets, SETUP};
use ooxml_formula::grid::{push_column_letters, MAX_COLUMN, MAX_ROW};
use ooxml_formula::{Calculation, ExcelError, Reason, Rests, Value};

fn cause(value: &Value) -> (Reason, &str) {
    match value {
        Value::NotCalculated(cause) => (cause.reason, &cause.name),
        other => panic!("calculated: {other:?}"),
    }
}

/// Numbers, text, a logical value, errors, blanks and formulas in `D!A1:F12`.
fn sheets() -> Sheets {
    let mut sheets = Sheets::default();
    for row in 1..=12 {
        for column in 1..=6 {
            let cell = at(2, row, column);
            match (row * 7 + column * 5) % 11 {
                0 => {}
                1 => sheets.text(cell, "x"),
                2 if row > 9 => sheets.error(cell, "#N/A"),
                3 => sheets.formula(cell, "ROW()*COLUMN()"),
                n => sheets.put(cell, number(f64::from(n))),
            }
        }
    }
    sheets
}

fn letters(column: u32) -> String {
    let mut out = String::new();
    assert!(push_column_letters(&mut out, column));
    out
}

/// A reference in A1 notation, and as `INDIRECT` takes it in R1C1 for a formula in `R!A100`.
fn spelled(seed: u32) -> (String, String) {
    let (mut state, mut dollars) = (seed.wrapping_mul(2_654_435_761), seed);
    let mut below = |n: u32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 12) % n
    };
    let far = below(5) == 0;
    let mut corner = || {
        if far {
            (MAX_ROW - below(3), MAX_COLUMN - below(3))
        } else {
            (below(12) + 1, below(6) + 1)
        }
    };
    let ((r, c), (r2, c2)) = (corner(), corner());
    let mut dollar = || {
        dollars = dollars.rotate_right(1);
        if dollars & 1 == 1 {
            "$"
        } else {
            ""
        }
    };
    let (kind, prefix) = (seed % 4, ["D!", "'D'!"][seed as usize / 4 % 2]);
    let mut a1 = |r: u32, c: u32| match kind {
        2 => format!("{}{}", dollar(), letters(c)),
        3 => format!("{}{r}", dollar()),
        _ => format!("{}{}{}{r}", dollar(), letters(c), dollar()),
    };
    let r1c1 = |r: u32, c: u32| {
        let row = if r % 2 == 0 {
            format!("R{r}")
        } else {
            format!("r[{}]", i64::from(r) - 100)
        };
        let column = if c % 2 == 0 {
            format!("C{c}")
        } else {
            format!("C[{}]", c - 1)
        };
        match kind {
            2 => column,
            3 => row,
            _ => row + &column,
        }
    };
    let (first, other) = (a1(r, c), r1c1(r, c));
    if kind == 0 {
        return (format!("{prefix}{first}"), format!("{prefix}{other}"));
    }
    (
        format!("{prefix}{first}:{}", a1(r2, c2)),
        format!("{prefix}{other}:{}", r1c1(r2, c2)),
    )
}

#[test]
fn indirect_of_a_references_text_gives_what_the_reference_gives() {
    let (mut sheets, mut calculated) = (sheets(), 0);
    for seed in 0..4_000 {
        let (a1, r1c1) = spelled(seed);
        let place = [
            "@",
            "SUM(@)",
            "@*2",
            "COUNTA(@)",
            "ROW(@)",
            "COLUMNS(@)",
            "IFERROR(@,7)",
            "INDEX(@,1,1)",
            "COUNTIF(@,\">4\")",
            "IF(TRUE,@)",
            "MAX(@,3)",
            "ISBLANK(@)",
            "SUM(OFFSET(@,1,0,2,1))",
            "SUM(@:D!B2)",
            "SUMIF(@,\">4\",@)",
            "OFFSET(@,0,0)",
            "COUNTBLANK(OFFSET(@,-1,0))",
        ][seed as usize % 17];
        // over whole columns and rows as well, but not a million elements each
        let direct = sheets.of(&place.replace('@', &a1));
        for text in [format!("INDIRECT(\"{a1}\")"), format!("INDIRECT(\"{r1c1}\",FALSE)")] {
            let formula = place.replace('@', &text);
            assert_eq!(sheets.of(&formula), direct, "{formula}, {a1}");
        }
        calculated += u32::from(!matches!(direct, Value::NotCalculated(_)));
    }
    assert_eq!(calculated, 4_000);
}

/// Neither the text nor what is in it is told, whichever cell it came from.
#[test]
fn a_cause_never_says_the_text() {
    let mut sheets = sheets();
    sheets.secret = "Heron";
    sheets.text(at(1, 1, 2), "[Heron.xlsx]Prices!A1");
    sheets.text(at(1, 2, 2), "[Budget.xlsx]Prices!A1");
    let indirect = (Reason::Unsupported, "INDIRECT");
    for (formula, expected) in [
        ("INDIRECT(B1)", (Reason::Withheld, "")),
        ("INDIRECT(\"D!Her\"&\"on\")", (Reason::Withheld, "")), // not told right or wrong
        ("ISERROR(INDIRECT(\"Her\"&\"on!A1\"))", (Reason::Withheld, "")),
        ("INDIRECT(B2)", indirect),
        ("IFERROR(INDIRECT(B2),0)", indirect),
        ("INDIRECT(\"Budget.xlsx!Rate\")", indirect),
        ("INDIRECT(\"Budget[Cost]\")", indirect),
        ("INDIRECT(\"Budget[Cost]\",FALSE)", indirect),
        ("INDIRECT(\"D!A1..B2\")", (Reason::Unmeasured, "reference_text")),
        ("INDIRECT(\"D! Rates\")", (Reason::Unmeasured, "reference_text")),
        (
            "SUMPRODUCT(MAX(OFFSET(D!A1,D!A1:A3,0)))",
            (Reason::Unmeasured, "array_argument"),
        ),
        ("SUM(D!A1:INDEX(D!A1:A3*1,2))", (Reason::Unmeasured, "array_argument")),
        ("SUM(D!A1:5)", (Reason::Unmeasured, "argument")),
    ] {
        assert_eq!(cause(&sheets.of(formula)), expected, "{formula}");
    }
}

/// A table's text is the host's as it stands, after the sheet, which has to be one: a `!` or a
/// `:` in its brackets is its column's.
#[test]
fn a_table_in_a_text_is_the_hosts_with_all_its_signs() {
    let mut sheets = sheets();
    let direct = sheets.of("SUM(Rates)");
    for text in ["Sales[a!b]", "D!Sales[a!b]", "'D'!Sales[a!b]  "] {
        assert_eq!(sheets.of(&format!("SUM(INDIRECT(\"{text}\"))")), direct, "{text}");
        assert_eq!(sheets.of(&format!("SUM(INDIRECT(\"{text}\",FALSE))")), direct, "{text}");
    }
    let nowhere = sheets.of("INDIRECT(\"Nowhere!Sales[a!b]\")");
    assert_eq!(nowhere, Value::Error(ExcelError::Reference));
    let spaced = sheets.of("INDIRECT(\"D! Sales[a!b]\")");
    assert_eq!(cause(&spaced), (Reason::Unmeasured, "reference_text"));
}

#[test]
fn a_text_of_up_to_255_characters_is_read() {
    let mut sheets = sheets();
    let direct = sheets.of("D!B2");
    let padded = |spaces: usize| format!("INDIRECT(\"D!B2{}\")", " ".repeat(spaces));
    assert_eq!(sheets.of(&padded(251)), direct);
    sheets.formula(at(1, 1, 1), &format!("ISERROR({})", padded(252)));
    assert_eq!(sheets.value(at(1, 1, 1)), Value::Bool(true));
}

/// What a reference worked out rests on is what is there: a hidden cell, a circle, the clock.
#[test]
fn what_is_behind_a_reference_worked_out_is_behind_its_formula() {
    let mut sheets = sheets();
    for (row, formula) in [
        "INDIRECT(\"A2\")", // a circle of two
        "OFFSET(A3,-2,0)",
        "ROW(OFFSET(A3,0,0))", // its own cell, not read: no circle (measured)
        "INDIRECT(\"D!A\"&5)",
        "INDIRECT(\"A6\")",
        "TODAY()",
    ]
    .iter()
    .enumerate()
    {
        sheets.formula(at(1, u32::try_from(row).unwrap() + 1, 1), formula);
    }
    assert_eq!(cause(&sheets.value(at(1, 1, 1))), (Reason::Circular, ""));
    assert_eq!(sheets.value(at(1, 1, 1)), sheets.value(at(1, 2, 1)));
    assert_eq!(sheets.value(at(1, 3, 1)), Value::Number(3.0));
    sheets.hidden = Some(at(2, 5, 1));
    sheets.formula(at(1, 7, 1), "SUM(OFFSET(D!A1,0,0,9))");
    assert_eq!(cause(&sheets.value(at(1, 7, 1))), (Reason::Withheld, ""));
    let mut run = Calculation::new(&sheets, &Never, SETUP);
    run.value(at(1, 5, 1)).unwrap();
    assert_eq!(run.rests(at(1, 5, 1)).1, Rests::Day);
}
