//! What a picture shows behind cells of the slide, held to the slide our own renderer draws;
//! and `check`'s and `render`'s words for text over pictures, on made-up pictures.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]

use super::*;
use crate::call::{DeckCall, DeckChecking};
use crate::check::{check, contrast, image_facts};
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_layout::resolve::Layer;
use ooxml_slides_layout::{resolve_slide, SheetContext};
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts, SlideRaster};
use ooxml_tools::ToolArgs;
use ooxml_tools_shared::Check;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use tiny_skia::{Pixmap, PremultipliedColorU8};

const SAMPLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
/// A pixel of the slide drawn at 1280 x 720, EMU.
const PX: f64 = 9525.0;

struct Asked(bool);
impl Cancel for Asked {
    fn is_cancelled(&self) -> bool {
        self.0
    }
}
const NEVER: Asked = Asked(false);

/// A made-up PNG, each pixel `colour(x, y)` (straight RGBA).
fn png(width: u32, height: u32, colour: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut pixmap = Pixmap::new(width, height).unwrap();
    for (k, pixel) in pixmap.pixels_mut().iter_mut().enumerate() {
        let [r, g, b, a] = colour(k as u32 % width, k as u32 / width);
        let p = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
        *pixel = PremultipliedColorU8::from_rgba(p.red(), p.green(), p.blue(), p.alpha()).unwrap();
    }
    pixmap.encode_png().unwrap()
}

/// Red across, green down, blue along a diagonal: no turn, flip or crop leaves it as it is.
fn asymmetric() -> Vec<u8> {
    png(320, 180, |x, y| {
        [
            (x * 255 / 319) as u8,
            (y * 255 / 179) as u8,
            ((x + 2 * y) * 255 / 677) as u8,
            255,
        ]
    })
}

fn grey(v: u8) -> [u8; 4] {
    [v, v, v, 255]
}

/// The sample with its first slide's background `background` and shapes `shapes`, `rId9` the
/// picture `picture`.
fn deck_of(background: &str, shapes: &str, picture: &[u8]) -> Deck {
    let slide = format!(
        r#"<p:sld {NS}><p:cSld>{background}<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/made.png"/></Relationships>"#;
    let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let types = package.read("[Content_Types].xml").unwrap().unwrap();
    let types = String::from_utf8(types.to_vec()).unwrap().replacen(
        "<Default ",
        r#"<Default Extension="png" ContentType="image/png"/><Default "#,
        1,
    );
    let package = package
        .with_bytes("[Content_Types].xml", Arc::from(types.into_bytes()))
        .with_bytes("ppt/slides/slide1.xml", Arc::from(slide.into_bytes()))
        .with_bytes("ppt/slides/_rels/slide1.xml.rels", Arc::from(rels.as_bytes()))
        .with_bytes("ppt/media/made.png", Arc::from(picture));
    Deck::read(package).unwrap()
}

/// A picture 256 of `rId9`, its box in pixels.
fn pic(xfrm: &str, (x, y, w, h): (i64, i64, i64, i64), effects: &str, fill: &str) -> String {
    let [x, y, w, h] = [x, y, w, h].map(|v| v * 9525);
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="3" name="Photo"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId9">{effects}</a:blip>{fill}</p:blipFill><p:spPr><a:xfrm{xfrm}><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    )
}

const STRETCH: &str = "<a:stretch><a:fillRect/></a:stretch>";

/// A text box of 20 pt text in `colour`, its box in pixels, no insets.
fn text(id: u32, (x, y, w, h): (i64, i64, i64, i64), colour: &str, fill: &str, words: &str) -> String {
    let [x, y, w, h] = [x, y, w, h].map(|v| v * 9525);
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}</p:spPr><p:txBody><a:bodyPr lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1400"><a:solidFill><a:srgbClr val="{colour}"/></a:solidFill></a:rPr><a:t>{words}</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

/// Words that fill some 1,100 pixels of a line.
const LONG: &str = "Made up words that run on across the slide so that a line of them reaches from its left edge nearly to its right edge and over all that lies between the two of them here";

/// The mean of the drawn slide's pixels over each cell.
fn drawn(deck: &Deck, cells: &[Rect]) -> Vec<[f64; 3]> {
    let fonts = SlideFonts::of_deck(deck, repo_office());
    let options = RenderOptions::at(Clock::from_unix(0));
    let slide = render_slide(deck, &deck.slides()[0], &fonts, &options)
        .unwrap()
        .unwrap();
    let png = SlideRaster::folders(&[], false)
        .png(&slide.svg, ooxml_raster::Fit::Original)
        .unwrap();
    let pixmap = Pixmap::decode_png(&png).unwrap();
    assert_eq!((pixmap.width(), pixmap.height()), (1280, 720));
    cells
        .iter()
        .map(|&(l, t, r, b)| {
            let (mut sums, mut count) = ([0.0; 3], 0.0);
            for y in (t / PX) as u32..(b / PX) as u32 {
                for x in (l / PX) as u32..(r / PX) as u32 {
                    let p = pixmap.pixel(x, y).unwrap();
                    for (sum, v) in sums.iter_mut().zip([p.red(), p.green(), p.blue()]) {
                        *sum += f64::from(v);
                    }
                    count += 1.0;
                }
            }
            sums.map(|s| s / count)
        })
        .collect()
}

fn rgb(hex: &str) -> [f64; 3] {
    [1, 3, 5].map(|at| f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap()))
}

