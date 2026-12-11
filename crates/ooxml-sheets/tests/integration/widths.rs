//! Column widths as xlsx-agent 0.1.43 measured them, and a number's fitted text against 0.1's
//! `shown_text` (tests/data/fit-text-0.1.json: made-up numbers and codes, en-US, made by the
//! frozen 0.1; decision xlsx-fit-shown-numfmt-2026-12-09).

use ooxml_sheets::widths::{
    digit_width, fit_padding, fit_text, fitted_width, measurable, shown_width, stored_width, text_pixels, Face,
};
use serde_json::Value;

fn face(name: &str, size: f64, bold: bool) -> Face {
    Face {
        name: name.into(),
        size,
        bold,
    }
}

#[test]
fn fit_text_is_0_1s_shown_text_within_its_domain() {
    let data: Value = serde_json::from_str(include_str!("../data/fit-text-0.1.json")).unwrap();
    let locale = ooxml_numfmt::EN_US;
    let mut wrong = Vec::new();
    let cases = data["cases"].as_array().unwrap();
    for case in cases {
        let number = case["number"].as_f64().unwrap();
        let code = case["code"].as_str().unwrap();
        let expected = case["shown"].as_str();
        let got = fit_text(number, Some(code), &locale);
        if got.as_deref() != expected {
            wrong.push(format!("{number} in {code:?}: 0.1 {expected:?}, here {got:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}

#[test]
fn widths_are_stored_as_excel_stores_them() {
    // 0.1's measured examples (Excel for Mac 16.106, Calibri 11, widest digit 6 px)
    let calibri = face("Calibri", 11.0, false);
    let digit = digit_width(&calibri);
    assert_eq!(digit, 6);
    for (given, stored) in [
        (12.0, 12.832_031_25),
        (20.0, 20.832_031_25),
        (8.43, 9.332_031_25),
        (1.0, 1.832_031_25),
    ] {
        assert!((stored_width(given, digit) - stored).abs() < 1e-12, "{given}");
    }
    assert_eq!(digit_width(&face("Calibri", 16.0, false)), 8);
    for name in ["Arial", "Aptos Narrow"] {
        assert_eq!(
            digit_width(&face(name, if name == "Arial" { 10.0 } else { 11.0 }, false)),
            6,
            "{name}"
        );
    }
    assert_eq!(fit_padding(&calibri), 7);
    assert_eq!(fit_padding(&face("Calibri", 20.0, false)), 9);
    assert!(measurable("Aptos Narrow") && measurable("Calibri") && !measurable("Calibri Light"));
}

#[test]
fn a_stored_width_reads_back_as_the_characters_that_store_it() {
    // ECMA-376's pixels-to-characters, two places: 12 is stored 12.83203125 in a 6 px digit
    // and reads 12 again; 8.43 is 51 px of a 6 px digit, so 8.5, which stores the same width.
    assert!((shown_width(12.832_031_25, 6) - 12.0).abs() < 1e-12);
    assert!((shown_width(9.332_031_25, 6) - 8.5).abs() < 1e-12);
    assert!((shown_width(stored_width(42.0, 7), 7) - 42.0).abs() < 1e-12);
    assert!(shown_width(0.0, 7).abs() < 1e-12);
    for digit in [5, 6, 7, 8, 9, 11, 14] {
        for tenths in 0..=2550 {
            let stored = stored_width(f64::from(tenths) / 10.0, digit);
            let again = stored_width(shown_width(stored, digit), digit);
            assert!(
                (again - stored).abs() < 1e-12,
                "{tenths} tenths in {digit} px: {stored} then {again}"
            );
        }
    }
}

#[test]
fn a_fitted_width_is_its_text_plus_the_padding() {
    // stock.xlsx's bold headers as 0.1 fitted them (test_format's frozen stream)
    let bold = face("Calibri", 11.0, true);
    let digit = 6;
    let width = |text: &str| fitted_width(text_pixels(&bold, text, digit), digit, fit_padding(&bold));
    assert!((width("SKU") - 4.164_062_5).abs() < 1e-12);
    assert!((width("Item") - 4.832_031_25).abs() < 1e-12);
    assert!((width("Quantity") - 8.0).abs() < 1e-12);
    assert!((width("Price") - 5.164_062_5).abs() < 1e-12);
}
