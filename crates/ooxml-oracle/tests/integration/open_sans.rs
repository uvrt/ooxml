//! Open Sans, shipped in the font bundle and laid out with its own advances (decision
//! open-sans-bundled-2026-12-16), against PowerPoint (`powerpoint/probes/open_sans_probe.py`,
//! `powerpoint/observations/open-sans.json`: made-up paragraphs in boxes of two widths, four
//! styles and three sizes, laid out by PowerPoint with Open Sans 3.003's Regular and Bold
//! installed; its italic boxes, laid out where no italic was installed, are not the bundle's
//! case: `italic_cuts.rs` holds those). That Mac's 3.003 is measured here as an application supplies it
//! ([`office_with_own_open_sans`]). The package's own files are set on a slide by the numbers of 1.10,
//! which Windows has (decision open-sans-windows-2027-01-02,
//! `powerpoint/observations/windows/open-sans.json`).

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::{BodyProperties, Paragraph, RunProperties, TextBody, TextRun, Transform};
use ooxml_drawingml::layout::{lay_out, LineContent};
use ooxml_fonts::testing::{office_with_own_open_sans, repo_office_tables};
use ooxml_fonts::{metrics_from_faces, FaceResolver, OfficeTables};
use ooxml_render::measure::TableMeasurer;
use ooxml_render::{POWERPOINT, WORD};
use ooxml_text::{DrawingMeasure, Faces, Style};
use std::path::PathBuf;
use std::sync::Arc;

const PT: f64 = 12700.0;

fn bundled(name: &str) -> Vec<u8> {
    let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    std::fs::read(files.join(name)).expect("a bundled Open Sans face")
}

fn open_sans() -> Faces<'static> {
    Faces {
        latin: Some("Open Sans"),
        east_asian: None,
        complex: None,
        symbol: None,
    }
}

fn body(family: &str, text: &str, size: f64, bold: bool, italic: bool) -> TextBody {
    TextBody {
        paragraphs: vec![Paragraph {
            runs: vec![TextRun {
                text: text.into(),
                properties: RunProperties {
                    // as the probes' deck states it: kern 1200
                    kern: ooxml_drawingml::text::Kern::From(Some(12.0)),
                    font_size: Some(size),
                    font_family: Some(family.into()),
                    bold,
                    italic,
                    ..RunProperties::default()
                },
            }],
            ..Paragraph::default()
        }],
        properties: BodyProperties {
            margin_left: 0.0,
            margin_right: 0.0,
            margin_top: 0.0,
            margin_bottom: 0.0,
            auto_fit: "noAutofit".into(),
            ..BodyProperties::default()
        },
    }
}

/// Each line's text as laid out on a slide with `office`, its trailing blanks left out.
fn lines(text: &TextBody, width_pt: f64, office: Arc<OfficeTables>) -> Vec<String> {
    let measure = TableMeasurer::for_rules(&POWERPOINT, office);
    let frame = Transform {
        extent_width: width_pt * PT,
        extent_height: 400.0 * PT,
        ..Transform::default()
    };
    let layout = lay_out(text, &frame, POWERPOINT.layout(), &measure);
    layout.columns[0]
        .lines
        .iter()
        .filter_map(|line| match &line.content {
            LineContent::Text { segments, .. } => Some(
                segments
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<String>()
                    .trim_end()
                    .to_owned(),
            ),
            LineContent::Blank => None,
        })
        .collect()
}

