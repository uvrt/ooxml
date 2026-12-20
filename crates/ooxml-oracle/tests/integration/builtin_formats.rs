//! Built-in number format ids against Excel (round 72, R1a): every case of the observations of
//! `builtin_formats_probe.py` (Excel 16.106 Mac, one per locale Excel was started in), read
//! with `BuiltinFormats::for_locale` and written by `ooxml_numfmt::cell_text` under that
//! locale, equals what Excel showed; the code of an id Excel saves as another id is that id's;
//! a code Excel writes out on save (currency, accounting) is ours exactly; and the month and
//! day names Excel showed are the formatter's.
//!
//! Not compared: `####` (a negative date or time; an accounting code's `*` fill, which Excel
//! for Mac's Range.Text gives as `####` at any width) and ids 13 and 70 (`# ??/??`: Excel takes
//! the last continued-fraction convergent, round 72 R1b).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_numfmt::{cell_text, CellValue, Locale};
use ooxml_sheets::book::BuiltinFormats;
use serde_json::Value;
use std::path::Path;

fn observed(locale: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("excel/observations")
        .join(format!("builtin-formats-excel-{locale}.json"));
    let found: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(found["locale"], locale);
    found
}

fn en_us() -> Locale {
    Locale::default()
}

fn nl_be() -> Locale {
    Locale::new(',', '.', "dmy", "nl-BE", ';').unwrap()
}

/// fr-BE: the thousands separator Excel showed is a plain space (U+0020), not a no-break space.
fn fr_be() -> Locale {
    Locale::new(',', ' ', "dmy", "fr-BE", ';').unwrap()
}

#[test]
fn builtin_ids_show_what_excel_shows_in_en_us() {
    compare("en_US", &en_us());
}

#[test]
fn builtin_ids_show_what_excel_shows_in_nl_be() {
    compare("nl_BE", &nl_be());
}

#[test]
fn builtin_ids_show_what_excel_shows_in_fr_be() {
    compare("fr_BE", &fr_be());
}

fn compare(measured: &str, locale: &Locale) {
    let found = observed(measured);
    let builtins = BuiltinFormats::for_locale(locale);
    let mut wrong = Vec::new();
    let cases = found["cases"].as_array().unwrap();
    for case in cases {
        let id = case["id"].as_i64().unwrap();
        let ours = builtins.format(id);
        let code = ours.code.clone();
        if let Some(saved) = case["saved_id"].as_i64() {
            let as_saved = builtins.format(saved).code;
            if code != as_saved {
                wrong.push(format!(
                    "id {id}: code {code:?}, Excel saves it as id {saved} ({as_saved:?})"
                ));
            }
        }
        if let Some(saved) = case["saved_code"].as_str() {
            if code.as_deref() != Some(saved) {
                wrong.push(format!("id {id}: code {code:?}, Excel saved {saved:?}"));
            }
        }
        let shown = case["shown"].as_str().unwrap();
        if matches!(id, 13 | 70) || (shown.starts_with("##") && shown.chars().all(|c| c == '#')) {
            continue;
        }
        let text;
        let value = if case["kind"] == "text" {
            text = case["value"].as_str().unwrap().to_owned();
            CellValue::Text(&text)
        } else {
            CellValue::Number(case["value"].as_f64().unwrap())
        };
        let got = cell_text(value, code.as_deref(), locale, false);
        if got.as_deref() != Some(shown) {
            wrong.push(format!("id {id} {value:?} ({code:?}): Excel {shown:?}, ours {got:?}"));
        }
    }
    for case in found["names"].as_array().unwrap() {
        let code = case["code"].as_str().unwrap();
        let value = CellValue::Number(case["value"].as_f64().unwrap());
        let got = cell_text(value, Some(code), locale, false);
        let shown = case["shown"].as_str().unwrap();
        if got.as_deref() != Some(shown) {
            wrong.push(format!("{code} {value:?}: Excel {shown:?}, ours {got:?}"));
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

/// The accounting ids (41-44) at a normal width, where Excel for Mac's Range.Text gives
/// `####` (the `*` fill): the formatter writes the fill as nothing and each `_x` as one space;
/// the code itself is Excel's (compared above).
#[test]
fn accounting_ids_without_the_fill() {
    let (en, nl, fr) = (en_us(), nl_be(), fr_be());
    let cases: [(&Locale, i64, f64, &str); 9] = [
        (&en, 41, -1234.5, " (1,235)"),
        (&en, 42, 1234.5, " $1,235 "),
        (&en, 42, 0.0, " $- "),
        (&en, 44, -1234.5, " $(1,234.50)"),
        (&en, 44, 0.0, " $-   "),
        (&nl, 42, 1234.5, " € 1.235 "),
        (&nl, 44, -1234.5, " € (1.234,50)"),
        (&fr, 42, 1234.5, " 1 235  € "),
        (&fr, 44, -1234.5, " (1 234,50) € "),
    ];
    for (locale, id, value, expected) in cases {
        let code = BuiltinFormats::for_locale(locale).format(id).code.unwrap();
        let shown = cell_text(CellValue::Number(value), Some(&code), locale, false);
        assert_eq!(shown.as_deref(), Some(expected), "{} id {id} {value}", locale.language);
    }
}

/// A locale with no measured table reads §18.8.30 (en-GB's id 14 stays `mm-dd-yy`), and the
/// standard's language tables still apply (ja-JP's id 27 is a date).
#[test]
fn other_locales_read_the_standard() {
    let en_gb = Locale::new('.', ',', "dmy", "en-GB", ',').unwrap();
    assert_eq!(
        BuiltinFormats::for_locale(&en_gb).format(14).code.as_deref(),
        Some("mm-dd-yy")
    );
    assert_eq!(BuiltinFormats::for_locale(&en_gb).format(27).code, None);
    let ja = Locale::new('.', ',', "ymd", "ja-JP", ',').unwrap();
    assert!(BuiltinFormats::for_locale(&ja).format(27).kind.is_date());
    assert_eq!(BuiltinFormats::default(), BuiltinFormats::for_locale(&en_us()));
}
