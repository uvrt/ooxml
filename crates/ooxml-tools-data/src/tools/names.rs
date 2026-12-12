//! Owns: a column a call names in the wrong case or misspelt (tool rules 1 and 2). A name
//! that matches one column ignoring case is that column: the call runs with it, and a note
//! says so. Otherwise the refusal says the closest name, and its way out is the call with
//! that name in place.
//!
//! Must not: guess between names that differ only in case (`Region` and `region` both in a
//! table): then the exact name is needed, and the refusal lists them.

use ooxml_tools::close_matches;
use serde_json::{Map, Value};

/// The fields of a data tool's call that name columns: directly (`column`), as a list
/// (`columns`, `group_by`), as items with a `column` (`where`, `right_where`, `sort`, `measures`), or as
/// pairs (`on`).
const NAMING: [&str; 8] = [
    "column",
    "columns",
    "group_by",
    "where",
    "right_where",
    "sort",
    "measures",
    "on",
];

/// The one column of `columns` named `asked` ignoring case, if exactly one is.
pub(super) fn case_match(asked: &str, columns: &[String]) -> Option<String> {
    let folded = asked.to_lowercase();
    let mut same = columns.iter().filter(|c| c.to_lowercase() == folded);
    match (same.next(), same.next()) {
        (Some(one), None) if one != asked => Some(one.clone()),
        _ => None,
    }
}

/// The column of `columns` closest to `asked` (case ignored), if any is close.
pub(super) fn did_you_mean(asked: &str, columns: &[String]) -> Option<String> {
    let folded: Vec<String> = columns.iter().map(|c| c.to_lowercase()).collect();
    let options: Vec<&str> = folded.iter().map(String::as_str).collect();
    let best = close_matches(&asked.to_lowercase(), &options, 1, 0.6)
        .into_iter()
        .next()?;
    let at = folded.iter().position(|f| *f == best)?;
    columns.get(at).cloned()
}

/// `arguments` with every column named `asked` named `used` instead.
pub(super) fn renamed(arguments: &Map<String, Value>, asked: &str, used: &str) -> Map<String, Value> {
    fn swap(value: &mut Value, asked: &str, used: &str) {
        match value {
            Value::String(name) if name == asked => *value = Value::from(used),
            Value::Array(items) => items.iter_mut().for_each(|i| swap(i, asked, used)),
            Value::Object(item) => {
                if let Some(column) = item.get_mut("column") {
                    swap(column, asked, used);
                }
            }
            _ => {}
        }
    }
    let mut out = arguments.clone();
    for field in NAMING {
        if let Some(value) = out.get_mut(field) {
            swap(value, asked, used);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn one_column_in_another_case_is_that_column() {
        let columns = names(&["id", "Region", "amount"]);
        assert_eq!(case_match("region", &columns).as_deref(), Some("Region"));
        assert_eq!(case_match("Region", &columns), None, "the exact name needs no fix");
        assert_eq!(case_match("regio", &columns), None);
        let twins = names(&["Region", "region"]);
        assert_eq!(case_match("REGION", &twins), None, "two in other cases: no guess");
    }

    #[test]
    fn a_misspelt_column_gets_the_closest() {
        let columns = names(&["id", "Region", "amount"]);
        assert_eq!(did_you_mean("amout", &columns).as_deref(), Some("amount"));
        assert_eq!(did_you_mean("REGOIN", &columns).as_deref(), Some("Region"));
        assert_eq!(did_you_mean("zzz", &columns), None);
    }

    #[test]
    fn every_field_naming_the_column_is_renamed() {
        let call = json!({
            "export": "region",
            "column": "region",
            "columns": ["id", "region"],
            "group_by": "region",
            "where": [{"column": "region", "op": "eq", "value": "region"}],
            "sort": [{"column": "region"}],
            "measures": [{"fn": "count", "column": "region"}],
            "on": [["region", "Region"]],
        });
        let out = renamed(call.as_object().unwrap(), "region", "Region");
        assert_eq!(
            Value::Object(out),
            json!({
                "export": "region",
                "column": "Region",
                "columns": ["id", "Region"],
                "group_by": "Region",
                "where": [{"column": "Region", "op": "eq", "value": "region"}],
                "sort": [{"column": "Region"}],
                "measures": [{"fn": "count", "column": "Region"}],
                "on": [["Region", "Region"]],
            })
        );
    }
}
