//! The chart goldens, as a test: every chart ooxml-common's golden harness draws
//! (`python/ooxml-common/tests/fixtures/charts.json`, each under its rules) is laid out by
//! `ooxml-chart`, painted by `ooxml-render` and written as the harness writes it, and must
//! equal its golden (`tests/golden/charts`) byte for byte.
//!
//! Where PowerPoint was measured to draw a chart otherwise than 0.3.10 did, a case is drawn as
//! the SVG `frozen/pptx2svg/chart-known.json` names for it instead (0.3.10's golden kept
//! frozen): a registered decision and its observation, and only while the case still differs
//! from 0.3.10's. Word's cases have no such path: they stay byte-equal to docx2svg's.
//!
//! Re-blessing: add the entry (`decision`, `observation`, `case`, `golden`), then run this test
//! with `CHART_KNOWN_BLESS=1`. It writes each listed case's SVG to its `golden`, and passes
//! only where every other case is still equal. Commit the SVGs with the entry.

use ooxml_oracle::slides_model::Known;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const COMMON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../python/ooxml-common/tests");
/// The repository's root.
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The cases drawn as PowerPoint or Word draws them (`chart-known.json`): case -> SVG, repository-relative.
///
/// # Errors
/// An entry that is not a case, names a case twice, or whose observation is missing; a Word case
/// whose observation was not made in Word itself, or a PowerPoint one whose observation was.
fn known_cases(text: &str, root: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for k in Known::read(text)? {
        let (case, golden) = k.case.ok_or(format!("{}: a chart entry names its case", k.decision))?;
        let word = case.ends_with("-word");
        if word != k.observation.starts_with("crates/ooxml-oracle/word/observations/") {
            return Err(format!(
                "{case}: Word's golden is known by an observation made in Word, PowerPoint's by no such one: {}",
                k.observation
            ));
        }
        if !root.join(&k.observation).is_file() {
            return Err(format!("{case}: its observation {} is missing", k.observation));
        }
        if out.insert(case.clone(), golden).is_some() {
            return Err(format!("{case} is known twice"));
        }
    }
    Ok(out)
}

/// The file `produced` must equal: its known SVG, or the frozen golden; `None` where a known
/// case is drawn as 0.3.10 drew it again (a stale entry).
fn expected_path(case: &str, produced: &str, frozen: &str, known: &BTreeMap<String, String>) -> Option<String> {
    match known.get(case) {
        Some(golden) if std::fs::read_to_string(frozen).ok().as_deref() != Some(produced) => {
            Some(format!("{ROOT}/{golden}"))
        }
        Some(_) => None,
        None => Some(frozen.to_owned()),
    }
}

fn first_difference(name: &str, produced: &str, expected: &str) -> String {
    let at = produced
        .bytes()
        .zip(expected.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(produced.len().min(expected.len()));
    let from = at.saturating_sub(80);
    format!(
        "{name} at byte {at}:\n  rust:     {}\n  expected: {}",
        produced.get(from..(at + 120).min(produced.len())).unwrap_or(""),
        expected.get(from..(at + 120).min(expected.len())).unwrap_or("")
    )
}

#[test]
fn every_chart_golden_is_drawn_byte_for_byte() {
    let root = Path::new(ROOT);
    let known_text =
        std::fs::read_to_string(root.join("crates/ooxml-oracle/frozen/pptx2svg/chart-known.json")).unwrap();
    let known = known_cases(&known_text, root).unwrap();
    let bless = std::env::var_os("CHART_KNOWN_BLESS").is_some();
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{COMMON}/fixtures/charts.json")).unwrap()).unwrap();
    let mut failures = Vec::new();
    let mut admitted = Vec::new();
    let mut count = 0;
    for (name, entry) in manifest.as_object().unwrap() {
        for rules in entry["rules"].as_array().unwrap() {
            let rules = rules.as_str().unwrap();
            let mut spec = entry.clone();
            spec["file"] = Value::String(format!("{COMMON}/fixtures/charts/{name}.xml"));
            spec["rules"] = Value::String(rules.to_owned());
            let produced = ooxml_oracle::chart::drawn::golden(&spec).unwrap();
            let case = format!("{name}-{rules}");
            let frozen = format!("{COMMON}/golden/charts/{case}.svg");
            count += 1;
            if known.contains_key(&case) {
                admitted.push(case.clone());
            }
            let Some(path) = expected_path(&case, &produced, &frozen, &known) else {
                failures.push(format!(
                    "{case} is drawn as 0.3.10 drew it again: its chart-known entry is stale"
                ));
                continue;
            };
            if bless && known.contains_key(&case) {
                std::fs::create_dir_all(Path::new(&path).parent().unwrap()).unwrap();
                std::fs::write(&path, &produced).unwrap();
                continue;
            }
            let expected = std::fs::read_to_string(&path).unwrap_or_default();
            if produced != expected {
                failures.push(first_difference(&case, &produced, &expected));
            }
        }
    }
    assert_eq!(count, 62, "the manifest holds {count} cases");
    let stale: Vec<_> = known.keys().filter(|c| !admitted.contains(c)).collect();
    assert!(stale.is_empty(), "chart-known entries no case matches: {stale:?}");
    assert!(
        failures.is_empty(),
        "{} of {count} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn a_chart_known_entry_is_powerpoints_observed_and_admits_only_a_case_that_still_differs() {
    let root = Path::new(ROOT);
    let observation = "crates/ooxml-oracle/powerpoint/observations/chart-line-default-width.json";
    let entry = |case: &str, observation: &str| {
        format!(r#"[{{"decision": "d", "observation": "{observation}", "case": "{case}", "golden": "g/{case}.svg"}}]"#)
    };
    // Word's golden is known by what was seen in Word; an observation must exist; a case is known once
    let in_word = "crates/ooxml-oracle/word/observations/chart-combined-word.json";
    for (case, other) in [
        ("c-word", observation),
        ("c-powerpoint", in_word),
        ("c-word", "nowhere.json"),
    ] {
        let refused = known_cases(&entry(case, other), root).unwrap_err();
        assert!(refused.contains("made in Word"), "{refused}");
    }
    assert!(known_cases(&entry("c-word", in_word), root).is_ok());
    let gone = "crates/ooxml-oracle/powerpoint/observations/nowhere.json";
    assert!(known_cases(&entry("c-powerpoint", gone), root)
        .unwrap_err()
        .contains("missing"));
    let twice = format!(
        r#"[{{"decision": "d", "observation": "{observation}", "case": "c-powerpoint", "golden": "a"}},
           {{"decision": "e", "observation": "{observation}", "case": "c-powerpoint", "golden": "b"}}]"#
    );
    assert!(known_cases(&twice, root).unwrap_err().contains("twice"));
    // a known case is compared with its own SVG while it differs from 0.3.10's, stale once equal
    let case = "case-01-a-wrapped-side-legend-sits-where-powerpoint";
    let known = known_cases(&entry(case, observation), root).unwrap();
    let frozen = format!("{COMMON}/golden/charts/{case}.svg");
    let drawn_by_0310 = std::fs::read_to_string(&frozen).unwrap();
    assert_eq!(
        expected_path(case, "drawn otherwise", &frozen, &known),
        Some(format!("{ROOT}/g/{case}.svg"))
    );
    assert_eq!(expected_path(case, &drawn_by_0310, &frozen, &known), None);
    // a case not listed is compared with its frozen golden
    assert_eq!(
        expected_path("other-powerpoint", "drawn otherwise", &frozen, &known),
        Some(frozen.clone())
    );
}
