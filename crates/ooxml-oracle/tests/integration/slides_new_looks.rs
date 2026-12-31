//! What each tool makes in a deck whose theme defines how new shapes look (decision
//! new-looks-2026-12-31; made-up definitions): shapes, paths, text boxes, tiles and drafted
//! text boxes, lines and connectors, on the slides of either master; what a call states goes
//! over it piece by piece, and the box it states stays; an icon's tile and a drawing keep their
//! own look. What PowerPoint makes of a definition is compared in `ooxml_slides::new_look`.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_tiles::{host, ok, part, TWO_MASTERS};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use serde_json::{json, Value};
use std::sync::Arc;

/// White with an accent 2 line of 2 pt dashes, a shadow, 3 pt in, at the top, bold, left.
const SHAPE: &str = concat!(
    r#"<a:spDef><a:spPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln w="25400"><a:solidFill><a:schemeClr val="accent2"/></a:solidFill>"#,
    r#"<a:prstDash val="dash"/></a:ln><a:effectLst><a:outerShdw blurRad="50800"><a:srgbClr val="112233"/></a:outerShdw></a:effectLst></a:spPr>"#,
    r#"<a:bodyPr wrap="none" lIns="38100" anchor="t"><a:spAutoFit/></a:bodyPr><a:lstStyle><a:defPPr algn="l"><a:defRPr sz="1300" b="1"><a:solidFill>"#,
    r#"<a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:defPPr></a:lstStyle></a:spDef>"#
);
const LINE: &str = r#"<a:lnDef><a:spPr><a:ln w="38100"><a:prstDash val="dot"/><a:tailEnd type="triangle"/></a:ln></a:spPr><a:bodyPr/><a:lstStyle/></a:lnDef>"#;
const TEXT_BOX: &str = r#"<a:txDef><a:spPr><a:solidFill><a:schemeClr val="accent4"/></a:solidFill></a:spPr><a:bodyPr wrap="none" lIns="0"><a:spAutoFit/></a:bodyPr><a:lstStyle><a:defPPr><a:spcBef><a:spcPts val="300"/></a:spcBef><a:defRPr sz="1100" i="1"/></a:defPPr></a:lstStyle></a:txDef>"#;

/// The two-master deck, its themes with these definitions.
fn deck(first: &str, second: &str) -> Vec<u8> {
    let mut package = Package::open(Arc::from(TWO_MASTERS), &Limits::default()).unwrap();
    for (theme, stated) in [("ppt/theme/theme1.xml", first), ("ppt/theme/theme2.xml", second)] {
        let text = String::from_utf8(package.read(theme).unwrap().unwrap().to_vec()).unwrap();
        let (head, rest) = text.split_once("<a:objectDefaults").unwrap();
        let tail = &rest[rest.find("<a:extraClrSchemeLst").unwrap()..];
        let text = format!("{head}<a:objectDefaults>{stated}</a:objectDefaults>{tail}");
        package = package.with_bytes(theme, Arc::from(text.into_bytes()));
    }
    package.save().unwrap()
}

fn all() -> String {
    [SHAPE, LINE, TEXT_BOX].concat()
}

/// `item` made on the slide `n` by `ppt_add_shape`: its XML.
fn made(s: &HostSession, n: usize, mut item: Value) -> String {
    if item.get("path").is_none() {
        item["box"] = json!({"x": 40, "y": 300, "w": 200, "h": 60});
    }
    let slide = slide(s, n);
    let reply = ok(
        s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": slide, "items": [item]}),
    );
    last(s, n, reply["created"][0].as_str().unwrap())
}

fn slide(s: &HostSession, n: usize) -> String {
    let reply = ok(s, "describe", json!({"doc": "d1"}));
    reply["data"]["slides"][n - 1]["id"].as_str().unwrap().to_owned()
}

