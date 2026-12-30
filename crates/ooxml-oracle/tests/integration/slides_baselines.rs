//! Where the lines of a slide's text stand, against PowerPoint (decision
//! text-baselines-2026-12-29): two made-up decks as PowerPoint for Windows saved them, box by box
//! (`powerpoint/observations/windows/lines.json`), and what else on a line moves it, in PowerPoint
//! for the Mac and, exact spacing, for Windows (`text-baselines.json`).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::{Bullet, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform};
use ooxml_drawingml::layout::{lay_out, LaidLine, LineContent, TextLayout};
use ooxml_drawingml::text::Spacing;
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_opc::{Limits, Package};
use ooxml_oracle::slides_text::{deck_measure, CLOCK};
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_slides::Deck;
use ooxml_slides_layout::{fit_bodies_and_tables, resolve_slide, Fitting, Layer, TextFit};
use serde_json::Value;
use std::sync::Arc;

/// Points in a pixel.
const PT: f64 = 0.75;
/// How far off a baseline may be: the Windows PDF's own step, and what its file is rounded to.
const NEAR: f64 = 0.155;
/// The boxes in which a line still stands or ends elsewhere. A box that no longer does leaves the
/// list; none joins it. All hold U+202F, which Open Sans lacks: the face PowerPoint takes it from
/// seems to count on the line (0.19 pt), and it is narrower there than ours.
const MISSES: [&str; 6] = [
    "narrow|50",
    "narrow|70",
    "narrow|85",
    "narrow|100",
    "narrow|120",
    "narrow|150",
];

fn letters(text: &str) -> String {
    let shown = |c: &char| !c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{202f}' | '\u{ad}');
    text.chars().filter(shown).flat_map(char::to_uppercase).collect()
}

/// A line that shows letters: them, its left edge and the baseline of its first, points.
type Line = (String, f64, f64);

/// The lines of `layout` that show letters, with the paragraph each is of.
fn lines(layout: &TextLayout<'_>) -> Vec<(usize, Line)> {
    let mut out = Vec::new();
    for column in &layout.columns {
        let shown = |line: &LaidLine| {
            let LineContent::Text { segments, .. } = &line.content else {
                return None;
            };
            let text = letters(&segments.iter().map(|s| s.text.as_str()).collect::<String>());
            let first = layout.run(line.paragraph, segments.first()?.run)?;
            let raised = first.raised().unwrap_or(0.0) * first.font_size.unwrap_or(0.0);
            let baseline = (column.y_start + line.baseline) * PT - raised;
            (!text.is_empty()).then_some((line.paragraph, (text, line.x * PT, baseline)))
        };
        out.extend(column.lines.iter().filter_map(shown));
    }
    out
}

/// The texts of each slide of `deck`, laid out.
pub(crate) fn slide_texts(deck: &Deck) -> Vec<Vec<TextFit>> {
    let measure = deck_measure(deck);
    let of = |entry| {
        let fitting = Fitting::new(deck, entry, CLOCK, &measure, repo_office());
        let slide = resolve_slide(deck, repo_office(), entry).unwrap().unwrap();
        let (fits, _) = fit_bodies_and_tables(&fitting, &slide);
        fits.into_iter().filter(|f| f.layer == Layer::Slide).collect()
    };
    deck.slides().iter().map(of).collect()
}

/// Why a paragraph drawn as `ours` is not `theirs`.
fn apart(ours: &[Line], theirs: &Value) -> Option<String> {
    let theirs: Vec<Line> = theirs
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                letters(l[0].as_str().unwrap()),
                l[1].as_f64().unwrap(),
                l[2].as_f64().unwrap(),
            )
        })
        .collect();
    let near = |(a, b): (&Line, &Line)| a.0 == b.0 && (a.1 - b.1).abs() < 0.3 && (a.2 - b.2).abs() < NEAR;
    let same = ours.len() == theirs.len() && ours.iter().zip(&theirs).all(near);
    (!same).then(|| format!("{ours:.2?}\n   not {theirs:.2?}"))
}

