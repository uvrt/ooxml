//! A shape that is there given one of the deck's looks (production round 89): `look` in an item of
//! `ppt_set_shape`, over what the shape has and under what the call states, with the record by which it
//! follows the look from then on; `none`; and `flip`, which gave it its room in the definition.

use crate::common::{call_as, dot, session};
use ooxml_opc::{Limits, Package};
use ooxml_session::{CallContext, DocId, DocKind, Session};
use ooxml_slides::looks::Worn;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::ShapeIndex;
use ooxml_tools::blobs::{Blob, BlobList};
use serde_json::{json, Value};
use std::sync::Arc;

/// Three slides, two masters, each with a theme of its own.
const DECK: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const CARD: &str = "fill bg1; line #DDE5DF 0.75; corner 6; text tx1 14";
const ICON: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M2 2h20v20z'/></svg>";
const STYLE: &str = r#"<p:style><a:lnRef idx="2"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#;
const TEXT: &str = r#"<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1100"/><a:t>Berths let this week</a:t></a:r><a:r><a:rPr lang="en-US" sz="2400" b="1"/><a:t>12</a:t></a:r></a:p></p:txBody>"#;
const PLACED: &str = r#"<a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="1270000"/></a:xfrm>"#;

/// A shape as a person draws one: `geometry`, what `properties` it states and `rest` after them.
fn drawn(id: u32, geometry: &str, properties: &str, rest: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{PLACED}<a:prstGeom prst="{geometry}"><a:avLst/></a:prstGeom>{properties}</p:spPr>{rest}</p:sp>"#
    )
}

fn rect(id: u32) -> String {
    drawn(id, "rect", "", &[STYLE, TEXT].concat())
}

struct Open {
    s: Session,
    doc: String,
}

