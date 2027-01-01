//! A slide's, layout's or master's background set through `ppt_set_shape`, as PowerPoint
//! writes it (observation slide-background-powerpoint-2026-12-15), on a made-up deck: three
//! slides, the second with a picture background and the third a gradient, under a master
//! whose background is the theme's (`p:bgRef idx="1001"`, bg1).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::super::SetShapeEdit;
use crate::args::SetShape;
use crate::edit::{Content, DeckEdit, Working};
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, SeenIds};
use ooxml_tools::ToolArgs;
use serde_json::{json, Map, Value};
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../background.pptx");
const SLIDE2: &str = "ppt/slides/slide2.xml";
const SLIDE3: &str = "ppt/slides/slide3.xml";
const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";

/// The made-up deck with a second master (a copy of the first, with copies of its first two
/// layouts), slide 3 on it with Hide Background Graphics on, and layout 1 green: made by
/// `two_masters` of `crates/ooxml-oracle/powerpoint/probes/apply_to_all_probe.py` from
/// `background.pptx`.
const TWO_MASTERS: &[u8] = include_bytes!("../background-two-masters.pptx");

fn deck() -> (Deck, Package) {
    deck_of(DECK)
}

fn deck_of(data: &[u8]) -> (Deck, Package) {
    let package = Package::open(Arc::from(data), &Limits::default()).unwrap();
    (Deck::read(package.clone()).unwrap(), package)
}

/// The deck's first layout's key (`L…`) and part.
fn first_layout() -> (String, String) {
    let (deck, _) = deck();
    let (key, _) = crate::text::templates(&deck)
        .into_iter()
        .find(|(k, _)| k.starts_with('L'))
        .unwrap();
    let sheet = ooxml_slides::Sheet::parse(&key).unwrap();
    let part = deck.template(&sheet).unwrap().unwrap().part;
    (key, part)
}

/// `items` run: the reply and the parts written, or the refusal.
fn run_with(items: Value, image: bool) -> Result<(Value, Vec<(String, Content)>), ooxml_tools::ToolError> {
    run_on(DECK, items, image)
}

fn run_on(data: &[u8], items: Value, image: bool) -> Result<(Value, Vec<(String, Content)>), ooxml_tools::ToolError> {
    let (deck, package) = deck_of(data);
    let arguments = json!({"doc": "d1", "items": items});
    let (args, _) = SetShape::accept(arguments.clone(), Some("pptx")).unwrap();
    let images: Vec<Option<Arc<[u8]>>> = args
        .items
        .iter()
        .map(|_| image.then(|| Arc::from(&b"png"[..])))
        .collect();
    let map: Map<String, Value> = arguments.as_object().unwrap().clone();
    let mut working = Working::new(deck, SeenIds::opened(package), repo_office_tables());
    let targets = super::super::targets_of(&args.items, "ppt_set_shape", &map, &mut Vec::new()).unwrap();
    let edit = SetShapeEdit {
        items: &args.items,
        targets: &targets,
        judged: std::sync::Mutex::default(),
        pictures: ooxml_tools_pictures::PictureInputs {
            assets: None,
            kept: None,
            fonts: None,
        },
        images: &images,
        tool: "ppt_set_shape",
        arguments: &map,
        readable: None,
    };
    let out = edit.prepare(&mut working)?;
    Ok((out, working.finish(crate::recorder::still()).unwrap().parts))
}

fn run(items: Value) -> Result<(Value, Vec<(String, Content)>), ooxml_tools::ToolError> {
    run_with(items, false)
}

/// The `p:bg` of `part` as written (`""`: none).
fn bg(parts: &[(String, Content)], part: &str) -> String {
    let Some((_, Content::Tree(tree))) = parts.iter().find(|(p, _)| p == part) else {
        panic!(
            "{part} not written: {:?}",
            parts.iter().map(|(p, _)| p).collect::<Vec<_>>()
        );
    };
    let xml = String::from_utf8(tree.write()).unwrap();
    match (xml.find("<p:bg>"), xml.find("</p:bg>")) {
        (Some(start), Some(end)) => xml[start..end + "</p:bg>".len()].to_owned(),
        _ => String::new(),
    }
}

#[test]
fn a_theme_colour_replaces_a_picture_background_and_the_picture_goes() {
    let (out, parts) = run(json!([{"target": "257", "fill": "accent1"}])).unwrap();
    assert_eq!(out["changed"], json!(["257 background"]));
    assert_eq!(out["boxes"], json!({}));
    assert_eq!(
        bg(&parts, SLIDE2),
        r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#
    );
    // the picture's relationship and its media part are released, as PowerPoint drops them
    assert!(parts
        .iter()
        .any(|(p, c)| p == "ppt/media/image1.png" && matches!(c, Content::Removed)));
}