/// What the first picture of the first slide (else its background) shows of `cells`, over
/// white; `None` where it cannot be told.
fn looked(deck: &Deck, cells: &[Rect]) -> Option<Vec<[f64; 3]>> {
    let entry = &deck.slides()[0];
    let office = repo_office();
    let slide = resolve_slide(deck, office, entry).unwrap().unwrap();
    let context = SheetContext::new(deck, office, &entry.part).unwrap().unwrap();
    let mut elements = Vec::new();
    contrast::flatten(&slide.elements, &mut elements);
    let what = match elements.iter().find(|e| e.layer == Layer::Slide) {
        Some(element) => contrast::drawn_what(element, &context, &entry.part),
        None => contrast::background_of(&slide, deck.size()),
    };
    let contrast::Beneath::Picture(placed) = what else {
        panic!("{what:?}")
    };
    match Samples::new(deck, None, &NEVER).seen(&placed, cells) {
        Seen::Untold => None,
        Seen::Nothing => Some(vec![[255.0; 3]; cells.len()]),
        Seen::Cells(seen) => Some(
            seen.iter()
                .map(|(hex, alpha)| rgb(hex).map(|v| v * alpha + 255.0 * (1.0 - alpha)))
                .collect(),
        ),
    }
}

/// How far a cell may be from the drawing, levels, where the picture covers it whole.
const WHOLE: f64 = 4.0;
/// And where an edge runs through it: half of one point in twelve across, of 255 levels (10.6),
/// and the pixel read there.
const EDGE: f64 = 12.0;

/// Every cell of a 16 x 9 grid of the slide shows what the renderer draws there, within
/// `within` levels.
#[track_caller]
fn held_to_the_drawing(name: &str, background: &str, shapes: &str, picture: &[u8], within: f64) {
    let deck = deck_of(background, shapes, picture);
    let side = 80.0 * PX;
    let grid: Vec<Rect> = (0..144)
        .map(|k| (f64::from(k % 16) * side, f64::from(k / 16) * side))
        .map(|(x, y)| (x, y, x + side, y + side))
        .collect();
    let (seen, want) = (looked(&deck, &grid).unwrap(), drawn(&deck, &grid));
    let mut coloured = 0;
    for (k, (seen, want)) in seen.iter().zip(&want).enumerate() {
        coloured += usize::from(want.iter().any(|v| *v < 250.0));
        for (s, w) in seen.iter().zip(want) {
            assert!((s - w).abs() <= within, "{name}, cell {k}: {seen:?}, drawn {want:?}");
        }
    }
    assert!(coloured >= 12, "{name}: the picture shows in {coloured} cells");
}

