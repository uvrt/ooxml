//! Tests of [`super::followed`]: two edits' as one, and what a reply says of many.

use super::followed::{into_checks, merged, Followed};
use serde_json::{json, Map, Value};

fn followed(table: &str, moved: &[&str], gone: &[&str], loose: &[&str]) -> Followed {
    let list = |icons: &[&str]| icons.iter().map(|icon| (*icon).to_owned()).collect();
    Followed {
        table: table.to_owned(),
        moved: list(moved),
        gone: list(gone),
        loose: list(loose),
    }
}

fn said(all: &[Followed]) -> Value {
    let mut checks = Map::new();
    into_checks(all, &mut checks);
    Value::Object(checks)
}

#[test]
fn a_batch_says_what_became_of_each_icon_in_the_end() {
    let first = vec![followed("256.4", &["256.5", "256.6", "256.7"], &[], &[])];
    let then = vec![
        followed("256.4", &["256.6", "256.8"], &["256.5"], &["256.7"]),
        followed("257.4", &["257.5"], &[], &[]),
    ];
    let icons = said(&merged(first, then));
    let one = json!({"table": "256.4", "moved_along": ["256.6", "256.8"], "deleted_with_cell": ["256.5"], "let_go": ["256.7"]});
    assert_eq!(
        icons,
        json!({"icons": [one, {"table": "257.4", "moved_along": ["257.5"]}]})
    );
    assert_eq!(said(&[]), json!({}));
}

#[test]
fn of_many_icons_and_tables_the_first_are_named_and_the_others_counted() {
    let icons: Vec<String> = (0..30).map(|n| format!("256.{n}")).collect();
    let icons: Vec<&str> = icons.iter().map(String::as_str).collect();
    let tables: Vec<Followed> = (0..12).map(|n| followed(&format!("{n}.4"), &icons, &[], &[])).collect();
    let said = said(&tables);
    let first = said.pointer("/icons/0").cloned().unwrap_or_default();
    let named = first.get("moved_along").and_then(Value::as_array).map(Vec::len);
    assert_eq!((named, first.get("moved_along_more")), (Some(10), Some(&json!(20))));
    let listed = said.get("icons").and_then(Value::as_array).map(Vec::len);
    assert_eq!((listed, said.get("icons_tables_more")), (Some(10), Some(&json!(2))));
}