#[test]
fn none_on_a_slide_is_no_fill_and_s_prefixed_ids_are_slides() {
    let (out, parts) = run(json!([{"target": "s:258", "fill": "none"}])).unwrap();
    assert_eq!(out["changed"], json!(["258 background"]));
    assert_eq!(
        bg(&parts, SLIDE3),
        "<p:bg><p:bgPr><a:noFill/><a:effectLst/></p:bgPr></p:bg>"
    );
}

#[test]
fn inherit_follows_the_layout_again_and_again_is_a_no_op() {
    let (out, parts) = run(json!([{"target": "258", "fill": "inherit"}])).unwrap();
    assert_eq!(out["changed"], json!(["258 background"]));
    assert_eq!(bg(&parts, SLIDE3), "");
    let (out, parts) = run(json!([{"target": "256", "fill": "inherit"}])).unwrap();
    assert_eq!(out["changed"], json!([]));
    assert_eq!(
        out["warnings"],
        json!(["256's background is that already: nothing changed"])
    );
    assert!(parts.is_empty());
}

#[test]
fn a_gradient_and_a_layouts_colour() {
    let (layout, part) = first_layout();
    let (out, parts) = run(json!([
        {"target": "256", "gradient": {"stops": [{"position": 0, "color": "accent1"}, {"position": 100, "color": "bg1"}]}},
        {"target": layout, "fill": "#1F4E79"}
    ]))
    .unwrap();
    assert_eq!(
        out["changed"],
        json!(["256 background", format!("{layout} background")])
    );
    assert!(bg(&parts, "ppt/slides/slide1.xml").starts_with("<p:bg><p:bgPr><a:gradFill"));
    assert_eq!(
        bg(&parts, &part),
        r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="1F4E79"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#
    );
}

#[test]
fn a_masters_none_is_solid_bg1_with_a_note_and_its_inherit_the_themes() {
    let (deck, _) = deck();
    let master = crate::text::templates(&deck)
        .into_iter()
        .find(|(k, _)| k.starts_with('M'))
        .unwrap()
        .0;
    let (out, parts) = run(json!([{"target": master, "fill": "none"}])).unwrap();
    assert_eq!(
        bg(&parts, MASTER),
        r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#
    );
    assert!(out["warnings"][0]
        .as_str()
        .unwrap()
        .contains("solid bg1, as PowerPoint writes it"));
    let (out, parts) = run(json!([{"target": master, "fill": "inherit"}])).unwrap();
    assert!(parts.is_empty());
    assert_eq!(out["changed"], json!([]));
}

#[test]
fn a_backgrounds_other_fields_are_refused_with_the_call_without_them() {
    let error = run(json!([{"target": "257", "fill": "accent1", "x": 10, "name": "bg"}])).unwrap_err();
    assert_eq!(error.code().as_str(), "invalid_arguments");
    assert_eq!(error.field(), Some("items[0].x"));
    assert!(
        error.message().contains("takes fill or gradient only, not x, name"),
        "{}",
        error.message()
    );
    let call = error.way_out().unwrap().try_call().unwrap();
    assert_eq!(call.arguments["items"], json!([{"target": "257", "fill": "accent1"}]));
}

#[test]
fn a_background_needs_one_fill_and_no_picture() {
    let both = run(json!([{"target": "257", "fill": "accent1",
        "gradient": {"stops": [{"position": 0, "color": "accent1"}]}}]))
    .unwrap_err();
    assert_eq!(both.field(), Some("items[0].gradient"));
    let neither = run(json!([{"target": "257"}])).unwrap_err();
    assert!(
        neither.message().contains("give its background as fill"),
        "{}",
        neither.message()
    );
    let picture = run_with(json!([{"target": "257", "fill": "b2"}]), true).unwrap_err();
    assert_eq!(picture.field(), Some("items[0].fill"));
    assert!(picture.message().contains("picture background is not offered"));
    let colour = run(json!([{"target": "257", "fill": "not a colour"}])).unwrap_err();
    assert_eq!(colour.field(), Some("items[0].fill"));
}

#[test]
fn a_layout_the_deck_has_not_is_refused_with_those_it_has() {
    let error = run(json!([{"target": "L99", "fill": "accent1"}])).unwrap_err();
    assert_eq!(error.code().as_str(), "not_found");
    assert!(!error.way_out().unwrap().valid_options().is_empty());
}

