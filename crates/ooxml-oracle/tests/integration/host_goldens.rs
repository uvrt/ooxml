//! The host goldens replayed against the Rust host (Phase 3 D1, design section 7.2): every
//! docx stream's calls the Rust host serves answer as the Python host recorded them, but
//! where a known difference admits it; the calls that wait for a later PR (D2, D3, G1) are
//! counted. The report (`host-replay.json` in the test's target folder) lists each stream's
//! counts and every difference.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_oracle::host_replay::{Outcome, Replayer};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[derive(Default)]
struct Counts {
    equal: u64,
    known: u64,
    different: u64,
    waiting: BTreeMap<String, u64>,
    /// The known differences' entries that admitted a difference (their indices).
    used: std::collections::BTreeSet<usize>,
}

/// One stream's cases replayed: its counts and its differences.
fn replay_stream(replayer: &Replayer, name: &str, path: &Path, every: usize) -> (Counts, Vec<Value>) {
    let mut counts = Counts::default();
    let mut differences = Vec::new();
    for (case, events) in Replayer::cases(path).unwrap().into_iter().step_by(every) {
        for (event, outcome) in replayer.replay(name, &events) {
            let call = matches!(event["event"].as_str(), Some("call" | "calls" | "change"));
            match outcome {
                Outcome::Equal if call => counts.equal += 1,
                Outcome::Known(used) => {
                    counts.known += u64::from(call);
                    counts.used.extend(used);
                }
                Outcome::Waiting(waits, after) if call => {
                    let key = if after {
                        format!("{} (after)", waits.name())
                    } else {
                        waits.name().to_owned()
                    };
                    *counts.waiting.entry(key).or_default() += 1;
                }
                Outcome::Different(paths, want, have) => {
                    counts.different += 1;
                    differences.push(json!({"stream": name, "case": case, "at": event["at"],
                        "tool": event["tool"], "arguments": event["arguments"], "paths": paths,
                        "want": want, "have": have}));
                }
                _ => {}
            }
        }
    }
    (counts, differences)
}

#[test]
fn every_call_the_rust_host_serves_answers_as_recorded() {
    let replayer = Replayer::new(root()).unwrap();
    let streams = replayer.streams();
    assert!(streams.len() > 100, "the docx streams are there");
    let only = std::env::var("HOST_REPLAY_ONLY").ok();
    // every case with HOST_REPLAY_EVERY=1 (E1's gate, about 15 minutes); a tenth by default
    let every: usize = std::env::var("HOST_REPLAY_EVERY")
        .ok()
        .and_then(|e| e.parse().ok())
        .filter(|e| *e > 0)
        .unwrap_or(10);
    let mut report = Map::new();
    let mut totals = Counts::default();
    let mut differences = Vec::new();
    let streams: Vec<_> = streams
        .into_iter()
        // (several streams: their names' parts, comma-separated)
        .filter(|(name, _)| only.as_deref().is_none_or(|o| o.split(',').any(|o| name.contains(o))))
        .collect();
    // each stream's cases replayed on one of a few threads (the replay is the host's, and
    // a session is its own: nothing is shared but the faces)
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: std::sync::Mutex<Vec<(String, Counts, Vec<Value>)>> = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((name, path)) = streams.get(k) else { break };
                let (counts, found) = replay_stream(&replayer, name, path, every);
                done.lock().unwrap().push((name.clone(), counts, found));
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, counts, mut found) in done {
        differences.append(&mut found);
        totals.equal += counts.equal;
        totals.known += counts.known;
        totals.different += counts.different;
        totals.used.extend(&counts.used);
        for (key, n) in &counts.waiting {
            *totals.waiting.entry(key.clone()).or_default() += n;
        }
        report.insert(
            name,
            json!({"equal": counts.equal, "known": counts.known, "different": counts.different,
                   "waiting": counts.waiting}),
        );
    }
    // A stale admission: an entry naming a docx stream (by its `stream`) whose calls now answer
    // as recorded, or that an earlier entry already admits. Only a replay of every case can say.
    let every_case = every == 1 && only.is_none();
    let stale: Vec<Value> = replayer
        .known()
        .iter()
        .enumerate()
        .filter(|(i, entry)| {
            every_case && entry.stream.as_deref().is_some_and(|s| s.starts_with("docx/")) && !totals.used.contains(i)
        })
        .map(|(_, e)| json!({"stream": e.stream, "case": e.case, "case_glob": e.case_glob, "tool": e.tool, "at": e.at}))
        .collect();
    let summary = json!({"equal": totals.equal, "known": totals.known, "different": totals.different,
                         "waiting": totals.waiting, "stale": stale.len()});
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("host-replay.json");
    let written = json!({"summary": summary, "streams": report, "differences": differences, "stale": stale});
    std::fs::write(&out, serde_json::to_string_pretty(&written).unwrap()).unwrap();
    eprintln!("host replay: {summary} (report: {})", out.display());
    let shown: Vec<&Value> = differences.iter().take(5).collect();
    assert_eq!(totals.different, 0, "calls that differ from the recording: {shown:#?}");
    assert!(
        stale.is_empty(),
        "known differences that admit no difference any more (remove them): {stale:#?}"
    );
}