#[test]
fn a_cell_shows_what_the_renderer_draws_there_however_the_picture_is_placed() {
    let place = (160, 80, 960, 480);
    let cases = [
        ("stretched", WHOLE, "", STRETCH),
        (
            "cropped",
            WHOLE,
            "",
            r#"<a:srcRect l="25000" t="10000" r="5000" b="40000"/><a:stretch><a:fillRect/></a:stretch>"#,
        ),
        (
            "a crop past its edge",
            EDGE,
            "",
            r#"<a:srcRect l="-25000" b="-20000"/><a:stretch><a:fillRect/></a:stretch>"#,
        ),
        (
            "stretched within its frame",
            EDGE,
            "",
            r#"<a:stretch><a:fillRect l="25000" t="0" r="10000" b="50000"/></a:stretch>"#,
        ),
        ("flipped across", WHOLE, r#" flipH="1""#, STRETCH),
        ("flipped down", WHOLE, r#" flipV="1""#, STRETCH),
        ("turned 90 degrees", EDGE, r#" rot="5400000""#, STRETCH),
        (
            "turned 30 degrees and flipped",
            EDGE,
            r#" rot="1800000" flipH="1""#,
            STRETCH,
        ),
        (
            "tiled",
            EDGE,
            "",
            r#"<a:tile tx="190500" ty="95250" sx="50000" sy="60000" flip="none" algn="tl"/>"#,
        ),
        (
            "tiled, mirrored, from the centre",
            EDGE,
            "",
            r#"<a:tile tx="0" ty="0" sx="75000" sy="75000" flip="xy" algn="ctr"/>"#,
        ),
    ];
    for (name, within, xfrm, fill) in cases {
        held_to_the_drawing(name, "", &pic(xfrm, place, "", fill), &asymmetric(), within);
    }
}

#[test]
fn a_picture_in_a_turned_and_scaled_group_is_placed_through_it() {
    let inner = pic(r#" flipV="1""#, (0, 0, 400, 200), "", STRETCH);
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm rot="900000" flipH="1"><a:off x="1905000" y="952500"/><a:ext cx="7620000" cy="3810000"/><a:chOff x="0" y="0"/><a:chExt cx="3810000" cy="1905000"/></a:xfrm></p:grpSpPr>{inner}</p:grpSp>"#
    );
    held_to_the_drawing("grouped", "", &group, &asymmetric(), EDGE);
}

#[test]
fn a_recoloured_picture_shows_the_colours_the_renderer_draws() {
    let place = (160, 80, 960, 480);
    for (name, effects) in [
        ("grey", "<a:grayscl/>"),
        ("washed out", r#"<a:lum bright="70000" contrast="-70000"/>"#),
        ("darkened", r#"<a:lum bright="-30000" contrast="20000"/>"#),
        (
            "duotone",
            r#"<a:duotone><a:srgbClr val="102040"/><a:srgbClr val="F0E0C0"/></a:duotone>"#,
        ),
        ("half see-through", r#"<a:alphaModFix amt="50000"/>"#),
        ("grey, half see-through", r#"<a:alphaModFix amt="50000"/><a:grayscl/>"#),
    ] {
        held_to_the_drawing(name, "", &pic("", place, effects, STRETCH), &asymmetric(), WHOLE);
    }
    // a mean colour does not show these
    for effects in [
        r#"<a:biLevel thresh="50000"/>"#,
        r#"<a:clrChange><a:clrFrom><a:srgbClr val="FFFFFF"/></a:clrFrom><a:clrTo><a:srgbClr val="FFFFFF"><a:alpha val="0"/></a:srgbClr></a:clrTo></a:clrChange>"#,
    ] {
        let deck = deck_of("", &pic("", place, effects, STRETCH), &asymmetric());
        assert_eq!(looked(&deck, &[(0.0, 0.0, 9e6, 5e6)]), None, "{effects}");
    }
}

#[test]
fn a_see_through_surround_and_picture_fills_and_backgrounds_show_as_drawn() {
    let logo = png(200, 100, |x, y| {
        if (50..150).contains(&x) && (25..75).contains(&y) {
            [20, 30, 90, 255]
        } else {
            [0, 0, 0, 0]
        }
    });
    held_to_the_drawing("a logo", "", &pic("", (160, 80, 960, 480), "", STRETCH), &logo, EDGE);
    let filled = format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="S"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm flipH="1"><a:off x="1524000" y="762000"/><a:ext cx="9144000" cy="4572000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:blipFill><a:blip r:embed="rId9"/>{STRETCH}</a:blipFill></p:spPr></p:sp>"#
    );
    held_to_the_drawing("a fill", "", &filled, &asymmetric(), WHOLE);
    let background = |fill: &str| {
        format!(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId9"/>{fill}</a:blipFill><a:effectLst/></p:bgPr></p:bg>"#
        )
    };
    held_to_the_drawing("a background", &background(STRETCH), "", &asymmetric(), WHOLE);
    let tiled = background(r#"<a:tile tx="0" ty="0" sx="100000" sy="100000" flip="x" algn="tl"/>"#);
    held_to_the_drawing("a tiled background", &tiled, "", &asymmetric(), EDGE);
}

#[test]
fn a_texts_box_is_cut_in_cells_no_smaller_than_a_line() {
    assert_eq!(cells((0.0, 0.0, 600.0, 90.0), 20.0).len(), 18);
    assert_eq!(cells((0.0, 0.0, 600.0, 20.0), 20.0).len(), 6);
    assert_eq!(cells((0.0, 0.0, 50.0, 45.0), 20.0).len(), 4);
    assert_eq!(cells((10.0, 20.0, 15.0, 22.0), 20.0), [(10.0, 20.0, 15.0, 22.0)]);
    assert_eq!(cells((0.0, 0.0, 60.0, 20.0), 20.0)[2], (40.0, 0.0, 60.0, 20.0));
}

// --- check and render over pictures

struct Counted(AtomicUsize);
impl SmallPictures for Counted {
    fn small(&self, data: &[u8]) -> Option<Arc<SmallPicture>> {
        self.0.fetch_add(1, Ordering::Relaxed);
        ooxml_raster::small(data).map(Arc::new)
    }
}

fn checked_with(deck: &Deck, pictures: Option<&dyn SmallPictures>, cancel: &dyn Cancel) -> Value {
    let arguments = json!({"doc": "d1", "slides": [1], "include": [], "contrast": 4.5});
    let map = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        checking: DeckChecking {
            pictures,
            ..DeckChecking::NONE
        },
        ..DeckCall::bare(deck, "check", &map)
    };
    let (args, _) = Check::accept(arguments, Some("pptx")).unwrap();
    match check(&args, &call, cancel) {
        Ok(done) => json!({"summary": done.summary, "data": done.data}),
        Err(error) => error.to_json(),
    }
}

fn checked(deck: &Deck) -> Value {
    checked_with(deck, None, &NEVER)
}

/// The `contrast` entries of a slide with a picture over its whole width and `colour` text
/// of one line over it.
fn over(picture: &[u8], colour: &str) -> Value {
    let shapes = pic("", (0, 0, 1280, 720), "", STRETCH) + &text(4, (60, 300, 1160, 60), colour, "", LONG);
    let found = checked(&deck_of("", &shapes, picture));
    assert_eq!(found["data"].get("contrast_unknown"), None, "{found}");
    found["data"]["contrast"].clone()
}

/// How many cells an entry says are below, and of how many.
fn sampled(entry: &Value) -> (usize, usize) {
    let words: Vec<&str> = entry["sampled"].as_str().unwrap().split(' ').collect();
    (words[0].parse().unwrap(), words[2].parse().unwrap())
}

#[test]
fn text_reads_on_a_flat_picture_and_is_listed_over_a_dark_part_of_one() {
    // near white, a speck of a few dark pixels on it: reads
    let flat = png(640, 360, |x, y| {
        grey(if (300..306).contains(&x) && (150..180).contains(&y) {
            0
        } else {
            244
        })
    });
    assert_eq!(over(&flat, "000000"), json!([]));
    // light to dark across: listed by its dark end, though its mean reads
    let gradient = over(&png(640, 360, |x, _| grey((250 - x * 240 / 640) as u8)), "000000");
    let (below, all) = sampled(&gradient[0]);
    assert!(0 < below && below < all, "{gradient}");
    assert_eq!(gradient[0]["over"], "256.3");
    // half dark
    let half = over(&png(640, 360, |x, _| grey(if x < 320 { 250 } else { 10 })), "000000");
    let (below, all) = sampled(&half[0]);
    assert!(below * 3 >= all && below * 2 <= all + 1, "{half}");
    assert_eq!(half[0]["behind"], "#0A0A0A");
    // a busy photo of middling greys: black reads on every cell's mean, white on none
    let busy = png(640, 360, |x, y| grey(80 + ((x * 7919 + y * 104_729) % 97) as u8));
    assert_eq!(over(&busy, "000000"), json!([]));
    let white = over(&busy, "FFFFFF");
    let (below, all) = sampled(&white[0]);
    assert_eq!(below, all, "{white}");
}

/// A text block over the whole slide is cut in 18 cells, however long: a small dark area within
/// one of them does not list it (one in ten is left out), one that spans two cells does. A
/// line has six cells, of which none is left out: a sixth of it unreadable is listed.
#[test]
fn a_small_dark_area_lists_a_line_over_it_but_not_a_whole_block() {
    let block = |dark: std::ops::Range<u32>, colour: &str| {
        let picture = png(640, 360, |x, y| {
            let busy = dark.contains(&x) && (105..185).contains(&y);
            grey(if busy {
                ((x * 7919 + y * 104_729) % 40) as u8
            } else {
                245
            })
        });
        let words = vec![LONG; 26].join(" ");
        let shapes = pic("", (0, 0, 1280, 720), "", STRETCH) + &text(4, (0, 0, 1280, 720), colour, "", &words);
        checked(&deck_of("", &shapes, &picture))["data"]["contrast"].clone()
    };
    // the picture is drawn at twice its size: a cell of the block is some 106 by 97
    // pixels of it, its 26 lines a little shorter than the slide
    assert_eq!(block(225..305, "000000"), json!([]));
    let two = block(225..410, "000000");
    assert_eq!(sampled(&two[0]), (2, 18), "{two}");
    let white = block(225..305, "FFFFFF");
    assert_eq!(sampled(&white[0]), (17, 18), "{white}");
    let line = png(640, 360, |x, _| grey(if (225..305).contains(&x) { 20 } else { 245 }));
    let line = over(&line, "000000");
    assert_eq!(sampled(&line[0]), (1, 6), "{line}");
}

#[test]
fn text_partly_beside_a_picture_is_measured_on_both_parts() {
    // the picture under the right third alone: the box's centre is off it
    let dark = png(64, 64, |_, _| grey(15));
    let light = png(64, 64, |_, _| grey(250));
    let line = |colour: &str, fill: &str| text(4, (60, 300, 1160, 60), colour, fill, LONG);
    let right = pic("", (860, 0, 420, 720), "", STRETCH);
    let black = checked(&deck_of("", &(right.clone() + &line("000000", "")), &dark));
    let entry = &black["data"]["contrast"][0];
    assert_eq!(
        (&entry["behind"], &entry["over"]),
        (&json!("#0F0F0F"), &json!("256.3")),
        "{black}"
    );
    let (below, all) = sampled(entry);
    assert!(below < all, "{black}");
    // and white text on the part beside the picture, over the white slide
    let white = checked(&deck_of("", &(right.clone() + &line("FFFFFF", "")), &dark));
    let entry = &white["data"]["contrast"][0];
    assert_eq!(
        (&entry["behind"], &entry["over"]),
        (&json!("#FFFFFF"), &json!("background")),
        "{white}"
    );
    // black reads on both
    let reads = checked(&deck_of("", &(right.clone() + &line("000000", "")), &light));
    assert_eq!(reads["data"]["contrast"], json!([]), "{reads}");
    // the shape's own opaque fill hides the picture
    let fill = r#"<a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>"#;
    let filled = checked(&deck_of("", &(right + &line("000000", fill)), &dark));
    assert_eq!(filled["data"]["contrast"], json!([]), "{filled}");
}

#[test]
fn see_through_pixels_show_what_is_beneath_the_picture_not_white() {
    // a logo's empty surround on a dark panel: black text over it is text on the panel
    let clear = png(64, 64, |x, _| if x < 4 { [255, 255, 255, 255] } else { [0, 0, 0, 0] });
    let panel = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="P"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="12192000" cy="6858000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="1B2A41"/></a:solidFill></p:spPr></p:sp>"#;
    let shapes = |effects: &str| {
        panel.to_owned()
            + &pic("", (0, 0, 1280, 720), effects, STRETCH)
            + &text(
                4,
                (200, 300, 1000, 60),
                "000000",
                "",
                "Words over the logo's empty surround",
            )
    };
    let found = checked(&deck_of("", &shapes(""), &clear));
    let entry = &found["data"]["contrast"][0];
    assert_eq!(
        (&entry["behind"], &entry["over"]),
        (&json!("#1B2A41"), &json!("256.2")),
        "{found}"
    );
    // a white picture at half opacity: halfway between the two, not white
    let white = png(8, 8, |_, _| grey(255));
    let found = checked(&deck_of("", &shapes(r#"<a:alphaModFix amt="50000"/>"#), &white));
    assert_eq!(found["data"]["contrast"], json!([]), "{found}");
    let pale = shapes(r#"<a:alphaModFix amt="50000"/>"#).replace("000000", "FFFFFF");
    let found = checked(&deck_of("", &pale, &white));
    assert_eq!(found["data"]["contrast"][0]["behind"], "#8D94A0", "{found}");
}

/// The case reported: a slide with no picture of its own, its text over a near-white picture of
/// its layout, or its master. Black text on it is no issue; white text is, over that picture.
#[test]
fn text_over_a_picture_of_its_layout_or_master_is_held_to_it() {
    const IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
    for (part, layer) in [("slideLayouts/slideLayout1", "L"), ("slideMasters/slideMaster1", "M")] {
        let (folder, name) = part.split_once('/').unwrap();
        let (xml, rels) = (format!("ppt/{part}.xml"), format!("ppt/{folder}/_rels/{name}.xml.rels"));
        let light = png(64, 64, |_, _| grey(248));
        let on = |colour: &str| {
            let line = text(4, (60, 300, 1160, 60), colour, "", LONG);
            let package = deck_of("", &line, &light).package().clone();
            let of = |name: &str| String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap();
            let photo = pic("", (0, 0, 1280, 720), "", STRETCH)
                .replace(r#"id="3""#, r#"id="903""#)
                .replace("rId9", "rId903")
                .replace("<p:pic>", &format!("<p:pic {NS}>"));
            let drawn = of(&xml).replacen("</p:spTree>", &format!("{photo}</p:spTree>"), 1);
            let related = of(&rels).replacen(
                "</Relationships>",
                &format!(r#"<Relationship Id="rId903" Type="{IMAGE}" Target="../media/made.png"/></Relationships>"#),
                1,
            );
            assert!(drawn.contains("903") && !of(&rels).contains("rId903"), "{part}");
            let package = package
                .with_bytes(&xml, Arc::from(drawn.into_bytes()))
                .with_bytes(&rels, Arc::from(related.into_bytes()));
            checked(&Deck::read(package).unwrap())
        };
        let black = on("000000");
        assert!(
            black["summary"]
                .as_str()
                .unwrap()
                .ends_with(", 0 text(s) below 4.5:1 contrast"),
            "{part}: {black}"
        );
        let white = on("FFFFFF");
        let entry = &white["data"]["contrast"][0];
        assert_eq!(entry["behind"], "#F8F8F8", "{part}: {white}");
        let over = entry["over"].as_str().unwrap();
        assert!(over.starts_with(layer) && over.ends_with(".903"), "{part}: {white}");
    }
}

#[test]
fn text_not_measured_is_counted_apart_and_is_no_issue() {
    let shapes = |count: u32| {
        (0..count).fold(pic("", (0, 0, 1280, 720), "", STRETCH), |all, k| {
            let low = text(
                40 + k,
                (20, 20 + 40 * i64::from(k), 600, 30),
                "FFFFFF",
                "",
                "Pale words",
            );
            all + &low
        })
    };
    // bytes that are no picture; six texts over them, four listed
    let deck = deck_of("", &shapes(6), b"GIF89a, or so it says");
    let found = checked(&deck);
    let data = &found["data"];
    assert_eq!(data["contrast"], json!([]), "{found}");
    assert_eq!(data.get("contrast_note"), None);
    assert_eq!(data["contrast_unknown"].as_array().unwrap().len(), 4);
    assert_eq!(data["contrast_unknown_left_out"], 2);
    assert!(data["contrast_unknown_note"].as_str().unwrap().contains("not measured"));
    let entry = &data["contrast_unknown"][0];
    assert_eq!((&entry["behind"], &entry["over"]), (&json!("unknown"), &json!("256.3")));
    assert_eq!(entry.get("ratio"), None);
    assert!(
        found["summary"]
            .as_str()
            .unwrap()
            .ends_with(", 0 text(s) below 4.5:1 contrast, 6 over a picture, table or chart (not measured)"),
        "{found}"
    );
    // the measured keep their twelve places beside them
    let panel = r#"<a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>"#;
    let low = (0..13).fold(shapes(6), |all, k| {
        all + &text(
            60 + k,
            (660, 20 + 40 * i64::from(k), 600, 30),
            "EEEEEE",
            panel,
            "Paler words",
        )
    });
    let found = checked(&deck_of("", &low, b"no picture"));
    assert_eq!(found["data"]["contrast"].as_array().unwrap().len(), 12);
    assert_eq!(found["data"]["contrast_left_out"], 1);
    assert_eq!(found["data"]["contrast_unknown"].as_array().unwrap().len(), 4);

    // render's words
    let said = |deck: &Deck| {
        let map = serde_json::Map::new();
        let (facts, said) = image_facts(&DeckCall::bare(deck, "render", &map), &[deck.slides()[0].id], &NEVER);
        (facts.is_some(), said)
    };
    let one = deck_of("", &shapes(1), b"no picture");
    assert_eq!(
        said(&one),
        (
            true,
            "check: no issues found; 1 text(s) over a picture not measured for contrast".to_owned()
        )
    );
    let light = deck_of("", &shapes(1).replace("FFFFFF", "000000"), &png(8, 8, |_, _| grey(250)));
    assert_eq!(said(&light), (false, "check: no issues".to_owned()));
    let pale = deck_of("", &shapes(1), &png(8, 8, |_, _| grey(250)));
    assert_eq!(said(&pale), (true, "check: contrast 1".to_owned()));
}

#[test]
fn a_picture_is_read_once_a_call_not_under_a_fill_and_not_once_stopped() {
    let picture = png(64, 64, |_, _| grey(250));
    let photo = pic("", (0, 0, 640, 720), "", STRETCH);
    let over = photo.clone()
        + &text(4, (20, 20, 500, 40), "000000", "", "One line")
        + &text(5, (20, 90, 500, 40), "000000", "", "Another line");
    let counted = Counted(AtomicUsize::new(0));
    checked_with(&deck_of("", &over, &picture), Some(&counted), &NEVER);
    assert_eq!(counted.0.load(Ordering::Relaxed), 1);
    // text on its own fill does not look at what is beneath
    let fill = r#"<a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>"#;
    let covered = photo + &text(4, (20, 20, 500, 40), "000000", fill, "One line");
    checked_with(&deck_of("", &covered, &picture), Some(&counted), &NEVER);
    assert_eq!(counted.0.load(Ordering::Relaxed), 1);
    // stopped: nothing is read, and the call says so
    let stopped = checked_with(&deck_of("", &over, &picture), Some(&counted), &Asked(true));
    assert_eq!(counted.0.load(Ordering::Relaxed), 1);
    assert_eq!(stopped["code"], "timeout", "{stopped}");
}

/// A picture is decoded only where a text's lines lie over it, not where the text's box alone
/// does, nor where its frame leaves room beside it.
#[test]
fn a_picture_beside_the_text_is_not_read() {
    let light = png(64, 64, |_, _| grey(250));
    let line = |colour: &str| text(4, (20, 20, 1200, 40), colour, "", "One line");
    let reads = |deck: &Deck| {
        let counted = Counted(AtomicUsize::new(0));
        let found = checked_with(deck, Some(&counted), &NEVER);
        (counted.0.load(Ordering::Relaxed), found)
    };
    // its lines end left of it: the box's centre, at 620, is over it
    let beside = pic("", (500, 0, 700, 720), "", STRETCH);
    let below = pic("", (0, 200, 1280, 500), "", STRETCH);
    let tiled = pic(
        "",
        (500, 0, 700, 720),
        "",
        r#"<a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/>"#,
    );
    let right_half = r#"<a:stretch><a:fillRect l="50000"/></a:stretch>"#;
    let half = pic("", (0, 0, 1280, 720), "", right_half);
    for (name, photo) in [
        ("beside", &beside),
        ("below", &below),
        ("tiled", &tiled),
        ("half", &half),
    ] {
        assert_eq!(
            reads(&deck_of("", &(photo.clone() + &line("000000")), &light)).0,
            0,
            "{name}"
        );
        // one that cannot be decoded leaves the text measured on what is behind it
        let (_, found) = reads(&deck_of("", &(photo.clone() + &line("EEEEEE")), b"no picture"));
        assert_eq!(found["data"].get("contrast_unknown"), None, "{name}: {found}");
        assert!(found["data"]["contrast"][0]["ratio"].is_number(), "{name}: {found}");
    }
    // one under the text and another beside it, each a part of its own: the first is read
    let other = beside.replace(r#"id="3""#, r#"id="5""#).replace("rId9", "rId10");
    let under = pic("", (0, 0, 400, 720), "", STRETCH);
    let deck = deck_of("", &(under + &other + &line("000000")), &light);
    let rels = "ppt/slides/_rels/slide1.xml.rels";
    let package = deck.package().clone();
    let stated = String::from_utf8(package.read(rels).unwrap().unwrap().to_vec()).unwrap();
    let both = stated.replace(
        "</Relationships>",
        r#"<Relationship Id="rId10" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/other.png"/></Relationships>"#,
    );
    let package = package
        .with_bytes(rels, Arc::from(both.into_bytes()))
        .with_bytes("ppt/media/other.png", Arc::from(png(32, 32, |_, _| grey(9))));
    let deck = Deck::read(package).unwrap();
    assert_eq!(reads(&deck).0, 1);
    // the text carried on over the second: both
    let long = Deck::read(
        deck.package().clone().with_bytes(
            "ppt/slides/slide1.xml",
            Arc::from(
                String::from_utf8(deck.package().read("ppt/slides/slide1.xml").unwrap().unwrap().to_vec())
                    .unwrap()
                    .replace("One line", LONG)
                    .into_bytes(),
            ),
        ),
    )
    .unwrap();
    assert_eq!(reads(&long).0, 2);
}

// --- what a picture hides of a text

/// The collisions told of the first slide of `deck`: a text, and the picture over it.
fn hidden(deck: &Deck, pictures: Option<&dyn SmallPictures>) -> usize {
    let arguments = json!({"doc": "d1", "include": ["collisions"]});
    let map = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        checking: DeckChecking {
            pictures,
            ..DeckChecking::NONE
        },
        ..DeckCall::bare(deck, "check", &map)
    };
    let (args, _) = Check::accept(arguments, Some("pptx")).unwrap();
    let told = check(&args, &call, &NEVER).unwrap();
    json!(told.data)["collisions"].as_array().unwrap().len()
}

#[test]
fn a_picture_hides_a_text_only_where_its_pixels_are_opaque() {
    let words = text(2, (100, 100, 400, 40), "000000", "<a:noFill/>", "Words below");
    let over = |picture: &[u8], effects: &str| {
        let shapes = words.clone() + &pic("", (80, 80, 440, 80), effects, STRETCH);
        hidden(&deck_of("", &shapes, picture), None)
    };
    let alike = |alpha: u8| png(40, 8, move |_, _| [200, 30, 30, alpha]);
    assert_eq!(over(&alike(255), ""), 1);
    assert_eq!(over(&alike(140), ""), 1, "over half opaque");
    assert_eq!(over(&alike(100), ""), 0, "under half");
    assert_eq!(over(&alike(0), ""), 0);
    assert_eq!(
        over(&alike(255), r#"<a:alphaModFix amt="30000"/>"#),
        0,
        "made see-through"
    );
    // opaque beside the letters alone: the words end before the middle
    assert_eq!(over(&png(40, 8, |x, _| [9, 9, 9, if x > 20 { 255 } else { 0 }]), ""), 0);
    assert_eq!(over(&png(40, 8, |x, _| [9, 9, 9, if x < 20 { 255 } else { 0 }]), ""), 1);
}

/// One that is not decoded goes by its header: no alpha, no see-through pixels.
#[test]
fn a_picture_that_is_not_decoded_goes_by_its_header() {
    let header = |colour: u8, more: &[u8]| {
        let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x08\0\0\0\x08\x08".to_vec();
        data.extend([colour, 0, 0, 1, 0, 0, 0, 0]);
        data.extend(more);
        data.extend(b"\0\0\0\0IDAT\0\0\0\0");
        data
    };
    let words = text(2, (100, 100, 400, 40), "000000", "<a:noFill/>", "Words below");
    let shapes = words + &pic("", (80, 80, 440, 80), "", STRETCH);
    for (what, data, told) in [
        ("no alpha", header(2, b""), 1),
        ("alpha", header(6, b""), 0),
        ("a see-through colour", header(3, b"\0\0\0\x01tRNS\0\0\0\0\0"), 0),
        ("a JPEG", b"\xff\xd8\xff\xe0 no picture".to_vec(), 1),
        ("a GIF", b"GIF89a\x01\0\x01\0\0\0\0".to_vec(), 0),
        ("an SVG", b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(), 0),
    ] {
        assert_eq!(hidden(&deck_of("", &shapes, &data), None), told, "{what}");
    }
}

#[test]
fn a_picture_is_read_only_where_it_lies_over_letters() {
    let kept = Counted(AtomicUsize::new(0));
    let beside = text(2, (100, 300, 400, 40), "000000", "<a:noFill/>", "Words below");
    let shapes = beside + &pic("", (80, 80, 440, 80), "", STRETCH);
    assert_eq!(hidden(&deck_of("", &shapes, &asymmetric()), Some(&kept)), 0);
    assert_eq!(kept.0.load(Ordering::Relaxed), 0);
}
