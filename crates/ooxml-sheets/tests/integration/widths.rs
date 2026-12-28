//! Column widths as xlsx-agent 0.1.43 measured them, and a number's fitted text against 0.1's
//! `shown_text` (tests/data/fit-text-0.1.json: made-up numbers and codes, en-US, made by the
//! frozen 0.1; decision xlsx-fit-shown-numfmt-2026-12-09).

use ooxml_fonts::testing::repo_office_tables;
use ooxml_sheets::widths::{
    column_pixels, digit_width, fit_padding, fit_text, fitted_width, measurable, number_pixels, sheet_default_width,
    shown_width, stored_width, text_pixels, Face,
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
    let digit = digit_width(&repo_office_tables(), &calibri);
    assert_eq!(digit, 6);
    for (given, stored) in [
        (12.0, 12.832_031_25),
        (20.0, 20.832_031_25),
        (8.43, 9.332_031_25),
        (1.0, 1.832_031_25),
    ] {
        assert!((stored_width(given, digit) - stored).abs() < 1e-12, "{given}");
    }
    assert_eq!(digit_width(&repo_office_tables(), &face("Calibri", 16.0, false)), 8);
    for name in ["Arial", "Aptos Narrow"] {
        assert_eq!(
            digit_width(
                &repo_office_tables(),
                &face(name, if name == "Arial" { 10.0 } else { 11.0 }, false)
            ),
            6,
            "{name}"
        );
    }
    assert_eq!(fit_padding(&repo_office_tables(), &calibri), 7);
    assert_eq!(fit_padding(&repo_office_tables(), &face("Calibri", 20.0, false)), 9);
    assert!(
        measurable(&repo_office_tables(), "Aptos Narrow")
            && measurable(&repo_office_tables(), "Calibri")
            && !measurable(&repo_office_tables(), "Calibri Light")
    );
}

#[test]
fn a_stored_width_reads_back_as_the_characters_that_store_it() {
    // ECMA-376's pixels-to-characters, two places: 12 is stored 12.83203125 in a 6 px digit
    // and reads 12 again; 8.43 is 51 px of a 6 px digit, so 8.5, which stores the same width.
    assert!((shown_width(12.832_031_25, 6) - 12.0).abs() < 1e-12);
    assert!((shown_width(9.332_031_25, 6) - 8.5).abs() < 1e-12);
    assert!((shown_width(stored_width(42.0, 7), 7) - 42.0).abs() < 1e-12);
    assert!(shown_width(0.0, 7).abs() < 1e-12);
    // under one character: 0.5 stored is 3 px of a 6 px digit, 3/11 characters
    assert!((shown_width(0.5, 6) - 0.27).abs() < 1e-12);
    assert!((stored_width(0.5, 6) - 1.0).abs() < 1e-12);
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
    let width = |text: &str| {
        fitted_width(
            text_pixels(&repo_office_tables(), &bold, text, digit),
            digit,
            fit_padding(&repo_office_tables(), &bold),
        )
    };
    assert!((width("SKU") - 4.164_062_5).abs() < 1e-12);
    assert!((width("Item") - 4.832_031_25).abs() < 1e-12);
    assert!((width("Quantity") - 8.0).abs() < 1e-12);
    assert!((width("Price") - 5.164_062_5).abs() < 1e-12);
}