#[test]
fn lines_stand_where_powerpoint_for_windows_stands_them() {
    let seen: Value = serde_json::from_str(include_str!("../../powerpoint/observations/windows/lines.json")).unwrap();
    let decks: [(&str, &[u8]); 2] = [
        (
            "a",
            include_bytes!("../../powerpoint/observations/windows/lines-a.pptx"),
        ),
        (
            "b",
            include_bytes!("../../powerpoint/observations/windows/lines-b.pptx"),
        ),
    ];
    let (mut checked, mut wrong) = (0, Vec::new());
    for (which, bytes) in decks {
        let deck = Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap();
        let mut missed = Vec::new();
        for (boxes, fits) in seen["a"].as_array().unwrap().iter().zip(slide_texts(&deck)) {
            let boxes = boxes.as_array().unwrap();
            assert!(boxes.is_empty() || boxes.len() == fits.len());
            for (case, fit) in boxes.iter().zip(&fits) {
                let name = case[0].as_str().unwrap();
                let own = seen[which].get(name).unwrap_or(&case[1]);
                let ours = lines(&fit.layout);
                for (index, theirs) in own.as_array().unwrap().iter().enumerate() {
                    let of = ours.iter().filter(|(p, _)| *p == index).map(|(_, l)| l.clone());
                    let of: Vec<Line> = of.collect();
                    checked += of.len();
                    if let Some(why) = apart(&of, theirs) {
                        missed.push(name);
                        if !MISSES.contains(&name) {
                            wrong.push(format!("{which} {name}, paragraph {index}: {why}"));
                        }
                    }
                }
            }
        }
        for name in MISSES {
            assert!(
                missed.contains(&name),
                "{which}: {name} is PowerPoint's now: take it out"
            );
        }
    }
    assert!(checked > 1_450, "{checked}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

/// A run or an end: `[size, face, baseline]`, the last where it has one.
fn set(stated: &[Value]) -> RunProperties {
    RunProperties {
        font_size: Some(number(&stated[0])),
        font_family: Some(stated[1].as_str().unwrap().into()),
        baseline: stated.get(2).map_or(0.0, number),
        ..RunProperties::default()
    }
}

fn paragraph(stated: &Value) -> Paragraph {
    let runs = stated["runs"].as_array().unwrap().iter().map(|run| TextRun {
        text: run[0].as_str().unwrap().replace('\u{b}', "\n"),
        properties: set(&run.as_array().unwrap()[1..]),
    });
    Paragraph {
        runs: runs.collect(),
        properties: ParagraphProperties {
            line_spacing: match (stated["spacing"].as_f64(), stated["exactly"].as_f64()) {
                (Some(percent), _) => Some(Spacing::Percent(percent * 1000.0)),
                (None, points) => points.map(|v| Spacing::Points(v * 100.0)),
            },
            bullet: stated["bullet"].as_str().map(|_| Bullet::Char("•".into())),
            bullet_font: stated["bullet"].as_str().map(Into::into),
            ..ParagraphProperties::default()
        },
        end_properties: stated["end"].as_array().map(|end| set(end)),
    }
}

/// `text-baselines.json`: the paragraph's end and a break count as text of the last text's size in
/// their own face, a bullet for nothing; spacing; superscript alone. `windows`: exact spacing.
#[test]
fn what_ends_a_line_counts_in_where_it_stands() {
    let seen: Value = serde_json::from_str(include_str!("../../powerpoint/observations/text-baselines.json")).unwrap();
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let frame = Transform {
        extent_width: 300.0 * 12_700.0,
        extent_height: 300.0 * 12_700.0,
        ..Transform::default()
    };
    let mut wrong = Vec::new();
    let all = |of: &str| {
        seen[of]
            .as_array()
            .unwrap()
            .iter()
            .map(|case| (of.to_owned(), case))
            .collect::<Vec<_>>()
    };
    for (of, case) in all("cases").into_iter().chain(all("windows")) {
        let mut text = TextBody {
            paragraphs: case["paragraphs"].as_array().unwrap().iter().map(paragraph).collect(),
            ..TextBody::default()
        };
        (text.properties.margin_left, text.properties.margin_top) = (0.0, 0.0);
        let layout = lay_out(&text, &frame, POWERPOINT.layout(), &measure);
        let ours: Vec<f64> = lines(&layout).iter().map(|(_, l)| l.2).collect();
        let theirs: Vec<f64> = case["baselines"].as_array().unwrap().iter().map(number).collect();
        // (the Mac's PDF has baselines on whole points, a subscript's a point too high; a line exactly
        // 0.18 pt high seems to take none on Windows)
        let name = case["case"].as_str().unwrap();
        let near = match of.as_str() {
            "windows" if name.ends_with("exactly 0.18") => 0.3,
            "windows" => NEAR,
            _ if name.contains("sub-") => 1.7,
            _ => 0.75,
        };
        let same = ours.len() == theirs.len() && ours.iter().zip(&theirs).all(|(a, b)| (a - b).abs() < near);
        if !same {
            wrong.push(format!("{name}: {ours:.2?}, not {theirs:.2?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
