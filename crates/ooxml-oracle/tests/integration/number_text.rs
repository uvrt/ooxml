//! A cell's formatted text against Excel (X1): every case of the observations of
//! `number_text_probe.py` (Excel 16.106 Mac), written by `ooxml_numfmt::cell_text` under the
//! locale Excel was measured in, equals what Excel showed. A `####` that fills the column (a
//! negative date, a date past 9999) is `None`.
//!
//! - `number-text-excel-en_US.json`: Excel started in en_US and English for the run; the
//!   formatter under its default locale (en-US), compared exactly.
//! - `fraction-excel-en_US.json` (`fraction_probe.py`): fraction codes, the same way.
//! - `number-commas-excel-en_US.json` (`number_commas_probe.py`): commas before the point, after
//!   the last digit and among literals, and `General`, the same way.
//! - `number-text-excel.json`: the machine's nl_BE; the formatter under nl-BE (its
//!   separators, day-month-year, Dutch date names). Excel writes logical values and errors in
//!   its interface language and the formatter in en-US (as Excel did under en_US), so the
//!   Dutch names measured are read as their en-US ones.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_numfmt::{cell_text, CellValue, Locale};
use serde_json::Value;
use std::path::Path;

/// Excel's Dutch names of the logical values and errors measured, as en-US writes them
/// (ONWAAR before WAAR, which it holds).
const DUTCH: [(&str, &str); 4] = [
    ("ONWAAR", "FALSE"),
    ("WAAR", "TRUE"),
    ("#N/B", "#N/A"),
    ("#DELING.DOOR.0!", "#DIV/0!"),
];

fn en_us(shown: &str) -> String {
    DUTCH
        .iter()
        .fold(shown.to_owned(), |text, (nl, en)| text.replace(nl, en))
}

#[test]
fn cell_text_shows_what_excel_shows_in_en_us() {
    compare("number-text-excel-en_US.json", "en_US", &Locale::default(), |s| {
        s.to_owned()
    });
}

/// Fractions (round 72 R1b): `fraction_probe.py`'s made-up values through fraction codes with
/// and without an integer part, fixed denominators and a text section, Excel in en_US.
#[test]
fn fractions_show_what_excel_shows_in_en_us() {
    compare("fraction-excel-en_US.json", "en_US", &Locale::default(), |s| {
        s.to_owned()
    });
}

/// Commas by where they stand, and `General` over many sizes: `number_commas_probe.py`'s made-up
/// values, Excel in en_US.
#[test]
fn commas_scale_as_excel_scales_them() {
    compare("number-commas-excel-en_US.json", "en_US", &Locale::default(), |s| {
        s.to_owned()
    });
}

#[test]
fn cell_text_shows_what_excel_shows_in_nl_be() {
    let locale = Locale::new(',', '.', "dmy", "nl-BE", ';').unwrap();
    compare("number-text-excel.json", "nl_BE", &locale, en_us);
}

/// Every case of `file`, measured in `measured`, through `cell_text` under `locale`; Excel's
/// text read through `names`.
fn compare(file: &str, measured: &str, locale: &Locale, names: fn(&str) -> String) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("excel/observations")
        .join(file);
    let observed: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(observed["locale"], measured);
    let mut wrong = Vec::new();
    let cases = observed["cases"].as_array().unwrap();
    for case in cases {
        let code = case["code"].as_str().unwrap();
        let shown = case["shown"].as_str().unwrap();
        let text;
        let value = match case["kind"].as_str().unwrap() {
            "number" => CellValue::Number(case["value"].as_f64().unwrap()),
            "bool" => CellValue::Bool(case["value"].as_bool().unwrap()),
            kind => {
                text = case["value"].as_str().unwrap().to_owned();
                if kind == "text" {
                    CellValue::Text(&text)
                } else {
                    CellValue::Error(&text)
                }
            }
        };
        let expected = (!shown.chars().all(|c| c == '#') || shown.is_empty()).then(|| names(shown));
        let got = cell_text(value, Some(code), locale, false);
        if got != expected {
            wrong.push(format!("{code:?} {value:?}: Excel {expected:?}, ours {got:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} cases differ:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}
