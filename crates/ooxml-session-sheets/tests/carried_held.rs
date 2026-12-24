//! What a workbook's versions keep of its sheets is counted once, however many versions share
//! it, and freed as the workbook closes. A process of its own: the accounts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "integration/common.rs"]
#[allow(dead_code)]
mod common;

use ooxml_base::held::held;
use ooxml_session::DocKind;
use serde_json::json;
use std::sync::Arc;

/// What the accounts hold, but those empty.
fn accounts() -> Vec<(&'static str, usize)> {
    held().into_iter().filter(|(_, bytes)| *bytes > 0).collect()
}

#[test]
fn what_versions_share_is_counted_once_and_freed_with_the_workbook() {
    let before = accounts();
    let rows: Vec<[String; 2]> = (1..=3_000).map(|r| [r.to_string(), format!("=A{r}*2")]).collect();
    let rows: Vec<[&str; 2]> = rows.iter().map(|r| [&*r[0], &*r[1]]).collect();
    let rows: Vec<&[&str]> = rows.iter().map(|r| &r[..]).collect();
    let sheets = [
        ("Big", common::sheet(&rows)),
        ("Small", common::sheet(&[&["1", "=Big!B9+A1"]])),
    ];
    let s = common::session();
    let bytes = Arc::from(common::zipped(common::parts(&sheets, "")));
    let id = s.open(bytes, DocKind::Xlsx, "made-up.xlsx").unwrap();
    let d = id.to_string();
    let read = |of: &str| common::read(&s, &d, of, json!({}))["rows"][0].clone();
    let (big, _) = (read("Big!A1:B3000"), read("Small!A1:B1"));
    let first = accounts();
    let of = |accounts: &[(&str, usize)], name: &str| accounts.iter().find(|(n, _)| *n == name).map_or(0, |(_, b)| *b);
    for number in 2..12 {
        let cells = json!([{"address": "Small!A1", "number": number}]);
        assert_eq!(
            common::call(&s, "xlsx_set_cells", json!({"doc": d, "cells": cells}))["ok"],
            json!(true)
        );
        assert_eq!(
            (read("Big!A1:B3000"), read("Small!B1")[0]["v"].clone()),
            (big.clone(), json!(18 + number))
        );
    }
    let last = accounts();
    // Small's facts for each of the 10 versions, Big's once
    let (one, facts) = (of(&first, "sheet_facts") / 2, of(&last, "sheet_facts"));
    assert!(one > 0 && facts <= 12 * one, "{first:?} {last:?}");
    s.close(&id).unwrap();
    assert_eq!(accounts(), before, "freed");
    drop(s);
}
