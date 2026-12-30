//! Text with line breaks as PowerPoint for Windows lays it out (`powerpoint/observations/windows/
//! breaks.json`, decision text-breaks-2026-12-30): text that does not wrap, the line a break at a
//! paragraph's end opens, and percent spacing beside lines of several sizes; and what the tools say
//! of a text that does not wrap in a box too low for its lines.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_baselines::slide_texts;
use crate::slides_host::session;
use crate::slides_tiles::{ok, DECK};
use ooxml_drawingml::drawable::{Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform};
use ooxml_drawingml::layout::{lay_out, sp_autofit_needed, Anchor, Column, LaidLine, LineContent};
use ooxml_drawingml::text::{Kern, Spacing};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_slides::Deck;
use serde_json::{json, Value};
use std::sync::Arc;

const PX: f64 = 4.0 / 3.0;
/// A baseline of the PDFs is on a grid of 0.12 pt, each box a part of a pixel off.
const NEAR: f64 = 0.16;
/// A line's left edge: what the widths of its letters add up to is in it (0.33 at most here).
const BESIDE: f64 = 0.35;
/// The boxes whose lines still stand elsewhere: `anchorCtr` centres the bullet with its text, where
/// ours centres the text alone. A box that no longer does leaves the list.
const MISSES: [&str; 1] = ["c|anchorCtr bullet"];

fn observed() -> Value {
    serde_json::from_str(include_str!("../../powerpoint/observations/windows/breaks.json")).unwrap()
}

fn set(size: f64) -> RunProperties {
    RunProperties {
        font_size: Some(size),
        font_family: Some("Open Sans".into()),
        kern: Kern::From(None),
        ..RunProperties::default()
    }
}

/// A paragraph of `runs` (each its text and size, `\v` a break; one that states no size has the
/// `inherited` one, and with 18 pt the deck's own face: only the list style of 40 pt names Open Sans),
/// and `end` where the file states one.
fn paragraph(runs: &Value, end: Option<f64>, inherited: f64) -> Paragraph {
    let runs = runs.as_array().unwrap().iter();
    Paragraph {
        runs: runs
            .map(|run| TextRun {
                text: run[0].as_str().unwrap().replace('\u{b}', "\n"),
                properties: RunProperties {
                    font_family: Some(
                        if run[1].is_null() && inherited < 40.0 {
                            "Aptos"
                        } else {
                            "Open Sans"
                        }
                        .into(),
                    ),
                    ..set(run[1].as_f64().unwrap_or(inherited))
                },
            })
            .collect(),
        end_properties: end.map(set),
        ..Paragraph::default()
    }
}

/// `paragraphs` in a box without insets, points; the height they need, by which boxes and rows grow,
/// is the height drawn.
fn laid(paragraphs: Vec<Paragraph>, (width, height): (f64, f64), wrap: &str, anchor: &str) -> Column {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let mut text = TextBody {
        paragraphs,
        ..TextBody::default()
    };
    let properties = &mut text.properties;
    (properties.margin_left, properties.margin_right) = (0.0, 0.0);
    (properties.margin_top, properties.margin_bottom) = (0.0, 0.0);
    (properties.wrap, properties.anchor) = (wrap.into(), anchor.into());
    let frame = Transform {
        extent_width: width * 12_700.0,
        extent_height: height * 12_700.0,
        ..Transform::default()
    };
    let column = lay_out(&text, &frame, POWERPOINT.layout(), &measure).columns.remove(0);
    let needed = sp_autofit_needed(&text, width * PX, 0.0, POWERPOINT.layout(), &measure).unwrap();
    assert!((needed - column.text_height).abs() < 1e-6);
    column
}

/// The lines that show letters.
fn shown(column: &Column) -> Vec<&LaidLine> {
    let letters = |line: &&LaidLine| match &line.content {
        LineContent::Text { segments, .. } => segments.iter().any(|s| !s.text.trim().is_empty()),
        LineContent::Blank => false,
    };
    column.lines.iter().filter(letters).collect()
}

/// Their baselines, points below the box's top.
fn baselines(column: &Column) -> Vec<f64> {
    let down = |line: &LaidLine| (column.y_start + line.baseline) / PX;
    shown(column).into_iter().map(down).collect()
}

