#![allow(clippy::unwrap_used)]

use super::*;

fn t(text: &str, marks: Marks) -> Inline {
    Inline::Text(text.into(), marks, None)
}

#[test]
fn text_is_escaped_and_a_line_start_kept_from_reading_as_a_block() {
    let plain = Marks::default();
    assert_eq!(
        inline_markdown(&[t("a*b_[c] &amp; x", plain)], true, false, false),
        "a\\*b\\_\\[c\\] \\&amp; x"
    );
    assert_eq!(inline_markdown(&[t("- item", plain)], true, false, false), "\\- item");
    assert_eq!(inline_markdown(&[t("11.9%", plain)], true, false, false), "11.9%");
    assert_eq!(inline_markdown(&[t("1. one", plain)], true, false, false), "1\\. one");
    assert_eq!(inline_markdown(&[t("a|b", plain)], false, true, false), "a\\|b");
}

#[test]
fn marks_stay_off_whitespace_and_nest_by_how_long_they_last() {
    let strong = Marks::default().with(Mark::Strong);
    let both = strong.with(Mark::Em);
    let items = [t("Bold", strong), t("both", both), t(" end", Marks::default())];
    assert_eq!(inline_markdown(&items, true, false, false), "**Bold*both*** end");
    // a blank inside marked text moves out of the delimiters, so the line no longer reads
    // back as given: 0.1 then drops the marks
    let moved = [t("Bold ", strong), t("end", Marks::default())];
    assert_eq!(inline_markdown(&moved, true, false, false), "Bold end");
    let code = Marks::default().with(Mark::Code);
    assert_eq!(inline_markdown(&[t("a`b", code)], true, false, false), "``a`b``");
}

#[test]
fn a_break_is_a_backslash_line_end_or_br_on_one_line() {
    let plain = Marks::default();
    let items = [t("a", plain), Inline::Br, t("b", plain)];
    assert_eq!(inline_markdown(&items, true, false, false), "a\\\nb");
    assert_eq!(inline_markdown(&items, false, false, true), "a<br>b");
}

#[test]
fn lists_nest_by_level_and_number_from_their_start() {
    let p = |kind, level, text: &str| Paragraph {
        kind,
        level,
        start: 1,
        inline: vec![t(text, Marks::default())],
    };
    let lines = text_block(&[
        p(ListKind::Plain, 0, "Intro"),
        p(ListKind::Bullet, 0, "One"),
        p(ListKind::Number, 1, "Sub"),
        p(ListKind::Number, 1, "Sub two"),
        p(ListKind::Bullet, 0, "Two"),
    ]);
    assert_eq!(lines, ["Intro", "", "- One", "  1. Sub", "  2. Sub two", "- Two"]);
}

/// 0.1.27's `outline_escapes` and `MarkdownEscapeWarning` on a table of texts
/// (`outline-escapes-0.1.json`, recorded from the frozen reference by
/// ph4-t2/scripts/ref_escapes.py): escapes, line starts, bold, Windows paths and the bold
/// edge cases, each against the text it replaces.
#[test]
fn outline_escapes_are_found_as_0_1_finds_them() {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!("outline-escapes-0.1.json")).unwrap();
    assert_eq!(rows.len(), 67);
    for row in &rows {
        let text = row["text"].as_str().unwrap();
        let old = row["old"].as_str().unwrap();
        let pieces: Vec<String> = serde_json::from_value(row["pieces"].clone()).unwrap();
        assert_eq!(outline_escapes(text, old), pieces, "{text:?} over {old:?}");
        assert_eq!(
            escape_warning(text, old, "256.2").as_deref(),
            row["warning"].as_str(),
            "{text:?} over {old:?}"
        );
    }
}
