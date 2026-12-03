use super::*;

fn redaction(terms: &[&str], with: &str, whole: bool) -> Redaction {
    let terms: Vec<String> = terms.iter().map(|t| (*t).to_owned()).collect();
    Redaction::new(vec![Rule::new(&terms, with, whole).unwrap()])
}

#[test]
fn a_literal_term_is_found_case_aside_with_any_white_space() {
    let r = redaction(&["Acme Corp", "re:Project\\s+\\w+"], DEFAULT_WITH, false);
    assert_eq!(r.text("Call ACME  corp. today"), "Call [redacted]. today");
    assert_eq!(r.text("acme\ncorp and Project  Blue"), "[redacted] and [redacted]");
    assert_eq!(r.text("nothing here"), "nothing here");
    assert!(matches!(r.text("nothing here"), Cow::Borrowed(_)));
    assert!(r.holds("our acme corp"));
    assert!(!r.holds("Acme"));
}

#[test]
fn a_longer_term_holding_a_shorter_one_is_found_whole() {
    let r = redaction(&["Acme", "Acme Corp"], "X", false);
    assert_eq!(r.text("Acme Corp and Acme"), "X and X");
}

#[test]
fn whole_words_leave_a_term_inside_a_word_alone() {
    let r = redaction(&["Ann"], "[who]", true);
    assert_eq!(
        r.text("Annual report by Ann, ann_x and -ann-"),
        "Annual report by [who], ann_x and -[who]-"
    );
    let inside = redaction(&["Ann"], "[who]", false);
    assert_eq!(inside.text("Annual"), "[who]ual");
}

#[test]
fn whole_words_try_the_next_term_where_the_longest_runs_into_a_word() {
    let r = redaction(&["Acme", "Acme Co"], "X", true);
    assert_eq!(r.text("Acme Corp"), "X Corp");
}

#[test]
fn rules_apply_in_order_each_to_what_the_last_left() {
    let first = Rule::new(&["Acme".to_owned()], "Globex", false).unwrap();
    let second = Rule::new(&["Globex".to_owned()], "[x]", false).unwrap();
    let r = Redaction::new(vec![first, second]);
    assert_eq!(r.text("Acme"), "[x]");
}

#[test]
fn a_pattern_matching_empty_text_or_with_lookaround_is_refused() {
    let empty = compile_pattern("x*").unwrap_err();
    assert_eq!(empty.code, "bad_pattern");
    assert!(empty.message.contains("matches empty text"));
    assert_eq!(compile_pattern("(?<=a)b").unwrap_err().code, "bad_pattern");
    assert!(compile_pattern("[0-9]{3}").is_ok());
}

#[test]
fn a_long_text_is_searched_whole() {
    let r = redaction(&["re:[a-z]+[0-9]"], "#", false);
    let long = "a".repeat(32_767);
    assert_eq!(r.text(&long), long);
    assert_eq!(r.text(&format!("{long}7")), "#");
}

#[test]
fn literal_hit_finds_a_term_as_a_rule_would() {
    assert!(literal_hit("Acme Corp", "x acme\tcorp", false));
    assert!(!literal_hit("Ann", "Annual", true));
}
