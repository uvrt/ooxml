//! Superscript and subscript (`a:rPr@baseline`) laid out as PowerPoint lays them out
//! (`powerpoint/observations/text-superscript.json`, decision text-superscript-2026-12-25).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::{Paragraph, RunProperties, TextBody, TextRun, Transform};
use ooxml_drawingml::layout::lay_out;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::{TableMeasurer, POWERPOINT};
use serde_json::Value;

const PX: f64 = 4.0 / 3.0;

fn run(text: &str, size: f64, baseline: f64) -> TextRun {
    TextRun {
        text: text.into(),
        properties: RunProperties {
            // as the probes' deck states it: kern 1200
            advances: ooxml_text::Advances::Eighths { kern_from: Some(12.0) },
            font_size: Some(size),
            font_family: Some("Calibri".into()),
            baseline,
            ..RunProperties::default()
        },
    }
}

/// size-*, scaled-*: the line `HHxHH`, its middle raised, is as wide as in PowerPoint, whose
/// letters stand on an eighth of a point each.
#[test]
fn a_line_is_as_wide_as_powerpoints() {
    let observed: Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/text-superscript.json")).unwrap();
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let frame = Transform {
        extent_width: 300.0 * 12_700.0,
        extent_height: 300.0 * 12_700.0,
        ..Transform::default()
    };
    let mut checked = 0;
    for (name, seen) in observed["cases"].as_object().unwrap() {
        let Some(rest) = name.strip_prefix("size-").or(name.strip_prefix("scaled-")) else {
            continue;
        };
        let (size, scale) = rest.split_once('@').unwrap_or((rest, "100"));
        let (size, scale): (f64, f64) = (size.parse().unwrap(), scale.parse().unwrap());
        let mut text = TextBody {
            paragraphs: vec![Paragraph {
                runs: vec![run("H", size, 0.0), run("HxH", size, 30.0), run("H", size, 0.0)],
                ..Paragraph::default()
            }],
            ..TextBody::default()
        };
        if scale != 100.0 {
            text.properties.auto_fit = "normAutofit".into();
            text.properties.font_scale = scale / 100.0;
        }
        // the last letter's start, and its width: the first's
        let letters = seen["letters"].as_array().unwrap();
        let x = |k: usize| letters[k][1].as_f64().unwrap();
        let width = lay_out(&text, &frame, POWERPOINT.layout(), &measure).columns[0].lines[0].width / PX;
        assert!((width - (x(4) + x(1))).abs() < 0.32, "{name}: {width}, {}", x(4) + x(1));
        checked += 1;
    }
    assert!(checked > 40, "{checked}");
}

/// The boxes of a quarter point's steps in which PowerPoint put a text on one line fewer are
/// ours, within a step, and so are its lines' heights.
#[test]
fn lines_break_where_powerpoint_breaks_them() {
    let observed: Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/text-superscript.json")).unwrap();
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    for (name, seen) in observed["wrap"].as_object().unwrap() {
        let runs: Vec<TextRun> = seen["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| run(r[0].as_str().unwrap(), 24.0, r[1].as_f64().unwrap_or(0.0) / 1000.0))
            .collect();
        let mut text = TextBody {
            paragraphs: vec![Paragraph {
                runs,
                ..Paragraph::default()
            }],
            ..TextBody::default()
        };
        (text.properties.margin_left, text.properties.margin_right) = (0.0, 0.0);
        let lines = |width: f64| {
            let frame = Transform {
                extent_width: width * 12_700.0,
                extent_height: 1_270_000.0,
                ..Transform::default()
            };
            let of = lay_out(&text, &frame, POWERPOINT.layout(), &measure);
            (of.columns[0].lines.len(), of.columns[0].text_height / PX)
        };
        let one = &seen["steps"][1];
        let from = one["from"].as_f64().unwrap();
        let (after, height) = lines(from + 0.3);
        assert_eq!((after, lines(from - 0.55).0), (1, 2), "{name} {from}");
        let theirs = one["heights"][0].as_f64().unwrap();
        assert!((height - theirs).abs() < 0.1, "{name}: {height} {theirs}");
    }
}
