//! A weight's own family name (`Open Sans Medium`) laid out, checked and drawn in the same face
//! (production round 76, decision named-weights-drawn-2026-12-24): with the cuts in the
//! application's font folder and without, a variable face's instance, a second family, a bold
//! run in a weight with no bold, and a weight nobody holds. The cuts are made up from the
//! bundle's faces (`ooxml_fonts::testing::MadeCut`), a medium one narrower and an extra bold
//! one wider than their regular.

use crate::common::{call, session_of, DECK};
use ooxml_base::Style;
use ooxml_fonts::testing::{font_folder, repo_office_with, MadeCut};
use ooxml_fonts::FaceResolver;
use ooxml_opc::{Limits, Package};
use ooxml_session::{CallContext, DocKind, Session};
use ooxml_session_slides::SlidesFormat;
use ooxml_slides_render::{RasterFonts, SlideRaster};
use serde_json::{json, Value};
use std::sync::Arc;

const TEXT: &str = "The harbour committee reviews the new ferry timetable before the season opens";
/// The cuts the bundle has not, and their advances in thousandths of the regular's: a narrower
/// one and a wider one.
const CUTS: [(&str, u16, u32); 2] = [("Medium", 500, 950), ("ExtraBold", 800, 1050)];

/// A text box: its face, bold, and its left, top, width and height in points.
pub(crate) type Box = (&'static str, bool, [i64; 4]);

pub(crate) fn deck(boxes: &[Box], wrap: &str) -> Arc<[u8]> {
    aligned(boxes, wrap, "l")
}

fn aligned(boxes: &[Box], wrap: &str, align: &str) -> Arc<[u8]> {
    let shapes: String = boxes
        .iter()
        .zip(2..)
        .map(|((face, bold, at), id)| {
            let [x, y, w, h] = at.map(|pt| pt * 12700);
            format!(
                r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Text {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="{wrap}" lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/><a:p><a:pPr algn="{align}"/><a:r><a:rPr lang="en-US" sz="1400" b="{}"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>{TEXT}</a:t></a:r></a:p></p:txBody></p:sp>"#,
                u8::from(*bold)
            )
        })
        .collect();
    slide(&shapes)
}

/// A table of one cell 515 pt wide in `face`, its one line ending 3 pt above the slide's foot.
pub(crate) fn table(face: &str) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="254000" y="4851400"/><a:ext cx="6540500" cy="254000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid><a:gridCol w="6540500"/></a:tblGrid><a:tr h="254000"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1400"><a:latin typeface="{face}"/></a:rPr><a:t>{TEXT}</a:t></a:r></a:p></a:txBody><a:tcPr marL="0" marR="0" marT="0" marB="0"/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

/// The sample deck with `shapes` alone on its first slide.
pub(crate) fn slide(shapes: &str) -> Arc<[u8]> {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" showMasterSp="0"><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let package = package.with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    Arc::from(package.save().unwrap())
}

/// A session with the bundle and, where `held`, a folder of the made-up cuts; and what answers
/// its face names.
fn opened(name: &str, held: bool) -> (Session, FaceResolver) {
    let made = |family, from| {
        CUTS.map(|(sub, weight, advances)| {
            let cut = MadeCut {
                from,
                names: (family, sub),
                weight,
                advances,
            };
            (format!("{family}{sub}.ttf"), cut.file())
        })
    };
    let files = [
        made("Open Sans", "OpenSans-Regular.ttf"),
        made("Harbour Serif", "Tinos-Regular.ttf"),
    ]
    .concat();
    let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, f)| (n.as_str(), f.clone())).collect();
    let folder = font_folder(name, if held { &files } else { &[] });
    opened_with(&folder)
}

/// A session with the application's font folder `folder` before the bundle, as a host makes one;
/// and what answers its face names.
pub(crate) fn opened_with(folder: &str) -> (Session, FaceResolver) {
    let office = repo_office_with(&[folder.to_owned()]);
    let fonts = RasterFonts::merged(office.folders().unwrap());
    let format = SlidesFormat {
        raster: Some(Arc::new(SlideRaster::with_fonts(Arc::new(fonts), 0))),
        ..SlidesFormat::new(Arc::clone(&office))
    };
    (session_of(format), FaceResolver::new([].into(), office))
}

