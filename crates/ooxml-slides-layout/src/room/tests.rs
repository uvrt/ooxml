#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::checks::{fit_facts, FitFacts};
use crate::faces::{deck_measure, FaceMemo};
use crate::fit::TextFit;
use crate::resolve::Layer;
use ooxml_drawingml::drawable::{
    BodyProperties, Bullet, ParagraphProperties, RunProperties, TextBody, TextRun, Transform,
};
use ooxml_drawingml::layout::{lay_out, TextLayout};
use ooxml_drawingml::text::{Capitals, Spacing, TabStop};
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_render::POWERPOINT;
use ooxml_slides::Deck;
use ooxml_text::DrawingMeasure;
use std::borrow::Cow;
use std::sync::Arc;

const PT: f64 = 12700.0;
const WORDS: [&str; 24] = [
    "harbour",
    "survey",
    "the",
    "of",
    "a",
    "planning",
    "board",
    "well-known",
    "budget,",
    "spring",
    "results",
    "(early)",
    "ferry",
    "42",
    "and",
    "timetable",
    "straße",
    "quay",
    "to",
    "in",
    "weather-dependent",
    "ﬁnal",
    "Ägir",
    "no",
];
const HEBREW: [&str; 6] = ["שלום", "עולם", "נמל", "סקר", "של", "תקציב"];
const MARKED: [&str; 5] = ["cafe\u{301}", "👩\u{200d}👩\u{200d}👧", "👍🏽", "🇳🇱🇧🇪", "nai\u{308}ve"];

/// A made-up choice, the same every run.
struct Pick(u64);

impl Pick {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as usize
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
    fn of<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())].clone()
    }
}

/// What a made-up text mixes.
#[derive(Clone, Copy, Default)]
struct Mix {
    /// Runs of several sizes in one paragraph.
    sizes: bool,
    columns: i64,
}

/// A paragraph's formatting.
fn paragraph(pick: &mut Pick) -> ParagraphProperties {
    let bulleted = pick.one_in(3);
    ParagraphProperties {
        alignment: Some(pick.of(&["l", "ctr", "r", "just"]).into()),
        line_spacing: pick.of(&[None, Some(Spacing::Percent(90_000.0)), Some(Spacing::Points(2_000.0))]),
        space_before: Spacing::Points(pick.of(&[0.0, 600.0])),
        space_after: Spacing::Percent(pick.of(&[0.0, 20_000.0])),
        bullet: bulleted.then(|| Bullet::Char("•".into())),
        margin_left: bulleted.then_some(18.0 * PT),
        indent: bulleted.then_some(-18.0 * PT),
        tab_stops: if pick.one_in(4) {
            vec![TabStop {
                position: 60.0 * PT,
                align: "l".into(),
            }]
        } else {
            Vec::new()
        },
        ..ParagraphProperties::default()
    }
}

fn body(pick: &mut Pick, mix: Mix) -> TextBody {
    let face = pick.of(&["Calibri", "Arial", "Georgia"]);
    let paragraphs = (0..=pick.below(4)).map(|_| {
        let words: &[&str] = if pick.one_in(6) {
            &HEBREW
        } else if pick.one_in(5) {
            &MARKED
        } else {
            &WORDS
        };
        let size = pick.of(&[9.0, 12.0, 18.0, 28.0]);
        let count = 1 + pick.below(25);
        let mut runs: Vec<TextRun> = Vec::new();
        let capitals = pick.of(&[
            Capitals::None,
            Capitals::None,
            Capitals::None,
            Capitals::All,
            Capitals::Small,
        ]);
        for at in 0..count {
            let word = if pick.one_in(40) {
                "Donaudampfschifffahrt".repeat(4)
            } else {
                pick.of(words).to_owned()
            };
            let after = match pick.below(30) {
                0 => "\n",
                1 => "\t",
                2 => "  ",
                _ => " ",
            };
            let text = if at + 1 == count { word } else { word + after };
            if at == 0 || pick.one_in(6) {
                runs.push(TextRun {
                    text,
                    properties: RunProperties {
                        font_size: Some(if mix.sizes { pick.of(&[9.0, 14.0, 24.0]) } else { size }),
                        font_family: Some(face.into()),
                        bold: pick.one_in(3),
                        capitals,
                        ..RunProperties::default()
                    },
                });
            } else {
                runs.last_mut().unwrap().text.push_str(&text);
            }
        }
        Paragraph {
            runs: if pick.one_in(12) { Vec::new() } else { runs },
            properties: paragraph(pick),
            ..Paragraph::default()
        }
    });
    let paragraphs = paragraphs.collect();
    TextBody {
        paragraphs,
        properties: BodyProperties {
            vert: if mix.columns > 1 {
                "horz"
            } else {
                pick.of(&["horz", "horz", "horz", "vert", "vert270"])
            }
            .into(),
            anchor: pick.of(&["t", "ctr", "b"]).into(),
            columns: mix.columns.max(1),
            column_spacing: 12.0 * PT,
            wrap: if mix.columns <= 1 && pick.one_in(10) {
                "none"
            } else {
                "square"
            }
            .into(),
            auto_fit: pick.of(&["noAutofit", "normAutofit"]).into(),
            font_scale: pick.of(&[1.0, 0.8]),
            line_reduction: pick.of(&[0.0, 0.1]),
            ..BodyProperties::default()
        },
    }
}

