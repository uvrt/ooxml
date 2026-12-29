//! A slide's text in capitals (`a:rPr@cap`) as PowerPoint shows it
//! (`powerpoint/observations/text-caps.json`, decision text-caps-2026-12-26): the letters it
//! draws, small capitals' size, and where lines end, told in the text typed.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::{Paragraph, RunProperties, TextBody, TextRun, Transform};
use ooxml_drawingml::layout::{lay_out, LineContent, TextLayout};
use ooxml_drawingml::text::Capitals;
use ooxml_drawingml::units::PX_PER_PT;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::{TableMeasurer, POWERPOINT};
use serde_json::Value;

fn observed() -> Value {
    serde_json::from_str(include_str!("../../powerpoint/observations/text-caps.json")).unwrap()
}

fn cap(said: Option<&str>) -> Capitals {
    match said {
        Some("all") => Capitals::All,
        Some("small") => Capitals::Small,
        _ => Capitals::None,
    }
}

fn run(text: &str, capitals: Capitals, size: f64, face: &str) -> TextRun {
    TextRun {
        text: text.into(),
        properties: RunProperties {
            // as the probes' deck states it: kern 1200
            advances: ooxml_text::Advances::Eighths { kern_from: Some(12.0) },
            font_size: Some(size),
            font_family: Some(face.into()),
            font_family_ea: Some("Yu Gothic".into()),
            capitals,
            lang: Some("en-US".into()),
            ..RunProperties::default()
        },
    }
}

fn body(runs: Vec<TextRun>) -> TextBody {
    let mut text = TextBody {
        paragraphs: vec![Paragraph {
            runs,
            ..Paragraph::default()
        }],
        ..TextBody::default()
    };
    (text.properties.margin_left, text.properties.margin_right) = (0.0, 0.0);
    text
}

fn laid(text: &TextBody, width: f64) -> TextLayout<'static> {
    let frame = Transform {
        extent_width: width * 12_700.0,
        extent_height: 12_700_000.0,
        ..Transform::default()
    };
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let of = lay_out(text, &frame, POWERPOINT.layout(), &measure);
    TextLayout {
        body: std::borrow::Cow::Owned(of.body.into_owned()),
        typed: of.typed,
        frame: of.frame,
        columns: of.columns,
        stacked: of.stacked,
    }
}

/// The probe's boxes' width: the letters it tells are the first line's (`latin-1` needs 217
/// points in capitals).
const BOX: f64 = 215.0;

/// The letters drawn on the first line.
fn first_line(layout: &TextLayout<'_>) -> String {
    match &layout.columns[0].lines[0].content {
        LineContent::Text { segments, .. } => segments.iter().map(|s| s.text.as_str()).collect(),
        LineContent::Blank => String::new(),
    }
}

/// Letters PowerPoint draws none of, or loses some of; and Georgian, as empty boxes: ours stay as typed.
const KEPT: [&str; 7] = [
    "n-apostrophe",
    "ligature-fi",
    "ligature-ffi",
    "j-caron",
    "greek-iota",
    "georgian",
    "armenian",
];

/// Every script's letters (`letters-*`): what PowerPoint draws of a text as typed, it draws in
/// capitals as ours does, and small capitals at the same letters.
#[test]
fn the_letters_are_powerpoints() {
    let observed = observed();
    let cases = observed["cases"].as_object().unwrap();
    let letters = |name: &str, how: &str| -> Vec<(String, f64)> {
        let case = &cases[&format!("letters-{name}-{how}")]["letters"];
        let each = case.as_array().unwrap().iter();
        each.map(|l| (l[0].as_str().unwrap().to_owned(), l[1].as_f64().unwrap()))
            .collect()
    };
    let text = |of: &[(String, f64)]| of.iter().map(|l| l.0.as_str()).collect::<String>();
    let mut checked = 0;
    for name in cases
        .keys()
        .filter_map(|k| k.strip_prefix("letters-")?.strip_suffix("-None"))
    {
        // (the PDF tells Arabic from right to left, and each mark in a place of its own)
        if KEPT.contains(&name) || ["arabic", "combining", "lithuanian"].contains(&name) {
            continue;
        }
        let typed = text(&letters(name, "None"));
        for how in ["all", "small"] {
            let mut one = run(&typed, cap(Some(how)), 24.0, "Arial");
            one.properties.lang = match name {
                "turkish" => Some("tr-TR".into()),
                "azeri" => Some("az-Latn-AZ".into()),
                "greek-el" => Some("el-GR".into()),
                _ => Some("en-US".into()),
            };
            let layout = laid(&body(vec![one]), BOX);
            assert_eq!(first_line(&layout), text(&letters(name, how)), "{name} {how}");
            assert_eq!(layout.typed_lines().concat(), typed, "{name} {how}");
            checked += 1;
        }
    }
    assert!(checked > 40, "{checked}");
}