/// The switch (Phase 3 E1a; user decision 2026-11-25, structured problems): `check`'s
/// `data.validate`, recorded as today's text, is answered by the Rust host as
/// `{code, part, element, message, severity}` objects -- each such call a known difference of
/// the decision's (its release-notes line), never an unlisted one.
#[test]
fn checks_data_validate_says_each_problem_in_the_one_shape() {
    let replayer = Replayer::new(root()).unwrap();
    let (_, path) = replayer
        .streams()
        .into_iter()
        .find(|(name, _)| name == "docx/tests/test_save_gate_check")
        .unwrap();
    let mut seen = 0;
    for (_, events) in Replayer::cases(&path).unwrap() {
        for (event, outcome) in replayer.replay("docx/tests/test_save_gate_check", &events) {
            let Some(validate) = event["result"]["data"].get("validate") else {
                continue;
            };
            if validate["new"].as_array().is_none_or(Vec::is_empty) {
                continue;
            }
            assert!(validate["new"][0].is_string(), "recorded as today's text: {event}");
            assert!(
                matches!(outcome, Outcome::Known(_)),
                "the decision's known difference: {event}"
            );
            seen += 1;
        }
    }
    assert!(seen > 0, "a check whose validate found new problems replayed");
}

#[test]
fn a_known_differences_case_is_exact_and_its_glob_is_its_own_key() {
    let text = "[[difference]]\ncase = \"t::y[a-b]#1\"\nrule = 1\nfields = [\"result\"]\ncause = \"c\"\n\n\
                [[difference]]\ncase_glob = \"t::y#*\"\nrule = 1\nfields = [\"result\"]\ncause = \"c\"\n";
    let entries = ooxml_oracle::host_replay::known_entries(text).unwrap();
    assert_eq!(entries[0].case.as_deref(), Some("t::y[a-b]#1"));
    assert_eq!(entries[0].case_glob, None);
    assert_eq!(entries[1].case_glob.as_deref(), Some("t::y#*"));
    assert!(ooxml_oracle::host_replay::glob("t::y#*", "t::y#12"));
}

#[test]
fn every_decision_used_is_registered_and_every_temporary_one_still_used() {
    use ooxml_oracle::decisions::{decisions, DECISIONS_FILE};
    use ooxml_oracle::host_replay::known_entries;
    let registered = decisions(DECISIONS_FILE).unwrap();
    // the known differences of the host and frozen streams, and the frozen pptx2svg ones
    let mut used: Vec<(String, String)> = Vec::new();
    for file in [
        "crates/ooxml-oracle/host/known-differences.toml",
        "crates/ooxml-oracle/frozen/pptx-agent/streams/known-differences.toml",
        "crates/ooxml-oracle/frozen/xlsx-agent/streams/known-differences.toml",
    ] {
        let text = std::fs::read_to_string(root().join(file)).unwrap();
        let entries = known_entries(&text).unwrap_or_else(|e| panic!("{file}: {e}"));
        used.extend(
            entries
                .into_iter()
                .filter_map(|e| e.decision)
                .map(|d| (d, file.to_owned())),
        );
    }
    let frozen = root().join("crates/ooxml-oracle/frozen/pptx2svg");
    for path in std::fs::read_dir(&frozen).unwrap().map(|e| e.unwrap().path()) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with("-known.json") {
            continue;
        }
        let entries: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        used.extend(
            entries
                .iter()
                .filter_map(|e| e["decision"].as_str())
                .map(|d| (d.to_owned(), name.clone())),
        );
    }
    // the tool definitions a decision changed since the frozen ones (each library's facade test)
    let changed = "crates/ooxml-oracle/changed-definitions.toml";
    for line in std::fs::read_to_string(root().join(changed)).unwrap().lines() {
        let line = line.split('#').next().unwrap_or_default();
        if let Some((_, id)) = line.split_once('=') {
            used.push((id.trim().trim_matches('"').to_owned(), changed.to_owned()));
        }
    }
    for (id, file) in &used {
        assert!(
            registered.iter().any(|d| &d.id == id),
            "{file}: decision {id} is not in decisions.toml"
        );
    }
    for decision in registered.iter().filter(|d| d.temporary) {
        assert!(
            used.iter().any(|(id, _)| id == &decision.id),
            "decisions.toml: the temporary decision {} is used nowhere: remove it",
            decision.id
        );
    }
    // the file's own rules: sorted, unique, each with a reason
    let unsorted = DECISIONS_FILE.replacen("id = \"anchor-centre", "id = \"zz-anchor-centre", 1);
    assert!(decisions(&unsorted).unwrap_err().contains("not sorted"));
    assert!(decisions("[[decision]]\nid = \"a\"\n").is_err());
}

#[test]
fn every_known_differences_file_reads_under_the_rust_rules_masked_included() {
    // one rule set: the Python replayer's keys, `masked` among them, read the same here
    for file in [
        "crates/ooxml-oracle/host/known-differences.toml",
        "crates/ooxml-oracle/frozen/pptx-agent/streams/known-differences.toml",
        "crates/ooxml-oracle/frozen/xlsx-agent/streams/known-differences.toml",
    ] {
        let text = std::fs::read_to_string(root().join(file)).unwrap();
        ooxml_oracle::host_replay::known_entries(&text).unwrap_or_else(|e| panic!("{file}: {e}"));
    }
    let text = "[[difference]]\nrule = 1\ntool = \"save_document\"\nfields = [\"result.summary\"]\n\
                masked = '(?<=, )[0-9,]+(?= bytes\\))'\ncause = \"c\"\n";
    let entries = ooxml_oracle::host_replay::known_entries(text).unwrap();
    assert_eq!(entries[0].masked.as_deref(), Some(r"(?<=, )[0-9,]+(?= bytes\))"));
    assert!(ooxml_oracle::host_replay::known_entries(&text.replace("[0-9,]+", "[0-9")).is_err());
}
