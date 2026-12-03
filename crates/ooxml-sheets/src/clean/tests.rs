//! xlsx-agent 0.1.43's `test_clean.py` and `test_extract_after.py` cases of the rules alone.

use super::labels::Labels;
use super::*;

const LEAD: &str = r"^Lead:[^;]*;\s*";
const STATUS: &str = r"Status:\s*(\S.*)$";
const WHOLE: &str = r"(?i)(?:Review state|Stand der Dinge|Etat du suivi)\s*[:：]\s*(\S[^-–—,.;:(\n]*)";
const AFTER_EXTRACT: &str = r"^\s*[:：]\s*(\S[^-–—,.;:(\n]*)";

fn clean(strip: Option<&str>, extract: Option<&str>, after: &[&str], split: Option<&str>, collapse: bool) -> Rules {
    Rules::compile(&Clean {
        strip: strip.map(str::to_owned),
        extract: extract.map(str::to_owned),
        after: after.iter().map(|a| (*a).to_owned()).collect(),
        split: split.map(str::to_owned),
        collapse_space: collapse,
        on: CleanOn::Text,
    })
    .unwrap()
}

fn extract(pattern: &str) -> Rules {
    clean(None, Some(pattern), &[], None, false)
}

fn text(value: &str, changed: bool) -> (Option<Cleaned>, bool) {
    (Some(Cleaned::Text(value.to_owned())), changed)
}

fn list(items: &[&str], changed: bool) -> (Option<Cleaned>, bool) {
    (
        Some(Cleaned::List(items.iter().map(|i| (*i).to_owned()).collect())),
        changed,
    )
}

fn apply(rules: &Rules, value: &str) -> (Option<Cleaned>, bool) {
    let out = rules.read(value);
    (out.value, out.changed)
}

fn read(rules: &Rules, value: &str) -> (Option<Cleaned>, bool, bool) {
    let out = rules.read(value);
    (out.value, out.changed, out.unmatched)
}

#[test]
fn strip_split_and_collapse_in_that_order() {
    let rule = clean(Some(LEAD), None, &[], Some(";"), true);
    assert_eq!(
        apply(&rule, "Lead: Robin;  Kim   Lee ;Ash;;"),
        list(&["Kim Lee", "Ash"], true)
    );
    assert_eq!(apply(&rule, "Kim"), list(&["Kim"], false));
    assert_eq!(apply(&rule, " Kim "), list(&["Kim"], true));
    assert_eq!(apply(&rule, "Lead: Robin;"), (None, true));
    let collapse = clean(None, None, &[], None, true);
    assert_eq!(apply(&collapse, " a \t b\n c "), text("a b c", true));
    assert_eq!(apply(&collapse, "a b"), text("a b", false));
    let strip = clean(Some("Lead: "), None, &[], None, false);
    assert_eq!(apply(&strip, "x Lead: y"), text("x Lead: y", false));
}

#[test]
fn a_label_is_looked_for_in_the_first_characters_only() {
    let rule = clean(Some(r"^[^;]*;"), None, &[], None, false);
    let near = format!("{};rest", "x".repeat(LABEL_WINDOW - 1));
    let far = format!("{};rest", "x".repeat(LABEL_WINDOW));
    assert_eq!(apply(&rule, &near), text("rest", true));
    assert_eq!(apply(&rule, &far), text(&far, false));
}

#[test]
fn extract_searches_and_gives_the_captured_text_or_blank() {
    let rule = extract(STATUS);
    assert_eq!(
        apply(&rule, "Long notes.\nStatus: Partly done"),
        text("Partly done", true)
    );
    assert_eq!(apply(&rule, "Status:Done"), text("Done", true));
    assert_eq!(apply(&rule, "No status line"), (None, true));
    assert_eq!(apply(&rule, "Status: done\nmore"), (None, true));
    assert_eq!(
        apply(&extract(r"(?m)^Status: (.*)$"), "a\nStatus: open\nb"),
        text("open", true)
    );
    assert_eq!(apply(&extract(r"^(\w+)"), "word rest"), text("word", true));
    assert_eq!(apply(&extract(r"x(y)?"), "x"), (None, true));
    assert_eq!(apply(&extract(r"(\d+)"), "12"), text("12", false));
}

#[test]
fn python_dollar_also_matches_before_a_final_line_break() {
    assert_eq!(apply(&extract(STATUS), "Status: done\n"), text("done", true));
}

