//! Two sessions of one process, each with an application folder holding another version of Open
//! Sans, never share a face: a text, a check and a chart of each are measured and drawn with its
//! own, whichever is asked first and however often (decision application-fonts-first-2026-12-29).
//! And of a family the application supplies in part, the picture is as wide as the layout in
//! every cut, its own and the font package's.

use crate::common::{call, DECK};
use crate::named_weights::{deck, drawn, laid_out, opened_with, Box};
use ooxml_fonts::testing::{font_folder, MadeCut};
use ooxml_fonts::FaceResolver;
use ooxml_opc::{Limits, Package};
use ooxml_session::{CallContext, DocKind, Session};
use serde_json::{json, Value};
use std::sync::Arc;

const NAME: &str = "Open Sans";

fn version(advances: u32) -> MadeCut<'static> {
    MadeCut {
        from: "OpenSans-Regular.ttf",
        names: (NAME, "Regular"),
        weight: 400,
        advances,
    }
}

fn session(name: &str, file: &MadeCut<'_>) -> (Session, FaceResolver) {
    opened_with(&font_folder(name, &[("theirs.ttf", file.file())]))
}

/// The sample deck, its slide 1 a chart alone, every text in `name`.
pub(crate) fn chart_deck(name: &str) -> Arc<[u8]> {
    let theme = "ppt/theme/theme1.xml";
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let xml = String::from_utf8(package.read(theme).unwrap().unwrap().to_vec()).unwrap();
    let named: Vec<String> = xml
        .split("<a:latin typeface=\"")
        .enumerate()
        .map(|(at, part)| match (at, part.find('"')) {
            (0, _) | (_, None) => part.to_owned(),
            (_, Some(end)) => format!("<a:latin typeface=\"{name}{}", &part[end..]),
        })
        .collect();
    let slide = "ppt/slides/slide1.xml";
    let mut xml = String::from_utf8(package.read(slide).unwrap().unwrap().to_vec()).unwrap();
    while let (Some(from), Some(to)) = (xml.find("<p:sp>"), xml.find("</p:sp>")) {
        xml.replace_range(from..to + "</p:sp>".len(), "");
    }
    assert!(xml.contains("<p:graphicFrame"));
    let package = package
        .with_bytes(theme, Arc::from(named.concat().into_bytes()))
        .with_bytes(slide, Arc::from(xml.into_bytes()));
    Arc::from(package.save().unwrap())
}

/// What a session says of a line in a box and of a chart: the ink's width, whether the check finds
/// that it does not fit, and where the chart's texts stand and its PNG.
#[derive(Debug, PartialEq)]
struct Seen {
    ink: f64,
    lines: usize,
    overflows: usize,
    svg: String,
    png: Vec<u8>,
}

/// The places of a drawing's texts and lines, its session's own ids left out.
fn texts(svg: &str) -> String {
    let places = svg
        .split(['<', '>'])
        .filter(|part| part.starts_with("text ") || part.starts_with("tspan "));
    places.collect::<Vec<_>>().join("\n")
}

/// The line is 530 pt long in the package's Open Sans.
const LINE: [Box; 1] = [(NAME, false, [20, 20, 680, 30])];
const NARROW: [Box; 1] = [(NAME, false, [20, 20, 560, 20])];

fn seen(s: &Session) -> Seen {
    let opened = |bytes| s.open(bytes, DocKind::Pptx, "deck.pptx").unwrap();
    let open = |bytes| opened(bytes).to_string();
    let line = open(deck(&LINE, "none"));
    let narrow = open(deck(&NARROW, "square"));
    let checked = call(s, "check", json!({"doc": narrow}));
    let (_, ink) = drawn(s, &line, &LINE)[0];
    let (lines, _) = drawn(s, &narrow, &[(NAME, false, [20, 20, 560, 60])])[0];
    let id = opened(chart_deck(NAME));
    // the live view's drawing: `ppt_read_slides` draws a chart as its frame
    let fed = s.feed(&id, None, true, &CallContext::default()).unwrap().changes;
    let svg = Value::Object(fed).to_string();
    assert!(svg.contains("Chart contract"), "the chart is drawn: {svg}");
    let chart = id.to_string();
    let png = s.call(
        "render",
        json!({"doc": chart, "slides": [1], "width": 960}),
        &CallContext::default(),
    );
    Seen {
        ink,
        lines,
        overflows: checked["data"]["overflows"].as_array().map_or(0, Vec::len),
        svg: texts(&svg),
        png: png.app.files.first().expect("one image").bytes.to_vec(),
    }
}