/// Where a line begins, points from its box's left.
fn left(line: &LaidLine) -> f64 {
    let before = match line.anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => line.width / 2.0,
        Anchor::End => line.width,
    };
    (line.x - before) / PX
}

fn near(ours: &[f64], theirs: &Value) -> bool {
    let theirs = theirs.as_array().unwrap();
    let close = |(ours, theirs): (&f64, &Value)| (ours - theirs.as_f64().unwrap()).abs() < NEAR;
    ours.len() == theirs.len() && ours.iter().zip(theirs).all(close)
}

/// `unwrapped`: a line a break, each aligned in the box though wider than it, all anchored together.
#[test]
fn a_text_that_does_not_wrap_has_a_line_a_break() {
    let runs = json!([
        ["First", 14],
        ["\u{b}", 14],
        ["Second one", 14],
        ["\u{b}", 14],
        ["Third", 14]
    ]);
    let seen = observed();
    for case in seen["unwrapped"].as_array().unwrap() {
        let mut text = paragraph(&runs, None, 18.0);
        text.properties.alignment = Some(case["align"].as_str().unwrap().into());
        let column = laid(vec![text], (60.0, 90.0), "none", case["anchor"].as_str().unwrap());
        let theirs = case["lines"].as_array().unwrap();
        assert_eq!(column.lines.len(), theirs.len(), "{case}");
        for ((line, y), theirs) in column.lines.iter().zip(baselines(&column)).zip(theirs) {
            let LineContent::Text { segments, .. } = &line.content else {
                panic!("{case}: a line without text")
            };
            let text: String = segments.iter().map(|s| s.text.as_str()).collect();
            let left = left(line);
            assert_eq!(text, theirs[0].as_str().unwrap());
            assert!(
                (left - theirs[1].as_f64().unwrap()).abs() < NEAR,
                "{case}: {text} at {left}"
            );
            assert!(
                (y - theirs[2].as_f64().unwrap()).abs() < NEAR,
                "{case}: {text} down {y}"
            );
        }
    }
}

