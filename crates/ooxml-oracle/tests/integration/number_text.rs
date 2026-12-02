//! A cell's formatted text against Excel (X1): every case of
//! `excel/observations/number-text-excel.json` (Excel 16.106 Mac, `number_text_probe.py`),
//! written by `ooxml_numfmt::cell_text` under the locale Excel was measured in, equals what
//! Excel showed. A `####` that fills the column (a negative date, a date past 9999) is `None`.
//! Excel writes logical values and errors in its interface language; the formatter writes
//! them in en-US, so the Dutch names measured are read as their en-US ones.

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
fn cell_text_shows_what_excel_shows() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("excel/observations/number-text-excel.json");
    let observed: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(observed["locale"], "nl_BE");
    let locale = Locale::new(',', '.', "dmy", "nl-BE", ';').unwrap();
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
        let expected = (!shown.chars().all(|c| c == '#') || shown.is_empty()).then(|| en_us(shown));
        let got = cell_text(value, Some(code), &locale, false);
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
