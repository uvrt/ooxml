//! Lines end in a slide's text where PowerPoint ends them, whatever the runs of a word
//! (`powerpoint/observations/text-word-across-runs.json`, decision
//! text-word-across-runs-2026-12-26).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::{Bullet, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform};
use ooxml_drawingml::layout::{lay_out, LineContent};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::{TableMeasurer, POWERPOINT};
use serde_json::Value;

/// A run of the probe's (`word_runs_probe.LOOKS`).
fn run(text: &str, look: &str) -> TextRun {
    let (latin, ea, lang) = match look.split('-').next().unwrap() {
        "ja" => ("Yu Gothic", "Yu Gothic", "ja-JP"),
        "ko" => ("Malgun Gothic", "Malgun Gothic", "ko-KR"),
        "th" => ("Tahoma", "Yu Gothic", "th-TH"),
        _ => ("Calibri", "Yu Gothic", "en-US"),
    };
    TextRun {
        text: match text {
            "<br>" => "\n".into(),
            "<field>" => "1".into(),
            text => text.into(),
        },
        properties: RunProperties {
            // as the probes' deck states it: kern 1200
            kern: ooxml_drawingml::text::Kern::From(Some(12.0)),
            font_size: Some(match look {
                "big" => 32.0,
                "small" => 12.0,
                _ => 20.0,
            }),
            font_family: Some(latin.into()),
            font_family_ea: Some(ea.into()),
            font_family_cs: Some(latin.into()),
            bold: look == "b",
            baseline: if look == "up" { 30.0 } else { 0.0 },
            spacing: if look == "wide" { 6.0 } else { 0.0 },
            lang: Some(lang.into()),
            ..RunProperties::default()
        },
    }
}

fn body(case: &Value) -> TextBody {
    let how = case["how"].as_str().unwrap();
    let (margin, indent) = match how {
        "bullet" => (342_900.0, -342_900.0),
        "indent" => (127_000.0, 254_000.0),
        _ => (0.0, 0.0),
    };
    let runs = case["runs"].as_array().unwrap().iter();
    let mut text = TextBody {
        paragraphs: vec![Paragraph {
            end_properties: None,
            runs: runs
                .map(|r| run(r[0].as_str().unwrap(), r[1].as_str().unwrap()))
                .collect(),
            properties: ParagraphProperties {
                alignment: Some(if how == "just" { "just" } else { "l" }.into()),
                margin_left: Some(margin),
                indent: Some(indent),
                bullet: (how == "bullet").then(|| Bullet::Char("\u{2022}".into())),
                hanging_punct: true,
                ..ParagraphProperties::default()
            },
        }],
        ..TextBody::default()
    };
    (text.properties.margin_left, text.properties.margin_right) = (0.0, 0.0);
    if how == "fit" {
        text.properties.auto_fit = "normAutofit".into();
        text.properties.font_scale = 0.7;
    }
    text
}

/// The lines of `text` in a box `width` points wide, white space at their ends left out.
fn lines(text: &TextBody, width: f64, measure: &TableMeasurer) -> Vec<String> {
    let frame = Transform {
        extent_width: width * 12_700.0,
        extent_height: 12_700_000.0,
        ..Transform::default()
    };
    let laid = lay_out(text, &frame, POWERPOINT.layout(), measure);
    let line = |content: &LineContent| match content {
        LineContent::Text { segments, .. } => segments.iter().map(|s| s.text.as_str()).collect::<String>(),
        LineContent::Blank => String::new(),
    };
    let lines = laid.columns[0].lines.iter();
    lines.map(|l| trimmed(&line(&l.content))).collect()
}

fn trimmed(line: &str) -> String {
    line.trim_matches([' ', '\n', '\r', '\u{a0}']).to_owned()
}

/// Where ours breaks otherwise in one run as well, not for the runs: PowerPoint ends a line between
/// any two Korean syllables and between Thai words, and after a dash that starts a word; it keeps
/// a tab that starts a line; it draws U+2010 in another face than Calibri; and ours measures
/// Yu Gothic's Latin letters up to a few percent off the font file's widths, which PowerPoint keeps.
const OTHERWISE: [&str; 10] = [
    "ko",
    "ko-latin",
    "th",
    "dash-first",
    "dashes",
    "tab",
    "hyphen-2010",
    "one-ja",
    "latin-ja-one",
    "hang-ja",
];

/// Every text in every box as PowerPoint breaks it, or as it breaks it in a box half a point
/// narrower or wider.
#[test]
fn lines_end_where_powerpoint_ends_them() {
    let observed: Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/text-word-across-runs.json")).unwrap();
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let (mut checked, mut wrong) = (0, Vec::new());
    for (name, case) in observed["cases"].as_object().unwrap() {
        if OTHERWISE.contains(&name.as_str()) {
            continue;
        }
        let text = body(case);
        for step in case["steps"].as_array().unwrap() {
            let theirs: Vec<String> = step["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| trimmed(l.as_str().unwrap()))
                .collect();
            for width in [&step["from"], &step["to"]].map(|w| w.as_f64().unwrap()) {
                checked += 1;
                let ours = [0.0, -0.5, 0.5].map(|by| lines(&text, width + by, &measure));
                // PowerPoint kerns across a run's edge, ours does not: “c is 0.93 pt closer there
                if name == "quote" && width == 85.0 {
                    assert!(!ours.contains(&theirs), "kerned across a run's edge now: take this out");
                    continue;
                }
                if !ours.contains(&theirs) {
                    wrong.push(format!(
                        "{name}@{width}: {} not {}",
                        ours[0].join(" / "),
                        theirs.join(" / ")
                    ));
                }
            }
        }
    }
    assert!(checked > 1_000, "{checked}");
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
}
