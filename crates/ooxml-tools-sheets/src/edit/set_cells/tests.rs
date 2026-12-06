// Tests may unwrap and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;

fn refused(given: &Given) -> Option<String> {
    let mut refusals = Refusals::default();
    if value_of(given, "Stock!A1", &mut refusals).is_some() {
        return None;
    }
    let error = refusals.error(|_, _| WayOut::one(Value::from("x"))).unwrap();
    Some(error.to_json()["details"]["code"].as_str().unwrap().to_owned())
}

#[test]
fn counts_are_grouped_by_thousands_as_python_formats_them() {
    assert_eq!(thousands(7), "7");
    assert_eq!(thousands(32_768), "32,768");
    assert_eq!(thousands(1_234_567), "1,234,567");
}

#[test]
fn values_are_checked_for_their_form_before_anything_is_written() {
    assert_eq!(refused(&Given::Inexact).as_deref(), Some("bad_number"));
    assert_eq!(refused(&Given::Text(String::new())).as_deref(), Some("bad_value"));
    assert_eq!(
        refused(&Given::Text("w".repeat(MAX_TEXT + 1))).as_deref(),
        Some("text_too_long")
    );
    // a text XML cannot carry is stored _xHHHH_-escaped, and the stored length counts
    assert_eq!(
        refused(&Given::Text("\u{1}".repeat(MAX_TEXT / 7 + 1))).as_deref(),
        Some("text_too_long")
    );
    assert_eq!(
        refused(&Given::Formula("=SUM(1".into())).as_deref(),
        Some("bad_formula")
    );
    assert_eq!(refused(&Given::Formula("=".into())).as_deref(), Some("bad_formula"));
    assert_eq!(refused(&Given::Text("=literal".into())), None);
    assert_eq!(refused(&Given::Number(42.5)), None);
    assert_eq!(refused(&Given::Blank), None);
}

#[test]
fn a_formula_problem_says_what_is_not_closed() {
    assert_eq!(
        formula_problem("=\"open").as_deref(),
        Some("a string or sheet name is not closed")
    );
    assert_eq!(formula_problem("=T[x").as_deref(), Some("a bracket is not closed"));
    assert_eq!(
        formula_problem("=(1+2))").as_deref(),
        Some("its parentheses do not pair")
    );
    assert_eq!(formula_problem("=SUM(A1:A3)*2"), None);
}

#[test]
fn an_expected_date_is_its_serial_in_either_date_system() {
    assert_eq!(iso_serial("2026-10-20", false), Some(46_315.0));
    assert_eq!(iso_serial("1904-01-02", true), Some(1.0));
    assert_eq!(iso_serial("2026-02-30", false), None);
    assert_eq!(iso_serial("20261020", false), None);
}

#[test]
fn a_held_type_is_worded_with_its_article() {
    assert_eq!(article("blank"), "nothing");
    assert_eq!(article("error"), "an error");
    assert_eq!(article("number"), "a number");
}

#[test]
fn markdown_is_rich_text_where_marked_and_plain_text_otherwise() {
    let mut refusals = Refusals::default();
    let (rich, wrap) = value_of(&Given::Markdown("**Total** due\n- *now*".into()), "S!A1", &mut refusals).unwrap();
    assert!(wrap);
    let Given::Rich(runs) = rich else {
        panic!("rich text expected")
    };
    assert_eq!(plain(&runs), "Total due\n\u{2022} now");
    let (text, wrap) = value_of(&Given::Markdown("1. one\n2. two".into()), "S!A1", &mut refusals).unwrap();
    assert_eq!((text, wrap), (Given::Text("1. one\n2. two".into()), true));
    assert_eq!(refused(&Given::Markdown("   ".into())).as_deref(), Some("bad_value"));
}

#[test]
fn an_escape_spanning_two_runs_has_its_underscore_escaped() {
    let run = |text: &str, bold| Run {
        text: text.into(),
        bold,
        ..Run::default()
    };
    let stored = rich_stored(&[run("a_x00", true), run("41_", false)]);
    assert_eq!(stored[0].text, "a_x005F_x00");
    assert_eq!(stored[1].text, "41_");
    assert_eq!(rich_stored(&[run("plain", true)])[0].text, "plain");
}