/// size-*, scaled-*: small capitals are four fifths of the size, not rounded: the place of the
/// last letter of `Hxx`.
#[test]
fn small_capitals_are_four_fifths() {
    let observed = observed();
    let mut checked = 0;
    for (name, case) in observed["cases"].as_object().unwrap() {
        let Some(said) = name.strip_prefix("size-").or_else(|| name.strip_prefix("scaled-")) else {
            continue;
        };
        let (size, scale) = said.split_once('@').unwrap_or((said, "100"));
        let (size, scale) = (size.parse::<f64>().unwrap(), scale.parse::<f64>().unwrap() / 100.0);
        // PowerPoint sets scaled text at a whole size
        let size = if scale < 1.0 { (size * scale).round() } else { size };
        let two = laid(&body(vec![run("Hx", Capitals::Small, size, "Arial")]), 1_000.0);
        let width = two.columns[0].lines[0].width / PX_PER_PT;
        let theirs = case["letters"][2][1].as_f64().unwrap() - case["letters"][0][1].as_f64().unwrap();
        // a scaled size's own rounding is not this rule's
        let within = if scale < 1.0 { 1.0 } else { 0.35 };
        assert!((width - theirs).abs() < within, "{name}: {width} not {theirs}");
        checked += 1;
    }
    assert!(checked > 40, "{checked}");
}

fn trimmed(line: &str) -> String {
    line.trim_matches([' ', '\n', '\r']).to_owned()
}

/// `wrap`: every text in every box as PowerPoint breaks it, or as in a box half a point
/// narrower or wider; the lines hold the text typed.
#[test]
fn lines_end_where_powerpoint_ends_them() {
    let observed = observed();
    let (mut checked, mut wrong) = (0, Vec::new());
    for (name, case) in observed["wrap"].as_object().unwrap() {
        // (letters whose capital is several: PowerPoint tells no line of it)
        if name == "all-ligature" {
            continue;
        }
        let runs = case["runs"].as_array().unwrap().iter().map(|part| {
            let mut one = run(part[0].as_str().unwrap(), cap(part[1].as_str()), 20.0, "Calibri");
            match part[2].as_str() {
                Some(more) if more.contains("spc") => one.properties.spacing = 3.0,
                Some(more) if more.contains("baseline") => one.properties.baseline = 30.0,
                _ => {}
            }
            one
        });
        let text = body(runs.collect());
        for step in case["steps"].as_array().unwrap() {
            let theirs = step["lines"].as_array().unwrap().iter();
            let theirs: Vec<String> = theirs.map(|l| trimmed(l.as_str().unwrap())).collect();
            for width in [&step["from"], &step["to"]].map(|w| w.as_f64().unwrap()) {
                checked += 1;
                let ours = [0.0, -0.5, 0.5].map(|by| {
                    let lines = laid(&text, width + by).typed_lines();
                    lines.iter().map(|l| trimmed(l)).collect::<Vec<_>>()
                });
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
    assert!(checked > 150, "{checked}");
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
}

/// alone-*: a line of small capitals alone is as high as full-size text, and starts as high.
#[test]
fn a_line_of_small_capitals_is_as_high_as_full_size_text() {
    let place = |capitals| {
        let of = laid(&body(vec![run("hxx\nhxx", capitals, 40.0, "Arial")]), 1_000.0);
        let column = &of.columns[0];
        (column.y_start, column.lines[1].baseline, column.text_height)
    };
    assert_eq!(place(Capitals::Small), place(Capitals::None));
}
