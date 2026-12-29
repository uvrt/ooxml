//! Which lines a slide's text has and how high each is, in the picture and in the height the text
//! needs (`powerpoint/observations/text-line-count.json`, decision text-line-count-2026-12-29).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::{Paragraph, RunProperties, TextBody, TextRun, Transform};
use ooxml_drawingml::layout::{lay_out, sp_autofit_needed, Column, LineContent};
use ooxml_drawingml::text::Kern;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::{TableMeasurer, POWERPOINT};
use serde_json::Value;

const PX: f64 = 4.0 / 3.0;

fn observed() -> Value {
    serde_json::from_str(include_str!("../../powerpoint/observations/text-line-count.json")).unwrap()
}

fn measure() -> TableMeasurer {
    TableMeasurer::for_rules(&POWERPOINT, repo_office_tables())
}

fn set(face: &str, size: f64, kerned: bool) -> RunProperties {
    RunProperties {
        font_size: Some(size),
        font_family: Some(face.into()),
        kern: Kern::From(kerned.then_some(12.0)),
        ..RunProperties::default()
    }
}

/// A paragraph of `runs` in `face`, each its text and size (`\v`: a line break), ending at `end` pt.
fn paragraph(face: &str, runs: &[(&str, f64)], end: f64, kerned: bool) -> Paragraph {
    let runs = runs.iter().filter(|(text, _)| !text.is_empty());
    Paragraph {
        runs: runs
            .map(|(text, size)| TextRun {
                text: text.replace('\u{b}', "\n"),
                properties: set(face, *size, kerned),
            })
            .collect(),
        end_properties: Some(set(face, end, kerned)),
        ..Paragraph::default()
    }
}

/// `paragraphs` laid out in a box `width` pt wide without insets, anchored `anchor`.
fn laid(paragraphs: Vec<Paragraph>, width: f64, anchor: &str, measure: &TableMeasurer) -> Column {
    let mut text = TextBody {
        paragraphs,
        ..TextBody::default()
    };
    let properties = &mut text.properties;
    (properties.margin_left, properties.margin_right) = (0.0, 0.0);
    (properties.margin_top, properties.margin_bottom) = (0.0, 0.0);
    properties.anchor = anchor.into();
    let frame = Transform {
        extent_width: width * 12_700.0,
        extent_height: 400.0 * 12_700.0,
        ..Transform::default()
    };
    let column = lay_out(&text, &frame, POWERPOINT.layout(), measure).columns.remove(0);
    // what a table's row and a shape that grows need is what the lines take
    let needed = sp_autofit_needed(&text, width * PX, 0.0, POWERPOINT.layout(), measure).unwrap();
    let lines: f64 = column.lines.iter().map(|l| l.height).sum();
    assert!((needed - lines).abs() < 1e-6 && (column.text_height - lines).abs() < 1e-6);
    column
}