impl Open {
    /// The deck with the look `card`, `shapes` on its first slide.
    fn with(shapes: &str) -> Open {
        let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
        let slide = String::from_utf8(package.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
        let slide = slide.replace("</p:spTree>", &format!("{shapes}</p:spTree>"));
        let bytes = package.with_bytes(SLIDE, Arc::from(slide.into_bytes())).save().unwrap();
        let s = session();
        let doc = s
            .open(Arc::from(bytes), DocKind::Pptx, "deck.pptx")
            .unwrap()
            .to_string();
        let open = Open { s, doc };
        open.look("card", CARD);
        open
    }

    fn reply(&self, tool: &str, mut arguments: Value) -> Value {
        arguments["doc"] = json!(self.doc);
        let mut blobs = dot().0.clone();
        blobs.push(Blob {
            handle: "b2".into(),
            name: "bolt.svg".into(),
            mime: "image/svg+xml".into(),
            data: Arc::from(ICON.as_bytes()),
        });
        let images = CallContext {
            blobs: Some(Arc::new(BlobList(blobs))),
            ..CallContext::default()
        };
        call_as(&self.s, tool, arguments, &images)
    }

    #[track_caller]
    fn call(&self, tool: &str, arguments: Value) -> Value {
        let reply = self.reply(tool, arguments);
        assert_eq!(reply["ok"], json!(true), "{reply}");
        reply
    }

    #[track_caller]
    fn look(&self, name: &str, look: &str) -> Value {
        self.call("ppt_set_theme", json!({"looks": [{"name": name, "look": look}]}))
    }

    #[track_caller]
    fn set(&self, item: Value) -> Value {
        self.call("ppt_set_shape", json!({"items": [item]}))
    }

    fn refused(&self, item: Value) -> Value {
        let reply = self.reply("ppt_set_shape", json!({"items": [item]}));
        assert_eq!(reply["ok"], json!(false), "{reply}");
        reply["error"].clone()
    }

    fn part(&self, part: &str) -> String {
        let saved = self.s.save(&DocId::parse(&self.doc).unwrap()).unwrap();
        let package = Package::open(Arc::from(saved), &Limits::default()).unwrap();
        String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
    }

    /// The shape `local` of the first slide as saved, and its record.
    #[track_caller]
    fn shape(&self, local: &str) -> (String, Option<Worn>) {
        let tree = ooxml_xml::parse(self.part(SLIDE).as_bytes(), &ooxml_xml::Limits::default()).unwrap();
        let index = ShapeIndex::of_part(tree.root());
        let shape = shape_at(tree.root(), &index.find(local).unwrap().path).unwrap();
        (String::from_utf8(shape.write()).unwrap(), Worn::of(shape))
    }

    #[track_caller]
    fn worn(&self, local: &str) -> Worn {
        self.shape(local).1.expect("a record of a look")
    }
}

#[track_caller]
fn has(xml: &str, parts: &[&str]) {
    for part in parts {
        assert!(xml.contains(part), "{part} is not in {xml}");
    }
}

const WHITE: &str = r#"<a:solidFill><a:schemeClr val="bg1"/></a:solidFill><a:ln w="9525">"#;
const SIX: &str = r#"prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 6000"/>"#;

#[test]
fn a_drawn_rectangle_takes_the_look_whole_and_follows_it_from_then_on() {
    let open = Open::with(&rect(140));
    let reply = open.set(json!({"targets": ["256.140"], "look": "card"}));
    assert_eq!(reply["data"]["looks"], json!({"card": 1}), "{reply}");
    let (xml, worn) = open.shape("140");
    has(
        &xml,
        &[SIX, WHITE, r#"<a:lvl1pPr><a:defRPr sz="1400">"#, "Berths let this week"],
    );
    // the size of most of the text gave way, the large bold number stays
    assert!(!xml.contains(r#"sz="1100""#), "{xml}");
    has(&xml, &[r#"sz="2400" b="1""#]);
    let worn = worn.unwrap();
    assert_eq!(
        (worn.look.as_str(), worn.gave.as_str(), worn.own.as_str()),
        ("card", CARD, "")
    );
    let reply = open.look("card", "fill accent2; corner 12");
    assert_eq!(reply["ok"], json!(true));
    has(
        &open.shape("140").0,
        &[
            "fmla=\"val 12000\"",
            r#"<a:schemeClr val="accent2"/></a:solidFill><a:ln w="9525">"#,
        ],
    );
}

#[test]
fn what_the_call_states_goes_over_the_look_and_its_size_sets_the_corner() {
    let open = Open::with(&rect(140));
    let item = json!({"targets": ["256.140"], "look": "card", "fill": "accent3", "line": {"width": 2}, "h": 50});
    open.set(item.clone());
    let (xml, worn) = open.shape("140");
    has(
        &xml,
        &[
            "fmla=\"val 12000\"",
            r#"<a:schemeClr val="accent3"/></a:solidFill><a:ln w="25400"><a:solidFill><a:srgbClr val="DDE5DF"/>"#,
        ],
    );
    assert_eq!(worn.unwrap().own, "fill line");
    let reply = open.set(item);
    assert_eq!(reply["data"].get("looks"), None, "{reply}");
    assert!(
        reply["summary"].as_str().unwrap().starts_with("Nothing changed"),
        "{reply}"
    );
}

#[test]
fn what_the_look_does_not_say_stays_and_a_look_that_says_it_later_leaves_it() {
    let shadow = r#"<a:effectLst><a:outerShdw blurRad="50800" dist="12700" dir="5400000"><a:srgbClr val="112233"/></a:outerShdw></a:effectLst>"#;
    let open = Open::with(&[drawn(140, "rect", shadow, &[STYLE, TEXT].concat()), rect(141)].concat());
    open.set(json!({"targets": ["256.140", "256.141"], "look": "card"}));
    has(&open.shape("140").0, &[shadow]);
    open.look("card", "shadow #000000 blur 9 distance 2 angle 90");
    has(&open.shape("140").0, &[shadow]);
    has(&open.shape("141").0, &[r#"blurRad="114300""#]);
}

#[test]
fn the_same_look_again_heals_and_another_takes_its_place() {
    let open = Open::with(&[rect(140), rect(141)].concat());
    let both = json!(["256.140", "256.141"]);
    open.look("band", "fill accent2; shadow #000000 blur 9 distance 2 angle 90");
    open.set(json!({"targets": both, "look": "card"}));
    open.set(json!({"targets": ["256.140"], "fill": "C00000", "preset": "rect"}));
    let reply = open.set(json!({"targets": both, "look": "card"}));
    assert_eq!(reply["data"]["looks"], json!({"card": 1}), "{reply}");
    let unnumbered = |local: &str| {
        let (quoted, name) = (format!("\"{local}\""), format!("Shape {local}"));
        open.shape(local).0.replace(&quoted, "").replace(&name, "")
    };
    assert_eq!(unnumbered("140"), unnumbered("141"));
    // what `card` gave and `band` does not say: the template's default again
    open.set(json!({"targets": ["256.140"], "look": "band"}));
    let (xml, worn) = open.shape("140");
    has(
        &xml,
        &[r#"prst="rect""#, r#"<a:schemeClr val="accent2"/>"#, "outerShdw"],
    );
    assert!(!xml.contains("DDE5DF") && !xml.contains(r#"sz="1400""#), "{xml}");
    assert_eq!(worn.unwrap().look, "band");
}

#[test]
fn none_takes_the_record_and_leaves_the_formatting_and_undo_is_one_step() {
    let open = Open::with(&[rect(140), rect(141)].concat());
    let drawn = open.part(SLIDE);
    let theme = open.part("ppt/theme/theme1.xml");
    let both = json!(["256.140", "256.141"]);
    open.set(json!({"targets": both, "look": "card"}));
    // the template's default for new shapes is not touched
    assert_eq!(open.part("ppt/theme/theme1.xml"), theme);
    let reply = open.set(json!({"targets": both, "look": "none"}));
    assert_eq!(reply["data"]["looks"], json!({"none": 2}), "{reply}");
    let (xml, worn) = open.shape("140");
    assert_eq!(worn, None);
    has(&xml, &[SIX, WHITE]);
    let again = open.set(json!({"targets": both, "look": "none"}));
    assert!(
        again["summary"].as_str().unwrap().starts_with("Nothing changed"),
        "{again}"
    );
    open.look("card", "fill accent2");
    has(&open.shape("140").0, &[WHITE]);
    for _ in 0..3 {
        open.call("undo", json!({}));
    }
    assert_eq!(open.part(SLIDE), drawn);
}

#[test]
fn lines_take_the_line_ellipses_no_corner_and_a_text_box_all_with_one_warning() {
    let line = r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="142" name="Line"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="0"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom><a:ln><a:tailEnd type="triangle"/></a:ln></p:spPr></p:cxnSp>"#;
    let box_ = rect(143)
        .replace("<p:cNvSpPr/>", r#"<p:cNvSpPr txBox="1"/>"#)
        .replace(STYLE, "");
    // (one without a text has the look's for what is typed in it)
    let bare = drawn(144, "ellipse", "", "");
    let open = Open::with(&[&drawn(140, "ellipse", "", TEXT), line, &box_, &bare].concat());
    let targets = json!(["256.140", "256.142", "256.143", "256.144"]);
    let reply = open.set(json!({"targets": targets, "look": "card"}));
    assert_eq!(
        reply["warnings"],
        json!(["256.140, 256.144: only a rectangle takes the corner of a look"])
    );
    assert_eq!(reply["data"]["looks"], json!({"card": 4}));
    let (xml, worn) = open.shape("142");
    has(
        &xml,
        &[r#"<a:ln w="9525"><a:solidFill><a:srgbClr val="DDE5DF"/></a:solidFill><a:tailEnd"#],
    );
    assert_eq!(worn.unwrap().gave, "line #DDE5DF 0.75");
    has(&open.shape("143").0, &[SIX, WHITE]);
    has(&open.shape("144").0, &["<p:txBody>", r#"sz="1400""#]);
}

#[test]
fn a_placeholder_has_its_layouts_under_the_look_and_a_corner_where_it_has_a_place() {
    let title = |id: u32, frame: &str| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr>{frame}</p:spPr>{TEXT}</p:sp>"#
        )
    };
    let open = Open::with(&[title(140, ""), title(141, PLACED)].concat());
    let reply = open.set(json!({"targets": ["256.140", "256.141"], "look": "card"}));
    let warnings = reply["warnings"].as_array().unwrap();
    assert!(
        warnings.len() == 1 && warnings[0].as_str().unwrap().starts_with("256.140: a placeholder"),
        "{reply}"
    );
    assert!(!open.shape("140").0.contains("prstGeom"));
    has(&open.shape("141").0, &[SIX, WHITE]);
    assert_eq!(open.worn("141").of, Worn::PLACEHOLDER);
    // a piece the look says no longer: the layout's again, and not a new shape's
    open.look("card", "fill inherit");
    let (xml, _) = open.shape("141");
    assert!(!xml.contains("bg1") && !xml.contains("accent1"), "{xml}");
    let before = open.shape("141").0;
    open.set(json!({"targets": ["256.141"], "look": "none"}));
    let (xml, worn) = open.shape("141");
    assert_eq!(worn, None);
    let formatted = |xml: &str| xml[xml.find("<p:spPr").unwrap()..].to_owned();
    assert_eq!(formatted(&xml), formatted(&before));
}

#[test]
fn a_kind_of_record_not_known_here_is_left_alone() {
    let open = Open::with(&rect(140));
    open.set(json!({"targets": ["256.140"], "look": "card"}));
    let slide = open
        .part(SLIDE)
        .replace(r#"gave="fill bg1"#, r#"of="caption" gave="fill bg1"#);
    let shape = slide[slide.find("<p:sp><p:nvSpPr><p:cNvPr id=\"140\"").unwrap()..]
        .split_once("</p:spTree>")
        .unwrap()
        .0;
    let open = Open::with(shape);
    let before = open.shape("140").0;
    open.look("card", "fill accent2");
    assert_eq!(open.shape("140").0, before);
}

#[test]
fn a_group_is_told_by_its_shapes_and_a_table_and_a_background_refused() {
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="150" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="2540000"/><a:chOff x="1270000" y="1270000"/><a:chExt cx="2540000" cy="1270000"/></a:xfrm></p:grpSpPr>{}{}</p:grpSp>"#,
        rect(151),
        rect(152)
    );
    let open = Open::with(&[group, rect(140)].concat());
    let error = open.refused(json!({"targets": ["256.140", "256.150"], "look": "card"}));
    assert_eq!(error["field"], "items[0].look", "{error}");
    let way_out = error.to_string();
    has(&way_out, &[r#""targets":["256.140","256.151","256.152"]"#]);
    // shown twice as large as it says: six points are half of what they would be
    open.set(json!({"targets": ["256.151"], "look": "card"}));
    has(&open.shape("151").0, &["fmla=\"val 3000\""]);
    let table = open.call(
        "ppt_add_table",
        json!({"slide": "s:256", "data": [["Berth", "Boat"], ["4", "Heron"]]}),
    );
    let error = open.refused(json!({"targets": [table["created"][0]], "look": "card"}));
    has(&error.to_string(), &["set_style"]);
    let chart = open.call(
        "edit_chart",
        json!({"target": "s:256", "action": "add", "chart_type": "column", "box": {"x": 10, "y": 10, "w": 200, "h": 150}, "categories": ["Q1", "Q2"],
               "data": [{"name": "Berths", "values": [3, 4]}]}),
    );
    let chart = chart["created"][0].as_str().unwrap().to_owned();
    let error = open.refused(json!({"targets": [chart], "look": "card"})).to_string();
    has(&error, &["takes no look", "edit_chart"]);
    assert!(!error.contains("able"), "{error}");
    let diagram = PLACED.replace("a:xfrm", "p:xfrm");
    let diagram = format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="140" name="Diagram"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>{diagram}<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"/></a:graphic></p:graphicFrame>"#
    );
    let error = Open::with(&diagram).refused(json!({"targets": ["256.140"], "look": "card"}));
    let error = error.to_string();
    has(&error, &["takes no look"]);
    assert!(!error.contains("able") && !error.contains("chart"), "{error}");
    let error = open.refused(json!({"targets": ["256"], "look": "card"}));
    has(&error.to_string(), &["not look"]);
    let error = open.refused(json!({"targets": ["256.140"], "look": "crad"}));
    has(&error.to_string(), &["no look 'crad'", "card"]);
}

#[test]
fn an_icon_takes_its_colour_and_size_and_a_tile_with_its_icon_both() {
    let open = Open::with("");
    open.look("tile", "fill accent2; corner 4; icon bg1 20 tile 30");
    let at = |x: f64| json!({"x": x, "y": 100, "w": 60, "h": 60});
    let plain = json!({"slide": "s:256", "items": [{"image": "b2", "box": at(100.0)}, {"image": "b2", "box": at(300.0), "tile": {"fill": "accent1"}}]});
    let made = open.call("ppt_add_picture", plain);
    let made: Vec<&str> = made["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one.as_str().unwrap())
        .collect();
    let reply = open.set(json!({"targets": made, "look": "tile"}));
    assert_eq!(reply["data"]["looks"], json!({"tile": 2}), "{reply}");
    let alone = made[0].split_once('.').unwrap().1;
    let warnings = reply["warnings"].to_string();
    has(
        &warnings,
        &[&format!("[\"{}: an icon that is there gets no tile", made[0])],
    );
    has(&open.shape(alone).0, &[r#"cx="254000" cy="254000""#]);
    assert_eq!(open.worn(alone).gave, "icon bg1 20");
    let group = open.shape(made[1].split_once('.').unwrap().1).0;
    has(
        &group,
        &[
            r#"cx="381000" cy="381000""#,
            r#"cx="254000" cy="254000""#,
            r#"<a:schemeClr val="accent2"/>"#,
        ],
    );
    // the same again is nothing, and a changed look reaches them
    let again = open.set(json!({"targets": made, "look": "tile"}));
    assert!(
        again["summary"].as_str().unwrap().starts_with("Nothing changed"),
        "{again}"
    );
    open.look("tile", "icon 24");
    has(&open.shape(alone).0, &[r#"cx="304800" cy="304800""#]);
    open.set(json!({"targets": [made[1]], "look": "none"}));
    assert!(!open
        .shape(made[1].split_once('.').unwrap().1)
        .0
        .contains("urn:uvrt:pptx-agent:looks"));
}

#[test]
fn a_drawings_shape_and_text_stay_what_their_record_says() {
    let open = Open::with("");
    open.look("band", "fill accent2; line none; text bg1 18");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540"><g look="card"><rect id="a" x="100" y="100" width="200" height="100"/><circle id="c" cx="120" cy="120" r="5" fill="red"/><text x="110" y="150">Open berths</text></g></svg>"#;
    open.call("ppt_add_svg", json!({"slide": "s:256", "svg": svg}));
    let slide = ooxml_xml::parse(open.part(SLIDE).as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let index = ShapeIndex::of_part(slide.root());
    let records = index.shapes().iter().filter_map(|one| {
        let worn = Worn::of(shape_at(slide.root(), &one.path)?)?;
        Some((one.local.clone(), worn.of))
    });
    let records: Vec<(String, String)> = records.collect();
    let targets: Vec<String> = records.iter().map(|(local, _)| format!("256.{local}")).collect();
    assert!(!records.is_empty());
    open.set(json!({"targets": targets, "look": "band"}));
    for (local, of) in records {
        let (xml, worn) = open.shape(&local);
        let worn = worn.unwrap();
        assert_eq!((worn.look.as_str(), &worn.of), ("band", &of));
        has(&xml, &[r#"sz="1800""#]);
        assert_eq!(
            xml.contains(r#"<a:schemeClr val="accent2"/>"#),
            of == Worn::DRAWN,
            "{xml}"
        );
    }
}

#[test]
fn flip_says_both_directions_and_the_old_two_one_each() {
    let open = Open::with(&rect(140));
    let flips = |item: Value| {
        let mut item = item;
        item["targets"] = json!(["256.140"]);
        let reply = open.set(item);
        let xml = open.shape("140").0;
        let on = |name: &str| xml.contains(&format!("{name}=\"1\""));
        (
            on("flipH"),
            on("flipV"),
            reply["changed"].as_array().map_or(0, Vec::len),
        )
    };
    assert_eq!(flips(json!({"flip": "none"})), (false, false, 0));
    assert_eq!(flips(json!({"flip": "vertical"})), (false, true, 1));
    assert_eq!(flips(json!({"flip_h": true})), (true, true, 1));
    assert_eq!(flips(json!({"flip": "horizontal"})), (true, false, 1));
    assert_eq!(flips(json!({"flip_h": false, "flip_v": false})), (false, false, 1));
    assert_eq!(flips(json!({"flip": "both"})), (true, true, 1));
    let error = open.refused(json!({"targets": ["256.140"], "flip": "none", "flip_h": true}));
    assert_eq!(error["field"], "items[0].flip", "{error}");
    assert!(!error["options"].to_string().contains("flip_h\":"), "{error}");
}