/// Every observed upright and bold box breaks into PowerPoint's lines, at each size and width.
#[test]
fn open_sans_breaks_where_powerpoint_breaks_it() {
    let observed: serde_json::Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/open-sans.json")).expect("open-sans.json");
    assert_eq!(
        observed["open_sans"].as_str(),
        Some("Version 3.003"),
        "the bundle's release"
    );
    let mut checked = 0;
    for (case, seen) in observed["cases"].as_object().expect("cases") {
        let text = observed["texts"][seen["text"].as_str().expect("text")]
            .as_str()
            .expect("a text");
        let style = seen["style"].as_str().expect("style");
        if style.ends_with("italic") {
            continue;
        }
        let size = seen["size"].as_f64().expect("size");
        let width = seen["width"].as_f64().expect("width");
        let powerpoint: Vec<String> = seen["lines"]
            .as_array()
            .expect("lines")
            .iter()
            .map(|l| l["text"].as_str().expect("line text").trim_end().to_owned())
            .collect();
        let body = body(
            "Open Sans",
            text,
            size,
            style.starts_with("bold"),
            style.ends_with("italic"),
        );
        assert_eq!(lines(&body, width, office_with_own_open_sans()), powerpoint, "{case}");
        checked += 1;
    }
    assert_eq!(checked, 24, "every observed upright and bold box");
}

/// Open Sans Light and SemiBold, the bundle's own cuts, set bold or not, break into PowerPoint's
/// lines but for one near tie (decision open-sans-weights-2026-12-24, `powerpoint/probes/open_sans_weights_probe.py`);
/// each upright line that ends in a blank is as wide as PowerPoint's, a bold one within a point.
#[test]
fn open_sans_weights_break_where_powerpoint_breaks_them() {
    let observed: serde_json::Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/open-sans-weights.json"))
            .expect("open-sans-weights.json");
    let measure = TableMeasurer::for_rules(&POWERPOINT, office_with_own_open_sans());
    let (mut checked, mut misses) = (0, Vec::new());
    for (case, seen) in observed["cases"].as_object().expect("cases") {
        let family = seen["family"].as_str().expect("family");
        let text = observed["texts"][seen["text"].as_str().expect("text")]
            .as_str()
            .expect("a text");
        let bold = seen["style"] == "bold";
        let size = seen["size"].as_f64().expect("size");
        let powerpoint: Vec<&str> = seen["lines"]
            .as_array()
            .expect("lines")
            .iter()
            .map(|l| l["text"].as_str().expect("line text").trim_end())
            .collect();
        let ours = lines(
            &body(family, text, size, bold, false),
            seen["width"].as_f64().expect("width"),
            office_with_own_open_sans(),
        );
        if ours != powerpoint {
            misses.push(case.clone());
        }
        let faces = Faces {
            latin: Some(family),
            ..open_sans()
        };
        for line in seen["lines"].as_array().expect("lines") {
            // the line's last blank included
            let text = line["text"].as_str().expect("line text");
            let ours = measure.width_in_eighths(text, size, Style::new(bold, false), faces, true) * 0.75;
            let theirs = line["width"].as_f64().expect("line width");
            let miss = if bold || !text.ends_with(' ') { 1.0 } else { 0.02 };
            assert!((ours - theirs).abs() < miss, "{case} {text}: {ours:.2} {theirs:.2}");
        }
        checked += 1;
    }
    assert_eq!(checked, 32, "every box");
    // PowerPoint does not widen the bold of a face that is heavy enough already; ours widens it
    // as a light one's (1.0013 times), by 0.6 pt in this line.
    assert_eq!(
        misses,
        ["Open Sans SemiBold|mixed-bold-14@190"],
        "boxes that break otherwise than PowerPoint"
    );
}