/// The shape or connector `address` on the slide `n` (its part's number).
fn last(s: &HostSession, n: usize, address: &str) -> String {
    let xml = part(s, &format!("slides/slide{n}.xml"));
    let id = format!(r#"<p:cNvPr id="{}""#, address.split_once('.').unwrap().1);
    let at = xml.find(&id).unwrap();
    let from = xml[..at].rfind("<p:nv").unwrap();
    let ends = ["</p:sp>", "</p:cxnSp>"].map(|end| xml[at..].find(end));
    xml[from..at + ends.into_iter().flatten().min().unwrap()].to_owned()
}

#[track_caller]
fn has(xml: &str, wanted: &[&str], not: &[&str]) {
    for piece in wanted {
        assert!(xml.contains(piece), "{piece} is not in {xml}");
    }
    for piece in not {
        assert!(!xml.contains(piece), "{piece} is in {xml}");
    }
}

const WHITE: &str = r#"<a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln w="25400"><a:solidFill><a:schemeClr val="accent2"/></a:solidFill><a:prstDash val="dash"/></a:ln><a:effectLst>"#;
const DOTS: &str = r#"<a:ln w="38100"><a:prstDash val="dot"/><a:tailEnd type="triangle"/></a:ln>"#;

#[test]
fn every_tool_begins_with_the_look_of_its_slides_theme() {
    let s = host(&deck(&all(), ""), 2);
    for item in [
        json!({"preset": "rect", "text": "One\nTwo"}),
        json!({"path": "M 60 200 L 200 200 L 200 280 Z", "text": "One\nTwo"}),
    ] {
        let shape = made(&s, 1, item);
        let frame = r#"<a:bodyPr rtlCol="0" anchor="t" lIns="38100"/>"#;
        has(&shape, &[WHITE, frame], &["<p:style>"]);
        let run = r#" sz="1300" b="1"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:rPr><a:t>"#;
        assert_eq!(shape.matches(run).count(), 2, "{shape}");
        assert_eq!(shape.matches(r#"<a:pPr algn="l"/>"#).count(), 2, "{shape}");
    }
    let boxed = made(&s, 1, json!({"preset": "textbox", "text": "One"}));
    has(
        &boxed,
        &[
            r#"</a:prstGeom><a:solidFill><a:schemeClr val="accent4"/></a:solidFill></p:spPr>"#,
            r#"<a:bodyPr vert="horz" wrap="square" rtlCol="0" lIns="0"><a:noAutofit/></a:bodyPr>"#,
            r#"<a:spcPts val="300"/>"#,
            r#" sz="1100" i="1"/><a:t>One"#,
        ],
        &["<a:noFill/>"],
    );
    for item in [
        json!({"preset": "other", "preset_name": "arc"}),
        json!({"preset": "line"}),
        json!({"path": "M 60 200 L 200 200 L 200 280"}),
    ] {
        has(&made(&s, 1, item), &[DOTS], &["<p:style>"]);
    }
    let ends = json!([{"kind": "straight", "from": {"x": 10, "y": 10}, "to": {"x": 90, "y": 90}}]);
    let reply = ok(
        &s,
        "ppt_add_connector",
        json!({"doc": "d1", "slide": slide(&s, 1), "items": ends}),
    );
    let line = last(&s, 1, reply["created"][0].as_str().unwrap());
    has(&line, &[DOTS], &["<p:style>"]);
    let grid = json!({"columns": 2, "gap": 4, "box": {"x": 40, "y": 100, "w": 640, "h": 200}});
    let tiles = json!({"doc": "d1", "slide": slide(&s, 1), "from": "d:areas", "text": "{name}", "grid": grid});
    let reply = ok(&s, "ppt_tiles", tiles);
    let tile = last(&s, 1, reply["created"][1].as_str().unwrap());
    has(&tile, &[WHITE, r#" b="1""#, "Area 2"], &["<p:style>"]);
    // on the other master's slide: its theme defines nothing
    let plain = made(&s, 3, json!({"preset": "rect", "text": "One"}));
    has(
        &plain,
        &["<p:style>", r#"<a:bodyPr rtlCol="0" anchor="ctr"/>"#],
        &["<a:ln ", r#" b="1""#],
    );
}

#[test]
fn a_drafted_text_box_has_it_under_its_own_format() {
    let s = host(&deck(&all(), ""), 2);
    let markdown = "<!-- layout: Title Only -->\n\n# Depots\n\nFirst **bold** words\n\nSecond";
    ok(&s, "ppt_draft_slides", json!({"doc": "d1", "markdown": markdown}));
    let xml = part(&s, "slides/slide4.xml");
    let from = xml.find(r#"txBox="1""#).unwrap_or_else(|| panic!("{xml}"));
    let boxed = &xml[from..from + xml[from..].find("</p:sp>").unwrap()];
    has(
        boxed,
        &[r#"<a:schemeClr val="accent4"/>"#, "<a:spAutoFit/>", r#"wrap="square""#],
        &["<a:noFill/>", r#"wrap="none""#],
    );
    let runs = boxed.matches("<a:t>").count();
    assert!(runs >= 3, "{boxed}");
    assert_eq!(boxed.matches(r#" i="1""#).count(), runs, "{boxed}");
}

#[test]
fn what_a_call_states_goes_over_it_piece_by_piece() {
    let s = host(&deck(&all(), ""), 2);
    let filled = made(&s, 1, json!({"preset": "rect", "text": "One", "fill": "accent3"}));
    let accent3 = r#"</a:prstGeom><a:solidFill><a:schemeClr val="accent3"/></a:solidFill><a:ln w="25400">"#;
    has(
        &filled,
        &[accent3, "<a:outerShdw", r#"<a:schemeClr val="tx1"/>"#],
        &["FFFFFF"],
    );
    let lined = made(&s, 1, json!({"preset": "rect", "line": {"color": "accent5"}}));
    let accent5 =
        r#"<a:ln w="25400"><a:solidFill><a:schemeClr val="accent5"/></a:solidFill><a:prstDash val="dash"/></a:ln>"#;
    has(&lined, &["FFFFFF", accent5], &["accent2"]);
    let run = json!([{"runs": [{"text": "Own", "size": 20, "bold": false}, {"text": "not"}]}]);
    let framed = made(
        &s,
        1,
        json!({"preset": "rect", "paragraphs": run, "frame": {"anchor": "bottom"}}),
    );
    has(
        &framed,
        &[
            r#"anchor="b""#,
            r#"lIns="38100""#,
            r#" sz="2000" b="0">"#,
            r#" sz="1300" b="1">"#,
        ],
        &[],
    );
}

#[test]
fn a_drawing_and_an_icons_tile_keep_their_own() {
    let s = host(&deck(&all(), ""), 2);
    let markup = "<svg viewBox='0 0 960 540'><rect x='40' y='40' width='90' height='50' fill='#336699'/></svg>";
    ok(
        &s,
        "ppt_add_svg",
        json!({"doc": "d1", "slide": slide(&s, 1), "svg": markup}),
    );
    let xml = part(&s, "slides/slide1.xml");
    let shape = &xml[xml.rfind("<p:sp>").unwrap()..];
    has(shape, &["336699", "<p:style>"], &["outerShdw", "<a:prstDash"]);
    let icon = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M4 12h16'/></svg>";
    s.add_blob(Arc::from(icon.as_bytes()), "icon.svg", Some("image/svg+xml"))
        .unwrap();
    let item = json!({"image": "b1", "box": {"x": 300, "y": 300, "w": 40, "h": 40}, "tile": {"fill": "accent3"}});
    ok(
        &s,
        "ppt_add_picture",
        json!({"doc": "d1", "slide": slide(&s, 1), "items": [item]}),
    );
    let xml = part(&s, "slides/slide1.xml");
    let tile = &xml[xml.rfind("<p:sp>").unwrap()..];
    has(tile, &["accent3"], &["outerShdw", "<a:prstDash", "336699"]);
}

/// A template may define a line nobody sees; the call that relies on it hears so.
#[test]
fn a_default_line_that_is_not_drawn_is_told() {
    let reference = |name: &str| format!(r#"<a:{name} idx="0"><a:schemeClr val="accent1"/></a:{name}>"#);
    let style = ["lnRef", "fillRef", "effectRef"].map(reference).concat();
    let font = r#"<a:fontRef idx="minor"><a:schemeClr val="tx1"/></a:fontRef>"#;
    let line = format!("<a:lnDef><a:spPr/><a:bodyPr/><a:lstStyle/><a:style>{style}{font}</a:style></a:lnDef>");
    let s = host(&deck(&line, ""), 2);
    let told = |tool: &str, item: Value| {
        let reply = ok(&s, tool, json!({"doc": "d1", "slide": slide(&s, 1), "items": [item]}));
        let warnings = reply["warnings"].as_array().cloned().unwrap_or_default();
        warnings
            .iter()
            .filter(|w| w.as_str().unwrap().contains("default line is not drawn"))
            .count()
    };
    let connector =
        |line: Value| json!({"kind": "straight", "from": {"x": 40, "y": 40}, "to": {"x": 90, "y": 80}, "line": line});
    assert_eq!(told("ppt_add_connector", connector(Value::Null)), 1);
    assert_eq!(told("ppt_add_connector", connector(json!({"width": 2}))), 1);
    assert_eq!(told("ppt_add_connector", connector(json!({"color": "accent2"}))), 0);
    let path = "M 300 40 L 400 40 L 400 90";
    assert_eq!(told("ppt_add_shape", json!({"path": path})), 1);
    assert_eq!(told("ppt_add_shape", json!({"path": path, "fill": "accent2"})), 0);
    assert_eq!(told("ppt_add_shape", json!({"path": format!("{path} Z")})), 0);
}

/// A definition's picture is the slide's own from then on, whatever becomes of the theme's.
#[test]
fn a_definitions_picture_is_related_from_the_slide() {
    let picture = r#"<a:spDef><a:spPr><a:blipFill xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><a:blip r:embed="rId7"/><a:stretch/></a:blipFill></a:spPr><a:bodyPr/><a:lstStyle/></a:spDef>"#;
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId7" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/></Relationships>"#;
    let package = Package::open(Arc::from(deck(picture, "")), &Limits::default()).unwrap();
    let related = package.with_bytes("ppt/theme/_rels/theme1.xml.rels", Arc::from(rels.as_bytes()));
    let s = host(&related.save().unwrap(), 2);
    let shape = made(&s, 1, json!({"preset": "rect"}));
    let id = shape.split_once(r#"r:embed=""#).unwrap().1.split_once('"').unwrap().0;
    let saved = s.save(&ooxml_session::DocId::parse("d1").unwrap()).unwrap();
    let package = Package::open(Arc::from(saved.data.as_slice()), &Limits::default()).unwrap();
    let held = package.relationships("ppt/slides/slide1.xml").unwrap();
    let image = held.iter().find(|r| r.id == id).unwrap();
    assert!(image.target.contains("image1.png"), "{image:?}");
}
