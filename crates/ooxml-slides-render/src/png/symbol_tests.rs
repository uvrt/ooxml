//! Symbols of absent faces in a slide's picture (decision symbol-widths-2026-12-29), end to end:
//! a made-up slide drawn with the bundle's faces alone, as on a server without Wingdings, and
//! its pixels read.

use super::*;
use crate::{render_slide, RenderOptions, SlideFonts};
use ooxml_opc::Limits;
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::Clock;

const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
/// Pixels a point: the slide is drawn 1920 px wide.
const SCALE: usize = 2;
const EMU: usize = 12_700;

/// A run in `colour`, or a symbol where `text` is one.
fn run(text: &str, size: usize, colour: &str) -> String {
    let symbol = text.starts_with(|c: char| ('\u{F000}'..='\u{F0FF}').contains(&c));
    let face = if symbol {
        r#"<a:sym typeface="Wingdings" charset="2"/>"#
    } else {
        ""
    };
    format!(
        r#"<a:r><a:rPr lang="en-US" sz="{}"><a:solidFill><a:srgbClr val="{colour}"/></a:solidFill><a:latin typeface="Calibri"/>{face}</a:rPr><a:t>{text}</a:t></a:r>"#,
        size * 100
    )
}

/// A row of `count` red symbols, a run each, and a blue text after them.
fn row(code: char, count: usize, text: &str, size: usize) -> String {
    format!(
        "<a:p>{}{}</a:p>",
        run(&code.to_string(), size, "FF0000").repeat(count),
        run(text, size, "0000FF")
    )
}

fn text_box(id: usize, top: usize, width: usize, paragraphs: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Row {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/>{paragraphs}</p:txBody></p:sp>"#,
        top * EMU,
        width * EMU,
        30 * EMU
    )
}

fn slide(shapes: &str) -> SlideSvg {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    let deck = Deck::read(package).unwrap();
    let fonts = SlideFonts::of_deck(&deck, ooxml_fonts::testing::repo_office());
    let options = RenderOptions::at(Clock::from_unix(1_769_850_000));
    render_slide(&deck, &deck.slides()[0], &fonts, &options)
        .unwrap()
        .unwrap()
}

/// The runs of columns with red, and with blue, between the rows `top` and `bottom` (points).
struct Columns {
    red: Vec<(usize, usize)>,
    blue: Vec<(usize, usize)>,
}

fn columns(slide: &SlideSvg, bands: &[(usize, usize)]) -> Vec<Columns> {
    let raster = SlideRaster::folders(&[PathBuf::from(ooxml_fonts::testing::REPO_BUNDLE)], false);
    let held = raster.pictures.hold(&slide.svg, &slide.pictures, prepared);
    let drawn = raster.raster_held(held, Fit::Width(1920)).unwrap();
    let (width, pixels) = (drawn.width() as usize, drawn.premultiplied());
    let runs = |(top, bottom): (usize, usize), is: &dyn Fn(&[u8]) -> bool| {
        let mut found: Vec<(usize, usize)> = Vec::new();
        for x in 0..width {
            let inked = (top * SCALE..bottom * SCALE).any(|y| is(&pixels[4 * (y * width + x)..][..4]));
            match found.last_mut() {
                Some((_, end)) if inked && *end == x => *end = x + 1,
                _ if inked => found.push((x, x + 1)),
                _ => {}
            }
        }
        found
    };
    let red = |p: &[u8]| p[0] > 200 && p[2] < 100;
    let blue = |p: &[u8]| p[2] > 200 && p[0] < 100;
    let both = |band: &(usize, usize)| Columns {
        red: runs(*band, &red),
        blue: runs(*band, &blue),
    };
    bands.iter().map(both).collect()
}

/// The production report: 1, 4, 9 and 18 squares, a run each at 12 pt, and "  18 vans" after
/// them. The squares stand nine points apart, two of them free, as PowerPoint draws them
/// (`symbol-widths.json`: 9.0 and 2.0), and none lies under the text, whose place was right.
#[test]
fn a_count_of_squares_ends_before_its_text() {
    let counts = [1, 4, 9, 18];
    let rows: String = counts
        .iter()
        .enumerate()
        .map(|(i, n)| text_box(i + 2, i * 40, 400, &row('\u{F06E}', *n, "  18 vans", 12)))
        .collect();
    let bands: Vec<(usize, usize)> = (0..counts.len()).map(|i| (i * 40, i * 40 + 20)).collect();
    for (count, drawn) in counts.into_iter().zip(columns(&slide(&rows), &bands)) {
        assert_eq!(drawn.red.len(), count, "each square apart: {:?}", drawn.red);
        let (last, text) = (drawn.red[count - 1].1, drawn.blue[0].0);
        // PowerPoint: the last square ends 5 pt before the text at 12 pt, the first spaces' width
        assert!(last + 4 * SCALE < text, "{count}: {last} {text}");
        assert!(text < last + 9 * SCALE, "{count}: {last} {text}");
        if count > 1 {
            let pitch = (drawn.red[count - 1].0 - drawn.red[0].0) as f64 / (count - 1) as f64 / SCALE as f64;
            assert!((pitch - 8.96).abs() < 0.06, "{pitch}");
            let gap = drawn.red[1].0 - drawn.red[0].1;
            assert!(gap >= SCALE, "{:?}", drawn.red);
        }
    }
}

