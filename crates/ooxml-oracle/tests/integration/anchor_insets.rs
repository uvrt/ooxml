//! Where text stands within its insets, and that it takes no ligature, against PowerPoint
//! (`powerpoint/probes/anchor_insets_probe.py`, `powerpoint/observations/text-anchor-insets.json`
//! and `text-ligatures.json`; made-up shapes): the layout the renderer draws from and the box
//! the checks take the text to be in give PowerPoint's top, both.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_opc::{Limits, Package};
use ooxml_oracle::slides_text::{deck_measure, CLOCK};
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_slides::Deck;
use ooxml_slides_layout::items::text_inks;
use ooxml_slides_layout::{fit_bodies_and_tables, resolve_slide, Fitting, Layer, SheetContext, TextFit};
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts};
use ooxml_text::{DrawingMeasure, Faces, Style};
use serde_json::Value;
use std::sync::Arc;

const SAMPLE: &[u8] = include_bytes!("../../frozen/pptx2svg/decks/vrt/sample.pptx");
const PT: f64 = 12_700.0;

fn observed() -> Value {
    serde_json::from_str(include_str!("../../powerpoint/observations/text-anchor-insets.json")).unwrap()
}

/// The sample with `shapes` as all its first slide holds.
fn deck(shapes: &str) -> Deck {
    let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let part = "ppt/slides/slide1.xml";
    let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let (from, to) = (text.find("<p:sp>").unwrap(), text.find("</p:spTree>").unwrap());
    let text = format!("{}{shapes}{}", &text[..from], &text[to..]);
    Deck::read(package.with_bytes(part, Arc::from(text.into_bytes()))).unwrap()
}

fn paragraph(text: &str, points: i64) -> String {
    format!(
        r#"<a:p><a:r><a:rPr lang="en-US" sz="{points}00"><a:latin typeface="Calibri"/></a:rPr><a:t>{text}</a:t></a:r></a:p>"#
    )
}

/// A 100 x 100 pt shape at the slide's corner.
fn shape(id: usize, preset: &str, xfrm: &str, body: &str, paragraphs: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Made {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm {xfrm}><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom></p:spPr><p:txBody>{body}<a:lstStyle/>{paragraphs}</p:txBody></p:sp>"#
    )
}

/// The first slide's own bodies laid out, and the tops the checks have them at, points.
fn laid(deck: &Deck) -> (Vec<TextFit>, Vec<Option<f64>>) {
    let entry = &deck.slides()[0];
    let measure = deck_measure(deck);
    let fitting = Fitting::new(deck, entry, CLOCK, &measure, repo_office());
    let slide = resolve_slide(deck, repo_office(), entry).unwrap().unwrap();
    let sheet = SheetContext::new(deck, repo_office(), &entry.part).unwrap().unwrap();
    let inks = text_inks(&fitting, &slide, &sheet);
    let (fits, _) = fit_bodies_and_tables(&fitting, &slide);
    let fits: Vec<TextFit> = fits.into_iter().filter(|f| f.layer == Layer::Slide).collect();
    let tops = fits
        .iter()
        .map(|f| inks.iter().find(|(path, _)| *path == f.path).map(|(_, r)| r.1 / PT))
        .collect();
    (fits, tops)
}

/// From a block's top to its first baseline: an 18 pt body without insets, anchored `t`.
fn ascent() -> f64 {
    let body = r#"<a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0" anchor="t"/>"#;
    let (fits, _) = laid(&deck(&shape(2, "rect", "", body, &paragraph("Row 1", 18))));
    fits[0].layout.columns[0].y_start
}

/// Every measured shape: anchors, presets, text past its room, insets that cross, columns,
/// vertical and turned text.
#[test]
fn text_stands_within_its_insets_where_powerpoint_stands_it() {
    let observed = observed();
    let cases = observed["shapes"].as_array().unwrap();
    let made: String = cases
        .iter()
        .enumerate()
        .map(|(k, case)| {
            let rows: String = (1..=case["rows"].as_i64().unwrap())
                .map(|n| paragraph(&format!("Row {n}"), 18))
                .collect();
            let at = |key: &str| case[key].as_str().unwrap();
            shape(k + 2, at("preset"), at("xfrm"), at("body"), &rows)
        })
        .collect();
    let (fits, inks) = laid(&deck(&made));
    assert_eq!(fits.len(), cases.len());
    let ascent = ascent();
    let mut checked = 0;
    for ((case, fit), ink) in cases.iter().zip(&fits).zip(&inks) {
        let name = case["name"].as_str().unwrap();
        let seen: Vec<f64> = case["text"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_f64)
            .collect();
        let [left, top, width, height] = seen[..] else {
            panic!("{name}")
        };
        // from the edge the text's own top faces
        let powerpoint = if name.starts_with("vert270") {
            left
        } else if name.starts_with("vert") || name.starts_with("eaVert") || name.starts_with("rot 90") {
            100.0 - left - width
        } else if name.starts_with("flipV") {
            100.0 - top - height
        } else {
            top
        };
        let drawn = fit.area_offset.1 / PT + (fit.layout.columns[0].y_start - ascent) * 0.75;
        assert!(
            (drawn - powerpoint).abs() < 0.05,
            "{name}: drawn at {drawn}, PowerPoint {powerpoint}"
        );
        // the checks' box: horizontal text of one column, not turned
        let plain = case["xfrm"] == "" && !name.contains("ert") && !name.contains("columns");
        if plain {
            let ink = ink.expect(name);
            assert!((ink - drawn).abs() < 0.01, "{name}: drawn at {drawn}, checked at {ink}");
            checked += 1;
        }
    }
    assert!(checked >= 20, "{checked}");
}