fn measure() -> impl DrawingMeasure {
    const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
    let deck = Deck::read(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()).unwrap();
    deck_measure(&FaceMemo::default().resolver(&deck, repo_office()), repo_office())
}

fn laid(body: &TextBody, (width, height): (f64, f64), measure: &dyn DrawingMeasure) -> TextFit {
    let frame = Transform {
        extent_width: width * PT,
        extent_height: height * PT,
        ..Transform::default()
    };
    let laid = lay_out(body, &frame, POWERPOINT.layout(), measure);
    TextFit {
        layer: Layer::Slide,
        path: vec![0],
        frame,
        outer: (frame.extent_width, frame.extent_height),
        area_offset: (0.0, 0.0),
        layout: TextLayout {
            body: Cow::Owned(laid.body.into_owned()),
            typed: laid.typed,
            frame: laid.frame,
            columns: laid.columns,
            stacked: laid.stacked,
        },
        broken: Vec::new(),
    }
}

fn facts(body: &TextBody, size: (f64, f64), measure: &dyn DrawingMeasure) -> FitFacts {
    fit_facts(&laid(body, size, measure))
}

/// The first `characters` of `body`, a paragraph's end counted as one, as a caller cuts a text.
fn cut(body: &TextBody, mut characters: usize) -> TextBody {
    let mut out = body.clone();
    out.paragraphs.clear();
    for paragraph in &body.paragraphs {
        let mut kept = paragraph.clone();
        for run in &mut kept.runs {
            let length = run.text.chars().count();
            run.text = run.text.chars().take(characters).collect();
            characters -= length.min(characters);
        }
        kept.runs.retain(|r| !r.text.is_empty());
        if kept.runs.is_empty() && !paragraph.runs.is_empty() && !out.paragraphs.is_empty() {
            break; // (an end of a paragraph left last goes too)
        }
        out.paragraphs.push(kept);
        if characters == 0 {
            break;
        }
        characters -= 1;
    }
    // (a line break left last goes too)
    let last = out.paragraphs.last_mut().and_then(|p| p.runs.last_mut());
    if let Some(run) = last.filter(|r| r.text.ends_with('\n')) {
        run.text.pop();
    }
    out
}

fn length(body: &TextBody) -> usize {
    let of = |p: &Paragraph| p.runs.iter().map(|r| r.text.chars().count()).sum::<usize>();
    body.paragraphs.iter().map(of).sum::<usize>() + body.paragraphs.len() - 1
}

/// Over made-up texts of `mix`: how many overflowed, and of those how many had room for 0, 1, 2...
/// lines more than told.
fn tried(seed: u64, mix: Mix, texts: usize) -> (usize, Vec<usize>) {
    let measure = measure();
    let mut pick = Pick(seed);
    let (mut told, mut low) = (0, Vec::new());
    for n in 0..texts {
        let body = body(&mut pick, mix);
        let size = (90.0 + 20.0 * pick.below(15) as f64, 30.0 + 11.0 * pick.below(14) as f64);
        let fit = laid(&body, size, &measure);
        let Some(room) = fit_facts(&fit).room else {
            continue;
        };
        let Ok(room) = room else {
            assert!(matches!(room, Err(NoRoom::NotOneLine(_))), "{n}: {room:?}");
            continue;
        };
        told += 1;
        assert_eq!(room.characters + room.cut, length(&body), "{n}");
        assert!(room.cut > 0, "{n}: {room:?}");
        let paragraphs: Vec<String> = body
            .paragraphs
            .iter()
            .map(|p| letters(Some(p)).iter().collect())
            .collect();
        let typed: Vec<char> = paragraphs.join("\n").chars().collect();
        let at = [
            room.characters,
            room.characters.saturating_sub(1),
            pick.below(room.characters + 1),
        ];
        for characters in at {
            // (a caller cuts between letters)
            let characters = whole(&typed, characters);
            let shorter = laid(&cut(&body, characters), size, &measure);
            assert!(
                !fit_facts(&shorter).overflows(),
                "{n}: {characters} of {room:?}:\n{:#?}\nof\n{:#?}",
                shorter.layout.typed_lines(),
                fit.layout.typed_lines()
            );
        }
        // the first line after those told with which the text overflows
        let ends = ends(&fit.layout);
        let overflows = |line: usize| {
            let end = &ends[line];
            let before: usize = paragraphs[..end.paragraph].iter().map(|p| p.chars().count() + 1).sum();
            facts(&cut(&body, before + end.at), size, &measure).overflows()
        };
        let more = (room.lines..ends.len()).take_while(|line| !overflows(*line)).count();
        low.resize(low.len().max(more + 1), 0);
        low[more] += 1;
    }
    (told, low)
}