#[test]
fn shapes_beside_a_background_are_changed_as_before() {
    let (out, _) = run(json!([{"target": "257", "fill": "FF0000"}, {"target": "256.2", "fill": "00FF00"}])).unwrap();
    assert_eq!(out["changed"], json!(["257 background", "256.2"]));
    assert!(out["boxes"].get("256.2").is_some());
}

#[test]
fn describe_gives_a_stated_background_as_written() {
    let (_, parts) = run(json!([{"target": "257", "fill": "accent1 lumMod=75%"}])).unwrap();
    let Some((_, Content::Tree(tree))) = parts.iter().find(|(p, _)| p == SLIDE2) else {
        panic!()
    };
    assert_eq!(
        crate::read::describe::stated_background(tree.root()).as_deref(),
        Some("accent1 lumMod=75%")
    );
    let (deck, package) = deck();
    let master = package.tree(MASTER).unwrap().unwrap();
    assert_eq!(
        crate::read::describe::stated_background(master.root()).as_deref(),
        Some("bg1")
    );
    let gradient = package.tree(SLIDE3).unwrap().unwrap();
    assert_eq!(
        crate::read::describe::stated_background(gradient.root()).as_deref(),
        Some("gradient")
    );
    let picture = package.tree(SLIDE2).unwrap().unwrap();
    assert_eq!(
        crate::read::describe::stated_background(picture.root()).as_deref(),
        Some("picture")
    );
    let plain = package.tree("ppt/slides/slide1.xml").unwrap().unwrap();
    assert_eq!(crate::read::describe::stated_background(plain.root()), None);
    drop(deck);
}

/// What each slide draws beneath its shapes after `items`: a solid colour as RRGGBB, else
/// the kind of fill.
fn drawn(items: Value) -> Vec<String> {
    let (deck, package) = deck();
    let arguments = json!({"doc": "d1", "items": items});
    let (args, _) = SetShape::accept(arguments.clone(), Some("pptx")).unwrap();
    let map: Map<String, Value> = arguments.as_object().unwrap().clone();
    let mut working = Working::new(deck, SeenIds::opened(package), repo_office_tables());
    let targets = super::super::targets_of(&args.items, "ppt_set_shape", &map, &mut Vec::new()).unwrap();
    let edit = SetShapeEdit {
        items: &args.items,
        targets: &targets,
        judged: std::sync::Mutex::default(),
        pictures: ooxml_tools_pictures::PictureInputs {
            assets: None,
            kept: None,
            fonts: None,
        },
        images: &[],
        tool: "ppt_set_shape",
        arguments: &map,
        readable: None,
    };
    edit.prepare(&mut working).unwrap();
    let now = working.deck_now().unwrap();
    now.slides()
        .iter()
        .map(|entry| {
            let slide = ooxml_slides_layout::resolve_slide(&now, repo_office(), entry)
                .unwrap()
                .unwrap();
            match slide.background.map(|p| p.fill) {
                Some(ooxml_drawingml::resolve::Resolved::Solid(c)) => {
                    format!("{:02X}{:02X}{:02X}", c.rgb[0], c.rgb[1], c.rgb[2])
                }
                Some(ooxml_drawingml::resolve::Resolved::None) => "none".to_owned(),
                Some(ooxml_drawingml::resolve::Resolved::Gradient(_)) => "gradient".to_owned(),
                Some(_) => "other".to_owned(),
                None => "unstated".to_owned(),
            }
        })
        .collect()
}

#[test]
fn the_view_draws_each_background_as_set() {
    let (deck, _) = deck();
    let master = crate::text::templates(&deck)
        .into_iter()
        .find(|(k, _)| k.starts_with('M'))
        .unwrap()
        .0;
    // a master's colour shows on the slide that follows it; a slide's own stays its own
    let after = drawn(json!([{"target": master, "fill": "FF0000"}, {"target": "257", "fill": "none"}]));
    assert_eq!(after, vec!["FF0000", "none", "gradient"]);
    // following the master again
    let after = drawn(json!([{"target": master, "fill": "00FF00"}, {"target": "258", "fill": "inherit"}]));
    assert_eq!(after, vec!["00FF00", "other", "00FF00"]);
}

/// Apply to All, as measured (observation slide-background-apply-all-powerpoint-2026-12-15).
mod all {
    use super::*;

    const MASTER2: &str = "ppt/slideMasters/slideMaster2.xml";
    const LAYOUT1: &str = "ppt/slideLayouts/slideLayout1.xml";

