//! The Python host's frozen answers for the values a Word call reads from its sources
//! (`frozen/values.jsonl`, made by `python/freeze_values.py` over docx-agent's tests):
//! `word_insert_markdown`'s `from` naming one text field, `word_edit_table`'s `from` naming
//! rows, each cell's one-value `from` and its refusals -- each answered by the Rust host as
//! the Python host answered it, but where a known difference admits it. The cases the freezer
//! could not freeze are counted, with why.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_oracle::host_replay::{Outcome, Replayer};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn every_frozen_answer_of_a_value_from_a_source_is_the_rust_hosts() {
    let replayer = Replayer::new(root()).unwrap();
    let path = root().join("crates/ooxml-oracle/frozen/values.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    let cases: Vec<Value> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(!cases.is_empty(), "the frozen answers are there");
    let (mut equal, mut known) = (0, 0);
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let mut different = Vec::new();
    for case in &cases {
        match replayer.frozen(case) {
            Outcome::Equal => equal += 1,
            Outcome::Known(_) => known += 1,
            Outcome::Waiting(..) => {
                *skipped
                    .entry(case["skipped"].as_str().unwrap_or("settings").to_owned())
                    .or_default() += 1;
            }
            Outcome::Different(paths, want, have) => {
                different.push(serde_json::json!({"test": case["test"], "tool": case["tool"],
                    "arguments": case["arguments"], "paths": paths, "want": want, "have": have}));
            }
        }
    }
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("frozen-values.json");
    std::fs::write(&out, serde_json::to_string_pretty(&different).unwrap()).unwrap();
    eprintln!(
        "frozen values: {equal} equal, {known} known, {} different; not frozen: {skipped:?}",
        different.len()
    );
    let shown: Vec<&Value> = different.iter().take(5).collect();
    assert!(
        different.is_empty(),
        "answers that differ from the Python host's: {shown:#?}"
    );
}
