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

use ooxml_numfmt::{cell_text, format_axis_number, format_number, CellValue, Locale, EN_US};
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

/// PowerPoint's labels, names and numbers along axes (`chart_numbers_probe.py`, PowerPoint in
/// en_US), read off its PDF: the spaces that only pad are not compared. Word's are the same.
#[test]
fn chart_numbers_show_what_powerpoint_and_word_show() {
    let read = |name: &str| -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    };
    let observed = read("powerpoint/observations/chart-numbers.json");
    let word = read("word/observations/chart-numbers-word.json");
    let words = word["charts"].as_object().unwrap();
    assert_eq!(words.len(), 6);
    for (name, shown) in words {
        assert_eq!(shown, &observed["charts"][name]["shown"], "{name}");
    }
    let texts = |of: &Value| -> Vec<String> {
        of.as_array()
            .unwrap()
            .iter()
            .map(|t| t.as_str().unwrap().replace(' ', ""))
            .collect()
    };
    let number = |v: &Value| v.as_f64().unwrap();
    let mut wrong = Vec::new();
    let (mut labels, mut ticks) = (0, 0);
    // (their last step misses the axis' end by the doubles' last digits)
    let unended = ["long-step-millions", "start-hundred-thousand"];
    for (name, chart) in observed["charts"].as_object().unwrap() {
        if unended.iter().any(|u| name.ends_with(u)) {
            continue;
        }
        let label = |v: &Value, code: &str| format_number(number(v), Some(code), &EN_US, false);
        let ours: Vec<String> = if let Some(rows) = chart["rows"].as_array() {
            labels += rows.len();
            rows.iter().map(|r| label(&r[0], r[1].as_str().unwrap())).collect()
        } else if let (Some(points), Some(code)) = (chart["points"].as_array(), chart["code"].as_str()) {
            let each = points.iter().map(|p| match p.as_array() {
                Some(xy) => format!("{}|{}", label(&xy[0], code), label(&xy[1], code)),
                None => format_number(number(p).abs(), Some(code), &EN_US, false),
            });
            each.collect()
        } else if let Some([low, high, step]) = chart["limits"].as_array().map(Vec::as_slice) {
            let (low, high, step) = (number(low), number(high), number(step));
            let steps = ((high - low) / step + 1e-9).floor() as i32;
            ticks += steps + 1;
            // (to the fifteen digits of the farther end, as the chart's layout rounds its ticks)
            let digit = 10f64.powi(low.abs().max(high.abs()).log10().floor() as i32 - 14);
            let at = |i: i32| ((low + f64::from(i) * step) / digit).round() * digit;
            let code = chart["code"].as_str();
            (0..=steps)
                .map(|i| format_axis_number(at(i), code, &EN_US, false))
                .collect()
        } else {
            continue; // automatic, logarithmic or in shares: the chart's layout says the values
        };
        let ours: Vec<String> = ours.iter().map(|t| t.replace(' ', "")).collect();
        let shown = texts(&chart["shown"]);
        if ours != shown {
            wrong.push(format!("{name}: PowerPoint {shown:?}, ours {ours:?}"));
        }
    }
    assert!(labels > 700 && ticks > 500, "{labels} {ticks}");
    assert!(wrong.is_empty(), "{} charts differ:\n{}", wrong.len(), wrong.join("\n"));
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