    fn masters(data: &[u8]) -> Vec<String> {
        let (deck, _) = deck_of(data);
        crate::text::templates(&deck)
            .into_iter()
            .filter(|(k, _)| k.starts_with('M'))
            .map(|(k, _)| k)
            .collect()
    }

    fn xml(parts: &[(String, Content)], part: &str) -> String {
        let Some((_, Content::Tree(tree))) = parts.iter().find(|(p, _)| p == part) else {
            panic!("{part} not written");
        };
        String::from_utf8(tree.write()).unwrap()
    }

    #[test]
    fn every_master_takes_the_fill_and_every_layout_and_slide_follows() {
        let master = masters(DECK).remove(0);
        let (out, parts) = run(json!([{"target": "all", "fill": "accent2"}])).unwrap();
        assert_eq!(
            bg(&parts, MASTER),
            r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="accent2"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#
        );
        assert_eq!(bg(&parts, SLIDE2), "");
        assert_eq!(bg(&parts, SLIDE3), "");
        assert_eq!(
            out["changed"],
            json!([format!("{master} background"), "257 background", "258 background"])
        );
        assert_eq!(out["warnings"], json!([]));
        // the picture the second slide's background was goes with it
        assert!(parts
            .iter()
            .any(|(p, c)| p == "ppt/media/image1.png" && matches!(c, Content::Removed)));
        let after = drawn(json!([{"target": "all", "fill": "FF0000"}]));
        assert_eq!(after, vec!["FF0000", "FF0000", "FF0000"]);
    }

    #[test]
    fn none_is_a_no_fill_on_the_master_without_a_note() {
        let (out, parts) = run(json!([{"target": "all", "fill": "none"}])).unwrap();
        assert_eq!(
            bg(&parts, MASTER),
            "<p:bg><p:bgPr><a:noFill/><a:effectLst/></p:bgPr></p:bg>"
        );
        assert_eq!(bg(&parts, SLIDE3), "");
        assert_eq!(out["warnings"], json!([]));
    }

    #[test]
    fn inherit_leaves_the_master_and_takes_every_own_background_away() {
        let (out, parts) = run(json!([{"target": "all", "fill": "inherit"}])).unwrap();
        assert_eq!(out["changed"], json!(["257 background", "258 background"]));
        assert!(parts.iter().all(|(p, _)| p != MASTER));
        assert_eq!(bg(&parts, SLIDE2), "");
        assert_eq!(bg(&parts, SLIDE3), "");
    }

    #[test]
    fn a_gradient_is_the_masters_as_stated() {
        let (_, parts) = run(json!([{"target": "ALL", "gradient": {"stops": [
            {"position": 0, "color": "accent1"}, {"position": 100, "color": "bg1"}]}}]))
        .unwrap();
        assert!(bg(&parts, MASTER).starts_with("<p:bg><p:bgPr><a:gradFill"));
        assert_eq!(bg(&parts, SLIDE3), "");
    }

    #[test]
    fn every_master_of_two_and_hide_background_graphics_kept() {
        let keys = masters(TWO_MASTERS);
        assert_eq!(keys.len(), 2);
        let (out, parts) = run_on(TWO_MASTERS, json!([{"target": "all", "fill": "FF0000"}]), false).unwrap();
        let red = r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#;
        assert_eq!(bg(&parts, MASTER), red);
        assert_eq!(bg(&parts, MASTER2), red);
        assert_eq!(bg(&parts, LAYOUT1), "");
        assert_eq!(bg(&parts, SLIDE3), "");
        // slide 3 hides its master's graphics still (main's p5-c1all ruling)
        assert!(xml(&parts, SLIDE3).contains(r#"showMasterSp="0""#));
        let changed = out["changed"].as_array().unwrap();
        for key in &keys {
            assert!(changed.contains(&json!(format!("{key} background"))), "{changed:?}");
        }
    }

    #[test]
    fn the_same_again_is_one_note() {
        let (out, _) = run(json!([
            {"target": "all", "fill": "FF0000"},
            {"target": "all", "fill": "FF0000"}
        ]))
        .unwrap();
        assert_eq!(
            out["warnings"],
            json!(["every background is that already (all): nothing changed"])
        );
    }

    #[test]
    fn other_fields_are_refused_as_for_one_sheet() {
        let refused = run(json!([{"target": "all", "fill": "FF0000", "x": 10}])).unwrap_err();
        assert_eq!(refused.field(), Some("items[0].x"));
    }
}