/// A shape in a group drawn at twice its size, and table cells by their margins.
#[test]
fn text_in_groups_and_cells_stands_within_its_insets() {
    let observed = observed();
    let body = r#"<a:bodyPr lIns="0" tIns="355600" rIns="0" bIns="0" anchor="ctr"/>"#;
    let child = shape(3, "rect", "", body, &paragraph("Row 1", 10)).replace("1270000", "635000");
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="2" name="Made group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/><a:chOff x="0" y="0"/><a:chExt cx="635000" cy="635000"/></a:xfrm></p:grpSpPr>{child}</p:grpSp>"#
    );
    let (_, inks) = laid(&deck(&group));
    let powerpoint = observed["group"].as_f64().unwrap();
    assert!(
        (inks[0].unwrap() - powerpoint).abs() < 0.05,
        "{inks:?}, PowerPoint {powerpoint}"
    );

    let cells = observed["cells"].as_array().unwrap();
    let made: String = cells
        .iter()
        .map(|c| {
            let emu = |key: &str| c[key].as_i64().unwrap() * 12_700;
            format!(
                r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{}</a:txBody><a:tcPr marL="0" marR="0" marT="{}" marB="{}" anchor="{}"/></a:tc>"#,
                paragraph("Cell", 18),
                emu("top"),
                emu("bottom"),
                c["anchor"].as_str().unwrap()
            )
        })
        .collect();
    let columns = r#"<a:gridCol w="1397000"/>"#.repeat(cells.len());
    let table = format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Made table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="8382000" cy="1524000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid>{columns}</a:tblGrid><a:tr h="1524000">{made}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    );
    let svg = drawn(&deck(&table));
    let baselines: Vec<f64> = svg
        .split("<text ")
        .skip(1)
        .map(|t| {
            t.split(" y=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .parse::<f64>()
                .unwrap()
                * 0.75
        })
        .collect();
    assert_eq!(baselines.len(), cells.len(), "{svg}");
    for (ours, cell) in baselines.iter().zip(cells) {
        // PowerPoint's PDF stands text on a grid of about a quarter point
        let powerpoint = cell["baseline"].as_f64().unwrap();
        assert!((ours - powerpoint).abs() < 0.5, "{cell}: {ours}");
    }
}

fn drawn(deck: &Deck) -> String {
    let fonts = SlideFonts::of_deck(deck, repo_office());
    let slide = render_slide(deck, &deck.slides()[0], &fonts, &RenderOptions::at(CLOCK));
    slide.unwrap().unwrap().svg
}

/// Each text says it takes no ligature; a span of a script whose letters join keeps them.
#[test]
fn slide_text_says_it_takes_no_ligature_and_joined_scripts_keep_theirs() {
    let body = "<a:bodyPr/>";
    let latin = drawn(&deck(&shape(2, "rect", "", body, &paragraph("titan office", 18))));
    assert_eq!(latin.matches("<text ").count(), 1);
    assert_eq!(
        latin.matches(r#"style="font-variant-ligatures:none""#).count(),
        1,
        "{latin}"
    );
    assert!(!latin.contains("ligatures:normal"));
    for joined in ["\u{644}\u{627}", "\u{915}\u{94d}\u{937}", "\u{e01}\u{e33}"] {
        let svg = drawn(&deck(&shape(2, "rect", "", body, &paragraph(joined, 18))));
        assert_eq!(
            svg.matches(r#"style="font-variant-ligatures:normal""#).count(),
            1,
            "{svg}"
        );
    }
}

/// A line is as wide as its letters one by one, with their kerning, in any face: no width of
/// a ligature.
#[test]
fn the_layout_measures_no_ligature() {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    for family in ["Calibri", "Cambria", "Lato", "Open Sans", "Raleway"] {
        let faces = Faces {
            latin: Some(family),
            east_asian: None,
            complex: None,
            symbol: None,
        };
        for text in ["ti", "tti", "fi", "fl", "ffi", "ffl"] {
            let letters: Vec<String> = text.chars().map(String::from).collect();
            let apart: f64 = letters
                .iter()
                .map(|c| measure.width(c, 40.0, Style::default(), faces))
                .sum::<f64>()
                + letters
                    .windows(2)
                    .map(|p| measure.kern_between(&p[0], &p[1], 40.0, Style::default(), faces))
                    .sum::<f64>();
            let whole = measure.width(text, 40.0, Style::default(), faces);
            assert!((whole - apart).abs() < 1e-6, "{family} {text}: {whole}, {apart}");
        }
    }
}
