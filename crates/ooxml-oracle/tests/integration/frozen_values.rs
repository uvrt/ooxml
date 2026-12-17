//! The Python host's frozen answers for the values a call reads from its sources, made by
//! `python/freeze_values.py`: over docx-agent's tests (`frozen/values.jsonl`:
//! `word_insert_markdown`'s `from` naming one text field, `word_edit_table`'s `from` naming
//! rows, each cell's one-value `from` and its refusals), and over pptx-agent 0.1's
//! (`frozen/pptx-agent/values/values.jsonl`: `ppt_add_table`'s and `ppt_edit_table`'s `from`)
//! -- each answered by the Rust host as the Python host answered it, but where a known
//! difference admits it. The cases the freezer could not freeze are counted, with why, and a
//! call refused as not supported fails the count (every form is served).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_fonts::testing::repo_office_tables;
use ooxml_oracle::host_replay::{Outcome, Replayer, Waits};
use ooxml_session::Format;
use ooxml_session_slides::SlidesFormat;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn every_frozen_answer_of_a_value_from_a_source_is_the_rust_hosts() {
    let replayer = Replayer::new(root()).unwrap();
    let counted = replay(
        &root().join("crates/ooxml-oracle/frozen/values.jsonl"),
        "frozen-values.json",
        |case| replayer.frozen(case),
    );
    assert_eq!(counted.waiting_forms, 0, "every Word form is ported");
}

#[test]
fn every_frozen_answer_of_a_decks_table_from_a_source_is_the_rust_hosts() {
    let values = root().join("crates/ooxml-oracle/frozen/pptx-agent/values");
    let deck: Arc<dyn Format> = Arc::new(SlidesFormat::new(repo_office_tables()));
    let replayer = Replayer::new(root()).unwrap().for_package(values.clone(), vec![deck]);
    let counted = replay(&values.join("values.jsonl"), "frozen-pptx-values.json", |case| {
        replayer.frozen_of("frozen/pptx-agent/values", case)
    });
    assert!(counted.equal > 0);
    assert_eq!(counted.waiting_forms, 0, "every deck table and chart form is ported");
}

/// What a replay of frozen answers counted.
struct Counted {
    equal: usize,
    /// Calls whose form is refused as not supported yet.
    waiting_forms: usize,
}

/// Each frozen answer in `path` replayed by `frozen`, counted by tool; the answers that differ
/// written to `out` in the target's temporary folder, and refused.
fn replay(path: &Path, out: &str, frozen: impl Fn(&Value) -> Outcome) -> Counted {
    let text = std::fs::read_to_string(path).unwrap();
    let cases: Vec<Value> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(!cases.is_empty(), "the frozen answers are there");
    let (mut equal, mut known) = (0, 0);
    let mut by_tool: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let mut waiting_forms = 0;
    let mut different = Vec::new();
    for case in &cases {
        let tool = case["tool"].as_str().unwrap_or_default().to_owned();
        let counts = by_tool.entry(tool).or_default();
        match frozen(case) {
            Outcome::Equal => {
                equal += 1;
                counts[0] += 1;
            }
            Outcome::Known(_) => {
                known += 1;
                counts[1] += 1;
            }
            Outcome::Waiting(Waits::Port, _) => {
                waiting_forms += 1;
                counts[2] += 1;
            }
            Outcome::Waiting(..) => {
                counts[2] += 1;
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
    let written = Path::new(env!("CARGO_TARGET_TMPDIR")).join(out);
    std::fs::write(&written, serde_json::to_string_pretty(&different).unwrap()).unwrap();
    eprintln!(
        "{}: {equal} equal, {known} known, {waiting_forms} waiting for a port, {} different; not frozen: \
         {skipped:?}; by tool (equal, known, waiting): {by_tool:?}",
        path.display(),
        different.len()
    );
    let shown: Vec<&Value> = different.iter().take(5).collect();
    assert!(
        different.is_empty(),
        "answers that differ from the Python host's: {shown:#?}"
    );
    Counted { equal, waiting_forms }
}