fn heights(column: &Column) -> Vec<f64> {
    column
        .lines
        .iter()
        .map(|l| (l.height / PX * 10.0).round() / 10.0)
        .collect()
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

/// `no_break`: a space beside a no-break space ends no line, whichever stands first; beside a
/// narrow one it does.
#[test]
fn a_space_beside_a_no_break_space_ends_no_line() {
    let measure = measure();
    let (mut checked, mut wrong) = (0, Vec::new());
    for case in observed()["no_break"].as_array().unwrap() {
        let (text, width) = (case["text"].as_str().unwrap(), number(&case["width"]));
        let kerned = case["kerned"].as_bool().unwrap();
        // in one run, and with the no-break space in a run of its own
        let at = text.find(['\u{a0}', '\u{202f}']).unwrap();
        let next = at + text[at..].chars().next().unwrap().len_utf8();
        let whole = [(text, 14.0)];
        let cut = [(&text[..at], 14.0), (&text[at..next], 14.0), (&text[next..], 14.0)];
        for runs in [&whole[..], &cut[..]] {
            let column = laid(vec![paragraph("Open Sans", runs, 14.0, kerned)], width, "t", &measure);
            let lines = column.lines.iter().map(|line| match &line.content {
                LineContent::Text { segments, .. } => segments.iter().flat_map(|s| s.text.chars()).collect(),
                LineContent::Blank => String::new(),
            });
            let ours: Vec<String> = lines
                .map(|l| l.chars().filter(|c| !c.is_whitespace()).collect())
                .collect();
            let same = serde_json::json!(ours) == case["lines"];
            // our U+202F is wider than PowerPoint's, so the words that just fit there do not here
            if case["case"] == "narrow" && width == 100.0 {
                assert!(!same, "as wide as PowerPoint's now: take this out");
            } else if !same {
                wrong.push(format!(
                    "{} {width} {}: {ours:?} not {}",
                    case["case"],
                    runs.len(),
                    case["lines"]
                ));
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 120);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `breaks`: a break at the paragraph's end opens one more line, as high as the paragraph's end.
#[test]
fn a_break_at_the_end_opens_a_line() {
    let measure = measure();
    let seen = observed();
    // how far below the top of its line PowerPoint's baseline is, of Open Sans at 14 pt
    let baseline = 0.942 * 14.0;
    for case in seen["breaks"].as_array().unwrap() {
        let (text, size, end) = (
            case["text"].as_str().unwrap(),
            number(&case["size"]),
            number(&case["end"]),
        );
        let paragraphs = vec![
            paragraph("Open Sans", &[(text, size)], end, true),
            paragraph("Open Sans", &[("after", 14.0)], 14.0, true),
        ];
        let column = laid(paragraphs, 90.0, "t", &measure);
        let above = column.text_height / PX - 14.0 * 1.2;
        // (the Mac's PDF puts a baseline on about a whole point)
        for (of, near) in [("windows", 0.15), ("mac", 0.6)] {
            let theirs = number(&case[of]) - baseline;
            assert!((above - theirs).abs() < near, "{case}: {above:.1}, not {theirs:.1}");
        }
    }
}

/// `heights`: each line as high as the largest text on it; and the text's height, by which its box
/// is filled from the bottom, is the lines'.
#[test]
fn each_line_is_as_high_as_its_own_text() {
    let measure = measure();
    for case in observed()["heights"].as_array().unwrap() {
        let runs: Vec<(&str, f64)> = case["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r[0].as_str().unwrap(), number(&r[1])))
            .collect();
        let theirs: Vec<f64> = case["lines"].as_array().unwrap().iter().map(number).collect();
        let text = || vec![paragraph("Calibri", &runs, number(&case["end"]), true)];
        let top = laid(text(), 110.0, "t", &measure);
        assert_eq!(heights(&top), theirs, "{}", case["case"]);
        let down = laid(text(), 110.0, "b", &measure).y_start - top.y_start;
        let room = 400.0 - theirs.iter().sum::<f64>();
        assert!((down / PX - room).abs() < 0.01, "{}: {}", case["case"], down / PX);
    }
}

/// `no-room.json`, `soft_hyphen`: a line ends after a soft hyphen only where the hyphen fits, and is
/// as wide with it as PowerPoint's.
#[test]
fn a_line_ends_after_a_soft_hyphen_where_its_hyphen_fits() {
    let measure = measure();
    let seen: Value = serde_json::from_str(include_str!("../../powerpoint/observations/no-room.json")).unwrap();
    let mut drawn = 0;
    for (face, case) in seen["soft_hyphen"].as_object().unwrap() {
        let (head, hyphen) = (number(&case["head"]), number(&case["hyphen"]));
        for (more, theirs) in case["more"].as_object().unwrap() {
            let text = [("Delivery inter\u{ad}national", 20.0)];
            let width = head + more.parse::<f64>().unwrap();
            let column = laid(vec![paragraph(face, &text, 20.0, true)], width, "t", &measure);
            let lines = column.lines.iter().map(|line| match &line.content {
                LineContent::Text { segments, .. } => segments.iter().map(|s| s.text.as_str()).collect(),
                LineContent::Blank => String::new(),
            });
            let theirs = theirs["lines"].as_array().unwrap().iter();
            let theirs: Vec<&str> = theirs.map(|l| l.as_str().unwrap().trim_end()).collect();
            assert_eq!(lines.collect::<Vec<_>>(), theirs, "{face} {more}");
            let first = &column.lines[0];
            assert_eq!(first.hyphen, theirs[0].ends_with('\u{ad}'), "{face} {more}");
            if first.hyphen {
                // (`head` and `hyphen` are the font's widths; laid out, each letter is whole eighths)
                assert!(
                    (first.width / PX - head - hyphen).abs() < 0.5,
                    "{face}: {}",
                    first.width / PX
                );
                drawn += 1;
            }
        }
    }
    assert_eq!(drawn, 10);
}