/// Excel for Mac 16.106's widths (crates/ooxml-oracle/excel/observations/widths-excel.json,
/// made-up workbooks; decision xlsx-column-width-unit-2026-12-11), for each default font:
/// a stored width reads back as `column width` and is `width` points (a point a pixel); a
/// `column width` given through the object model is stored as Excel stores it and reads back
/// as Excel reads it; and the default width with and without a `sheetFormatPr`.
#[test]
fn widths_replay_excel_for_mac() {
    let data: Value = serde_json::from_str(include_str!(
        "../../../ooxml-oracle/excel/observations/widths-excel.json"
    ))
    .unwrap();
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let mut wrong = Vec::new();
    let mut checked = 0;
    for (font, cases) in data["fonts"].as_object().unwrap() {
        let (name, size) = font.rsplit_once(' ').unwrap();
        let digit = digit_width(&repo_office_tables(), &face(name, size.parse().unwrap(), false));
        let main = &cases["none"];
        let read = &main["read"];
        for (column, stored) in data["stored"].as_object().unwrap() {
            let stored = stored.as_f64().unwrap();
            let seen = &read[column];
            let (characters, points) = (seen["column_width"].as_f64().unwrap(), seen["points"].as_f64().unwrap());
            if !close(shown_width(stored, digit), characters) || !close(column_pixels(stored, digit), points) {
                wrong.push(format!(
                    "{font}: stored {stored} reads {characters} ({points} pt); here {} ({} px)",
                    shown_width(stored, digit),
                    column_pixels(stored, digit)
                ));
            }
            checked += 1;
        }
        for (column, given) in data["given"].as_object().unwrap() {
            let given = given.as_f64().unwrap();
            let saved = &main["saved"]["cols"][column]["width"];
            // a width the same as the sheet's default is saved with no `col`
            let saved = saved.as_str().map_or_else(
                || sheet_default_width(None, None, false, digit),
                |w| w.parse::<f64>().unwrap(),
            );
            let characters = read[column]["column_width"].as_f64().unwrap();
            let ours = stored_width(given, digit);
            if !close(ours, saved) || !close(shown_width(ours, digit), characters) {
                wrong.push(format!(
                    "{font}: given {given}, Excel stores {saved} and reads {characters}; here {ours}, {}",
                    shown_width(ours, digit)
                ));
            }
            checked += 1;
        }
        for (case, format, present) in [
            ("none", None, false),
            ("row_height_only", None, true),
            ("base8", Some("8"), true),
        ] {
            let seen = &cases[case]["read"];
            let ours = sheet_default_width(None, format, present, digit);
            let standard = seen["standard"].as_f64().unwrap();
            if !close(shown_width(ours, digit), standard)
                || !close(column_pixels(ours, digit), seen["W"]["points"].as_f64().unwrap())
            {
                wrong.push(format!("{font} {case}: standard width {standard}; here {ours} stored"));
            }
            checked += 1;
        }
        let seen = &cases["default12"]["read"];
        let ours = sheet_default_width(Some("12.7109375"), Some("8"), true, digit);
        if !close(shown_width(ours, digit), seen["standard"].as_f64().unwrap()) {
            wrong.push(format!("{font} default12: {}", seen["standard"]));
        }
        checked += 1;
    }
    assert_eq!(checked, 5 * (13 + 8 + 4));
    assert!(
        wrong.is_empty(),
        "{} of {checked} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// A width is fitted to the text Excel shows, commas and all: every cell measured
/// (`number-commas-excel-en_US.json`) whose form is in the domain.
#[test]
fn fit_text_is_what_excel_shows_of_commas() {
    let data: Value = serde_json::from_str(include_str!(
        "../../../ooxml-oracle/excel/observations/number-commas-excel-en_US.json"
    ))
    .unwrap();
    let mut fitted = 0;
    for case in data["cases"].as_array().unwrap() {
        let (Some(number), Some(code)) = (case["value"].as_f64(), case["code"].as_str()) else {
            continue; // a text
        };
        if let Some(text) = fit_text(number, Some(code), &ooxml_numfmt::EN_US) {
            fitted += 1;

            assert_eq!(text, case["shown"].as_str().unwrap(), "{number} {code:?}");
        }
    }
    assert!(fitted > 50, "{fitted}");
}

/// Two commas between digits group, and `0,,0.0` is fitted as `#,##0.0` is for the same text, by
/// Excel (`number_commas_fit_probe.py`) and by us; no column is narrower than Excel's.
///
/// Open, not accepted: Excel fits a `.` or `,` of a number format 3 px wide here, and one of
/// `General` a digit's 6 px; ours are all a digit wide, so 3 px too many for each of a format's.
/// `number_pixels` rests on xlsx-agent 0.1's 258 columns; the one number with a separator that
/// 0.1's tests kept of them is in `General`.
#[test]
fn a_column_is_fitted_to_a_grouped_number() {
    let data: Value = serde_json::from_str(include_str!(
        "../../../ooxml-oracle/excel/observations/number-commas-fit-excel.json"
    ))
    .unwrap();
    let (office, calibri) = (repo_office_tables(), face("Calibri", 11.0, false));
    let digit = digit_width(&office, &calibri);
    // each case's text, and its column as Excel and as we fit it
    let columns = |code: &str| -> Vec<(String, f64, f64)> {
        let cases = data["cases"].as_array().unwrap().iter().filter(|c| c["code"] == code);
        cases
            .map(|case| {
                let text = fit_text(case["value"].as_f64().unwrap(), Some(code), &ooxml_numfmt::EN_US).unwrap();
                let pixels = number_pixels(&office, &calibri, &text, digit);
                let ours = fitted_width(pixels, digit, fit_padding(&office, &calibri));
                (text, case["width"].as_f64().unwrap(), ours)
            })
            .collect()
    };
    let [twice, once, plain] = ["0,,0.0", "#,##0.0", "00.0"].map(columns);
    for (text, excel, ours) in twice.iter().chain(&once).chain(&plain) {
        assert!(ours >= excel, "{text}: Excel {excel}, ours {ours}");
    }
    // a number in a format of text shows alone
    for code in ["\"t:\"@", "@\"x\"", "@ @"] {
        let shown = columns(code);
        assert_eq!(shown[0], ("12".to_owned(), shown[0].1, shown[0].1), "{code}");
        assert_eq!(shown[1], ("999.5".to_owned(), 5.664_062_5, 6.164_062_5), "{code}");
    }
    assert!(columns("General").iter().all(|(_, excel, ours)| excel == ours));
    let same = twice.iter().zip(&once).filter(|(a, b)| a.0 == b.0);
    assert_eq!(same.map(|(a, b)| assert_eq!(a, b)).count(), 5);
}
