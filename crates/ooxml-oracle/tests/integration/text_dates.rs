//! Numbers and dates stored as text against Excel (E3-3b2, `xlsx_derive`'s `coerce`): every
//! text of the observations of `text_dates_probe.py` (Excel 16.106 Mac, started in each
//! locale for the run), read as `coerce` reads it (`text_number`; `text_date` with local
//! dates on, in the locale's day order), equals what Excel's `VALUE()` makes of it wherever
//! both read it: the number, and the day of a date (Excel drops a time's fraction of a second
//! under de_CH; the AppleScript gives 13 digits). A time past 23:59 is not read (Excel carries
//! it into the next day). Where only one reads it, they part on
//! purpose: ISO 8601 with a `T`, and dates written with `.` where the locale does not use
//! them, are read here and an error to Excel; text Excel guesses at (month names, a time
//! alone, two-digit years, the day Excel invents, 1900-02-29) is not read here.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_numfmt::Locale;
use ooxml_sheets::cells::{day_serial, text_date, text_number, ReadSettings};
use serde_json::Value;
use std::path::Path;

fn settings(locale: &str) -> ReadSettings {
    let locale = match locale {
        "en_US" => ooxml_numfmt::EN_US,
        "nl_BE" => Locale::new(',', '.', "dmy", "nl-BE", ';').unwrap(),
        "fr_FR" => Locale::new(',', '\u{202f}', "dmy", "fr-FR", ';').unwrap(),
        "de_CH" => Locale::new('.', '\'', "dmy", "de-CH", ';').unwrap(),
        "ja_JP" => Locale::new('.', ',', "ymd", "ja-JP", ',').unwrap(),
        other => panic!("no locale for {other}"),
    };
    ReadSettings {
        now: None,
        locale,
        grouping: true,
        local_dates: true,
    }
}

/// Excel's value as its AppleScript wrote it (the machine's decimal comma); `None` for an
/// error (`missing value`).
fn excel(value: &Value) -> Option<f64> {
    value.as_str()?.replace(',', ".").parse().ok()
}

/// The day a date's ISO text names, as a 1900 serial; `None` when its time is not a time of
/// day (`25:00`: `text_date` keeps the text, the derive's key refuses it, 0.1's `_iso_key`).
fn day(iso: &str) -> Option<i64> {
    let part = |range: std::ops::Range<usize>| iso.get(range).map(|p| p.parse::<i64>().unwrap());
    let clock = [(11..13, 23), (14..16, 59), (17..19, 59)];
    if clock.into_iter().any(|(at, most)| part(at).is_some_and(|v| v > most)) {
        return None;
    }
    day_serial(part(0..4)?, part(5..7)?, part(8..10)?, false)
}

#[test]
fn coerce_reads_text_as_excel_does_where_both_read_it() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("excel/observations/text-dates-excel.json");
    let observed: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut wrong = Vec::new();
    let mut both = 0;
    for (locale, cases) in observed["locales"].as_object().unwrap() {
        let settings = settings(locale);
        for case in cases.as_array().unwrap() {
            let text = case["text"].as_str().unwrap();
            let Some(theirs) = excel(&case["value"]) else { continue };
            if case["kind"] == "number" {
                let Some(ours) = text_number(text, &settings) else {
                    continue;
                };
                both += 1;
                if (ours - theirs).abs() > 1e-12 * theirs.abs().max(1.0) {
                    wrong.push(format!("{locale} {text:?}: {ours} against Excel's {theirs}"));
                }
            } else {
                let Some(ours) = text_date(text, &settings).as_deref().and_then(day) else {
                    continue;
                };
                both += 1;
                #[allow(clippy::cast_possible_truncation)]
                let excel_day = theirs.floor() as i64;
                if ours != excel_day {
                    wrong.push(format!("{locale} {text:?}: day {ours} against Excel's {theirs}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(both >= 140, "only {both} texts read by both"); // 140 measured
}