#[test]
fn a_text_cut_to_the_characters_told_fits_and_a_line_more_does_not() {
    let (told, low) = tried(1, Mix::default(), 500);
    assert!(told > 150, "{told}");
    assert_eq!(low.len(), 1, "{low:?}");
}

#[test]
fn a_text_of_several_sizes_or_columns_is_told_at_most_a_little_low() {
    let sizes = Mix {
        sizes: true,
        ..Mix::default()
    };
    let (told, low) = tried(2, sizes, 400);
    assert!(
        told > 150 && low[0] * 100 > told * 95 && low.len() <= 3,
        "{low:?} of {told}"
    );
    let columns = Mix {
        columns: 2,
        ..Mix::default()
    };
    let (told, low) = tried(3, columns, 400);
    // whole lines in each column, where a fit adds the columns' heights up
    assert!(told > 150 && low.len() <= 4, "{low:?} of {told}");
}

#[test]
fn a_letter_or_an_emoji_is_never_counted_in_part() {
    for (text, inside) in [
        ("cafe\u{301}s", vec![4]),
        ("a👩\u{200d}👧b", vec![2, 3]),
        ("👍🏽!", vec![1]),
        ("🇳🇱🇧🇪", vec![1, 3]),
        ("❤\u{fe0f}x", vec![1]),
    ] {
        let letters: Vec<char> = text.chars().collect();
        for at in 0..=letters.len() {
            assert_eq!(whole(&letters, at) != at, inside.contains(&at), "{text} {at}");
        }
    }
    // a word no line is wide enough for ends its lines between emoji, not inside one
    let measure = measure();
    let word = "👩\u{200d}👩\u{200d}👧".repeat(30);
    let text = |text: &str| TextBody {
        paragraphs: vec![Paragraph {
            runs: vec![TextRun {
                text: text.into(),
                properties: RunProperties {
                    font_size: Some(12.0),
                    font_family: Some("Arial".into()),
                    ..RunProperties::default()
                },
            }],
            ..Paragraph::default()
        }],
        properties: BodyProperties::default(),
    };
    let told = facts(&text(&word), (150.0, 40.0), &measure).room.unwrap().unwrap();
    assert!(told.characters > 0 && told.characters.is_multiple_of(5), "{told:?}");
}

#[test]
fn no_number_is_told_where_none_holds() {
    let measure = measure();
    let mut pick = Pick(5);
    let mut body = body(&mut pick, Mix::default());
    while length(&body) < 200 {
        body = self::body(&mut pick, Mix::default());
    }
    body.properties = BodyProperties {
        auto_fit: "spAutofit".into(),
        ..BodyProperties::default()
    };
    let fit = facts(&body, (120.0, 40.0), &measure);
    assert_eq!(fit.room, Some(Err(NoRoom::Grows(Some(fit.needed)))));
    body.properties.auto_fit = "noAutofit".into();
    assert!(matches!(facts(&body, (120.0, 8.0), &measure).room, Some(Err(NoRoom::NotOneLine(n))) if n > 100_000));
    assert_eq!(facts(&body, (120.0, 9_000.0), &measure).room, None);
    body.properties.vert = "wordArtVert".into();
    let stacked = laid(&body, (60.0, 40.0), &measure);
    let height = Height {
        available: 1,
        insets: 0.0,
        allowance: true,
    };
    assert_eq!(text_room(&stacked.layout, height), Err(NoRoom::Stacked));
}
