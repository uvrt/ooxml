use super::*;
use crate::args::{AddPicture, AddSvg};
use ooxml_tools::ToolArgs;
use serde_json::json;

fn export(assets: bool) -> Value {
    let mut spec = AddPicture::spec();
    picture_with_assets(&mut spec, assets);
    spec.export(Some(&["pptx"]))
}

fn golden(name: &str) -> Value {
    let path = format!("{}/tests/golden/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_picture_tool_is_pptx_agents_with_and_without_a_catalogue() {
    assert_eq!(export(false), golden("ppt_add_picture"));
    assert_eq!(export(true), golden("ppt_add_picture.assets"));
}

#[test]
fn an_svgs_pictures_are_assets_where_there_is_a_catalogue() {
    let export = |assets: bool| {
        let mut spec = AddSvg::spec();
        svg_with_assets(&mut spec, assets);
        spec.export(Some(&["pptx"]))
    };
    assert_eq!(export(false), golden("ppt_add_svg"));
    assert_eq!(export(true), golden("ppt_add_svg.assets"));
}

#[test]
fn a_reply_that_resolves_needs_resolve() {
    let mut arguments = Map::new();
    arguments.insert("action".into(), json!("reply"));
    arguments.insert("items".into(), json!([{"resolve": true}]));
    assert_eq!(comment_role(&arguments), Some(RESOLVE));
    arguments.insert("items".into(), json!([{"resolve": false}]));
    assert_eq!(comment_role(&arguments), None);
}

#[test]
fn measuring_and_listing_only_read() {
    let mut arguments = Map::new();
    assert!(!measuring(&arguments));
    arguments.insert("measure".into(), json!(true));
    assert!(measuring(&arguments));
    arguments.insert("action".into(), json!("list"));
    assert!(listing_comments(&arguments));
    assert!(!reading_chart(&arguments));
}

/// Only `add` takes how a new chart is drawn, so a reader of charts is not sent it.
#[test]
fn how_a_new_chart_is_drawn_is_adds_alone() {
    let facts = host_facts().into_iter().find(|(name, _)| name == "edit_chart");
    let fields = facts.map(|(_, facts)| facts.action_fields).unwrap_or_default();
    for name in ["orientation", "connector"] {
        assert!(
            fields.iter().any(|(f, actions)| f == name && *actions == ["add"]),
            "{name}"
        );
    }
}