#[test]
fn extract_comes_after_strip_and_before_split_and_collapse() {
    let rule = clean(Some(LEAD), Some(r"Owners:\s*(\S.*)$"), &[], Some(","), true);
    assert_eq!(
        apply(&rule, "Lead: Robin; notes Owners: Kim  Lee, Ash"),
        list(&["Kim Lee", "Ash"], true)
    );
}

#[test]
fn an_extract_match_starts_in_the_last_characters_only() {
    let rule = extract(STATUS);
    let long = format!("{}\nStatus: open", "x".repeat(40_000));
    assert_eq!(apply(&rule, &long), text("open", true));
    let far = format!("Status: open\n{}", "x".repeat(EXTRACT_WINDOW));
    assert_eq!(read(&rule, &far), (None, true, true));
    assert_eq!(read(&rule, "no label"), (None, true, false));
    let anchored = extract(r"^(\w+)");
    assert_eq!(
        apply(&anchored, &format!("word {}", " ".repeat(EXTRACT_WINDOW))),
        (None, true)
    );
}

#[test]
fn a_match_in_the_window_reads_as_it_did() {
    let rule = extract(STATUS);
    assert_eq!(apply(&rule, "Status: old\nmore\nStatus: new"), text("new", true));
    let first = format!("Status: first {}\nStatus: last", "x".repeat(300));
    assert_eq!(apply(&rule, &first), text("last", true));
}

#[test]
fn the_labels_last_occurrence_is_the_one_tried() {
    let text_of = format!(
        "Review state: Early, {}\nReview state: Late, {}",
        "x".repeat(400),
        "y".repeat(400)
    );
    assert_eq!(apply(&extract(WHOLE), &text_of), text("Late", true));
    let labels = ["Review state", "Stand der Dinge", "Etat du suivi"];
    let after = clean(None, Some(AFTER_EXTRACT), &labels, None, false);
    assert_eq!(apply(&after, &text_of), text("Late", true));
    let mixed = format!(
        "Etat du suivi: Ouvert, {}\nReview state: Closed. {}",
        "x".repeat(400),
        "y".repeat(300)
    );
    assert_eq!(apply(&after, &mixed), text("Closed", true));
}

fn label_of(pattern: &str) -> Option<(Vec<String>, bool)> {
    let label = pattern::label(pattern)?;
    let mut texts = label.texts().to_vec();
    texts.sort();
    Some((texts, label.folds()))
}

#[test]
fn a_pattern_anchored_at_the_start_is_not_tried_elsewhere() {
    assert_eq!(label_of(r"^Status: (\w+)"), None);
    assert_eq!(label_of(r"\AStatus: (\w+)"), None);
    assert_eq!(
        label_of(r"(?m)^Status: (.*)$"),
        Some((vec!["Status: ".to_owned()], false))
    );
    let rule = extract(r"(?m)^Status: (\w+)");
    assert_eq!(
        apply(&rule, &format!("a\nStatus: open\n{}", "x".repeat(400))),
        text("open", true)
    );
}

#[test]
fn a_patterns_own_label_is_read_from_its_literal_start() {
    let cases: [(&str, &[&str], bool); 5] = [
        (STATUS, &["Status:"], false),
        (WHOLE, &["Etat du suivi", "Review state", "Stand der Dinge"], true),
        (
            r"(?:Review|Revision) state: (\w+)",
            &["Review state: ", "Revision state: "],
            false,
        ),
        (r"\bState(?:s|d): (\w+)", &["State"], false),
        (r"(?i:Next) step (\w+)", &["Next step "], true),
    ];
    for (pattern, texts, folds) in cases {
        let want: Vec<String> = texts.iter().map(|t| (*t).to_owned()).collect();
        assert_eq!(label_of(pattern), Some((want, folds)), "{pattern}");
    }
    for pattern in [r"(\d+)", r"x(y)?", r"\s*Status: (\w+)", r"[:：]\s*(\w+)", r"No(\w+)"] {
        assert_eq!(label_of(pattern), None, "{pattern}");
    }
}

