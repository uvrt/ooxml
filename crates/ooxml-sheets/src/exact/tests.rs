use super::{median, on_step, round_half_away, Partials, Ratio};
use ooxml_base::pyfmt::repr_float;
use serde_json::Value;
use std::path::Path;

fn number(text: &Value) -> f64 {
    text.as_str()
        .and_then(|t| t.parse().ok())
        .expect("a double as repr writes it")
}

fn partials(xs: &[f64]) -> Partials {
    let mut p = Partials::new();
    for x in xs {
        p.add(*x);
    }
    p
}

/// What the module answers for one vector (generate.py's ops).
fn answer(case: &Value) -> f64 {
    let xs: Vec<f64> = case["x"]
        .as_array()
        .map(|a| a.iter().map(number).collect())
        .unwrap_or_default();
    let int = |key: &str| case[key].as_i64().expect("a whole number");
    match case["op"].as_str().unwrap_or_default() {
        "sum" => partials(&xs).sum(),
        "mean" => partials(&xs)
            .exact()
            .div_int(i64::try_from(xs.len()).unwrap())
            .unwrap()
            .to_f64(),
        "median" => median(&xs).unwrap(),
        "share" => {
            let part = usize::try_from(int("part")).unwrap();
            partials(&xs[..part])
                .exact()
                .div(&partials(&xs).exact())
                .unwrap()
                .to_f64()
        }
        "count_share" => Ratio::of(int("n"), int("used")).unwrap().to_f64(),
        "round" => round_half_away(xs[0], i32::try_from(int("digits")).unwrap()),
        "serial_mean" => partials(&xs)
            .exact()
            .div_int(i64::try_from(xs.len()).unwrap())
            .and_then(|m| m.div_int(86_400_000))
            .unwrap()
            .to_f64(),
        other => panic!("unknown op {other}"),
    }
}

/// Every vector of `path` answered to the bit (so -0.0 is not 0.0), and written as repr
/// writes it.
fn check(path: &Path) -> usize {
    let text = std::fs::read_to_string(path).expect("the vectors");
    let mut wrong = Vec::new();
    let mut n = 0;
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).expect("a vector");
        let want = case["want"].as_str().unwrap_or_default();
        let got = answer(&case);
        if want.parse::<f64>().map(f64::to_bits) != Ok(got.to_bits()) {
            wrong.push(format!("{line} -> {} ({got:?})", repr_float(got)));
        } else if repr_float(got) != want {
            wrong.push(format!("{line} -> {} (repr)", repr_float(got)));
        }
        n += 1;
    }
    let bits = wrong.iter().filter(|w| !w.ends_with("(repr)")).count();
    assert!(
        wrong.is_empty(),
        "{} of {n} differ ({bits} in value), first: {}",
        wrong.len(),
        wrong[0]
    );
    n
}

#[test]
fn cpython_vectors_are_equal_to_the_digit() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/exact/vectors.jsonl");
    assert!(check(&path) > 1000);
}

/// The large run: `OOXML_EXACT_VECTORS=<generate.py's output> cargo test -p ooxml-sheets
/// exact -- --ignored`.
#[test]
#[ignore = "a local run over a generated file"]
fn generated_vectors_are_equal_to_the_digit() {
    let path = std::env::var("OOXML_EXACT_VECTORS").expect("OOXML_EXACT_VECTORS names the vectors");
    check(Path::new(&path));
}

#[test]
fn a_sum_is_exact_and_rounded_once() {
    assert_eq!(partials(&[0.1; 10]).sum(), 1.0);
    assert_eq!(partials(&[1e100, 1.0, -1e100, 1e-100]).sum(), 1.0);
    assert_eq!(partials(&[-0.0]).sum().to_bits(), 0.0_f64.to_bits());
    assert_eq!(partials(&[]).sum(), 0.0);
}

#[test]
fn a_mean_rounds_once() {
    // (0.1 + 0.2 + 0.3) / 3: the float sum is 0.6000000000000001; the exact mean is 0.2
    let mean = partials(&[0.1, 0.2, 0.3]).exact().div_int(3).unwrap().to_f64();
    assert_eq!(repr_float(mean), "0.2");
}

#[test]
fn ratios_round_to_the_nearest_double() {
    assert_eq!(Ratio::of(1, 3).unwrap().to_f64(), 1.0 / 3.0);
    assert_eq!(Ratio::of(-2, 3).unwrap().to_f64(), -2.0 / 3.0);
    assert_eq!(Ratio::from_f64(5e-324).to_f64(), 5e-324);
    assert_eq!(Ratio::from_f64(f64::MAX).to_f64(), f64::MAX);
    assert_eq!(Ratio::from_f64(5e-324).div_int(2).unwrap().to_f64(), 0.0); // a tie, to even
    assert_eq!(Ratio::from_f64(5e-324).div_int(3).unwrap().to_f64(), 0.0);
    assert!(Ratio::zero().div(&Ratio::zero()).is_none());
}

