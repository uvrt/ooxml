//! The calculator's own rules over made-up sheets: what "not calculated" does, circles,
//! limits, long chains, and the same results whatever is asked first.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{at, number, Never, Sheets, SETUP};
use ooxml_formula::{tokens, Calculation, Cell, Content, Formulas, Reason, Results, Setup, Stopped, TokenKind, Value};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

fn cause(value: &Value) -> (Reason, &str, Cell) {
    match value {
        Value::NotCalculated(cause) => (cause.reason, &cause.name, cause.at),
        other => panic!("calculated: {other:?}"),
    }
}

/// Formulas that read `D!A1`, which is not calculated, errors beside it.
const READ_IT: &[&str] = &[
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
    "ISERROR(D!A1)",
    "_xlfn.IFNA(D!A1,0)",
    "COUNTIF(D!A1:A3,1)",
    "COUNTBLANK(D!A1:A3)",
    "SUMIF(D!A2:A3,1,D!A1:A2)",
    "AVERAGEIFS(D!B1:B3,D!B1:B3,1,D!A1:A3,1)",
    "MATCH(1,D!A1:A3,0)",
    "MATCH(1,D!A2:A3,D!A1)",
    "VLOOKUP(1,D!A1:B3,2,FALSE)",
    "INDEX(D!A1:A3,1)",
    "SUM(INDEX(D!A1:B3,0,1))",
    "YEAR(D!A1)",
    "DATE(\"x\",1,D!A1)",
    "EDATE(TRUE,D!A1)",
    "EOMONTH(D!A1:A3,1)",
    "ROW(INDEX(D!B1:B9,D!A1))",
    "SUMPRODUCT(D!A1:A3)",
    "SUMPRODUCT(1/0,D!A1:A3)",
    "SUMPRODUCT(D!A2:A3,D!A1:A3)",
    "SUMPRODUCT(D!A2:A3*D!A1)",
    "SUMPRODUCT(--ISERROR(D!A1:A3))",
    "ROWS(D!A1:A3*1)",
    "MAX(INDEX(D!A1:A3*1,2))",
    "LEFT(1/0,D!A1)",
    "LEN(D!A1)",
    "EXACT(D!A3,D!A1)",
    "SUBSTITUTE(1/0,1,2,D!A1)",
    "CONCATENATE(1/0,D!A1)",
    "_xlfn.CONCAT(1/0,D!A1:A3)",
    "_xlfn.TEXTJOIN(1/0,TRUE,1,D!A1:A3)",
    "_xlfn.TEXTJOIN(D!A1:A3,1/0,1)",
    "TEXT(1/0,D!A1)",
    "VALUE(D!A1)",
    "RANK(1/0,D!A1:A3)",
    "RANK(1,D!A2:A3,D!A1)",
    "SMALL(D!A1:A3,1/0)",
    "LARGE(1/0,D!A1)",
    "WEEKDAY(-1,D!A1)",
    "SQRT(D!A1)",
    "SUBTOTAL(99,D!A1:A3)",
    "SUBTOTAL(D!A1,D!A2)",
    "SUBTOTAL(9,D!A2,D!A1:A3)",
    "_xlfn.XLOOKUP(1/0,D!A2:A3,D!A1:A2)",
    "_xlfn.XLOOKUP(1,D!A1:A3,D!B1:B3)",
    "_xlfn.XLOOKUP(1,D!A2,D!A2,0,D!A1)",
    "_xlfn.XLOOKUP(9,D!A2,D!A2,D!A1)",
    "LOOKUP(1/0,D!A2:A3,D!A1:A2)",
    "LOOKUP(1/0,D!A1:A3)",
    "NETWORKDAYS(-1,1,D!A1:A3)",
    "WORKDAY(1,0,D!A1:A3)",
    "DATEDIF(-1,1/0,D!A1)",
    "YEARFRAC(D!A1,1,9)",
    "WEEKNUM(-1,D!A1)",
    "TIME(-1,99999,D!A1)",
    "DATEVALUE(D!A1)",
    "SECOND(D!A1)",
    "CHOOSE(D!A1,1,2)",
    "CHOOSE(2,1,D!A1)",
    "_xlfn.IFS(FALSE,1,D!A1,2)",
    "_xlfn.IFS(TRUE,D!A1)",
    "_xlfn.SWITCH(D!A1,1,2)",
    "_xlfn.SWITCH(1,D!A1,2,1,3)",
    "_xlfn.SWITCH(1,2,3,D!A1)",
    "_xlfn.MAXIFS(D!A1:A3,D!B1:B3,\"\")",
    "_xlfn.MINIFS(D!B1:B3,D!A1:A3,1)",
    "MEDIAN(1/0,D!A1:A3)",
    "N(D!A1:A3)",
    "POWER(1/0,D!A1)",
    "EXP(D!A1)",
    "LN(D!A1)",
    "LOG10(D!A1)",
    "CEILING(1/0,D!A1)",
    "FLOOR(D!A1,0)",
    "PROPER(D!A1)",
    "LOOKUP(9.99E+307,D!A1:A3)",
];