/// The square of Wingdings is as wide as PowerPoint draws it (`symbol-widths.json`: 0.586 em, which
/// is 11.7 points at 20), as a run and as a list's marker.
#[test]
fn a_square_is_as_large_as_powerpoints() {
    let marker = format!(
        r#"<a:p><a:pPr marL="{0}" indent="-{0}"><a:buClr><a:srgbClr val="FF0000"/></a:buClr><a:buFont typeface="Wingdings" charset="2"/><a:buChar char="n"/></a:pPr>{1}</a:p>"#,
        27 * EMU,
        run("Load the van", 20, "0000FF")
    );
    let shapes = text_box(2, 0, 400, &row('\u{F06E}', 1, " van", 20)) + &text_box(3, 40, 400, &marker);
    for drawn in columns(&slide(&shapes), &[(0, 30), (40, 70)]) {
        let [(left, right)] = drawn.red[..] else {
            panic!("{:?}", drawn.red)
        };
        let points = (right - left) as f64 / SCALE as f64;
        assert!((points - 11.7).abs() < 0.6, "{points}");
    }
}

/// Ticks, crosses and arrows in a table's cells, centred too, and a list's Wingdings marker, end
/// before the text beside them; forty squares wrapped stay within their box.
#[test]
fn cells_markers_and_wrapped_rows_keep_their_symbols() {
    let cell = |align: &str, code: char, count: usize| {
        let text = row(code, count, " ready", 20).replacen("<a:p>", &format!(r#"<a:p><a:pPr algn="{align}"/>"#), 1);
        format!(r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{text}</a:txBody><a:tcPr marL="0" marR="0"/></a:tc>"#)
    };
    let rows = [('\u{F0FC}', 1), ('\u{F0FB}', 3), ('\u{F0E8}', 3)];
    let cells: String = rows
        .iter()
        .map(|(code, n)| {
            format!(
                r#"<a:tr h="{}">{}{}</a:tr>"#,
                40 * EMU,
                cell("l", *code, *n),
                cell("ctr", *code, *n)
            )
        })
        .collect();
    let table = format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="9" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="{0}" cy="{1}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="{2}"/><a:gridCol w="{2}"/></a:tblGrid>{cells}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
        600 * EMU,
        120 * EMU,
        300 * EMU
    );
    let marker = format!(
        r#"<a:p><a:pPr marL="{0}" indent="-{0}"><a:buClr><a:srgbClr val="FF0000"/></a:buClr><a:buFont typeface="Wingdings" charset="2"/><a:buChar char="n"/></a:pPr>{1}</a:p>"#,
        27 * EMU,
        run("Load the van", 32, "0000FF")
    );
    let list = text_box(2, 130, 400, &marker);
    let forty = text_box(3, 200, 120, &row('\u{F06E}', 40, "", 16));
    let bands = [(0, 38), (40, 78), (80, 118), (130, 170), (200, 300)];
    let drawn = columns(&slide(&format!("{table}{list}{forty}")), &bands);
    for ((_, count), found) in rows.iter().zip(&drawn) {
        assert_eq!(found.red.len(), 2 * count, "{:?}", found.red);
        let halves = |all: &[(usize, usize)]| -> Vec<Vec<(usize, usize)>> {
            let left = |c: &&(usize, usize)| c.0 < 300 * SCALE;
            vec![
                all.iter().filter(left).copied().collect(),
                all.iter().filter(|c| !left(c)).copied().collect(),
            ]
        };
        for (red, blue) in halves(&found.red).iter().zip(halves(&found.blue)) {
            assert!(red.last().unwrap().1 < blue[0].0, "{red:?} {blue:?}");
        }
    }
    let list = &drawn[3];
    assert!(
        list.red.len() == 1 && list.red[0].1 < list.blue[0].0,
        "{:?} {:?}",
        list.red,
        list.blue
    );
    let wrapped = &drawn[4].red;
    assert_eq!(wrapped.len(), 10, "{wrapped:?}");
    assert!(wrapped[9].1 < 120 * SCALE, "{wrapped:?}");
}

/// Symbols the text's own face lacks, in a chart's names too: the places are the layout's.
#[test]
fn a_charts_names_place_their_symbols() {
    let gallery: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/chart-gallery.pptx");
    let package = Package::open(Arc::from(gallery), &Limits::default()).unwrap();
    let part = "ppt/charts/chart1.xml";
    let chart = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let at = chart.find("<c:cat>").unwrap();
    let value = at + chart[at..].find("<c:v>").unwrap() + 5;
    let named = format!("{}★★★ {}", &chart[..value], &chart[value..]);
    let deck = Deck::read(package.with_bytes(part, Arc::from(named.into_bytes()))).unwrap();
    let fonts = SlideFonts::of_deck(&deck, ooxml_fonts::testing::repo_office());
    let options = RenderOptions::at(Clock::from_unix(1_769_850_000));
    let placed = |deck: &Deck| -> usize {
        let slides = deck.slides().iter();
        let drawn = slides.map(|entry| render_slide(deck, entry, &fonts, &options).unwrap().unwrap().svg);
        drawn
            .map(|svg| svg.matches("data-advance").count() + svg.matches(">★★★<").count())
            .sum()
    };
    assert_eq!(placed(&deck), 2, "one span of three stars, on their advances");
    let plain = Deck::read(Package::open(Arc::from(gallery), &Limits::default()).unwrap()).unwrap();
    assert_eq!(placed(&plain), 0);
}
