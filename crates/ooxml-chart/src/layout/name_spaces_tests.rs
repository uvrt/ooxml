//! Where a chart's lines end and what its spaces keep, against every chart measured in PowerPoint
//! and Word (`powerpoint/observations/chart-name-spaces.json`, `word/observations/chart-name-spaces-word.json`,
//! chart-name-spaces-2026-12-28).

use super::lines::{pieces, radar_name, wrapped};
use super::names_tests::{part, plot_of, texts_of, Spec};
use super::point_look_tests::laid_sized;
use super::text::text_width;
use crate::rules::{ChartRules, POWERPOINT, WORD};
use serde_json::Value;

const OBSERVED: &str = include_str!("../../../ooxml-oracle/powerpoint/observations/chart-name-spaces.json");
const OBSERVED_IN_WORD: &str = include_str!("../../../ooxml-oracle/word/observations/chart-name-spaces-word.json");
/// How far a line's start, or a word in it, may stand off, points (`names_tests`' own).
const NEAR: f64 = 1.4;
/// The kinds of case whose places are not compared: we draw a title and a data label on one line,
/// give a legend less room than Office (its lines are compared at Office's:
/// `a_legend_breaks_where_office_does`), do not break inside a radar's word or cut it, and draw a tab as a space. A character
/// Office draws from a face of other heights moves its line, and the PDF is read a word at a time,
/// which a hair space and names half a point apart do not end.
const NOT_COMPARED: [&str; 9] = [
    "title-",
    "label-",
    "radar-",
    "legend-",
    "-tab",
    "-ideographic",
    "-ogham",
    "-joiner",
    "-hair",
];
const NAMES_AT_A_WORD: [&str; 3] = ["turns-none-3", "turns-space-3", "turns-nbsp-3"];

/// A character drawn: its degrees read upwards, and where its baseline starts, points.
type Glyph = (char, f64, (f64, f64));

/// The characters of `text`, starting at `at`, that show.
fn glyphs(text: &str, turn: f64, at: (f64, f64)) -> Vec<Glyph> {
    let office = ooxml_fonts::testing::repo_office_tables();
    let (sin, cos) = turn.to_radians().sin_cos();
    let (mut pen, mut out) = (0.0, Vec::new());
    for c in text.chars() {
        if !(c.is_whitespace() || matches!(c, '\u{200B}' | '\u{2060}' | '\0')) {
            let c = if matches!(c, '\u{2011}' | '\u{AD}') { '-' } else { c }; // (what the PDF calls it)
            out.push((c, turn, (at.0 + pen * cos, at.1 - pen * sin)));
        }
        pen += text_width(&office, c.encode_utf8(&mut [0; 4]), Some("Arial"), 10.0, None);
    }
    out
}

fn number(text: &str, turn: f64) -> bool {
    turn == 0.0 && text.len() <= 2 && text.chars().all(|c| c.is_ascii_digit())
}

/// The names of a case as we draw them.
fn ours(case: &Value, default: &Value, rules: &ChartRules) -> Vec<Glyph> {
    let spec = Spec {
        case: &case["spec"],
        default,
    };
    let size = (spec.number("w").unwrap(), spec.number("h").unwrap());
    let xml = part(&spec);
    let laid = laid_sized(&xml, rules, size);
    let texts = texts_of(&laid, &spec, plot_of(&laid), rules);
    let texts = texts.iter().filter(|t| !number(&t.text, t.turn));
    texts.flat_map(|t| glyphs(&t.text, t.turn, t.at)).collect()
}

fn theirs(case: &Value) -> Vec<Glyph> {
    let mut out = Vec::new();
    for line in case["lines"].as_array().unwrap() {
        let at = |place: usize| line[place].as_f64().unwrap();
        let (sin, cos) = at(0).to_radians().sin_cos();
        for word in line[3].as_array().unwrap() {
            let along = word[1].as_f64().unwrap();
            let start = (at(1) + along * cos, at(2) - along * sin);
            out.extend(glyphs(word[0].as_str().unwrap(), at(0), start));
        }
    }
    out
}

/// The cases of `observed` drawn otherwise: a character of either without one of the other's near.
fn otherwise(observed: &Value, rules: &ChartRules) -> Vec<String> {
    let mut out = Vec::new();
    for (name, case) in observed["cases"].as_object().unwrap() {
        if NOT_COMPARED.iter().any(|kind| name.contains(kind)) || NAMES_AT_A_WORD.contains(&name.as_str()) {
            continue;
        }
        let (mut left, mut lost) = (theirs(case), Vec::new());
        for glyph in ours(case, &observed["spec"], rules) {
            let off = |other: &Glyph| (glyph.2 .0 - other.2 .0).abs().max((glyph.2 .1 - other.2 .1).abs());
            let alike = left
                .iter()
                .enumerate()
                .filter(|(_, o)| o.0 == glyph.0 && o.1 == glyph.1);
            match alike.map(|(at, o)| (at, off(o))).min_by(|a, b| a.1.total_cmp(&b.1)) {
                Some((at, off)) if off <= NEAR => {
                    left.remove(at);
                }
                _ => lost.push(glyph),
            }
        }
        if !lost.is_empty() || !left.is_empty() {
            let first = |glyphs: &[Glyph]| glyphs.iter().take(3).map(|g| format!("{g:.1?}")).collect::<String>();
            out.push(format!("{name}: ours {} for {}", first(&lost), first(&left)));
        }
    }
    out
}