#[test]
fn not_calculated_wins_over_errors_and_is_never_swallowed() {
    let mut sheets = Sheets::default();
    sheets.formula(at(2, 1, 1), "FILTER(B1:B9)");
    sheets.put(at(2, 2, 1), number(1.0));
    sheets.error(at(2, 3, 1), "#N/A");
    for text in READ_IT {
        let row = if *text == "D!A1:A3" { 1 } else { 100 };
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
    assert_eq!(sheets.of("INDEX(D!A1:A3,2)"), Value::Number(1.0));
    assert_eq!(sheets.of("_xlfn.XLOOKUP(1,D!A2:A3,D!A2:A3,D!A1)"), Value::Number(1.0));
    for text in [
        "CHOOSE(2,D!A1,3,NOSUCH(1))",
        "_xlfn.IFS(FALSE,D!A1,TRUE,3,D!A1,NOSUCH(1))",
        "_xlfn.SWITCH(2,1,D!A1,2,3,D!A1,NOSUCH(1),D!A1)",
        "_xlfn.SWITCH(9,1,D!A1,2,D!A1,3)",
        "SUM(CHOOSE(1,D!A2:A2,D!A1:A3),2)",
    ] {
        assert_eq!(sheets.of(text), Value::Number(3.0), "{text}");
    }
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
        ("@A1:A3", Reason::Unsupported, "implicit_intersection_operator"),
        ("[1]!Rate", Reason::Unsupported, "external_name"),
        ("#SPILL!", Reason::Unsupported, "#SPILL!"),
        ("[1]Prices!A1", Reason::Reference, "[1]Prices"),
        ("'Q3 sales'!A1", Reason::Reference, "'Q3 sales'"),
        ("Markup*2", Reason::Reference, "Markup"),
        ("Stock!Markup*2", Reason::Reference, "Stock!Markup"),
        ("Stock!(1)", Reason::Unreadable, "formula"),
        ("Sales[Price]", Reason::Reference, "Sales[Price]"),
        ("_xlfn.Filter(1,2,3)", Reason::UnknownFunction, "_xlfn.Filter"),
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
    assert_eq!(sheets.of("COUNT(D!Rates)"), Value::Number(0.0));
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
    // the letters of a code are others in another language's Excel
    elsewhere = Setup {
        english: false,
        ..SETUP
    };
    sheets.formula(here, "TEXT(1,\"0\")");
    let value = Calculation::new(&sheets, &Never, elsewhere).value(here).unwrap();
    assert_eq!(cause(&value), (Reason::Unmeasured, "application_locale", here));
}

/// Text cut in three gives itself back when joined, wherever it is cut.
#[test]
fn the_parts_of_a_text_joined_are_the_text() {
    const LETTERS: [char; 12] = ['a', 'B', ' ', 'é', 'Å', 'ž', '€', '1', '.', '*', '-', 'ß'];
    let mut sheets = Sheets::default();
    for seed in 0..300 {
        let mut made = Made(seed);
        let length = made.below(9);
        let text: String = (0..length).map(|_| LETTERS[made.below(12)]).collect();
        sheets.text(at(2, 1, 1), &text);
        let (from, count) = (made.below(length + 2), made.below(length + 2));
        let after = length.saturating_sub(from + count);
        let same = |formula: String, sheets: &mut Sheets| {
            assert_eq!(
                sheets.of(&formula),
                Value::Text(text.as_str().into()),
                "{text:?}: {formula}"
            );
        };
        let parts = format!("LEFT(D!A1,{from}),MID(D!A1,{},{count}),RIGHT(D!A1,{after})", from + 1);
        same(format!("CONCATENATE({parts})"), &mut sheets);
        same(format!("_xlfn.CONCAT({parts})"), &mut sheets);
        same(format!("_xlfn.TEXTJOIN(\"\",FALSE,{parts})"), &mut sheets);
        let part = format!("MID(D!A1,{},{count})", from + 1);
        same(format!("REPLACE(D!A1,{},{count},{part})", from + 1), &mut sheets);
        same(format!("SUBSTITUTE(D!A1,\"B\",\"B\",{})", from + 1), &mut sheets);
        let found = format!("EXACT(MID(D!A1,FIND({part},D!A1),LEN({part})),{part})");
        assert_eq!(sheets.of(&found), Value::Bool(true), "{text:?}: {found}");
    }
}

/// `XLOOKUP` finds what `INDEX` and `MATCH` do, and in a range in order the nearest too; the
/// numbers at every place are the range's, in order.
#[test]
fn a_lookup_or_a_place_is_what_older_formulas_say() {
    let mut found = 0;
    for seed in 0..200 {
        let mut made = Made(seed);
        let mut sheets = Sheets::default();
        let mut numbers: Vec<_> = (0..8).map(|_| made.below(9) as f64).collect();
        let in_order = seed % 2 == 0;
        if in_order {
            numbers.sort_by(f64::total_cmp);
        }
        for (row, n) in (1..).zip(&numbers) {
            let cell = at(2, row, 1);
            match made.below(6) {
                0 if !in_order => sheets.text(cell, ["b", "B", "*"][made.below(3)]),
                1 if !in_order => sheets.put(cell, Content::Value(Value::Bool(true))),
                _ => sheets.put(cell, number(*n)),
            }
            sheets.put(at(2, row, 2), number(f64::from(row)));
        }
        let mut same = |one: String, two: String| {
            let (one_is, two_is) = (sheets.of(&one), sheets.of(&two));
            assert_eq!(one_is, two_is, "seed {seed}: {one}, {two}");
            found += usize::from(matches!(one_is, Value::Number(_)));
        };
        for wanted in ["4", "\"b\"", "TRUE", "4.5"] {
            let older = |kind| format!("INDEX(D!B1:B8,MATCH({wanted},D!A1:A8,{kind}))");
            let newer = |more: &str| format!("_xlfn.XLOOKUP({wanted},D!A1:A8,D!B1:B8{more})");
            same(newer(""), older("0"));
            if in_order && wanted.starts_with('4') {
                same(newer(",,-1,-1"), older("1"));
                same(newer(",0,-1,-1"), format!("IFERROR({},0)", older("1")));
                let count = |test: &str| format!("COUNTIF(D!A1:A8,\"{test}{wanted}\")");
                let next = format!("IF({0}<8,{0}+1,NA())", count("<"));
                same(newer(",,1"), next);
            }
        }
        if in_order {
            for place in 1..=8 {
                same(format!("SMALL(D!A1:A8,{place})"), format!("D!A{place}"));
                same(format!("LARGE(D!A1:A8,{place})"), format!("D!A{}", 9 - place));
                let before = format!("COUNTIF(D!A1:A8,\"<\"&D!A{place})+1");
                same(format!("RANK(D!A{place},D!A1:A8,1)"), before);
            }
        }
    }
    assert!(found > 3000, "{found}");
}

/// A value above all of its kind finds the last of them, whatever is between; where one of
/// them is above it, in no order, nothing is found but not calculated.
#[test]
fn the_last_of_a_kind_is_found_by_a_value_above_them_all() {
    let (mut found, mut not) = (0, 0);
    for seed in 0..60 {
        let mut made = Made(seed);
        let mut sheets = Sheets::default();
        let (mut numbers, mut texts) = (Vec::new(), Vec::new());
        for row in 1..=30 {
            let cell = at(2, row, 1);
            match made.below(6) {
                0 => {}
                1 => sheets.error(cell, "#N/A"),
                2 => sheets.put(cell, Content::Value(Value::Bool(true))),
                3 => {
                    let text = ["b", "k", "Total", "c"][made.below(4)];
                    texts.push((row, text));
                    sheets.text(cell, text);
                }
                _ => {
                    numbers.push((row, made.below(50)));
                    sheets.put(cell, number(numbers.last().unwrap().1 as f64));
                }
            }
        }
        // the ranges end where they may, over one column kept
        for end in 1..=30 {
            let last = |lines: &mut dyn Iterator<Item = u32>| lines.filter(|row| *row <= end).last();
            let last_text = last(&mut texts.iter().map(|(row, _)| *row));
            for (wanted, line) in [
                ("9.99E+307", last(&mut numbers.iter().map(|(row, _)| *row))),
                ("\"zzz\"", last_text),
                ("REPT(\"z\",255)", last_text),
            ] {
                let is = sheets.of(&format!("IFERROR(MATCH({wanted},D!A1:A{end}),0)"));
                assert_eq!(
                    is,
                    Value::Number(f64::from(line.unwrap_or(0))),
                    "seed {seed}: {wanted} to {end}"
                );
            }
            let among = numbers.iter().filter(|(row, _)| *row <= end);
            let (count, greatest) = among.clone().fold((0u32, 0), |(n, most), (_, v)| (n + 1, most.max(*v)));
            let in_order = among.clone().is_sorted_by_key(|(_, v)| *v);
            for wanted in [greatest, greatest + 1] {
                let is = sheets.of(&format!("IFERROR(MATCH({wanted},D!A1:A{end}),0)"));
                if count == end {
                    continue; // nothing between: found by halves
                }
                if in_order || count == 0 || wanted > greatest {
                    let line = last(&mut among.clone().map(|(row, _)| *row)).unwrap_or(0);
                    assert_eq!(is, Value::Number(f64::from(line)), "seed {seed}: {wanted} to {end}");
                    found += 1;
                } else {
                    assert_eq!(cause(&is).1, "lookup_order", "seed {seed}: {wanted} to {end}");
                    not += 1;
                }
            }
        }
    }
    assert!(found > 1000 && not > 400, "{found} found, {not} not");
}

/// `FLOOR` and `CEILING` are multiples with the number between them, `LN` and `LOG10` give
/// `EXP` and a power of ten back, `MEDIAN` has as many below as above, and `MAXIFS` is the
/// greatest of what meets the condition.
#[test]
fn the_newer_functions_agree_with_the_older() {
    for seed in 0..400 {
        let mut made = Made(seed);
        let mut sheets = Sheets::default();
        let count = u32::try_from(made.below(9)).unwrap() + 1;
        let mut met = Vec::new();
        for row in 1..=count {
            let (value, kind) = (made.below(2000) as f64 / 8.0 - 100.0, made.below(3));
            sheets.put(at(2, row, 1), number(value));
            sheets.put(at(2, row, 2), number(kind as f64));
            met.extend((kind == 1).then_some(value));
        }
        let (x, by) = (made.below(100_000) as f64 / 64.0, (made.below(64) + 1) as f64 / 16.0);
        let text = format!("AND(FLOOR({x},{by})<={x},CEILING({x},{by})>={x},CEILING({x},{by})-FLOOR({x},{by})<={by},MOD(CEILING({x},{by}),{by})=0,MOD(FLOOR({x},{by}),{by})=0,-CEILING(-{x},-{by})=-CEILING({x},{by})*-1)");
        assert_eq!(sheets.of(&text), Value::Bool(true), "{text}");
        let all = format!("D!A1:A{count}");
        let text = format!("COUNTIF({all},\"<\"&MEDIAN({all}))=COUNTIF({all},\">\"&MEDIAN({all}))");
        let equal = format!("COUNTIF({all},MEDIAN({all}))<2");
        if sheets.of(&equal) == Value::Bool(true) {
            assert_eq!(sheets.of(&text), Value::Bool(true), "seed {seed}");
        }
        for (name, best) in [
            ("_xlfn.MAXIFS", met.iter().copied().reduce(f64::max)),
            ("_xlfn.MINIFS", met.iter().copied().reduce(f64::min)),
        ] {
            let is = sheets.of(&format!("{name}({all},D!B1:B{count},1)"));
            assert_eq!(is, Value::Number(best.unwrap_or(0.0)), "seed {seed}: {name}");
        }
        let n = (made.below(60_000) + 1) as f64 / 97.0;
        for text in [
            format!("ROUND(EXP(LN({n})),8)=ROUND({n},8)"),
            format!("ROUND(10^LOG10({n}),8)=ROUND({n},8)"),
        ] {
            assert_eq!(sheets.of(&text), Value::Bool(true), "{text}");
        }
    }
}

/// Every logarithm has a value, those of numbers around 1 too, and so has their sum.
#[test]
fn a_column_of_logarithms_has_its_total() {
    const ROWS: u32 = 1000;
    let mut sheets = Sheets::default();
    let mut sums = [0.0, 0.0];
    for row in 1..=ROWS {
        let value = 0.9 + f64::from(row) / 5000.0;
        sheets.put(at(2, row, 1), number(value));
        for (column, name) in [(2, "LN"), (3, "LOG10")] {
            sheets.formula(at(2, row, column), &format!("{name}(D!A{row})"));
            let Value::Number(log) = sheets.value(at(2, row, column)) else {
                panic!("{name}({value})")
            };
            let back = sheets.of(&format!("EXP(D!B{row})"));
            assert!(matches!(back, Value::Number(n) if (n - value).abs() < 1e-15), "{value}");
            sums[column as usize - 2] += log;
        }
    }
    assert_eq!(sheets.of("SUM(D!B1:B1000)"), Value::Number(sums[0]));
    assert_eq!(sheets.of("SUM(D!C1:C1000)"), Value::Number(sums[1]));
}

/// Working days and weeks are those counted day by day; a time's parts give it back; `LOOKUP`
/// finds what `INDEX` and `MATCH` do.
#[test]
fn days_and_times_are_those_counted_one_by_one() {
    let mut sheets = Sheets::default();
    let mut compared = 0;
    for seed in 0..150 {
        let mut made = Made(seed);
        let start = 40_000 + made.below(9000) as i64;
        let off: Vec<_> = (0..6).map(|_| start - 20 + made.below(60) as i64).collect();
        for (row, day) in (1..).zip(&off) {
            sheets.put(at(2, row, 1), number(*day as f64));
        }
        let works = |day: i64| day % 7 > 1 && !off.contains(&day);
        let mut same = |formula: String, expected: f64| {
            assert_eq!(sheets.of(&formula), Value::Number(expected), "seed {seed}: {formula}");
            compared += 1;
        };
        let end = start + made.below(50) as i64;
        let count = (start..=end).filter(|day| works(*day)).count() as f64;
        same(format!("NETWORKDAYS({start},{end},D!A1:A6)"), count);
        if end > start {
            same(format!("NETWORKDAYS({end},{start},D!A1:A6)"), -count);
        }
        let days = 1 + made.below(40);
        let ahead = (start + 1..).filter(|day| works(*day)).nth(days - 1).unwrap();
        same(format!("WORKDAY({start},{days},D!A1:A6)"), ahead as f64);
        let back = (0..start).rev().filter(|day| works(*day)).nth(days - 1).unwrap();
        same(format!("WORKDAY({start},-{days},D!A1:A6)"), back as f64);
        let week = format!("INT(({start}-DATE(YEAR({start}),1,1)+WEEKDAY(DATE(YEAR({start}),1,1))-1)/7)+1");
        let week = format!("WEEKNUM({start})-({week})");
        same(week, 0.0);
        let [hour, minute, second] = [24, 60, 60].map(|units| made.below(units));
        for (part, value) in [("HOUR", hour), ("MINUTE", minute), ("SECOND", second)] {
            same(format!("{part}({start}+TIME({hour},{minute},{second}))"), value as f64);
        }
        for (row, n) in (1..).zip(&off) {
            sheets.put(at(2, row, 2), number(1.0 / (n % 3) as f64));
        }
        let wanted = made.below(60) as i64 + start - 20;
        let range = |formula: &str| formula.replace('#', &wanted.to_string());
        for (one, two) in [
            ("LOOKUP(#,D!A1:A6,D!B1:B6)", "INDEX(D!B1:B6,MATCH(#,D!A1:A6))"),
            ("LOOKUP(#,D!A1:B6)", "VLOOKUP(#,D!A1:B6,2)"),
            ("LOOKUP(#,D!A1:A6*1,D!B1)", "INDEX(D!B1:G1,MATCH(#,INDEX(D!A1:A6*1,0)))"),
        ] {
            let (one, two) = (range(one), range(two));
            assert_eq!(sheets.of(&one), sheets.of(&two), "seed {seed}: {one}, {two}");
        }
    }
    assert!(compared > 1100, "{compared}");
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
fn a_shared_formula_past_the_edge_goes_on_at_the_other_side() {
    let mut sheets = Sheets::default();
    for (row, column, n) in [(1, 1, 5.0), (2, 1, 6.0), (1, 2, 1.0), (1, 4, 7.0)] {
        sheets.put(at(1, row, column), number(n));
    }
    // the formula, its first cell, another it is shared with, and Excel's value there
    for (text, first, member, value) in [
        ("A1048576+1", (1, 6), (2, 6), 6.0),
        ("A1048576+1", (1, 6), (3, 6), 7.0),
        ("XFD1+1", (5, 3), (5, 4), 6.0),
        ("SUM(XFC1:XFD1)", (6, 3), (6, 4), 13.0),
        ("SUM(A1048575:A1048576)", (8, 4), (9, 4), 11.0),
        ("SUM(XFD:XFD)", (10, 3), (10, 4), 11.0),
    ] {
        let (first, member) = (at(1, first.0, first.1), at(1, member.0, member.1));
        sheets.formula(first, text);
        let shared = sheets.cells[&first].clone();
        sheets.put(member, shared);
        assert_eq!(alone(&sheets, member).0, Value::Number(value), "{text}");
        sheets.cells.remove(&first);
        sheets.cells.remove(&member);
    }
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
    let mut sheets = Sheets::default();
    for row in 1..=5000 {
        sheets.formula(at(1, row, 1), &format!("A{}+1", row + 1));
    }
    let limit = Setup { cells: 100, ..SETUP };
    let mut short = Calculation::new(&sheets, &Never, limit);
    assert_eq!(short.value(at(1, 1, 1)), Err(Stopped::Limit));
    let cancel = After(AtomicU32::new(2));
    let mut calculation = Calculation::new(&sheets, &cancel, SETUP);
    assert_eq!(calculation.value(at(1, 1, 1)), Err(Stopped::Cancelled));
    assert_eq!(
        calculation.value(at(1, 4990, 1)),
        Ok(Value::Number(11.0)),
        "no cell was left open"
    );
}

#[test]
fn a_host_that_stops_ends_the_calculation_and_the_same_cell_asked_again_has_its_value() {
    let mut sheets = Sheets::default();
    sheets.put(at(2, 1, 1), number(2.0));
    let readers = [
        "D!A1",
        "D!A1+1",
        "SUM(D!A1:A3)",
        "IFERROR(D!A1,0)",
        "IF(D!A1,1,2)",
        "D!A1:A9",
        "COUNTIF(D!A1:A3,2)",
        "VLOOKUP(2,D!A1:A3,1)",
    ];
    for (row, text) in (1..).zip(readers) {
        sheets.formula(at(1, row, 1), text);
        sheets.formula(at(1, row, 2), &format!("7+SUM(A{row}:A{row},1)"));
    }
    sheets.formula(at(1, 1, 3), "SUM(A1:B8)");
    let mut asked: Vec<Cell> = (1..=8)
        .filter(|r| *r != 6)
        .flat_map(|r| [at(1, r, 2), at(1, r, 1)])
        .collect();
    asked.extend([at(1, 1, 3), at(2, 1, 1)]);
    let whole: Vec<_> = asked.iter().map(|cell| alone(&sheets, *cell).0).collect();
    for cell in &asked {
        sheets.stops = Some(at(2, 1, 1));
        let mut stopped = Calculation::new(&sheets, &Never, SETUP);
        assert_eq!(stopped.value(*cell), Err(Stopped::Cancelled), "{cell:?}");
        assert_eq!(stopped.value(*cell), Err(Stopped::Cancelled), "{cell:?}");
        // what it kept, gone on with: no cell left open, none with a value made without the cell
        let kept = stopped.into_results();
        sheets.stops = None;
        let mut again = Calculation::new(&sheets, &Never, SETUP).with(kept);
        for (cell, value) in asked.iter().zip(&whole) {
            assert_eq!(again.value(*cell).as_ref(), Ok(value), "{cell:?}");
        }
    }
}

/// A cell's value asked for alone, and whether it rests on an unverified one.
fn alone(sheets: &Sheets, cell: Cell) -> (Value, bool) {
    let mut calculation = Calculation::new(sheets, &Never, SETUP);
    let value = calculation.value(cell).unwrap();
    (value, calculation.rests(cell).0)
}

#[test]
fn what_is_withheld_is_told_of_the_formula_that_reads_it() {
    let mut sheets = Sheets {
        secret: "Zephyr",
        ..Sheets::default()
    };
    sheets.put(at(2, 1, 1), Content::Withheld);
    sheets.text(at(2, 1, 2), "Zeph");
    let readers = [
        "D!A1:A3", // in row 1: D!A1
        "D!A1+1",
        "SUM(D!A1:B9)",
        "IF(D!A1,1,2)",
        "IFERROR(D!A1,0)",
        "D!B1&\"yr\"",
        "COUNTIF(D!A1:A9,1)", // the range is kept, each reader named for itself
        "COUNTIF(D!A1:A9,1)",
        "MATCH(1,D!A1:A12,0)",
        "INDEX(D!A1:B2,1,1)",
        "SUMPRODUCT(D!A1:A9)",
        "SUMPRODUCT((D!A1:A9=1)*1)",
        "SUMPRODUCT(--(D!A1=D!B1:B2))",
        "COLUMNS(D!A1:B2*1)",
    ];
    for (row, text) in (1..).zip(readers) {
        sheets.formula(at(1, row, 1), text);
        sheets.formula(at(1, row, 2), &format!("A{row}&\"\""));
        sheets.formula(at(1, row, 3), &format!("IFERROR(SUM(B{row}:B{row},1/0),0)"));
        for column in [3, 1, 2] {
            let found = alone(&sheets, at(1, row, column));
            assert_eq!(cause(&found.0), (Reason::Withheld, "", at(1, row, 1)), "{text}");
        }
    }
    // hidden further down than a range is kept, past a cell that is not calculated
    sheets.hidden = Some(at(2, 9, 4));
    sheets.formula(at(2, 2, 4), "NOSUCH()");
    sheets.formula(at(3, 1, 1), "COUNTIF(D!D1:D5,1)");
    sheets.formula(at(3, 2, 1), "COUNTIF(D!D1:D9,1)");
    let mut run = Calculation::new(&sheets, &Never, SETUP);
    let causes = [1, 2].map(|row| run.value(at(3, row, 1)).unwrap());
    assert_eq!(cause(&causes[0]).0, Reason::UnknownFunction);
    assert_eq!(cause(&causes[1]), (Reason::Withheld, "", at(3, 2, 1)));
    // read by no branch taken; a cell asked for itself
    assert_eq!(sheets.of("IF(TRUE,D!B1,D!A1)"), Value::Text("Zeph".into()));
    assert_eq!(cause(&sheets.value(at(2, 1, 1))), (Reason::Withheld, "", at(2, 1, 1)));
}

#[test]
fn a_value_says_that_it_rests_on_an_unverified_one() {
    let mut sheets = Sheets::default();
    sheets.put(at(2, 1, 1), Content::Unverified(Value::Number(2.0)));
    for (text, rests) in [
        ("D!A1", true),
        ("SUM(D!A:A)", true),
        ("IF(FALSE,D!A1,1)", false),
        ("IF(D!A1,1,2)", true),
        ("D!A1+NOSUCH()", false), // not calculated
        ("1", false),
        ("COUNTIF(D!A1:A9,3)", true),
        ("COUNTIF(D!A2:A9,3)", false),
        ("MATCH(2,D!A1:A9)", true),
        ("INDEX(D!A1:A9,2)", false),
        ("INDEX(D!A1:A9,1)", true),
        ("SUMPRODUCT(D!A1:A9)", true),
        ("SUMPRODUCT(1*(D!A2:A9=D!A1))", true),
        ("SUMPRODUCT(1*(D!A2:A9=1))", false),
        ("INDEX(D!A1:A9*1,1)", true),
    ] {
        sheets.formula(at(1, 1, 1), text);
        sheets.formula(at(1, 1, 2), "A1");
        sheets.formula(at(1, 1, 3), "SUM(B1:B2)");
        for column in 1..=3 {
            assert_eq!(alone(&sheets, at(1, 1, column)).1, rests, "{text}, column {column}");
        }
    }
    assert!(alone(&sheets, at(2, 1, 1)).1);
}

/// Cancelled at the look after the first few.
struct After(AtomicU32);
impl ooxml_base::Cancel for After {
    fn is_cancelled(&self) -> bool {
        self.0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
            .is_err()
    }
}

#[test]
fn a_cap_or_a_stop_never_gives_another_value() {
    let mut sheets = Sheets::default();
    sheets.put(at(1, 1, 1), Content::Unverified(Value::Number(1.0)));
    for row in 2..=1200 {
        sheets.formula(at(1, row, 1), &format!("A{}+1", row - 1));
        sheets.formula(at(1, row, 2), &format!("\"a longer text \"&A{row}"));
        sheets.formula(at(1, row, 3), &format!("SUM(A{row},NOSUCH{row}())"));
        sheets.formula(
            at(1, row, 4),
            &format!("MATCH(A{row},A$1:A{row})+COUNTIF(A$1:A{row},A{row})"),
        );
        let lookup = format!("ROWS(B$1:B9*1)+MATCH(A{row},INDEX(A$1:A{row}*1,0),0)");
        sheets.formula(
            at(1, row, 5),
            &format!("SUMPRODUCT((A$1:A{row}<9)*1,A$1:A{row})+{lookup}"),
        );
    }
    let asked: Vec<Cell> = (2..=1200)
        .rev()
        .step_by(23)
        .flat_map(|r| (1..=5).map(move |c| at(1, r, c)))
        .collect();
    let alone: Vec<_> = asked.iter().map(|cell| alone(&sheets, *cell)).collect();
    let mut whole = Calculation::new(&sheets, &Never, SETUP);
    for (cell, value) in asked.iter().zip(&alone) {
        assert_eq!(whole.value(*cell).as_ref(), Ok(&value.0));
    }
    let results = whole.into_results();
    let full = results.bytes();

    // taken out and put back: all there, nothing read or calculated again
    let nothing = Setup {
        cells: 0,
        bytes: 0,
        ..SETUP
    };
    let mut again = Calculation::new(&sheets, &Never, nothing).with(results);
    for (cell, value) in asked.iter().zip(&alone) {
        let found = again.value(*cell).unwrap();
        assert_eq!((&found, again.rests(*cell).0), (&value.0, value.1));
    }

    let (mut stops, mut values) = ([0; 2], 0);
    for part in 0..=20 {
        let bytes = full / 20 * part;
        let cells = 400 * part as u64;
        for (setup, looks) in [
            (Setup { bytes, ..SETUP }, u32::MAX),
            (Setup { cells, ..SETUP }, u32::MAX),
            (SETUP, u32::try_from(part).unwrap()),
        ] {
            let mut results = Results::default();
            for (cell, value) in asked.iter().zip(&alone) {
                let cancel = After(AtomicU32::new(looks));
                let mut run = Calculation::new(&sheets, &cancel, setup).with(results);
                match run.value(*cell) {
                    Ok(found) => {
                        assert_eq!((&found, run.rests(*cell).0), (&value.0, value.1), "{cell:?}");
                        values += 1;
                        results = run.into_results();
                    }
                    Err(stopped) => {
                        stops[usize::from(stopped == Stopped::Cancelled)] += 1;
                        // let go, or kept with what was finished
                        results = if part % 2 == 0 {
                            Results::default()
                        } else {
                            run.into_results()
                        };
                    }
                }
            }
        }
    }
    assert!(stops[0] > 100 && stops[1] > 20 && values > 500, "{stops:?} {values}");
}

/// What a lookup or count over `D!A1:A{rows}` comes to from the cells one by one, each a
/// range of its own; the cause of a cell that is not calculated first.
fn by_cell(sheets: &mut Sheets, kind: usize, wanted: &str, rows: u32) -> Value {
    let calculated = sheets.of(&format!("COUNTA(D!A1:A{rows})"));
    if matches!(calculated, Value::NotCalculated(_)) {
        return calculated;
    }
    if kind == 3 {
        let Value::Number(wanted) = sheets.of(wanted) else {
            panic!("a number")
        };
        let numbers = (1..=rows).filter_map(|row| match sheets.value(at(2, row, 1)) {
            Value::Number(n) => Some((row, n)),
            _ => None,
        });
        let numbers: Vec<_> = numbers.collect();
        if numbers.len() < rows as usize && !numbers.is_sorted_by(|a, b| a.1 <= b.1) {
            if numbers.iter().any(|n| n.1 >= wanted) {
                return sheets.of("\"1.5x\"+0"); // not calculated
            }
            return Value::Number(f64::from(numbers[numbers.len() - 1].0));
        }
        let (mut from, mut to) = (0, numbers.len());
        while from < to {
            let middle = (from + to - 1) / 2;
            if numbers[middle].1 == wanted {
                let same = numbers[middle..].iter().take_while(|n| n.1 == wanted).count();
                from = middle + same;
                break;
            }
            if numbers[middle].1 < wanted {
                from = middle + 1;
            } else {
                to = middle;
            }
        }
        let found = from.checked_sub(1).map(|i| f64::from(numbers[i].0));
        return found.map_or_else(|| sheets.of("NA()"), Value::Number);
    }
    let mut sum = 0.0;
    for row in 1..=rows {
        let one = sheets.of(&match kind {
            0 => format!("COUNTIF(D!A{row}:A{row},{wanted})"),
            1 => format!("SUMIFS(D!B{row}:B{row},D!A{row}:A{row},{wanted})"),
            _ => format!("_xlfn.IFNA(MATCH({wanted},D!A{row}:A{row},0)*{row},0)"),
        });
        match one {
            Value::Number(n) if kind == 2 && n > 0.0 => return Value::Number(n),
            Value::Number(n) => sum += n,
            other => return other,
        }
    }
    if kind == 2 {
        return sheets.of("NA()");
    }
    Value::Number(sum)
}

#[test]
fn a_range_kept_gives_what_its_cells_one_by_one_do() {
    let wanted = [
        "2", "\"2\"", "\"b\"", "\"B*\"", "\"?\"", "\">1\"", "\"<>2\"", "TRUE", "\"\"", "\"#N/A\"", "\"1.5x\"",
    ];
    let (mut values, mut not) = (0, 0);
    for seed in 0..60 {
        let mut made = Made(seed);
        let mut sheets = Sheets::default();
        for row in 1..=12 {
            let cell = at(2, row, 1);
            match made.below(if seed % 2 == 0 { 13 } else { 7 }) {
                0..=2 => sheets.put(cell, number(made.below(4) as f64)),
                3 => sheets.formula(cell, &format!("{}+0", made.below(4))),
                4 => sheets.text(cell, ["b", "B", "bb", ""][made.below(4)]),
                5 => {}
                6 if row > 8 => sheets.formula(cell, "NOSUCH()"),
                7 => sheets.text(cell, ["2", "1.5x", "x"][made.below(3)]),
                8 => sheets.error(cell, "#N/A"),
                9 => sheets.put(cell, Content::Value(Value::Bool(made.below(2) == 0))),
                10 => sheets.put(cell, Content::Unverified(Value::Number(2.0))),
                _ => sheets.put(cell, number(f64::from(row))),
            }
            sheets.put(at(2, row, 2), number(f64::from(row) / 8.0));
        }
        let here = at(1, 100, 1);
        let mut cases = Vec::new();
        for rows in [7, 3, 12] {
            for kind in 0..4 {
                for wanted in &wanted[..if kind == 3 { 1 } else { wanted.len() }] {
                    let expected = by_cell(&mut sheets, kind, wanted, rows);
                    let text = match kind {
                        0 => format!("COUNTIF(D!A$1:A${rows},{wanted})"),
                        1 => format!("SUMIFS(D!B$1:B${rows},D!A$1:A${rows},{wanted})"),
                        2 => format!("MATCH({wanted},D!A$1:A${rows},0)"),
                        _ => format!("MATCH({wanted},D!A$1:A${rows},1)"),
                    };
                    cases.push((text, expected));
                }
            }
        }
        for (row, (text, _)) in (1..).zip(&cases) {
            sheets.formula(at(3, row, 1), text);
        }
        for bytes in [usize::MAX, 14_000] {
            let new = || Calculation::new(&sheets, &Never, Setup { bytes, ..SETUP });
            let mut run = new();
            for (row, (text, expected)) in (1..).zip(&cases) {
                let found = run.value(at(3, row, 1)).unwrap_or_else(|_| {
                    run = new(); // no room beside what is kept, as the host begins again
                    run.value(at(3, row, 1)).unwrap()
                });
                match (&found, expected) {
                    // a doubt of its own is told of the formula it is in
                    (Value::NotCalculated(a), Value::NotCalculated(b)) if b.at == here => {
                        assert_eq!((a.reason, a.at), (b.reason, at(3, row, 1)), "seed {seed}: {text}");
                    }
                    _ => assert_eq!(&found, expected, "seed {seed}: {text}"),
                }
                values += usize::from(!matches!(found, Value::NotCalculated(_)));
                not += usize::from(matches!(found, Value::NotCalculated(_)));
            }
        }
    }
    assert!(values > 3000 && not > 500, "{values} {not}");
}

#[test]
fn a_range_many_formulas_look_into_is_read_once_and_on_from_there() {
    const ROWS: u32 = 3000;
    let mut sheets = Sheets::default();
    for row in 1..=ROWS {
        sheets.put(at(2, row, 1), number(f64::from(row * 7 % ROWS)));
        sheets.formula(at(2, row, 2), &format!("A{row}*2"));
        sheets.text(at(2, row, 3), &format!("Item {}", row % 100));
        for (column, text) in (1..).zip([
            format!("VLOOKUP(D!A{row},D!A$1:B${ROWS},2,FALSE)"),
            format!("COUNTIF(D!C$1:C${ROWS},D!C{row})"),
            format!("COUNTIF(D!C$1:C{row},D!C{row})"), // ever longer
            format!("SUMIFS(D!B$1:B${ROWS},D!A$1:A${ROWS},D!A{row},D!C$1:C${ROWS},\"item*\")"),
            format!("INDEX(D!B:B,MATCH(D!B{row},D!B:B,0))"),
        ]) {
            sheets.formula(at(1, row, column), &text);
        }
    }
    let expected = |row: u32| {
        // 7 and 3000 have no common factor: every number is there once
        let double = f64::from(row * 7 % ROWS) * 2.0;
        [double, 30.0, f64::from(row.div_ceil(100)), double, double]
    };
    let cells = 60 * u64::from(ROWS);
    for down in [true, false] {
        let mut run = Calculation::new(&sheets, &Never, Setup { cells, ..SETUP });
        for step in 1..=ROWS {
            let row = if down { step } else { ROWS + 1 - step };
            for (column, value) in (1..).zip(expected(row)) {
                assert_eq!(
                    run.value(at(1, row, column)),
                    Ok(Value::Number(value)),
                    "{row} {column}"
                );
            }
        }
    }
    // it counts among the results' bytes; with no room for it only the time is another
    sheets.formula(at(3, 1, 1), &format!("COUNTA(D!B1:B{ROWS})"));
    sheets.formula(at(3, 1, 2), &format!("COUNTIF(D!B1:B{ROWS},2)"));
    let bytes = [1, 2].map(|column| {
        let mut run = Calculation::new(&sheets, &Never, SETUP);
        run.value(at(3, 1, column)).unwrap();
        run.into_results().bytes()
    });
    assert!(bytes[1] > bytes[0] + 8 * ROWS as usize, "{bytes:?}");
    let bytes = 2 * bytes[0] + 40_000;
    let mut run = Calculation::new(&sheets, &Never, Setup { bytes, ..SETUP });
    for row in (1..=ROWS).step_by(200) {
        for (column, value) in (1..).zip(expected(row)) {
            assert_eq!(
                run.value(at(1, row, column)),
                Ok(Value::Number(value)),
                "{row} {column}"
            );
        }
    }
}

#[test]
fn a_count_in_a_part_of_a_range_read_whole_costs_no_walk_through_it() {
    const ROWS: u32 = 60_000;
    let mut sheets = Sheets::default();
    for row in 1..=ROWS {
        sheets.put(at(1, row, 1), number(7.0));
        sheets.formula(at(1, row, 2), &format!("COUNTIF(A$1:A{row},A{row})"));
    }
    sheets.formula(at(1, 1, 3), &format!("COUNTIF(A$1:A${ROWS},7)"));
    let start = std::time::Instant::now();
    let mut run = Calculation::new(&sheets, &Never, SETUP);
    assert_eq!(run.value(at(1, 1, 3)), Ok(Value::Number(f64::from(ROWS))));
    for row in 1..=ROWS {
        assert_eq!(run.value(at(1, row, 2)), Ok(Value::Number(f64::from(row))));
    }
    // ROWS * ROWS / 2 steps took 219 s where this takes less than 1
    let took = start.elapsed();
    assert!(took.as_secs() < 30, "{took:?}");
}

/// Cancelled a while after it began, however few cells it read.
struct Late(std::time::Instant);
impl ooxml_base::Cancel for Late {
    fn is_cancelled(&self) -> bool {
        self.0.elapsed().as_millis() > 50
    }
}

#[test]
fn a_long_text_and_a_pattern_count_and_stop_as_the_cells_they_take_the_time_of() {
    let mut sheets = Sheets::default();
    for row in 1..=2000 {
        sheets.text(at(2, row, 1), &"a".repeat(32_767));
    }
    // each `a` of the text begins the pattern again, and only its end is another
    let pattern = format!("\"*{}b?\"", "a".repeat(250));
    for text in [
        format!("COUNTIF(D!A1:A2000,{pattern})"),
        format!("MATCH({pattern},D!A1:A2000,0)"),
    ] {
        sheets.formula(at(1, 1, 1), &text);
        let few = Setup {
            cells: 3_000_000,
            ..SETUP
        };
        let start = std::time::Instant::now();
        let stopped = Calculation::new(&sheets, &Never, few).value(at(1, 1, 1));
        assert_eq!(stopped, Err(Stopped::Limit), "{text}");
        let stopped = Calculation::new(&sheets, &Late(start), SETUP).value(at(1, 1, 1));
        assert_eq!(stopped, Err(Stopped::Cancelled), "{text}");
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }
}

#[test]
fn a_function_calculates_the_cells_it_reaches_and_no_circle_beside_them() {
    let mut sheets = Sheets::default();
    for (row, text) in (1..).zip(["2+1", "A1*2", "A2*2", "A3+1"]) {
        sheets.formula(at(1, row, 1), text);
    }
    // the cells added are as many as those tested: B1:B3 from B1
    sheets.formula(at(1, 3, 2), "A4+10");
    assert_eq!(sheets.of("SUMIF(A1:A3,\">6\",B1)"), Value::Number(23.0));
    assert_eq!(sheets.of("INDEX(A1:A100,2)"), Value::Number(6.0)); // holds its own cell
    assert_eq!(sheets.of("ROW(A100)+ROWS(A1:A100)+COLUMN()"), Value::Number(201.0));
    for text in [
        "COUNTIF(A1:A100,6)",
        "MATCH(6,A1:A100,0)",
        "MATCH(6,A1:A100)",
        "EDATE(A1:A100,1)",
        "DATE(\"x\",1,A100)",
    ] {
        assert_eq!(cause(&sheets.of(text)), (Reason::Circular, "", at(1, 100, 1)), "{text}");
    }
}

#[test]
fn texts_asked_one_by_one_count_toward_the_cap() {
    let mut sheets = Sheets::default();
    let mut results = Results::default();
    for row in 1..=200 {
        sheets.formula(at(1, row, 1), &format!("\"{}\"&{row}", "x".repeat(200)));
    }
    for row in 1..=200 {
        let mut run = Calculation::new(&sheets, &Never, SETUP).with(results);
        run.value(at(1, row, 1)).unwrap();
        results = run.into_results();
    }
    assert!(results.bytes() > 200 * 200, "{}", results.bytes());
}

#[test]
fn long_formulas_are_let_go_by_their_bytes_and_read_again_the_same() {
    // few of them, each of many bytes: 16 MiB are kept, and the one that goes past it
    let (mut formulas, most) = (Formulas::default(), 16 << 20);
    let text = |n: u32| format!("{n}{}", "+(1.5*2)".repeat(900));
    let first = formulas.read(&text(0), at(1, 1, 1));
    let one = formulas.bytes();
    let (mut let_go, mut before) = (0, one);
    for n in 1..=u32::try_from(3 * most / one).unwrap() {
        formulas.read(&text(n), at(1, 1, 1));
        assert!(formulas.bytes() < most + 2 * one, "{} bytes", formulas.bytes());
        let_go += u32::from(formulas.bytes() < before);
        before = formulas.bytes();
    }
    assert!(let_go >= 2 && formulas.len() < 65_536, "let go {let_go} times");
    let again = formulas.read(&text(0), at(1, 1, 1));
    assert!(!Arc::ptr_eq(&first, &again), "let go of");
    assert_eq!(format!("{first:?}"), format!("{again:?}"));
}

#[test]
fn more_formulas_than_are_known_are_read_again_the_same() {
    let mut formulas = Formulas::default();
    let mut sheets = Sheets::default();
    let mut most = 0;
    for row in 1..=70_000 {
        // every one different, and the first again after the known ones were let go
        let text = format!("{row}+1");
        sheets.read.push(formulas.read(&text, at(1, row, 1)));
        sheets.read.push(formulas.read("1+1", at(1, row, 2)));
        most = most.max(formulas.len());
        for column in 1..=2 {
            sheets.put(at(1, row, column), Content::Formula(u64::from(2 * row + column - 3)));
        }
    }
    assert!(
        most <= 65_536 && formulas.len() < 65_536 && formulas.bytes() > 0,
        "{most}"
    );
    let mut run = Calculation::new(&sheets, &Never, SETUP);
    for row in 1..=70_000 {
        assert_eq!(run.value(at(1, row, 1)), Ok(Value::Number(f64::from(row) + 1.0)));
        assert_eq!(run.value(at(1, row, 2)), Ok(Value::Number(2.0)));
    }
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

    fn area(&mut self) -> String {
        const COLUMNS: [&str; 4] = ["A", "B", "$C", "D"];
        let (from, rows) = (self.below(4), self.below(4) + 1);
        let to = if self.below(3) == 0 { 3 } else { from };
        format!("{}1:{}{rows}", COLUMNS[from], COLUMNS[to])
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
        let (area, like) = (self.area(), self.area());
        match self.below(42) {
            0 => format!("IF({a},{b},{})", self.formula(depth - 1)),
            1 => format!("IFERROR({a},{b})"),
            2 => format!("SUM({a},{b})"),
            3 => format!("AND({a},{b})"),
            4 => format!("COUNT({a},{b})"),
            5 => format!("({a})&({b})"),
            6 => format!("({a})<=({b})"),
            7 => format!("({a})/({b})"),
            8 => format!("({a})-({b})"),
            9 => format!("COUNTIF({area},{a})"),
            10 => format!("COUNTIFS({area},{a},{like},\"<>x\")"),
            11 => format!("SUMIFS({area},{like},{a},{like},\"<>\")"),
            12 => format!("AVERAGEIF({area},{a})"),
            13 => format!("SUMIF({area},\">0\")+COUNTBLANK({area})"),
            14 => format!("MATCH({a},{area},{})", self.below(2)),
            15 => format!("VLOOKUP({a},{area},{},{})", self.below(3) + 1, self.below(2)),
            16 => format!("INDEX({area},{a},{})", self.below(3)),
            17 => format!("_xlfn.IFNA({a},ISNUMBER({b}))"),
            18 => format!("ROUNDUP({a},1)*MOD({b},3)"),
            19 => format!("DATE({a},{b},{})", self.below(40)),
            20 => format!("EDATE({a},{b})+DAY({a})"),
            21 => format!("EOMONTH({a},{})-YEAR({b})*MONTH({a})", self.below(9)),
            22 => format!("ROW({area})*COLUMNS({like})+COLUMN()+ROWS({a})"),
            23 => format!("SUMPRODUCT({a},{b})"),
            24 => format!("SUMPRODUCT(({area}={a})*({like}<>{b}))"),
            25 => format!("SUMPRODUCT(--ISNUMBER({area}),{like},COUNTIF({like},{area}))"),
            26 => format!("SUMPRODUCT(MAX(({a})*{area}),VLOOKUP({b},{like},ROW(A1:A2),0))"),
            27 => format!("MATCH({a},INDEX({area}&{b},0),{})", self.below(2)),
            28 => format!("SUMPRODUCT(IFERROR({a},{area}),ABS(INDEX(({b})*{like},1)))"),
            29 => format!("_xlfn.XLOOKUP({a},{area},{like},{b},{})", self.below(3)),
            30 => format!("RANK({a},{area})+SMALL({like},{})-LARGE({area},2)", self.below(3)),
            31 => format!("SUBTOTAL({},{area},{like})", self.below(12)),
            32 => format!("LEFT({a},{})&TEXT({b},\"0.0\")", self.below(3)),
            33 => format!("_xlfn.TEXTJOIN({a},{b},{area},{like})"),
            35 => format!("CHOOSE({a},{b},{area},{like})"),
            36 => format!("_xlfn.IFS({a},{b},ISNUMBER({b}),{a})"),
            37 => format!("_xlfn.SWITCH({a},{b},{area},{},{like},3)", self.formula(depth - 1)),
            38 => format!("_xlfn.MAXIFS({area},{like},{a})-_xlfn.MINIFS({area},{like},\">0\")"),
            39 => format!("MEDIAN({a},{area})+N({b})"),
            40 => format!("CEILING({a},2)-FLOOR({b},{})", self.below(3)),
            34 => format!("SUMPRODUCT(LEN(MID({area},{},2)))", self.below(3)),
            _ => format!("SUM(INDEX({area},{},1),{b})", self.below(3)),
        }
    }
}

/// A calculation's setup with these limits.
fn within(cells: u64, bytes: usize) -> Setup {
    Setup { cells, bytes, ..SETUP }
}

#[test]
fn arrays_left_open_count_toward_the_cap_and_are_let_go() {
    // each formula holds 40 kB while the one in the row above is calculated
    let mut sheets = Sheets::default();
    sheets.put(at(1, 1, 1), number(1.0));
    sheets.put(at(2, 5000, 1), number(1.0));
    for row in 2..=600 {
        sheets.formula(
            at(1, row, 1),
            &format!("SUMPRODUCT((D!A$1:A$5000=1)*1,D!A$1:A$5000+A{}*0)", row - 1),
        );
    }
    let cap = 1_000_000;
    let mut deep = Calculation::new(&sheets, &Never, within(u64::MAX, cap));
    assert_eq!(deep.value(at(1, 600, 1)), Err(Stopped::Limit));
    // nothing of it stays: one by one there is room for each, in what is left of that run too
    for row in 2..=600 {
        assert_eq!(deep.value(at(1, row, 1)), Ok(Value::Number(1.0)), "{row}");
    }
    assert!(deep.bytes() < cap);
    let mut whole = Calculation::new(&sheets, &Never, SETUP);
    assert_eq!(whole.value(at(1, 600, 1)), Ok(Value::Number(1.0)));
}

#[test]
fn an_array_stopped_for_a_formula_goes_on_where_it_was() {
    // at each of 300 elements the function finds a cell not calculated: begun again each time
    // that would be 45,000 elements
    let mut sheets = Sheets::default();
    sheets.put(at(2, 1, 1), number(1.0));
    for column in 1..=300 {
        if column > 1 {
            sheets.formula(at(2, 1, column), "$A1*1");
        }
        sheets.put(at(2, 3, column), number(f64::from(column)));
    }
    sheets.formula(at(1, 1, 1), "SUMPRODUCT(VLOOKUP(1,D!A1:KN2,D!A3:KN3,0))");
    let mut run = Calculation::new(&sheets, &Never, within(3000, usize::MAX));
    assert_eq!(run.value(at(1, 1, 1)), Ok(Value::Number(300.0)));
}

#[test]
fn elements_count_and_stop_from_the_first_whatever_goes_through_them() {
    let mut sheets = Sheets::default();
    sheets.put(at(2, 3, 1), number(1.0));
    for text in [
        "SUMPRODUCT((D!A:A=\"\")*0.1)",
        "SUMPRODUCT(SUM((D!A:A=\"\")*0.1))",
        "SUMPRODUCT(ROW(D!A:A))",
        "SUMPRODUCT(D!A1:XFD9*1,D!A1:XFD9*1)",
        "ROWS(ROW(D!A:A)*1)",
        "SUM(INDEX((D!A:A=\"\")*1,0))",
        "MATCH(-1,INDEX(ROW(D!A:A)*1,0),0)",
        "SUMPRODUCT(LEN(ROW(D!A:A)))",
        "_xlfn.XLOOKUP(-1,ROW(D!A:A)*1,ROW(D!A:A),2)",
        "SUMPRODUCT(LARGE(ROW(D!A:A)*1,1))",
    ] {
        sheets.formula(at(1, 1, 1), text);
        let run = |cells, looks| {
            let cancel = After(AtomicU32::new(looks));
            Calculation::new(&sheets, &cancel, within(cells, usize::MAX)).value(at(1, 1, 1))
        };
        assert!(run(2_000_000, u32::MAX).is_ok(), "{text}");
        assert_eq!(run(30_000, u32::MAX), Err(Stopped::Limit), "{text}");
        assert_eq!(run(2_000_000, 12), Err(Stopped::Cancelled), "{text}");
        let mut whole = Calculation::new(&sheets, &Never, SETUP);
        assert!(whole.value(at(1, 1, 1)).is_ok() && whole.spent() > 30_000, "{text}");
    }
    // what costs only the cells stored, and what no limit lets begin
    sheets.formula(at(1, 1, 1), "SUMPRODUCT((D!A:A=1)*D!A:A)");
    let mut run = Calculation::new(&sheets, &Never, within(50, 10_000));
    assert_eq!(run.value(at(1, 1, 1)), Ok(Value::Number(1.0)));
    sheets.formula(at(1, 1, 1), "SUMPRODUCT(D!A1:XFD1048576*D!A1:A1048576)");
    sheets.put(at(2, 1_048_576, 16_384), number(1.0));
    let mut run = Calculation::new(&sheets, &Never, within(u64::MAX, 100_000_000));
    assert_eq!(run.value(at(1, 1, 1)), Err(Stopped::Limit));
}

#[test]
fn a_range_many_arrays_are_made_of_is_read_once() {
    let mut sheets = Sheets::default();
    for row in 1..=1000 {
        sheets.put(at(2, row, 1), number(f64::from(row % 7)));
        sheets.formula(at(1, row, 1), &format!("SUMPRODUCT(--(D!A$1:A{row}=3))"));
    }
    // half of 1000 x 1000 elements, gone through by three operations, for an error and for
    // the sum; eight to a cell
    let mut run = Calculation::new(&sheets, &Never, within(330_000, usize::MAX));
    for row in 1..=1000 {
        let count = f64::from((row + 4) / 7);
        assert_eq!(run.value(at(1, row, 1)), Ok(Value::Number(count)), "{row}");
    }
}

/// Every formula whose cells are all known calculated from their values alone, over and over:
/// the naive way. What is left refers to itself somewhere, taken or not.
fn naive(sheets: &Sheets, texts: &[(Cell, String)]) -> Vec<(Cell, Value)> {
    let given = sheets
        .cells
        .iter()
        .filter(|(_, c)| !matches!(c, Content::Formula(_)))
        .map(|(a, c)| (*a, c.clone()));
    let mut known = Sheets {
        cells: given.collect(),
        secret: sheets.secret,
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
    for seed in 0..600 {
        let mut made = Made(seed);
        let mut sheets = Sheets {
            secret: "x12",
            ..Sheets::default()
        };
        let mut texts = Vec::new();
        for row in 1..=6 {
            for column in 1..=4 {
                let cell = at(1, row, column);
                match made.below(9) {
                    0 => {}
                    1 => sheets.put(cell, number(made.below(9) as f64 / 4.0)),
                    2 => sheets.text(cell, ["12", "x", "TRUE", "1.5"][made.below(4)]),
                    3 => sheets.error(cell, "#N/A"),
                    4 if made.below(4) == 0 => sheets.put(cell, Content::Withheld),
                    4 => sheets.put(cell, Content::Unverified(Value::Number(2.0))),
                    _ => {
                        let text = made.formula(2);
                        sheets.formula(cell, &text);
                        texts.push((cell, text));
                    }
                }
            }
        }
        let all: Vec<Cell> = texts.iter().map(|(cell, _)| *cell).collect();
        let alone: Vec<(Value, bool)> = all.iter().map(|cell| alone(&sheets, *cell)).collect();
        let run = |order: Vec<usize>| {
            let mut calculation = Calculation::new(&sheets, &Never, SETUP);
            for i in order {
                for asked in ["first", "again"] {
                    let value = calculation.value(all[i]).unwrap();
                    let found = (value, calculation.rests(all[i]).0);
                    assert_eq!(found, alone[i], "seed {seed}, {asked}: {:?} {texts:?}", all[i]);
                }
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

/// A code of 20 places after the slash or more, up to the longest `TEXT` takes: the fraction of
/// 19 places, filled out.
#[test]
fn a_fraction_of_any_number_of_places_is_written() {
    let mut sheets = Sheets::default();
    for value in ["3.3E-11", "7E-13", "0.567", "1238.567"] {
        let mut written = |places: usize| {
            let code = format!("?/{}", "?".repeat(places));
            let Value::Text(text) = sheets.of(&format!("TEXT({value},\"{code}\")")) else {
                panic!("{value} by {places} places")
            };
            text.to_string()
        };
        let known = written(19);
        for places in [20, 63, 64, 100, 200, 249] {
            assert_eq!(
                written(places),
                format!("{known:<width$}", width = places + known.find('/').unwrap() + 1)
            );
        }
    }
    // the formula the fuzz job found
    let code = format!("\"\"Q\"\"0?????????/{}", "?".repeat(44));
    let Value::Text(text) = sheets.of(&format!("TEXT(1238.567,\"{code}\")")) else {
        panic!("{code}")
    };
    assert_eq!(text.trim_end(), "Q0  1238567/1000");
}