/// The text's width in points, as laid out: its face's advances (the made-up cuts have no
/// kerning).
pub(crate) fn laid_out(faces: &FaceResolver, face: &str, bold: bool) -> f64 {
    let face = faces.face(face);
    let table = face.table().unwrap();
    let units: u32 = TEXT
        .chars()
        .map(|c| table.advance(c, Style::new(bold, false)).unwrap())
        .sum();
    f64::from(units) / f64::from(table.units_per_em) * 14.0
}

/// The first slide drawn: for each box, the lines of ink in it and the widest's width, points.
pub(crate) fn drawn(s: &Session, doc: &str, boxes: &[Box]) -> Vec<(usize, f64)> {
    let ask = json!({"doc": doc, "slides": [1], "width": 1600});
    let result = s.call("render", ask, &CallContext::default());
    let png = &result.app.files.first().expect("one image").bytes;
    let picture = tiny_skia::Pixmap::decode_png(png).unwrap();
    let (width, scale) = (picture.width() as usize, f64::from(picture.width()) / 720.0);
    let ink = |x: usize, y: usize| picture.pixels()[y * width + x].red() < 160;
    boxes
        .iter()
        .map(|(_, _, [_, top, _, height])| {
            let rows = (*top as f64 * scale) as usize..((top + height) as f64 * scale) as usize;
            let (mut lines, mut inside, mut left, mut right) = (0, false, width, 0);
            for y in rows {
                let row: Vec<usize> = (0..width).filter(|x| ink(*x, y)).collect();
                lines += usize::from(!inside && !row.is_empty());
                inside = !row.is_empty();
                left = left.min(row.first().copied().unwrap_or(width));
                right = right.max(row.last().copied().unwrap_or(0));
            }
            (lines, (right as f64 - left as f64) / scale)
        })
        .collect()
}

