//! Two sessions of one process, each with an application folder holding another version of Open
//! Sans, never share a face: a text, a check and a chart of each are measured and drawn with its
//! own, whichever is asked first and however often (decision application-fonts-first-2026-12-29).
//! And of a family the application supplies in part, the picture is as wide as the layout in
//! every cut, its own and the font package's.

use crate::common::{call, session_of, DECK};
use crate::named_weights::{deck, drawn, laid_out, opened_with, Box};
use ooxml_base::Style;
use ooxml_fonts::testing::{font_folder, office_with_own_open_sans, repo_office_tables, MadeCut};
use ooxml_fonts::{FaceResolver, OfficeTables};
use ooxml_opc::{Limits, Package};
use ooxml_session::{CallContext, DocKind, Session};
use ooxml_session_slides::SlidesFormat;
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

/// A line of 14 pt Open Sans Light italic, which Windows' version sets 2 % narrower than the package's files
/// say: how wide the columns made for it are, how high a row and a drawn text in the width `between` the
/// two, whether the check finds it does not fit there, and a chart's texts.
fn light_italic(office: Arc<OfficeTables>, between: f64) -> (f64, f64, f64, usize, String) {
    const LINE: &str = "The harbour committee reviews the new ferry timetable before the season opens";
    let s = session_of(SlidesFormat::new(office));
    let doc = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap().to_string();
    let ok = |tool: &str, mut arguments: Value| {
        arguments["doc"] = json!(doc);
        let reply = call(&s, tool, arguments);
        assert_eq!(reply["ok"], json!(true), "{tool}: {reply:#}");
        reply
    };
    let created = |reply: &Value| reply["created"][0].as_str().unwrap().to_owned();
    let on = "s:256";
    let format = |target: &str| json!({"target": target, "font": "Open Sans Light", "italic": true});
    let table = |y: u32| {
        let at = json!({"x": 20, "y": y, "w": between + 14.4, "h": 0});
        let made = ok(
            "ppt_add_table",
            json!({"slide": on, "box": at, "size": 14, "data": [[LINE]]}),
        );
        let target = created(&made);
        let flags = json!({"target": target, "action": "set_flags", "flags": {"first_row": false}});
        ok("ppt_edit_table", flags);
        ok("ppt_format_text", json!({"items": [format(&target)]}));
        target
    };
    let (wide, high) = (table(20), table(120));
    let fitted = ok("ppt_edit_table", json!({"target": wide, "action": "fit_columns"}));
    ok("ppt_edit_table", json!({"target": high, "action": "fit_rows"}));
    let read = ok("ppt_read_slides", json!({"slides": [on], "detail": "geometry"}));
    let mut tables = read["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|shape| shape.get("table"));
    let edges = tables
        .next_back()
        .map(|table| table["row_y"].clone())
        .unwrap_or_default();
    let row = edges[1].as_f64().zip(edges[0].as_f64()).map(|(foot, top)| foot - top);
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='720' height='540'><text id='t' x='20' y='300' \
         font-family='Open Sans Light' font-style='italic' font-size='14' inline-size='{between}'>{LINE}</text></svg>"
    );
    let drawn = ok("ppt_add_svg", json!({"slide": on, "svg": svg}));
    let rows = drawn["data"]["made"].as_array().unwrap();
    let text = rows.first().unwrap_or(&Value::Null)[3][3].as_f64();

    let boxes = deck(&[("Open Sans Light", false, [20, 20, between as i64, 20])], "square");
    let package = Package::open(boxes, &Limits::default()).unwrap();
    let slide = "ppt/slides/slide1.xml";
    let xml = String::from_utf8(package.read(slide).unwrap().unwrap().to_vec()).unwrap();
    let xml = xml.replace("sz=\"1400\"", "sz=\"1400\" i=\"1\"");
    let boxes = package.with_bytes(slide, Arc::from(xml.into_bytes())).save().unwrap();
    let id = s
        .open(Arc::from(boxes), DocKind::Pptx, "boxes.pptx")
        .unwrap()
        .to_string();
    let checked = call(&s, "check", json!({"doc": id}));
    let overflows = checked["data"]["overflows"].as_array().map_or(0, Vec::len);

    // (the two regulars' digits, which the plot makes room for, are as wide)
    let id = s
        .open(chart_deck("Open Sans SemiBold"), DocKind::Pptx, "chart.pptx")
        .unwrap();
    let fed = s.feed(&id, None, true, &CallContext::default()).unwrap().changes;
    (
        fitted["data"]["widths"][0].as_f64().unwrap(),
        row.unwrap_or_else(|| panic!("{read:#}")),
        text.unwrap_or_else(|| panic!("{drawn:#}")),
        overflows,
        texts(&Value::Object(fed).to_string()),
    )
}

/// The package's Open Sans is set by Windows' numbers in every tool alike, an application's 3.003 by its
/// own (decision open-sans-windows-2027-01-02).
#[test]
fn every_tool_measures_the_packages_open_sans_as_windows_does() {
    let own = FaceResolver::new([].into(), office_with_own_open_sans()).face("Open Sans Light");
    let table = own.table().unwrap();
    let text = "The harbour committee reviews the new ferry timetable before the season opens";
    let units: u32 = text.chars().map(|c| table.advance(c, Style::ITALIC).unwrap()).sum();
    let between = (f64::from(units) / f64::from(table.units_per_em) * 14.0 - 4.0).floor();

    let windows = light_italic(repo_office_tables(), between);
    let supplied = light_italic(office_with_own_open_sans(), between);
    assert!(
        windows.0 < supplied.0 - 8.0,
        "fit_columns: {} {}",
        windows.0,
        supplied.0
    );
    assert!(supplied.1 > windows.1 * 1.5, "fit_rows: {} {}", windows.1, supplied.1);
    assert!(
        supplied.2 > windows.2 * 1.5,
        "ppt_add_svg: {} {}",
        windows.2,
        supplied.2
    );
    assert_eq!((windows.3, supplied.3), (0, 1), "check");
    assert!(windows.4 != supplied.4, "a chart's texts");
}