#[test]
fn medians_take_the_exact_midpoint() {
    assert_eq!(median(&[]), None);
    assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
    assert_eq!(median(&[1.0, 2.0]), Some(1.5));
    assert_eq!(median(&[f64::MAX, f64::MAX]), Some(f64::MAX)); // no overflow on the way
    assert_eq!(median(&[-0.0]).map(f64::to_bits), Some(0.0_f64.to_bits()));
}

#[test]
fn rounding_is_half_away_from_zero_on_the_repr() {
    assert_eq!(round_half_away(2.675, 2), 2.68);
    assert_eq!(round_half_away(-2.675, 2), -2.68);
    assert_eq!(round_half_away(2.5, 0), 3.0);
    assert_eq!(round_half_away(-2.5, 0), -3.0);
    assert_eq!(round_half_away(1234.5, -2), 1200.0);
    assert_eq!(round_half_away(1250.0, -2), 1300.0);
    assert_eq!(round_half_away(99.95, 1), 100.0);
    assert_eq!(round_half_away(1e-5, 2), 0.0);
    assert_eq!(round_half_away(-0.004, 2).to_bits(), 0.0_f64.to_bits());
    assert_eq!(round_half_away(0.5, -1), 0.0);
    assert_eq!(round_half_away(5.0, -1), 10.0);
    assert_eq!(round_half_away(1.5e16, -16), 2e16);
    assert!(round_half_away(f64::INFINITY, 2).is_infinite());
}

#[test]
fn steps_are_counted_on_the_decimals_python_shows() {
    let r = |x: f64| Ratio::of_repr(x).unwrap_or_else(Ratio::zero);
    // 0.3 is 0.1 plus two steps of 0.1 as decimals, though not as doubles
    assert!(on_step(&r(0.3), &r(0.1), &r(0.1)));
    assert!(on_step(&r(4.5), &r(1.0), &r(0.5)));
    assert!(!on_step(&r(4.25), &r(1.0), &r(0.5)));
    assert!(on_step(&Ratio::whole(7), &Ratio::zero(), &r(1.0)));
    assert!(on_step(&r(-2.5), &r(0.0), &r(0.5)));
    assert!(on_step(&r(1e-7), &r(0.0), &r(1e-7)));
    assert!(on_step(&r(1e22), &r(0.0), &r(0.5)));
    assert!(!on_step(&r(1.0), &r(0.0), &Ratio::zero()));
    assert_eq!(Ratio::of_repr(0.1), Ratio::of(1, 10));
    assert_eq!(Ratio::of_repr(1.5e16), Ratio::of(15_000_000_000_000_000, 1));
    assert_eq!(Ratio::of_repr(f64::NAN), None);
}

#[test]
fn a_ratio_is_ordered_rounded_half_even_and_written_out_as_a_decimal() {
    let d = |x: f64| Ratio::of_repr(x).unwrap();
    // 0.09 - 0.08 is 0.01 on the decimals Python shows, not the doubles' difference
    assert_eq!(d(0.09).sub(&d(0.08)).plain().as_deref(), Some("0.01"));
    assert_eq!(d(0.25).sub(&d(0.3)).plain().as_deref(), Some("-0.05"));
    assert_eq!(d(3.0).sub(&d(1.0)).plain().as_deref(), Some("2"));
    assert_eq!(
        d(2e22).sub(&d(1e22)).plain().as_deref(),
        Some("10000000000000000000000")
    );
    assert_eq!(Ratio::of(1, 3).unwrap().plain(), None);
    let third = Ratio::of(1, 3).unwrap().round_even(4);
    assert_eq!(third.plain().as_deref(), Some("0.3333"));
    assert_eq!(Ratio::of(1, 8).unwrap().round_even(2).plain().as_deref(), Some("0.12"));
    assert_eq!(Ratio::of(3, 8).unwrap().round_even(2).plain().as_deref(), Some("0.38"));
    assert_eq!(
        Ratio::of(-3, 8).unwrap().round_even(2).plain().as_deref(),
        Some("-0.38")
    );
    assert!(d(0.1) < d(0.2) && d(-1.0).is_negative() && !d(0.0).is_negative());
    assert_eq!(Ratio::of(-7, 2).unwrap().trunc(), Some(-3));
}
