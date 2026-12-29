//! Owns: two readings of the walk ([`super`]): an object of free names, each value checked
//! ([`named`]; a list of `{name, ...}` in its place read by its names), and a number given as
//! its text ([`number_text`]).
//!
//! Must not: look a name up where it is used.

use super::{check, type_error, CallError, Checked, Problem};
use crate::arg_path::ArgPath;
use crate::schema::Schema;
use serde_json::{Map, Number, Value};

/// `value` checked as an object of free names whose values are each a `values`; a value of
/// `null` is left out.
pub(super) fn named<'s>(
    values: &'s Schema,
    schema: &Schema,
    value: &Value,
    at: ArgPath<'_>,
    notes: &mut Vec<String>,
) -> Result<Checked<'s>, Box<CallError>> {
    let mut out = Map::new();
    let mut same = value.is_object();
    let mut take =
        |name: &str, given: &Value, at: ArgPath<'_>, notes: &mut Vec<String>| -> Result<(), Box<CallError>> {
            if given.is_null() {
                same = false;
                return Ok(());
            }
            let checked = check(values, given, at, notes, None)?;
            same &= checked.is_same();
            out.insert(name.to_owned(), checked.apply(given.clone()));
            Ok(())
        };
    match value {
        Value::Object(map) => {
            for (name, given) in map {
                take(name, given, at.name(name), notes)?;
            }
        }
        Value::Array(items) => {
            let listed: Option<Vec<(String, Value)>> = items.iter().map(by_name).collect();
            let Some(listed) = listed else {
                return Err(type_error(Problem::NotObject, "must be an object", schema, at));
            };
            for (index, (name, given)) in listed.iter().enumerate() {
                take(name, given, at.index(index), notes)?;
            }
            notes.push(format!("{at} given as a list: read by its names"));
        }
        _ => return Err(type_error(Problem::NotObject, "must be an object", schema, at)),
    }
    Ok(if same {
        Checked::Same
    } else {
        Checked::New(Value::Object(out))
    })
}

/// `{"name": n, ...}` as the name and the rest; `None` for an item without a name.
fn by_name(item: &Value) -> Option<(String, Value)> {
    let mut rest = item.as_object()?.clone();
    match rest.shift_remove("name") {
        Some(Value::String(name)) => Some((name, Value::Object(rest))),
        _ => None,
    }
}

/// The finite number `text` writes (`"13"`, `"10.5"`); `None` for any other text.
pub(super) fn number_text(text: &str) -> Option<Number> {
    let text = text.trim();
    match text.parse::<i64>() {
        Ok(whole) => Some(whole.into()),
        Err(_) => text.parse::<f64>().ok().and_then(Number::from_f64),
    }
}