#[test]
fn two_versions_of_a_face_in_one_process_stay_apart() {
    let (narrow, wide) = (version(900), version(1200));
    let mut answers = Vec::new();
    // both orders, both sessions open at once, each asked twice
    for (order, first, second) in [("ab", &narrow, &wide), ("ba", &wide, &narrow)] {
        let (one, _) = session(&format!("versions-{order}-1"), first);
        let (two, _) = session(&format!("versions-{order}-2"), second);
        let found = [seen(&one), seen(&two), seen(&one), seen(&two)];
        assert!(
            found[0] == found[2] && found[1] == found[3],
            "{order}: asked again, the same"
        );
        let [one, two, ..] = found;
        answers.push(if order == "ab" { [one, two] } else { [two, one] });
    }
    let [narrow, wide] = &answers[0];
    assert!(answers[0] == answers[1], "whichever is asked first");
    assert!(
        (wide.ink / narrow.ink - 1200.0 / 900.0).abs() < 0.01,
        "{} {}",
        narrow.ink,
        wide.ink
    );
    assert_eq!((narrow.lines, narrow.overflows), (1, 0));
    assert_eq!((wide.lines, wide.overflows), (2, 1));
    assert!(
        narrow.svg != wide.svg,
        "a chart's text is measured with its session's file"
    );
    assert!(narrow.png != wide.png);
}

/// A family whose widths are measured (`PT Serif`, from Office's and Windows' files) goes by the
/// application's file where it supplies one.
#[test]
fn a_supplied_file_goes_before_the_widths_measured_of_its_family() {
    let theirs = MadeCut {
        names: ("PT Serif", "Regular"),
        ..version(1150)
    };
    let open = font_folder(
        "measured-family",
        &[("open.ttf", version(1150).file()), ("serif.ttf", theirs.file())],
    );
    let none = font_folder("measured-family-none", &[("open.ttf", version(1150).file())]);
    let ((s, faces), (_, without)) = (opened_with(&open), opened_with(&none));
    let boxes: [Box; 1] = [("PT Serif", false, [20, 20, 690, 30])];
    let id = s.open(deck(&boxes, "none"), DocKind::Pptx, "deck.pptx").unwrap();
    let (laid, same) = (laid_out(&faces, "PT Serif", false), laid_out(&faces, NAME, false));
    assert!((laid - same).abs() < 1e-9, "the file's own: {laid} {same}");
    assert!((laid_out(&without, "PT Serif", false) - laid).abs() > 1.0);
    let (_, ink) = drawn(&s, &id.to_string(), &boxes)[0];
    assert!((laid - ink).abs() < laid / 80.0, "{laid:.2} {ink:.2}");
}

#[test]
fn a_family_supplied_in_part_is_drawn_as_wide_as_it_is_laid_out() {
    // the regular alone, of a family of static files and of one the package has as a variable file
    let raleway = MadeCut {
        names: ("Raleway", "Regular"),
        ..version(1150)
    };
    let calibri = MadeCut {
        from: "Carlito-Regular.ttf",
        names: ("Calibri", "Regular"),
        ..version(1150)
    };
    let files = [
        ("calibri.ttf", calibri.file()),
        ("open.ttf", version(1150).file()),
        ("raleway.ttf", raleway.file()),
    ];
    let (s, faces) = opened_with(&font_folder("in-part", &files));
    let boxes: Vec<Box> = [
        (NAME, false),
        (NAME, true),
        ("Open Sans Light", false),
        ("Raleway", false),
        ("Raleway", true),
        ("Raleway Light", false),
        ("Calibri", false),
        ("Calibri", true),
        ("Nosuchface", false),
    ]
    .into_iter()
    .zip(0..)
    .map(|((face, bold), n)| (face, bold, [20, 10 + 35 * n, 690, 30]))
    .collect();
    let id = s.open(deck(&boxes, "none"), DocKind::Pptx, "deck.pptx").unwrap();
    for ((face, bold, _), (_, ink)) in boxes.iter().zip(drawn(&s, &id.to_string(), &boxes)) {
        let laid = laid_out(&faces, face, *bold);
        println!("{face} {bold}: laid out {laid:.2}, ink {ink:.2}");
        // the advances alone: kerning takes up to 1 %
        assert!((laid - ink).abs() < laid / 80.0, "{face} {bold}: {laid:.2} {ink:.2}");
    }
}