#[test]
fn after_reads_from_the_labels_end_as_if_the_cell_began_there() {
    let rule = clean(None, Some(r"^\s*:\s*(\S[^,]*)"), &["Review state"], None, false);
    let any_case = format!("{}REVIEW STATE: Done, x", "x ".repeat(300));
    assert_eq!(apply(&rule, &any_case), text("Done", true));
    assert_eq!(apply(&rule, "Review state: Done"), text("Done", true));
    assert_eq!(read(&rule, "No label at all: Done"), (None, true, false));
    assert_eq!(read(&rule, "Review state - Done"), (None, true, true));
    let whole = clean(None, Some(WHOLE), &["Review state"], None, false);
    let far = format!("{}\nReview state: Partly, y", "x".repeat(1000));
    assert_eq!(apply(&whole, &far), text("Partly", true));
}

#[test]
fn after_a_value_running_past_the_reach_is_read_whole() {
    let rule = clean(None, Some(r"^:\s*(\S.*)$"), &["Review state"], None, false);
    let long_value = "v".repeat(EXTRACT_REACH * 2);
    assert_eq!(
        apply(&rule, &format!("Review state: {long_value}")),
        text(&long_value, true)
    );
    assert_eq!(
        read(&rule, &format!("Review state: {long_value}\nmore")),
        (None, true, true)
    );
    let comma = clean(None, Some(r"^:\s*(\S[^,]*),"), &["Review state"], None, false);
    assert_eq!(
        apply(&comma, &format!("Review state: {long_value}, rest")),
        text(&long_value, true)
    );
}

#[test]
fn after_a_value_starts_within_the_window_after_the_label() {
    let rule = clean(None, Some(r"(\d+)"), &["Review state"], None, false);
    let near = format!("Review state{}42", " ".repeat(EXTRACT_WINDOW - 1));
    assert_eq!(apply(&rule, &near), text("42", true));
    let far = format!("Review state{}42", " ".repeat(EXTRACT_WINDOW + 20));
    assert_eq!(read(&rule, &far), (None, true, true));
}

#[test]
fn labels_found_in_any_case_and_the_longest_where_two_end_alike() {
    let labels = Labels::new(&["state".to_owned(), "Review state".to_owned()], true);
    assert_eq!(labels.last("a REVIEW State: x"), Some((2, 14)));
    assert_eq!(labels.last("Straße Review state ß"), Some((7, 19)));
    assert_eq!(Labels::new(&["İx".to_owned()], true).last("aİx İX"), Some((4, 6)));
    let exact = Labels::new(&["Status".to_owned()], false);
    assert_eq!(exact.last("status Status"), Some((7, 13)));
    assert_eq!(exact.last("status"), None);
}

#[test]
fn refused_patterns_say_why() {
    let refused = |strip: &str| {
        Rules::compile(&Clean {
            strip: Some(strip.to_owned()),
            extract: None,
            after: Vec::new(),
            split: None,
            collapse_space: false,
            on: CleanOn::Text,
        })
        .unwrap_err()
    };
    assert!(refused(r"^(?=Lead)").message.starts_with("lookaround"));
    assert!(refused(r"(a)\1").message.starts_with("a backreference"));
    assert!(refused(r"(a)(?(1)b|c)").message.starts_with("a backreference"));
    assert!(refused(r"(a").message.starts_with("not a regular expression"));
    assert_eq!(refused(r"(a").key, "strip");
    let groups = Rules::compile(&Clean {
        strip: None,
        extract: Some(r"(a)(b)".to_owned()),
        after: Vec::new(),
        split: None,
        collapse_space: false,
        on: CleanOn::Text,
    })
    .unwrap_err();
    assert_eq!((groups.code, groups.key), ("bad_pattern", "extract"));
    // 0.1's cost refusals are dropped (regex-linear-2026-12-02).
    assert!(Rules::compile(&Clean {
        strip: Some(r"(a+)+$".to_owned()),
        extract: None,
        after: Vec::new(),
        split: None,
        collapse_space: false,
        on: CleanOn::Text,
    })
    .is_ok());
}

#[test]
fn python_syntax_read_with_pythons_meaning() {
    assert_eq!(pattern::python(r"a$"), r"a(?:\n?\z)");
    assert_eq!(pattern::python(r"(?m)a$"), r"(?m)a$");
    assert_eq!(pattern::python(r"a\Z"), r"a\z");
    assert_eq!(pattern::python(r"[[&~]\<"), r"[\[\&\~]<");
    assert_eq!(pattern::python(r"[]$]$"), r"[]$](?:\n?\z)");
    assert_eq!(pattern::python(r"[^]a]"), r"[^]a]");
}
