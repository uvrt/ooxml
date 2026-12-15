//! The measured cases ooxml-common's Python `numfmt.py` and `dates.py` were held to, moved
//! here with them (phase 5, p5-py6): `tests/data/measured-codes.json` (Excel for Mac 16.106,
//! 2026-10-25) and `tests/data/date-cases.json` (Excel, PowerPoint and Word for Mac,
//! 2026-10-16 and 2026-10-17). Each file's `_about` says what was measured and how.
#![allow(clippy::panic, clippy::indexing_slicing)]

use std::borrow::Cow;

use ooxml_numfmt::{classify, format_serial, is_date_code, Kind, Locale, EN_US};
use serde_json::Value;

fn data(name: &str) -> Value {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn rows<'a>(doc: &'a Value, key: &str) -> &'a Vec<Value> {
    doc[key].as_array().unwrap_or_else(|| panic!("no {key} list"))
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or_else(|| panic!("{row}: no {key}"))
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::General => "general",
        Kind::Number => "number",
        Kind::Percent => "percent",
        Kind::Date => "date",
        Kind::Time => "time",
        Kind::DateTime => "datetime",
        Kind::Text => "text",
    }
}

#[test]
fn every_measured_code_is_classified_as_excel_showed_it() {
    let doc = data("measured-codes.json");
    let mut wrong = Vec::new();
    for row in rows(&doc, "codes") {
        let (code, kind) = (text(row, "code"), text(row, "kind"));
        let found = classify(code, None).map(|c| kind_name(c.kind));
        let date = matches!(kind, "date" | "time" | "datetime");
        if found != Some(kind) || is_date_code(Some(code), None) != date {
            wrong.push(format!(
                "{code:?}: Excel {kind} ({}), read {found:?}",
                text(row, "shown")
            ));
        }
    }
    for row in rows(&doc, "sections") {
        let code = text(row, "code");
        let section = row["section"].as_u64().and_then(|s| usize::try_from(s).ok());
        let date = row["is_date"].as_bool();
        if Some(is_date_code(Some(code), section)) != date {
            wrong.push(format!("{code:?} section {section:?}: a date {date:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn locale_of(given: &Value) -> Locale {
    if given.is_null() {
        return EN_US;
    }
    let separator = |key: &str, default: char| given[key].as_str().and_then(|s| s.chars().next()).unwrap_or(default);
    Locale {
        decimal_separator: separator("decimal_separator", EN_US.decimal_separator),
        thousands_separator: separator("thousands_separator", EN_US.thousands_separator),
        date_order: given["date_order"]
            .as_str()
            .map_or(EN_US.date_order.clone(), |s| Cow::Owned(s.to_owned())),
        language: Cow::Owned(text(given, "language").to_owned()),
        list_separator: separator("list_separator", EN_US.list_separator),
    }
}

#[test]
fn every_date_case_is_written_as_office_showed_it() {
    let doc = data("date-cases.json");
    let mut wrong = Vec::new();
    for row in rows(&doc, "cases") {
        let serial = row["serial"].as_f64().unwrap_or_else(|| panic!("{row}: no serial"));
        let code = text(row, "code");
        let locale = locale_of(&row["locale"]);
        let found = format_serial(serial, Some(code), &locale, false);
        if found.as_deref() != row["shown"].as_str() {
            wrong.push(format!(
                "{serial} {code:?} {}: Office {}, written {found:?}",
                locale.language, row["shown"]
            ));
        }
    }
    assert!(wrong.is_empty(), "{} cases differ:\n{}", wrong.len(), wrong.join("\n"));
}
