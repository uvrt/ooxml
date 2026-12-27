//! A chart's numbers as PowerPoint and Word write them
//! (`powerpoint/observations/chart-numbers.json`, `word/observations/chart-numbers-word.json`): which
//! code an axis takes, `General` along it and in labels, and the document's separators.  Each code
//! through each value is `ooxml-oracle`'s `number_text` test.

use super::combined_tests::{axis, series, space, words};
use super::point_look_tests::laid_in;
use crate::rules::{ChartRules, POWERPOINT, WORD};
use ooxml_numfmt::{Locale, EN_US};
use serde_json::Value;

/// `kind`'s chart of S0 with `values` (and as many shares of S1), its value axis with `limits`
/// and `code` (and whether that follows the values'), its points labelled where `label` says how.
fn chart(kind: &str, grouping: &str, values: &[f64], limits: &str, code: Option<(&str, u8)>, label: &str) -> String {
    let labels = |code: &str| {
        let code = code.replace('"', "&quot;");
        format!(r#"<c:dLbls><c:numFmt formatCode="{code}" sourceLinked="0"/><c:showVal val="1"/></c:dLbls>"#)
    };
    let parts = if label.is_empty() { String::new() } else { labels(label) };
    let series = series(kind, 0, values, &parts) + &series(kind, 1, values, "");
    let numbers = code.map_or(String::new(), |(code, linked)| {
        format!(r#"<c:numFmt formatCode="{code}" sourceLinked="{linked}"/>"#)
    });
    let value = axis("valAx", 2, 1, code.is_none(), "autoZero", limits)
        .replace("<c:majorTickMark", &format!("{numbers}<c:majorTickMark"));
    let way = if kind == "barChart" {
        r#"<c:barDir val="col"/>"#
    } else {
        ""
    };
    let axes = axis("catAx", 1, 2, true, "autoZero", "") + &value;
    space(
        &format!(
            r#"<c:{kind}>{way}<c:grouping val="{grouping}"/>{series}<c:axId val="1"/><c:axId val="2"/></c:{kind}>{axes}"#
        ),
        "",
    )
}

/// The texts drawn, from the bottom up.
fn texts(xml: &str, rules: &ChartRules, locale: &Locale) -> Vec<String> {
    let mut found = words(&laid_in(xml, rules, (600.0, 400.0), locale));
    found.sort_by(|a, b| b.2.total_cmp(&a.2));
    found.into_iter().map(|w| w.0).collect()
}

fn observed() -> Value {
    serde_json::from_str(include_str!(
        "../../../ooxml-oracle/powerpoint/observations/chart-numbers.json"
    ))
    .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn an_axis_of_shares_is_per_cent_unless_it_has_a_code_of_its_own() {
    let observed = observed();
    let mut seen = 0;
    for (name, asked) in observed["charts"].as_object().into_iter().flatten() {
        if !name.starts_with("shares-") || name.starts_with("shares-values") {
            continue;
        }
        let code = asked["code"].as_str().unwrap_or_default();
        let linked = u8::from(asked["linked"] == 1);
        let xml = chart("barChart", "percentStacked", &[1.0, 3.0], "", Some((code, linked)), "");
        assert_eq!(
            serde_json::json!(texts(&xml, &POWERPOINT, &EN_US)),
            asked["shown"],
            "{name}"
        );
        seen += 1;
    }
    assert_eq!(seen, 8);
}

#[test]
fn general_has_nine_characters_along_an_axis_and_a_step_at_zero_is_zero() {
    let ends = |low: &str, high: &str, step: &str| {
        let limits = format!(r#"<c:max val="{high}"/><c:min val="{low}"/>"#);
        let xml = chart("lineChart", "standard", &[1.0, 0.5], &limits, Some(("General", 0)), "");
        let unit = format!(r#"<c:crosses val="autoZero"/><c:majorUnit val="{step}"/></c:valAx>"#);
        let xml = xml.replace(r#"<c:crosses val="autoZero"/></c:valAx>"#, &unit);
        let [powerpoint, word] = [&POWERPOINT, &WORD].map(|rules| texts(&xml, rules, &EN_US));
        assert_eq!(powerpoint, word);
        powerpoint
    };
    assert_eq!(
        ends("0", "1", "0.3333333333333333"),
        ["0", "0.3333333", "0.6666667", "1"]
    );
    let around = [
        "-1", "-0.8", "-0.6", "-0.4", "-0.2", "0", "0.2", "0.4", "0.6", "0.8", "1",
    ];
    assert_eq!(ends("-1", "1", "0.2"), around);
    let billions = ["0", "1.25E+09", "2.5E+09", "3.75E+09", "5E+09"];
    assert_eq!(ends("0", "5000000000", "1250000000"), billions);
}

#[test]
fn labels_are_written_as_a_cell_with_their_code_in_the_documents_separators() {
    let dutch = Locale::new(',', '.', "dmy", "nl-BE", ';').unwrap_or_else(|e| panic!("{e}"));
    for (value, code, english, comma) in [
        (1234.5678, "General", "1234.5678", "1234,5678"),
        (1_234_567.891, "#,##0,.0", "1,234.6", "1.234,6"),
        (46085.5, "yyyy-mm-dd", "2026-03-04", "2026-03-04"),
        (1234.5, r#"_("€"* #,##0.00_)"#, " €1,234.50 ", " €1.234,50 "),
    ] {
        let xml = chart("lineChart", "standard", &[value], "", None, code);
        for rules in [&POWERPOINT, &WORD] {
            assert_eq!(texts(&xml, rules, &EN_US), [english], "{code}");
            assert_eq!(texts(&xml, rules, &dutch), [comma], "{code}");
        }
    }
}
