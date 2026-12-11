//! Owns: a workbook's document properties as `describe` gives them (round 61, #10; decision
//! xlsx-workbook-properties-2026-12-11), as a deck's describe gives its own: the core
//! properties set (`title`, `subject`, `author`, `last_modified_by`, `created`, `modified`)
//! and its custom properties (`custom`: name -> `{value, type}`, the first
//! [`CUSTOM_SHOWN`], the rest counted in `custom_cut`); redacted as the workbook is.
//!
//! Must not: write a property.

use ooxml_opc::properties::{core_properties, custom_properties, CustomValue};
use ooxml_opc::Package;
use ooxml_sheets::Workbook;
use serde_json::{Map, Value};

/// The most custom properties shown.
const CUSTOM_SHOWN: usize = 20;
/// The core properties shown, by the name the reader gives them and the name shown.
const SHOWN: [(&str, &str); 6] = [
    ("title", "title"),
    ("subject", "subject"),
    ("creator", "author"),
    ("last_modified_by", "last_modified_by"),
    ("created", "created"),
    ("modified", "modified"),
];

/// The workbook's properties, `None` where it sets none (a part not read as XML is left out).
pub(super) fn properties(book: &Workbook) -> Option<Value> {
    properties_of(book.package(), book)
}

/// The properties `package` holds, redacted as `book` is (`set_properties`' reply: the
/// workbook's properties once written).
pub(crate) fn properties_of(package: &Package, book: &Workbook) -> Option<Value> {
    let text = |t: &str| Value::from(book.redacted(t).into_owned());
    let mut out = Map::new();
    for (name, value) in core_properties(package).unwrap_or_default() {
        if let Some((_, shown)) = SHOWN.iter().find(|(n, _)| *n == name) {
            if !value.trim().is_empty() {
                out.insert((*shown).into(), text(&value));
            }
        }
    }
    let custom = custom_properties(package).unwrap_or_default();
    if !custom.is_empty() {
        let mut listed = Map::new();
        for property in custom.iter().take(CUSTOM_SHOWN) {
            let value = match &property.value {
                CustomValue::Text(t) => text(t),
                CustomValue::Integer(n) => Value::from(*n),
                CustomValue::Number(n) => Value::from(*n),
                CustomValue::Bool(b) => Value::Bool(*b),
                CustomValue::Date(d) => Value::from(d.as_str()),
                CustomValue::Other { text: t, .. } => text(t),
            };
            let mut one = Map::new();
            one.insert("value".into(), value);
            one.insert("type".into(), Value::from(property.value.kind()));
            if property.linked.is_some() {
                one.insert("linked".into(), Value::Bool(true));
            }
            listed.insert(book.redacted(&property.name).into_owned(), Value::Object(one));
        }
        out.insert("custom".into(), Value::Object(listed));
        if custom.len() > CUSTOM_SHOWN {
            out.insert("custom_cut".into(), Value::from(custom.len() - CUSTOM_SHOWN));
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}