fn said(observed: &Value, rules: &ChartRules) {
    let found = otherwise(observed, rules);
    assert!(found.is_empty(), "{} otherwise:\n{}", found.len(), found.join("\n"));
}

#[test]
fn lines_end_and_spaces_stand_where_powerpoint_puts_them() {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    assert!(observed["cases"].as_object().unwrap().len() >= 489);
    said(&observed, &POWERPOINT);
}

#[test]
fn lines_end_and_spaces_stand_where_word_puts_them() {
    let observed: Value = serde_json::from_str(OBSERVED_IN_WORD).unwrap();
    assert!(observed["cases"].as_object().unwrap().len() >= 128);
    said(&observed, &WORD);
}

/// What Office wrote of a text in lines, top to bottom, each without what does not show.
fn shown(text: &str) -> String {
    glyphs(text, 0.0, (0.0, 0.0)).iter().map(|(c, ..)| *c).collect()
}

#[test]
fn a_legend_breaks_where_office_does() {
    let office = ooxml_fonts::testing::repo_office_tables();
    let font = super::text::ChartFont {
        family: Some("Arial".to_owned()),
        box_: super::text::font_box(&office, Some("Arial"), 10.0),
        family_ea: None,
        box_ea: None,
        colour: None,
        kern: ooxml_drawingml::text::Kern::ExactFrom(None),
        office,
    };
    let (mut legends, mut wrong) = (0, Vec::new());
    for observed in [OBSERVED, OBSERVED_IN_WORD] {
        let observed: Value = serde_json::from_str(observed).unwrap();
        for (name, case) in observed["cases"].as_object().unwrap() {
            let Some(text) = case["spec"]["legend_name"].as_str().filter(|_| !name.contains("-tab")) else {
                continue;
            };
            legends += 1;
            // (the room Office leaves a name of a legend at the right of these two widths)
            let room = if case["spec"]["w"] == 190 { 51.7 } else { 64.2 };
            let ours: Vec<String> = wrapped(text, &font, room).iter().map(|line| shown(line)).collect();
            let lines = case["lines"].as_array().unwrap().iter();
            let lines = lines.filter(|line| line[1].as_f64().unwrap() > 125.0);
            let theirs: Vec<String> = lines
                .map(|line| {
                    line[3]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|w| shown(w[0].as_str().unwrap()))
                        .collect()
                })
                .collect();
            if ours != theirs {
                wrong.push(format!("{name}: {ours:?} for {theirs:?}"));
            }
        }
    }
    assert!(legends >= 50 && wrong.is_empty(), "{legends}: {wrong:#?}");
    // a radar's, whose pieces we leave whole
    let lines = |text: &str| radar_name(text, &font, 50.0);
    assert_eq!(lines("Alpha\u{A0}Bravo Delta"), ["Alpha", "Bravo", "Delta"]);
    assert_eq!(
        lines("Alpha\u{202F}Bravo\u{202F}Delta Gamma"),
        ["Alpha\u{202F}Bravo\u{202F}Delta", "Gamma"]
    );
    assert_eq!(lines("Alpha\u{2013}Bravo"), ["Alpha\u{2013}", "Bravo"]);
    assert_eq!(lines(""), [""]);
    // Japanese lets no line start with a closing mark
    assert_eq!(wrapped("実績時点（あ）", &font, 60.0), ["実績時点", "（あ）"]);
}

#[test]
fn a_text_is_its_pieces_and_their_spaces() {
    for text in [
        "",
        " ",
        "  a  b ",
        "a--b - c-",
        "-5",
        "10\u{A0}000 units",
        "a\u{202F}b\tc",
        "売上 a売",
        "\u{2014}",
        " -",
    ] {
        for east_asian in [false, true] {
            let whole: String = pieces(text, east_asian)
                .map(|p| format!("{}{}", p.word, p.gap))
                .collect();
            assert_eq!(whole, text);
            assert!(pieces(text, east_asian).all(|p| !p.word.is_empty()), "{text:?}");
        }
    }
    let words = |text| pieces(text, false).map(|p| p.word).collect::<Vec<_>>();
    assert_eq!(
        words("  Fiscal 2019-2020 (a--b)"),
        ["  Fiscal", "2019-", "2020", "(a--", "b)"]
    );
    assert_eq!(words("10\u{A0}000\u{202F}m"), ["10", "000\u{202F}m"]);
}

#[test]
fn a_name_no_line_ends_in_is_told_and_fits_at_the_size_told() {
    let observed: Value = serde_json::from_str(OBSERVED).unwrap();
    let crowded = |name: &str, width: Option<f64>| {
        let spec = Spec {
            case: &observed["cases"][name]["spec"],
            default: &observed["spec"],
        };
        let own = (spec.number("w").unwrap(), spec.number("h").unwrap());
        laid_sized(&part(&spec), &POWERPOINT, (width.unwrap_or(own.0), own.1)).crowded
    };
    // (10 000 with a narrow no-break space lies over its neighbour, with a no-break space it breaks)
    for name in ["one-narrow", "one-figure", "turns-of-narrow-3"] {
        let [told] = &crowded(name, None)[..] else {
            panic!("{name}")
        };
        assert!(told.overlap >= 2 && told.rotated == 0.0, "{name}: {told:?}");
        assert_eq!(crowded(name, told.needs_width), [], "{name}");
    }
    assert_eq!(crowded("one-nbsp", None), []);
}