/// The table of a supplied 3.003, and the package's in Word, is the files' own: a string's width is the
/// sum of the Regular file's advances (Bold's for bold), with no kerning (a static face with no legacy
/// `kern` table), and a slide's line box is PowerPoint's 1.2 em.
#[test]
fn open_sans_is_measured_with_the_bundled_faces_advances() {
    let regular = bundled("OpenSans-Regular.ttf");
    let bold = bundled("OpenSans-Bold.ttf");
    let own = metrics_from_faces(
        "Open Sans",
        &[((false, false), &regular[..]), ((true, false), &bold[..])],
    )
    .expect("the bundled faces read");
    let text = "Wavy kites, jolly owls & 2,816 fizzy yaks.";
    let em = |advances: &std::collections::HashMap<char, u32>| -> f64 {
        text.chars().map(|c| f64::from(advances[&c])).sum::<f64>() / f64::from(own.units_per_em)
    };
    let measure = TableMeasurer::for_rules(&POWERPOINT, office_with_own_open_sans());
    let size = 20.0;
    // the measure answers CSS pixels: em x size (pt) x 4/3
    let px = |em: f64| em * size * 4.0 / 3.0;
    assert!((measure.width(text, size, Style::REGULAR, open_sans()) - px(em(own.widths(Style::REGULAR)))).abs() < 1e-6);
    assert!((measure.width(text, size, Style::BOLD, open_sans()) - px(em(own.widths(Style::BOLD)))).abs() < 1e-6);
    assert!(own.legacy_pairs().is_none(), "no legacy kern table");
    assert_eq!(measure.line_height_ratio(open_sans()), 1.2);
    // Word measures the package's Open Sans with the same table
    let word = TableMeasurer::for_rules(&WORD, repo_office_tables());
    assert_eq!(
        word.width(text, size, Style::REGULAR, open_sans()),
        measure.width(text, size, Style::REGULAR, open_sans())
    );
}

/// Open Sans is drawn as itself: its substitution row draws the face it is measured with, so
/// its glyphs are not positioned (decision glyph-positions-absent-faces-2026-12-15), and its
/// italic is drawn with the bundle's italic cuts, not slanted (decision
/// open-sans-italic-2026-12-16).
#[test]
fn open_sans_draws_itself_and_its_italic_cuts() {
    let row = ooxml_fonts::substitutes::substitution_for("Open Sans").expect("a row");
    assert_eq!(row.substitute, "Open Sans");
    assert!(row.same_metrics && row.has_italic_cut);
    let faces = ooxml_fonts::FaceResolver::new([].into(), repo_office_tables());
    assert!(!faces.face("Open Sans").apart);
}

fn on_windows() -> serde_json::Value {
    let seen = include_str!("../../powerpoint/observations/windows/open-sans.json");
    serde_json::from_str(seen).expect("windows/open-sans.json")
}

fn style(said: &serde_json::Value) -> Style {
    let said = said.as_str().expect("a style");
    Style::new(said.starts_with("bold"), said.ends_with("italic"))
}