fn check(s: &Session, doc: &str) -> Value {
    let reply = call(s, "check", json!({"doc": doc, "boxes": true}));
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

const EACH: [(&str, bool); 11] = [
    ("Open Sans", false),
    ("Open Sans Medium", false),
    ("Open Sans Extrabold", false),
    ("Open Sans ExtraBold", true),
    ("Open Sans Light", false),
    ("Open Sans SemiBold", true),
    ("Harbour Serif Medium", false),
    ("Raleway Light", false),
    ("Lato Light", false),
    ("Open Sans Demibold", true),
    ("Nosuchface Light", false),
];

#[test]
fn a_named_weight_is_drawn_as_wide_as_it_is_laid_out() {
    let boxes: Vec<Box> = EACH
        .iter()
        .zip(0..)
        .map(|((f, b), n)| (*f, *b, [20, 10 + 35 * n, 680, 30]))
        .collect();
    for held in [true, false] {
        let (s, faces) = opened(&format!("wide-{held}"), held);
        let doc = s
            .open(deck(&boxes, "none"), DocKind::Pptx, "deck.pptx")
            .unwrap()
            .to_string();
        for ((face, bold, _), (lines, ink)) in boxes.iter().zip(drawn(&s, &doc, &boxes)) {
            let laid = laid_out(&faces, face, *bold);
            println!("{held} {face} {bold}: laid out {laid:.2}, ink {ink:.2}, lines {lines}");
            // the advances alone: kerning takes 0.9 % from Raleway; a weight is 4 % or more
            assert!(
                (laid - ink).abs() < laid / 100.0,
                "{held} {face}: laid out {laid:.2}, drawn {ink:.2}"
            );
        }
        // the cuts are told apart by their widths
        let (medium, regular) = (
            laid_out(&faces, "Open Sans Medium", false),
            laid_out(&faces, "Open Sans", false),
        );
        assert_eq!(held, medium < regular * 0.96, "{medium} {regular}");
        let bold = laid_out(&faces, "Open Sans ExtraBold", true) / laid_out(&faces, "Open Sans ExtraBold", false);
        assert_eq!(held, bold < 1.005, "an extra bold is not made heavier: {bold}");
    }
}

/// The three facts of where text stands come from the layout the picture is drawn from. The
/// text of the first box is one line of 507 pt in its own cut, and two in the regular
/// (530 pt); not wrapped, it stays on the slide and clear of the box at its right in its own cut
/// alone.
#[test]
fn check_sees_the_text_that_is_drawn() {
    let name = "Open Sans Medium";
    for held in [true, false] {
        let (s, _) = opened(&format!("check-{held}"), held);
        let open = |boxes: &[Box], wrap| {
            let id = s.open(deck(boxes, wrap), DocKind::Pptx, "deck.pptx").unwrap();
            id.to_string()
        };
        let count = |reply: &Value, fact: &str| reply["data"][fact].as_array().map_or(0, Vec::len);
        let wrapped: [Box; 1] = [(name, false, [20, 20, 515, 20])];
        let doc = open(&wrapped, "square");
        let (reply, lines) = (
            check(&s, &doc),
            drawn(&s, &doc, &[(name, false, [20, 20, 515, 60])])[0].0,
        );
        assert_eq!(
            (count(&reply, "overflows"), lines),
            if held { (0, 1) } else { (1, 2) },
            "{reply}"
        );
        // what the check says of the face: nothing where it is held, else one line
        let said = json!("face 'Open Sans Medium' is not on this server: measured and drawn as Open Sans");
        let warned = reply["warnings"].as_array().is_some_and(|w| w.contains(&said));
        assert_eq!(warned, !held, "{reply}");

        // a table's row grows past the slide's foot (405 pt) with the text's second line
        let id = s.open(slide(&table(name)), DocKind::Pptx, "deck.pptx").unwrap();
        let reply = check(&s, &id.to_string());
        assert_eq!(count(&reply, "off_slide"), usize::from(!held), "{reply}");
        let beside = open(
            &[(name, false, [20, 20, 510, 20]), ("Arial", false, [532, 20, 180, 60])],
            "none",
        );
        let reply = check(&s, &beside);
        assert_eq!(count(&reply, "collisions"), usize::from(!held), "{reply}");
    }
}

/// Text past the edge of the 720 pt wide slide: 503.6 pt long in its own cut, 530.9 in the regular.
#[test]
fn text_past_the_slides_edge_is_off_slide() {
    let name = "Open Sans Medium";
    for held in [true, false] {
        let (s, _) = opened(&format!("edge-{held}"), held);
        let past = |bytes| {
            let id = s.open(bytes, DocKind::Pptx, "deck.pptx").unwrap();
            check(&s, &id.to_string())["data"]["off_slide"].clone()
        };
        let one = |at, wrap, align| past(aligned(&[(name, false, at)], wrap, align));
        let by = |found: &Value| found[0]["past"].as_f64().unwrap().round();
        // out of its box to the right, to the left, and (centred) past the left edge
        for (align, x, expected) in [
            ("l", 300, (84.0, 111.0)),
            ("r", 100, (104.0, 131.0)),
            ("ctr", 60, (42.0, 55.0)),
        ] {
            let found = one([x, 20, 300, 30], "none", align);
            assert_eq!(
                (found[0]["shape"].clone(), found[0]["text"].clone()),
                (json!("256.2"), json!(true)),
                "{found}"
            );
            assert_eq!(
                by(&found),
                if held { expected.0 } else { expected.1 },
                "{align} {found}"
            );
        }
        // a wrapped text's last line below the foot (405 pt), its box inside
        let below = one([20, 360, 200, 40], "square", "l");
        assert_eq!(below[0]["text"], json!(true), "{below}");
        // inside by 2 pt, and a box itself outside
        let inside = if held { 214 } else { 187 };
        assert_eq!(one([inside, 20, 300, 30], "none", "l"), json!([]));
        assert_eq!(
            one([-10, 20, 600, 30], "square", "l"),
            json!([{"shape": "256.2", "past": 10.0}])
        );
    }
}

/// Blank paragraphs and lines of spaces pass the edge unsaid; a drawn bullet or a field does not.
#[test]
fn blank_lines_past_the_edge_are_not_off_slide() {
    let (s, _) = opened("blank", true);
    let bullet = r#"<a:pPr marL="180000" indent="-180000"><a:buChar char="-"/></a:pPr>"#;
    let run = |text: &str| format!(r#"<a:r><a:rPr lang="en-US" sz="1400"/><a:t>{text}</a:t></a:r>"#);
    let p = |inner: &str| format!("<a:p>{inner}</a:p>");
    let (word, end) = (p(&run("Ferry")), p(r#"<a:endParaRPr lang="en-US" sz="1400"/>"#));
    let field = r#"<a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum"><a:rPr lang="en-US" sz="1400"/><a:t>1</a:t></a:fld>"#;
    // each: the paragraphs, the anchor of a box 20 pt high at the foot or the top, and whether reported
    for (paragraphs, anchor, reported) in [
        (format!("{word}{}", end.repeat(3)), "t", false),
        (format!("{}{word}", end.repeat(3)), "b", false),
        (format!("{word}{end}{}", p(&run("   "))), "t", false),
        (format!("{word}{end}{}", p(bullet)), "t", false),
        (format!("{word}{end}{}", p(&format!("{bullet}{}", run(" ")))), "t", true),
        (format!("{word}{end}{}", p(field)), "t", true),
        (format!("{word}{end}{word}"), "t", true),
        (format!("{word}{end}{word}"), "b", true),
    ] {
        let y = if anchor == "t" { 380 } else { 5 } * 12700;
        let shape = format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Text"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="254000" y="{y}"/><a:ext cx="2540000" cy="254000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr anchor="{anchor}" lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/>{paragraphs}</p:txBody></p:sp>"#
        );
        let id = s.open(slide(&shape), DocKind::Pptx, "deck.pptx").unwrap();
        let reply = check(&s, &id.to_string());
        let found = reply["data"]["off_slide"].as_array().map_or(0, Vec::len);
        assert_eq!(found, usize::from(reported), "{paragraphs} {reply}");
    }
}

/// The live view draws what `render` draws: the folder's cut by its family and weight.
#[test]
fn the_live_view_names_the_cut_render_draws() {
    let boxes: [Box; 2] = [
        ("Open Sans Medium", false, [20, 20, 680, 30]),
        ("Open Sans ExtraBold", true, [20, 60, 680, 30]),
    ];
    for (held, weights) in [(true, ["500", "800"]), (false, ["", "bold"])] {
        let (s, _) = opened(&format!("feed-{held}"), held);
        let id = s.open(deck(&boxes, "none"), DocKind::Pptx, "deck.pptx").unwrap();
        let fed = Value::Object(s.feed(&id, None, true, &CallContext::default()).unwrap().changes).to_string();
        for weight in weights {
            let attr = format!(r#"font-weight=\"{weight}\""#);
            assert_eq!(fed.contains(&attr), !weight.is_empty(), "{held} {attr}: {fed}");
        }
        assert!(fed.contains("'Open Sans Medium', 'Open Sans', sans-serif"), "{fed}");
    }
}

/// Bold in a cut that has no bold is drawn heavier, in PNG and in the live view, and as wide; in
/// a cut of class 600 or more it is drawn as the plain (decision bold-without-cut-2026-12-25).
#[test]
fn bold_in_a_cut_without_one_is_drawn_heavier() {
    let (s, faces) = opened("thickened", true);
    let ink = |face, bold| {
        let boxes: [Box; 1] = [(face, bold, [20, 20, 680, 30])];
        let id = s.open(deck(&boxes, "none"), DocKind::Pptx, "deck.pptx").unwrap();
        let ask = json!({"doc": id.to_string(), "slides": [1], "width": 1600});
        let result = s.call("render", ask, &CallContext::default());
        let picture = tiny_skia::Pixmap::decode_png(&result.app.files.first().unwrap().bytes).unwrap();
        let fed = Value::Object(s.feed(&id, None, true, &CallContext::default()).unwrap().changes).to_string();
        let dark: u64 = picture.pixels().iter().map(|p| u64::from(255 - p.red())).sum();
        (dark as f64, fed.contains("stroke-miterlimit"))
    };
    for (face, thickened) in [
        ("Open Sans Light", true),
        ("Open Sans Medium", true),
        ("Raleway Light", true),
        ("Open Sans SemiBold", false),
        ("Open Sans ExtraBold", false),
    ] {
        let ((plain, _), (bold, lined)) = (ink(face, false), ink(face, true));
        assert_eq!(lined, thickened, "{face}");
        assert_eq!(bold > plain * 1.15, thickened, "{face}: {plain} {bold}");
        // (a few letters stand an eighth of a point further on: bold is laid out 1.0013 times as wide)
        assert!(
            thickened || (bold - plain).abs() < plain / 100.0,
            "{face}: {plain} {bold}"
        );
        let (plain, bold) = (laid_out(&faces, face, false), laid_out(&faces, face, true));
        assert!((plain - bold).abs() < 1e-9, "{face}: {plain} {bold}");
    }
}

/// A slide of many unknown faces, and a substitute measured to the face's own widths: one line,
/// its names capped, the substitute not in it.
#[test]
fn stand_ins_are_said_in_one_line() {
    let faces = [
        "Calibri",
        "Nosuch A",
        "Nosuch B",
        "Lato Light",
        "Nosuch C",
        "Nosuch D",
        "Nosuch A",
    ];
    let boxes: Vec<Box> = faces
        .iter()
        .zip(0..)
        .map(|(f, n)| (*f, false, [20, 20 + 40 * n, 680, 30]))
        .collect();
    let (s, _) = opened("said", false);
    let doc = s
        .open(deck(&boxes, "none"), DocKind::Pptx, "deck.pptx")
        .unwrap()
        .to_string();
    let said = "faces not on this server: 'Nosuch A' (measured and drawn as Carlito), 'Nosuch B' (measured and \
                drawn as Carlito), 'Lato Light' (drawn as Lato), 'Nosuch C' (measured and drawn as Carlito), 1 more";
    for (tool, slides) in [("check", json!(null)), ("render", json!([1]))] {
        let reply = call(&s, tool, json!({"doc": doc, "slides": slides}));
        let warnings = reply["warnings"].as_array().unwrap_or_else(|| panic!("{reply}"));
        let lines: Vec<&Value> = warnings
            .iter()
            .filter(|w| w.to_string().contains("not on this server"))
            .collect();
        assert_eq!(lines, [&json!(said)], "{tool}");
    }
}

/// A render says once which faces its bold text is in have no bold; not one that has it, one as heavy
/// as a bold, or one not known.
#[test]
fn a_render_says_which_faces_have_no_bold() {
    let boxes: [Box; 6] = [
        ("Calibri Light", true, [20, 20, 680, 30]),
        ("Calibri Light", true, [20, 60, 680, 30]),
        ("Calibri", true, [20, 100, 680, 30]),
        ("Segoe UI Light", false, [20, 140, 680, 30]),
        ("Segoe UI Black", true, [20, 180, 680, 30]),
        ("Nosuch A", true, [20, 220, 680, 30]),
    ];
    let (s, _) = opened("no-bold", false);
    let doc = s
        .open(deck(&boxes, "none"), DocKind::Pptx, "deck.pptx")
        .unwrap()
        .to_string();
    let reply = call(&s, "render", json!({"doc": doc, "slides": [1]}));
    let warnings = reply["warnings"].as_array().unwrap_or_else(|| panic!("{reply}"));
    let lines: Vec<&Value> = warnings.iter().filter(|w| w.to_string().contains("no bold")).collect();
    let said = "'Calibri Light' has no bold: bold text in it is drawn in its own letters, a little thicker, as in \
                PowerPoint";
    assert_eq!(lines, [&json!(said)], "{reply}");
}
