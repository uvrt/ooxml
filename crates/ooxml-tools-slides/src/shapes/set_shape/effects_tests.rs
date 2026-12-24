//! A shadow, a soft edge and a gradient from the middle, through `ppt_set_shape`,
//! `ppt_add_shape` and `ppt_read_slides`: what they write, read back and say (decision
//! `shape-effects-2026-12-24`).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::args::{AddShape, ReadSlides};
use crate::recorder::Recorder;
use crate::shapes::add_shape::add_shape;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_tools::{Outcome, ToolArgs};
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("set_shape.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const THEME: &str = "ppt/theme/theme1.xml";
/// A theme's effect style with a glow and a shadow, both in the shape's own colour.
const STYLE: &str = concat!(
    r#"<a:effectStyle><a:effectLst><a:glow rad="101600"><a:schemeClr val="phClr"><a:alpha val="40000"/></a:schemeClr></a:glow>"#,
    r#"<a:outerShdw blurRad="63500" dist="50800" dir="2700000" algn="tl" rotWithShape="0"><a:schemeClr val="phClr">"#,
    r#"<a:shade val="50000"/><a:alpha val="60000"/></a:schemeClr></a:outerShdw></a:effectLst></a:effectStyle>"#
);
const GLOW: &str = r#"<a:glow rad="101600"><a:schemeClr val="accent2"><a:alpha val="40000"/></a:schemeClr></a:glow>"#;
const THEMES: &str = concat!(
    r#"<a:outerShdw blurRad="63500" dist="50800" dir="2700000" algn="tl" rotWithShape="0"><a:schemeClr val="accent2">"#,
    r#"<a:shade val="50000"/><a:alpha val="60000"/></a:schemeClr></a:outerShdw>"#
);

struct Never;
impl ooxml_base::Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn text_of(package: &Package, part: &str) -> String {
    String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
}

/// The deck, its rectangle (256.3) following the theme's third effect style in accent2.
fn styled() -> Package {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let theme = text_of(&package, THEME);
    let (last, end) = (
        theme.rfind("<a:effectStyle>").unwrap(),
        theme.find("</a:effectStyleLst>").unwrap(),
    );
    let theme = format!("{}{STYLE}{}", &theme[..last], &theme[end..]);
    let slide = text_of(&package, SLIDE);
    let (head, rest) = slide.split_at(slide.find(r#"name="Rectangle 2""#).unwrap());
    let (own, after) = rest.split_at(rest.find("</p:sp>").unwrap());
    let reference = own.find("<a:effectRef").unwrap();
    let close = own.find("</a:effectRef>").unwrap();
    let own = format!(
        r#"{}<a:effectRef idx="3"><a:schemeClr val="accent2"/>{}"#,
        &own[..reference],
        &own[close..]
    );
    package
        .with_bytes(THEME, Arc::from(theme.into_bytes()))
        .with_bytes(SLIDE, Arc::from(format!("{head}{own}{after}").into_bytes()))
}

/// The reply of a changing tool, and the package as it left it.
fn changed(package: &Package, tool: &str, items: Value) -> (Result<Value, ToolError>, Package) {
    let deck = Deck::read(package.clone()).unwrap();
    let recorder = Recorder::new(package.clone());
    let mut arguments = json!({"doc": "d1", "items": items});
    if tool == "ppt_add_shape" {
        arguments["slide"] = json!("s:256");
    }
    let given = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        editor: Some(&recorder),
        ..DeckCall::bare(&deck, tool, &given)
    };
    let (result, said) = if tool == "ppt_add_shape" {
        let (args, said) = AddShape::accept(arguments, Some("pptx")).unwrap();
        (add_shape(&args, &call), said)
    } else {
        let (args, said) = SetShape::accept(arguments, Some("pptx")).unwrap();
        (set_shape(&args, &call), said)
    };
    let mut after = package.clone();
    for (name, bytes) in recorder.parts() {
        if let Some(bytes) = bytes {
            after = after.with_bytes(&name, Arc::from(bytes));
        }
    }
    let reply = match result.outcome {
        Outcome::Done(done) => {
            let mut warnings = done.warnings.clone();
            warnings.extend(result.warnings.clone());
            Ok(
                json!({"changed": done.changed, "created": done.created, "unchanged": result.app.unchanged,
                "warnings": warnings, "read": format!("{said:?}")}),
            )
        }
        Outcome::Failed(error) => Err(error),
    };
    (reply, after)
}

/// The properties of the shape `name` on the slide, from its fill on.
fn properties(package: &Package, name: &str) -> String {
    let slide = text_of(package, SLIDE);
    let shape = &slide[slide.find(&format!("name=\"{name}\"")).unwrap()..];
    shape[..shape.find("</p:spPr>").unwrap()].to_owned()
}

fn effects(package: &Package, name: &str) -> String {
    let properties = properties(package, name);
    properties
        .find("<a:effectLst")
        .map_or_else(String::new, |at| properties[at..].to_owned())
}

/// The `geometry` entry of the shape at `address`.
fn read(package: &Package, address: &str) -> Value {
    let deck = Deck::read(package.clone()).unwrap();
    let arguments = json!({"doc": "d1", "detail": "geometry", "slides": [1]});
    let given = arguments.as_object().unwrap().clone();
    let call = DeckCall::bare(&deck, "ppt_read_slides", &given);
    let (args, _) = ReadSlides::accept(arguments, Some("pptx")).unwrap();
    let done = crate::read::read_slides::read_slides(&args, &call, &Never).unwrap();
    let data = serde_json::to_value(&done.data).unwrap();
    let entries = data.as_array().or_else(|| data["shapes"].as_array()).unwrap();
    entries.iter().find(|e| e["id"] == address).unwrap().clone()
}

fn set(package: &Package, item: Value) -> (Value, Package) {
    let (reply, after) = changed(package, "ppt_set_shape", json!([item]));
    (reply.unwrap(), after)
}

#[test]
fn a_shadow_and_a_soft_edge_are_written_read_back_and_taken_off() {
    let shadow = json!({"color": "000000 alpha=35%", "blur": 12, "distance": 4, "angle": 90});
    let (reply, after) = set(
        &styled(),
        json!({"targets": ["256.4", "256.11"], "shadow": shadow, "soft_edge": 2.5}),
    );
    assert_eq!(reply["changed"], json!(["256.4", "256.11"]));
    assert_eq!(reply["warnings"], json!([]));
    for name in ["Oval 3", "Rectangle 10"] {
        assert_eq!(
            effects(&after, name),
            concat!(
                r#"<a:effectLst><a:outerShdw blurRad="152400" dist="50800" dir="5400000" algn="ctr" rotWithShape="0">"#,
                r#"<a:srgbClr val="000000"><a:alpha val="35000"/></a:srgbClr></a:outerShdw><a:softEdge rad="31750"/></a:effectLst>"#
            )
        );
    }
    let entry = read(&after, "256.4");
    assert_eq!(
        entry["shadow"],
        json!({"color": "#000000 alpha=35%", "blur": 12.0, "distance": 4.0, "angle": 90.0})
    );
    assert_eq!(entry["soft_edge"], 2.5);
    assert_eq!(entry.get("effects_from"), None);
    // given back as read, nothing changes
    let (reply, same) = set(
        &after,
        json!({"targets": ["256.4"], "shadow": entry["shadow"], "soft_edge": entry["soft_edge"]}),
    );
    assert_eq!(reply["unchanged"], true);
    assert_eq!(text_of(&same, SLIDE), text_of(&after, SLIDE));
    let (_, off) = set(&after, json!({"targets": ["256.4"], "shadow": "none", "soft_edge": 0}));
    assert_eq!(effects(&off, "Oval 3"), "<a:effectLst/>");
    let entry = read(&off, "256.4");
    assert_eq!((entry.get("shadow"), entry.get("soft_edge")), (None, None));
}

#[test]
fn a_themes_effects_are_copied_before_the_first_change() {
    let deck = styled();
    let entry = read(&deck, "256.3");
    assert_eq!(entry["effects_from"], "theme");
    assert_eq!(entry["other_effects"], json!(["glow"]));
    assert_eq!(entry["shadow"]["blur"], 5.0);
    let (_, soft) = set(&deck, json!({"targets": ["256.3"], "soft_edge": 5}));
    assert_eq!(
        effects(&soft, "Rectangle 2"),
        format!(r#"<a:effectLst>{GLOW}{THEMES}<a:softEdge rad="63500"/></a:effectLst>"#)
    );
    let (_, own) = set(
        &deck,
        json!({"targets": ["256.3"], "shadow": {"color": "tx1 alpha=50%"}}),
    );
    let written = effects(&own, "Rectangle 2");
    assert!(written.starts_with(&format!(
        "<a:effectLst>{GLOW}<a:outerShdw blurRad=\"50800\" dist=\"38100\" dir=\"2700000\""
    )));
    // the theme's again, beside the glow the shape now states
    let (_, back) = set(&own, json!({"targets": ["256.3"], "shadow": "inherit"}));
    assert_eq!(
        effects(&back, "Rectangle 2"),
        format!("<a:effectLst>{GLOW}{THEMES}</a:effectLst>")
    );
    let (_, none) = set(&deck, json!({"targets": ["256.3"], "shadow": {"color": "none"}}));
    assert_eq!(
        effects(&none, "Rectangle 2"),
        format!("<a:effectLst>{GLOW}</a:effectLst>")
    );
    assert_eq!(read(&none, "256.3").get("shadow"), None);
}

#[test]
fn inherit_takes_off_a_list_that_holds_the_shadow_alone() {
    let (_, own) = set(&styled(), json!({"targets": ["256.4"], "shadow": {"color": "000000"}}));
    let (reply, back) = set(&own, json!({"targets": ["256.4"], "shadow": "inherit"}));
    assert_eq!(reply["changed"], json!(["256.4"]));
    assert_eq!(effects(&back, "Oval 3"), "");
}

#[test]
fn a_change_that_shows_nothing_new_is_none() {
    let deck = styled();
    for item in [
        json!({"targets": ["256.4"], "shadow": "none"}),
        json!({"targets": ["256.4"], "shadow": "inherit"}),
        json!({"targets": ["256.4"], "soft_edge": 0}),
        json!({"targets": ["256.3"], "shadow": "inherit"}),
    ] {
        let (reply, after) = set(&deck, item.clone());
        assert_eq!(reply["unchanged"], true, "{item}");
        assert_eq!(text_of(&after, SLIDE), text_of(&deck, SLIDE), "{item}");
    }
}

#[test]
fn an_empty_list_of_its_own_shows_none_of_the_themes() {
    let deck = styled();
    let slide = text_of(&deck, SLIDE);
    let at = slide.find(r#"name="Rectangle 2""#).unwrap();
    let end = at + slide[at..].find("</p:spPr>").unwrap();
    let slide = format!("{}<a:effectLst/>{}", &slide[..end], &slide[end..]);
    let deck = deck.with_bytes(SLIDE, Arc::from(slide.into_bytes()));
    let entry = read(&deck, "256.3");
    assert_eq!((entry.get("shadow"), entry.get("effects_from")), (None, None));
}

#[test]
fn other_effects_stay_and_an_effect_graph_is_refused() {
    let deck = styled();
    let with = |effects: &str| {
        let slide = text_of(&deck, SLIDE);
        let at = slide.find(r#"name="Oval 3""#).unwrap();
        let end = at + slide[at..].find("</p:spPr>").unwrap();
        let slide = format!("{}{effects}{}", &slide[..end], &slide[end..]);
        deck.with_bytes(SLIDE, Arc::from(slide.into_bytes()))
    };
    let inner = r#"<a:innerShdw blurRad="1"><a:srgbClr val="FF0000"/></a:innerShdw>"#;
    let reflection = r#"<a:reflection blurRad="6350"/>"#;
    let deck = with(&format!("<a:effectLst>{inner}{reflection}</a:effectLst>"));
    let (_, after) = set(
        &deck,
        json!({"targets": ["256.4"], "shadow": {"color": "accent1"}, "soft_edge": 1}),
    );
    let written = effects(&after, "Oval 3");
    assert!(
        written.starts_with(&format!("<a:effectLst>{inner}<a:outerShdw ")),
        "{written}"
    );
    assert!(
        written.ends_with(&format!(r#"{reflection}<a:softEdge rad="12700"/></a:effectLst>"#)),
        "{written}"
    );
    assert_eq!(
        read(&after, "256.4")["other_effects"],
        json!(["inner_shadow", "reflection"])
    );
    let graph = with("<a:effectDag/>");
    let (reply, _) = changed(
        &graph,
        "ppt_set_shape",
        json!([{"targets": ["256.4"], "shadow": "none"}]),
    );
    assert_eq!(reply.unwrap_err().code().as_str(), "refused");
}

#[test]
fn a_gradient_from_the_middle_keeps_its_opacity_and_says_an_angle_is_ignored() {
    let stops = json!([{"position": 0, "color": "accent1"}, {"position": 100, "color": "FFFFFF alpha=20%"}]);
    let radial = concat!(
        r#"<a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="accent1"/></a:gs><a:gs pos="100000">"#,
        r#"<a:srgbClr val="FFFFFF"><a:alpha val="20000"/></a:srgbClr></a:gs></a:gsLst><a:path path="circle">"#,
        r#"<a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill>"#
    );
    // `path` is taken for `kind`
    let item = json!({"targets": ["256.4"], "gradient": {"stops": stops, "path": "circle", "angle": 45}});
    let (reply, after) = set(&styled(), item);
    assert!(properties(&after, "Oval 3").contains(radial));
    assert!(reply["warnings"][0]
        .as_str()
        .unwrap()
        .starts_with("gradient.angle ignored"));
    let gradient = read(&after, "256.4")["gradient"].clone();
    assert_eq!(gradient["kind"], "circle");
    assert_eq!(
        gradient["stops"][1],
        json!({"position": 100.0, "color": "#FFFFFF alpha=20%"})
    );
    let (reply, _) = set(&after, json!({"targets": ["256.4"], "gradient": gradient}));
    assert_eq!(reply["unchanged"], true);
    let b = json!({"x": 40, "y": 160, "w": 200, "h": 60});
    let items = json!([{"preset": "rect", "box": b, "name": "Card", "gradient": {"stops": stops, "kind": "circle"},
        "shadow": {"color": "000000 alpha=30%", "blur": 10, "distance": 3, "angle": 90}, "soft_edge": 1}]);
    let (reply, added) = changed(&styled(), "ppt_add_shape", items);
    assert_eq!(reply.unwrap()["warnings"], json!([]));
    let written = properties(&added, "Card");
    assert!(written.contains(radial), "{written}");
    assert!(
        written.contains(r#"<a:outerShdw blurRad="127000" dist="38100" dir="5400000""#),
        "{written}"
    );
    assert!(
        written.ends_with(r#"<a:softEdge rad="12700"/></a:effectLst>"#),
        "{written}"
    );
}

#[test]
fn a_shadow_on_text_and_a_soft_edge_that_leaves_nothing_are_said() {
    let b = json!({"x": 40, "y": 160, "w": 200, "h": 60});
    let items = json!([{"preset": "textbox", "box": b, "text": "Words", "shadow": {"color": "000000"}},
        {"preset": "rect", "box": b, "soft_edge": 30}]);
    let (reply, _) = changed(&styled(), "ppt_add_shape", items);
    let reply = reply.unwrap();
    let warnings: Vec<&str> = reply["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("the shadow is its text's"));
    assert!(warnings[1].contains("leaves nothing of this shape"));
}

#[test]
fn a_table_and_a_fill_beside_a_gradient_are_refused_with_a_way_out() {
    let deck = styled();
    let (reply, _) = changed(
        &deck,
        "ppt_set_shape",
        json!([{"targets": ["256.22"], "shadow": {"color": "000000"}}]),
    );
    let error = reply.unwrap_err();
    assert_eq!(error.field(), Some("items[0].shadow"));
    let b = json!({"x": 40, "y": 160, "w": 200, "h": 60});
    let stops = json!([{"position": 0, "color": "accent1"}, {"position": 100, "color": "accent2"}]);
    let items = json!([{"preset": "rect", "box": b, "fill": "accent1", "gradient": {"stops": stops}}]);
    let error = changed(&deck, "ppt_add_shape", items).0.unwrap_err();
    assert_eq!(error.message(), "give fill or gradient, not both");
}

/// Calls made before `targets` was the only one shown mean what they meant.
#[test]
fn one_shape_is_still_named_by_target() {
    let deck = styled();
    let of = |item: Value| changed(&deck, "ppt_set_shape", json!([item])).0;
    for item in [
        json!({"target": "256.4", "h": 50}),
        json!({"targets": "256.4", "h": 50}),
        json!({"target": "256.4", "targets": ["256.4"], "h": 50}),
        json!({"target": "", "targets": ["256.4"], "h": 50}),
    ] {
        assert_eq!(of(item.clone()).unwrap()["changed"], json!(["256.4"]), "{item}");
    }
    let both = of(json!({"target": "256.3", "targets": ["256.4"], "h": 50})).unwrap_err();
    assert!(both.message().starts_with("give target or targets, not both"));
    let neither = of(json!({"h": 50})).unwrap_err();
    assert_eq!(neither.message(), "give targets, a list with at least one shape");
}

/// A slide's background takes a gradient from the middle, no shadow, and `describe` says it.
#[test]
fn a_background_takes_a_gradient_from_the_middle_and_no_shadow() {
    let stops = json!([{"position": 0, "color": "accent1"}, {"position": 100, "color": "bg1"}]);
    let (_, after) = set(
        &styled(),
        json!({"targets": ["256"], "gradient": {"stops": stops, "kind": "rect"}}),
    );
    let deck = Deck::read(after).unwrap();
    let given = Map::new();
    let call = DeckCall::bare(&deck, "describe", &given);
    let arguments = ooxml_tools_shared::Describe {
        doc: Some("d1".into()),
        max_tokens: None,
    };
    let done = crate::read::describe::describe(&arguments, &call, &Never).unwrap();
    let data = done.data.unwrap().into_value();
    assert_eq!(data["slides"][0]["background"], "gradient");
    assert_eq!(
        data["slides"][0]["background_gradient"],
        json!({"kind": "rect", "stops": [{"position": 0.0, "color": "accent1"}, {"position": 100.0, "color": "bg1"}]})
    );
    let shadow = json!([{"targets": ["256"], "shadow": {"color": "000000"}}]);
    let error = changed(&styled(), "ppt_set_shape", shadow).0.unwrap_err();
    assert!(
        error.message().contains("takes fill or gradient only, not shadow"),
        "{}",
        error.message()
    );
}

/// A picture, a line, a group and a shape in one take a shadow, each on its own properties; a
/// picture takes a soft edge too.
#[test]
fn pictures_lines_groups_and_their_members_take_a_shadow() {
    let frame = r#"<a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/>"#;
    let shape = |tag: &str, id: u32, kind: &str, middle: &str, geometry: &str| {
        format!(
            r#"<p:{tag}><p:nv{kind}Pr><p:cNvPr id="{id}" name="Made {id}"/><p:cNv{kind}Pr/><p:nvPr/></p:nv{kind}Pr>{middle}<p:spPr><a:xfrm>{frame}</a:xfrm><a:prstGeom prst="{geometry}"><a:avLst/></a:prstGeom></p:spPr></p:{tag}>"#
        )
    };
    let member = shape("sp", 94, "Sp", "", "rect");
    let children = frame.replace("a:off", "a:chOff").replace("a:ext", "a:chExt");
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="93" name="Made 93"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm>{frame}{children}</a:xfrm></p:grpSpPr>{member}</p:grpSp>"#
    );
    let fill = "<p:blipFill><a:blip/><a:stretch><a:fillRect/></a:stretch></p:blipFill>";
    let made = shape("pic", 91, "Pic", fill, "rect") + &shape("cxnSp", 92, "CxnSp", "", "line") + &group;
    let slide = text_of(&styled(), SLIDE).replace("</p:spTree>", &format!("{made}</p:spTree>"));
    let deck = styled().with_bytes(SLIDE, Arc::from(slide.into_bytes()));
    let shadow = json!({"color": "000000 alpha=18%", "blur": 10, "distance": 4, "angle": 90});
    let targets = ["256.91", "256.92", "256.93", "256.94"];
    let (reply, after) = set(&deck, json!({"targets": targets, "shadow": shadow}));
    assert_eq!(reply["changed"], json!(targets), "{reply:#}");
    let written = text_of(&after, SLIDE);
    assert_eq!(
        written
            .matches(r#"<a:srgbClr val="000000"><a:alpha val="18000"/>"#)
            .count(),
        4
    );
    for address in ["256.91", "256.92", "256.94"] {
        assert_eq!(
            read(&after, address)["shadow"]["color"],
            "#000000 alpha=18%",
            "{address}"
        );
    }
    let (_, after) = set(&after, json!({"targets": ["256.91"], "soft_edge": 6}));
    assert_eq!(read(&after, "256.91")["soft_edge"], 6.0);
}