/// The package's Open Sans breaks where PowerPoint for Windows breaks its own, in each of the eight cuts.
#[test]
fn a_slide_breaks_where_powerpoint_for_windows_breaks_it() {
    let seen = on_windows();
    let (mut checked, mut wrong, mut otherwise) = (0, Vec::new(), 0);
    for case in seen["paragraphs"].as_array().expect("paragraphs") {
        let (family, style) = (case[0].as_str().expect("a face"), style(&case[1]));
        let (size, width) = (case[2].as_f64().expect("a size"), case[3].as_f64().expect("a width"));
        let theirs: Vec<&str> = case[4]
            .as_array()
            .expect("lines")
            .iter()
            .map(|l| l.as_str().expect("a line"))
            .collect();
        let body = body(family, &theirs.join(" "), size, style.bold, style.italic);
        let ours = lines(&body, width, repo_office_tables());
        if ours != theirs {
            wrong.push(format!("{family} {style:?} {size}: {ours:#?}\nnot {theirs:#?}"));
        }
        otherwise += usize::from(lines(&body, width, office_with_own_open_sans()) != theirs);
        checked += 1;
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(
        (checked, otherwise),
        (32, 3),
        "and by 3.003's numbers, those that do not"
    );
}

/// Its pairs take as much off a line as there: each line kerned, beside the same one with `kern="0"`, from the
/// first letter to where the last begins. (The PDF sets letters on steps of its own, which add up to a point
/// over 40 of them, kerned or not.)
#[test]
fn a_slide_is_kerned_as_powerpoint_for_windows_kerns_it() {
    let seen = on_windows();
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let seen: Vec<(&str, Style, &str, bool, f64)> = seen["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|case| {
            let [face, text] = [0, 3].map(|i| case[i].as_str().expect("a text"));
            let kerned = case[2].as_f64() != Some(0.0);
            (face, style(&case[1]), text, kerned, case[4].as_f64().expect("a length"))
        })
        .collect();
    let (mut checked, mut wrong) = (0, Vec::new());
    for &(family, style, text, _, theirs) in seen.iter().filter(|line| line.3) {
        let same =
            |line: &&(&str, Style, &str, bool, f64)| !line.3 && (line.0, line.1, line.2) == (family, style, text);
        let unkerned = seen.iter().find(same).expect("the line not kerned").4;
        let faces = Faces {
            latin: Some(family),
            ..open_sans()
        };
        let last = text.char_indices().next_back().expect("a letter").0;
        let ours = |kerned| {
            let width = |text: &str| measure.width_in_eighths(text, 16.0, style, faces, kerned) * 0.75;
            width(text) - width(&text[last..])
        };
        let (taken, there) = (ours(false) - ours(true), unkerned - theirs);
        if (taken - there).abs() > 0.4 || (ours(true) - theirs).abs() > 1.2 {
            wrong.push(format!(
                "{family} {style:?} {text}: {taken:.2}, there {there:.2}; {:.2}, there {theirs}",
                ours(true)
            ));
        }
        checked += 1;
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(checked, 56);
}

/// The narrowest box a line stands in, whole or raised, to the quarter point it was tried in.
#[test]
fn a_line_needs_the_room_it_needs_in_powerpoint_for_windows() {
    let seen = on_windows();
    let text = seen["text"].as_str().expect("the text");
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    for case in seen["fits"].as_array().expect("fits") {
        let (size, raised) = (case[1].as_f64().expect("a size"), case[2] == true);
        let drawn = if raised { size * 2.0 / 3.0 } else { size };
        let faces = Faces {
            latin: case[0].as_str(),
            ..open_sans()
        };
        let ours = measure.width_in_eighths(text, drawn, Style::REGULAR, faces, false) * 0.75;
        let fits = case[4].as_f64().expect("a width");
        assert!(ours <= fits + 0.01 && ours > fits - 0.26, "{case}: {ours:.3}");
    }
}

/// One rule for every way a slide's text is measured, by the file used and not by the name: the
/// package's goes by Windows' numbers, also through the tables a chart and a metafile of the slide are
/// given; a supplied or an embedded file, were it the same bytes, by its own, and so does a Word page.
#[test]
fn only_the_packages_own_file_on_a_slide_goes_by_windows_numbers() {
    let (ours, supplied) = (repo_office_tables(), office_with_own_open_sans());
    let comma = |office: &Arc<OfficeTables>| {
        let asked = [office.metrics_for("Open Sans"), office.own_face("Open Sans")];
        asked.map(|face| face.and_then(|f| f.advance(',', Style::REGULAR)))
    };
    let own = metrics_from_faces("Open Sans", &[((false, false), &bundled("OpenSans-Regular.ttf")[..])])
        .expect("the bundled face reads");
    let file = own.advance(',', Style::REGULAR);
    assert_ne!(file, Some(502));
    assert_eq!(comma(&ours), [file; 2], "a Word page's, a sheet's");
    assert_eq!(comma(&supplied.for_slides()), [file; 2]);
    assert_eq!(comma(&ours.for_slides()), [Some(502); 2]);
    assert_eq!(
        comma(&TableMeasurer::for_rules(&POWERPOINT, repo_office_tables()).office),
        [Some(502); 2]
    );
    assert_eq!(
        comma(&TableMeasurer::for_rules(&WORD, repo_office_tables()).office),
        [file; 2]
    );

    let named = |faces: FaceResolver, name| {
        let face = faces.face(name);
        face.table().and_then(|t| t.advance(',', Style::REGULAR))
    };
    let embedded = [("open sans".to_owned(), Arc::new(own))].into();
    assert_eq!(
        named(FaceResolver::new(embedded, repo_office_tables()), "Open Sans"),
        file
    );
    assert_eq!(named(FaceResolver::new([].into(), supplied), "Open Sans"), file);
    assert_eq!(
        named(FaceResolver::new([].into(), repo_office_tables()), "Open Sans"),
        Some(502)
    );
}