/// `ends`: the line a break at the end opens is as high as the paragraph's end where the file states
/// one, else as the break.
#[test]
fn a_line_opened_by_the_last_break_is_as_high_as_that_break() {
    let seen = observed();
    let mut wrong = Vec::new();
    for case in seen["ends"].as_array().unwrap() {
        let inherited = case["inherited"].as_f64().unwrap();
        let first = paragraph(&case["runs"], case["end"].as_f64(), inherited);
        let after = paragraph(&json!([["Hx", 14]]), None, inherited);
        let ours = baselines(&laid(vec![first, after], (210.0, 120.0), "square", "t"));
        if !near(&ours, &case["baselines"]) {
            wrong.push(format!("{case}: {ours:.2?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `percent`: space before in percent is of the paragraph's first line, space after of its last.
#[test]
fn percent_spacing_is_of_the_line_beside_it() {
    let seen = observed();
    let mut wrong = Vec::new();
    for case in seen["percent"].as_array().unwrap() {
        let of = |key: &str| Spacing::Percent(case[key].as_f64().unwrap_or(0.0) * 1000.0);
        let mut middle = paragraph(&case["runs"], None, 18.0);
        middle.properties = ParagraphProperties {
            space_before: of("bef"),
            space_after: of("aft"),
            line_spacing: case["ln"].as_f64().map(|percent| Spacing::Percent(percent * 1000.0)),
            ..ParagraphProperties::default()
        };
        let beside = || paragraph(&json!([["H", 14]]), None, 18.0);
        let ours = baselines(&laid(vec![beside(), middle, beside()], (120.0, 250.0), "square", "t"));
        if !near(&ours, &case["baselines"]) {
            wrong.push(format!("{case}: {ours:.2?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `boxes`: every box of a deck of made-up texts, its lines where PowerPoint has them. Where a line
/// has a bullet only its baseline is looked at.
#[test]
fn every_box_of_the_deck_has_the_lines_powerpoint_gives_it() {
    let bytes = include_bytes!("../../powerpoint/observations/windows/breaks.pptx");
    let deck = Deck::read(Package::open(Arc::from(&bytes[..]), &Limits::default()).unwrap()).unwrap();
    let (seen, mut wrong, mut checked) = (observed(), Vec::new(), 0);
    let slides = seen["boxes"].as_array().unwrap();
    assert_eq!(slides.len(), deck.slides().len());
    for (boxes, fits) in slides.iter().zip(slide_texts(&deck)) {
        let boxes = boxes.as_array().unwrap();
        assert_eq!(boxes.len(), fits.len());
        for (case, fit) in boxes.iter().zip(&fits) {
            let column = &fit.layout.columns[0];
            let shown = shown(column);
            let theirs = case[1].as_array().unwrap();
            let same = shown.len() == theirs.len()
                && shown
                    .iter()
                    .zip(baselines(column))
                    .zip(theirs)
                    .all(|((line, y), theirs)| {
                        let bullet = matches!(&line.content, LineContent::Text { bullet: Some(_), .. });
                        let x = bullet || (left(line) - theirs[1].as_f64().unwrap()).abs() < BESIDE;
                        x && (y - theirs[2].as_f64().unwrap()).abs() < NEAR
                    });
            if MISSES.iter().any(|name| case[0] == *name) {
                assert!(!same, "{case}: as PowerPoint's now, take it out");
            } else if !same {
                let ours = shown.iter().zip(baselines(column)).map(|(line, y)| (left(line), y));
                wrong.push(format!("{case}: {:.2?}", ours.collect::<Vec<_>>()));
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 137);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A text that does not wrap, in a box too low for its lines, is told as one that wraps is, whatever
/// its autofit; and a box made as high as the reply says, or by `fit_height`, holds it.
#[test]
fn a_box_too_low_is_told_alike_where_its_text_does_not_wrap() {
    let s = session(DECK);
    ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "ref": "s"}));
    let run = [("size", json!(14)), ("font", json!("Open Sans"))];
    let add = |name: &str, wrap: bool, autofit: &str, text: &str, fit: bool| {
        let mut words = json!({"text": text});
        run.iter().for_each(|(key, value)| words[*key] = value.clone());
        let insets = json!({"left": 0, "top": 0, "right": 0, "bottom": 0});
        ok(
            &s,
            "ppt_add_shape",
            json!({"doc": "d1", "slide": "$s", "items": [{"preset": "textbox", "ref": name, "fit_height": fit,
                "box": {"x": 40, "y": 40, "w": 120, "h": 17}, "paragraphs": [{"runs": [words]}],
                "frame": {"insets": insets, "wrap": wrap, "autofit": autofit}}]}),
        )
    };
    let only = |of: &Value| of.as_object().unwrap().values().next().unwrap().clone();
    for autofit in ["none", "shape", "normal"] {
        let told = [true, false].map(|wrap| {
            let name = format!("{autofit}-{wrap}");
            add(&name, wrap, autofit, "First", false);
            let target = format!("${name}");
            let text = json!({"doc": "d1", "items": [{"target": target, "text": "First\u{b}Second\u{b}Third"}]});
            let told = only(&ok(&s, "ppt_set_text", text)["data"]["fits"]);
            let taller = json!({"doc": "d1", "items": [{"target": target, "h": told["needed"]}]});
            ok(&s, "ppt_set_shape", taller);
            let again = json!({"doc": "d1", "items": [{"target": target, "text": "First\u{b}Second\u{b}Third."}]});
            let after = only(&ok(&s, "ppt_set_text", again)["data"]["fits"]);
            assert_eq!(after["fits"], json!(true), "{name}: {after}");
            told
        });
        assert_eq!(told[0], told[1], "{autofit}");
        assert_eq!((&told[1]["fits"], &told[1]["needed"]), (&json!(false), &json!(50.4)));
        let fitted = add(
            &format!("{autofit}-fitted"),
            false,
            autofit,
            "First\u{b}Second\u{b}Third",
            true,
        );
        assert_eq!(only(&fitted["data"]["heights"])["h"], json!(50.4), "{fitted}");
    }
}
