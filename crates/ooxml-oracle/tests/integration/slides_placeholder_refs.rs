//! A new slide's placeholders addressed in the batch that makes it (`$page/title`,
//! `$page/1`, `$page/Content Placeholder 2`, `$page.2`), and the asset catalogue searched
//! inside `read_batch` and `batch`: round 77. The deck is the frozen streams' own; the
//! catalogue and every text are made up.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session_of};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{HostSession, HostSettings};
use ooxml_session::assets::{AssetCatalogue, CatalogueError};
use ooxml_session_slides::SlidesFormat;
use ooxml_tools::assets::Asset;
use serde_json::{json, Value};
use std::sync::Arc;

/// Two slides: s:256 "Plan" (Title Only), s:257 "Detail" (Title and Content).
const DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/3676f2c8a42d12d8adf456ec9173a9b58e941c5b94831a9916fae35d2bf58edd.pptx"
);

/// A catalogue of one picture, `logo`, and one it lists but cannot read, `broken`.
#[derive(Debug)]
struct Brand;
impl AssetCatalogue for Brand {
    fn search(&self, query: &str, limit: usize) -> Vec<Asset> {
        let asset = |id: &str| Asset {
            id: id.to_owned(),
            name: "x".repeat(200),
            keywords: vec!["brand".into()],
        };
        match query {
            "many" => (0..limit).map(|n| asset(&format!("a{n}"))).collect(),
            _ => vec![asset(query)],
        }
    }
    fn get(&self, id: &str) -> Result<(Vec<u8>, String), CatalogueError> {
        match id {
            "logo" => {
                let png = include_bytes!("../../../ooxml-tools-slides/src/slides/draft-marker.png");
                Ok((png.to_vec(), "image/png".into()))
            }
            "broken" => Err(CatalogueError::Failed("unreadable".into())),
            _ => Err(CatalogueError::Missing),
        }
    }
}

fn session_limited(result_chars: usize) -> HostSession {
    let mut settings = HostSettings {
        assets: Some(Arc::new(Brand)),
        ..HostSettings::default()
    };
    settings.limits.result_chars = result_chars;
    let format = SlidesFormat {
        assets: true,
        ..SlidesFormat::new(repo_office_tables())
    };
    session_of(DECK, format, settings)
}

fn session() -> HostSession {
    session_limited(24_000)
}

fn op(tool: &str, mut arguments: Value) -> Value {
    if tool != "ppt_find_asset" {
        arguments["doc"] = json!("d1");
    }
    json!({"tool": tool, "arguments": arguments})
}

fn add(layout: &str) -> Value {
    op("ppt_add_slide", json!({"layout": layout, "ref": "page"}))
}

fn say(target: &str, text: &str) -> Value {
    op("ppt_set_text", json!({"items": [{"target": target, "text": text}]}))
}

/// The batch's ops' outcomes, whole: each shape changed or the refusal's message.
fn ran(s: &HostSession, ops: &[Value]) -> Vec<Value> {
    let reply = call(s, "batch", json!({"ops": ops, "detail": "full"}));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    reply["data"]["ops"].as_array().unwrap().clone()
}

/// The outline of the slides, for what is where.
fn outline(s: &HostSession) -> String {
    let read = call(s, "ppt_read_slides", json!({"doc": "d1", "detail": "outline"}));
    read["data"].as_str().unwrap().to_owned()
}

#[test]
fn a_new_slides_placeholders_are_filled_in_the_batch_that_makes_it() {
    let s = session();
    let ops = ran(
        &s,
        &[
            add("Two Content"),
            say("$page/title", "Three regions"),
            say("$page/1", "Left"),
            say("$page/content placeholder 3", "Right"),
            say("$page.2", "Four regions"),
            op(
                "ppt_format_text",
                json!({"items": [{"target": "$page/title/p0", "bold": true}]}),
            ),
            op(
                "ppt_set_shape",
                json!({"items": [{"target": "$page/2", "alt_text": "Right side"}]}),
            ),
        ],
    );
    assert!(ops.iter().all(|o| o.get("error").is_none()), "{ops:#?}");
    let page = outline(&s);
    let at = |text: &str| page.find(text).unwrap_or_else(|| panic!("{text}: {page}"));
    assert!(
        at("# **Four regions**") < at("Left") && at("Left") < at("Right"),
        "{page}"
    );
    // one step, and the refs hold after it, alone too
    let alone = call(
        &s,
        "ppt_set_text",
        json!({"doc": "d1", "items": [{"target": "$page/title", "text": "Five"}]}),
    );
    assert_eq!(alone["changed"], json!(["258.2"]), "{alone:#}");
    let by_id = call(&s, "find_text", json!({"doc": "d1", "text": "Left"}));
    assert_eq!(by_id["ok"], json!(true), "{by_id:#}");
}

#[test]
fn a_repeated_type_is_told_apart_by_the_idx_and_name_the_reply_gives() {
    let s = session();
    let ops = ran(
        &s,
        &[add("Two Content"), say("$page/content", "x"), say("$page/body", "x")],
    );
    let listed = ops[0]["data"]["placeholders"].as_array().unwrap();
    assert!(
        listed[0].get("idx").is_none(),
        "a title is named by its type: {listed:#?}"
    );
    let named: Vec<(&Value, &Value)> = listed[1..].iter().map(|p| (&p["idx"], &p["name"])).collect();
    assert_eq!(
        named,
        [
            (&json!(1), &json!("Content Placeholder 2")),
            (&json!(2), &json!("Content Placeholder 3"))
        ]
    );
    for refused in &ops[1..] {
        let error = &refused["error"];
        assert_eq!(error["code"], json!("not_found"), "{error:#}");
        assert!(error["message"].as_str().unwrap().contains("s:258/1"), "{error:#}");
        assert_eq!(error["valid_options"], json!(["258.2", "258.3", "258.4"]), "{error:#}");
    }
    // what the layouts in describe say is what the address needs
    let describe = call(&s, "describe", json!({"doc": "d1"}));
    let text = describe["data"].to_string();
    assert!(
        text.contains("\"type\":\"title\"") && text.contains("\"idx\":2"),
        "{text}"
    );
}

#[test]
fn a_word_is_a_type_then_an_idx_then_a_name() {
    let s = session();
    // the second content placeholder named as an idx, then as a type, that another has
    for (name, word, expected) in [
        ("1", "$page/1", "258.3"),
        ("Title", "$page/title", "258.2"),
        ("Q3", "$page/q3", "258.4"),
        ("7", "$page/7", "258.4"),
    ] {
        let s = session();
        let ops = ran(
            &s,
            &[
                add("Two Content"),
                op("ppt_set_shape", json!({"items": [{"target": "$page/2", "name": name}]})),
                say(word, "Found"),
            ],
        );
        let changed = call(&s, "find_text", json!({"doc": "d1", "text": "Found"}));
        assert!(
            changed["data"].to_string().contains(expected),
            "{name} {word}: {ops:#?} {changed:#}"
        );
    }
    let none = call(
        &s,
        "ppt_set_text",
        json!({"doc": "d1", "items": [{"target": "s:256/body", "text": "x"}]}),
    );
    assert_eq!(none["error"]["field"], json!("items[0].target"), "{none:#}");
    assert_eq!(none["error"]["valid_options"], json!(["256.2"]), "{none:#}");
}

#[test]
fn a_filled_or_removed_placeholder_and_a_slides_notes_are_read_as_they_stand() {
    let s = session();
    let picture = |asset: &str| op("ppt_add_picture", json!({"target": "$page/pic", "asset": asset}));
    let ops = ran(
        &s,
        &[
            add("Picture with Caption"),
            picture("broken"),
            picture("logo"),
            // the picture is in the placeholder: the same address is it
            op(
                "ppt_set_shape",
                json!({"items": [{"target": "$page/pic", "alt_text": "The logo"}]}),
            ),
            say("$page/notes", "Say it"),
            op("ppt_arrange", json!({"action": "delete", "targets": ["$page/body"]})),
            say("$page/body", "gone"),
        ],
    );
    let failed: Vec<bool> = ops.iter().map(|o| o.get("error").is_some()).collect();
    assert_eq!(failed, [false, true, false, false, false, false, true], "{ops:#?}");
    assert_eq!(ops[6]["error"]["valid_options"], json!(["258.2", "258.3"]), "{ops:#?}");
}

#[test]
fn a_duplicate_and_an_import_are_named_and_undo_takes_the_batch_back() {
    let s = session();
    s.open(Arc::from(DECK), ooxml_session::DocKind::Pptx, "other.pptx")
        .unwrap();
    let before = outline(&s);
    let ops = ran(
        &s,
        &[
            op(
                "ppt_manage_slides",
                json!({"action": "duplicate", "slide": "s:257", "ref": "copy"}),
            ),
            say("$copy/title", "Copied"),
            op(
                "ppt_manage_slides",
                json!({"action": "import", "source_doc": "d2", "slide": "s:257", "ref": "brought"}),
            ),
            say("$brought/title", "Brought"),
        ],
    );
    assert!(ops.iter().all(|o| o.get("error").is_none()), "{ops:#?}");
    let after = outline(&s);
    assert!(after.contains("# Copied") && after.contains("# Brought"), "{after}");
    call(&s, "undo", json!({"doc": "d1"}));
    assert_eq!(outline(&s), before);
    // an atomic batch whose placeholder is none changes nothing
    let refused = call(
        &s,
        "batch",
        json!({"atomic": true, "ops": [add("Title Only"), say("$page/body", "x")]}),
    );
    assert_eq!(refused["ok"], json!(false), "{refused:#}");
    assert_eq!(outline(&s), before);
}

#[test]
fn the_asset_catalogue_is_searched_in_a_read_batch_and_a_batch_as_alone() {
    let s = session();
    let find = |query: &str, limit: i64| op("ppt_find_asset", json!({"query": query, "limit": limit}));
    let alone = call(&s, "ppt_find_asset", json!({"query": "logo", "limit": 1}));
    assert_eq!(alone["ok"], json!(true), "{alone:#}");
    let ops = json!([
        find("logo", 1),
        op("describe", json!({})),
        op("ppt_find_asset", json!({}))
    ]);
    let read = call(&s, "read_batch", json!({"ops": ops}));
    let answers = &read["data"]["ops"];
    assert_eq!(answers[0]["data"], alone["data"], "{read:#}");
    assert_eq!(answers[1]["doc"], json!("d1"));
    // (since round 80 the tool itself refuses it, neither query nor queries given: its own field)
    assert_eq!(answers[2]["error"]["field"], json!("query"), "{read:#}");
    assert_eq!(answers[2]["error"]["try_call"]["fill"], json!(["queries"]), "{read:#}");
    // before the change it places, and after the last one; atomic too
    let place = op("ppt_add_picture", json!({"slide": "s:256", "asset": "logo"}));
    for atomic in [false, true] {
        let ops = json!([find("logo", 1), place, find("logo", 1)]);
        let reply = call(&s, "batch", json!({"ops": ops, "atomic": atomic}));
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
        assert!(reply["data"].get("failed").is_none(), "{reply:#}");
        for at in [0, 2] {
            assert_eq!(reply["data"]["ops"][at]["data"], alone["data"], "{reply:#}");
        }
    }
}

/// Round 80: several searches in one call, in a batch as alone, and an id found placed by it.
#[test]
fn several_searches_in_one_call_are_answered_in_a_batch_as_alone() {
    let s = session();
    let search = op("ppt_find_asset", json!({"queries": ["logo", "globe"], "limit": 1}));
    let alone = call(&s, "ppt_find_asset", search["arguments"].clone());
    let searches = &alone["data"]["searches"];
    assert_eq!(searches[0]["query"], json!("logo"), "{alone:#}");
    assert_eq!(searches[1]["assets"][0]["id"], json!("globe"));
    let read = call(&s, "read_batch", json!({"ops": [search]}));
    assert_eq!(read["data"]["ops"][0]["data"], alone["data"], "{read:#}");
    let found = &searches[0]["assets"][0]["id"];
    let place = op("ppt_add_picture", json!({"slide": "s:256", "asset": found}));
    let done = ran(&s, &[search, place]);
    assert_eq!(done[0]["data"], alone["data"]);
    assert!(done[1].get("error").is_none(), "{done:#?}");
    // one query as a text is a list of one; both spellings at once is refused with the call
    let one = call(&s, "ppt_find_asset", json!({"queries": "logo"}));
    assert_eq!(one["data"]["searches"][0]["query"], json!("logo"), "{one:#}");
    let both = call(&s, "ppt_find_asset", json!({"query": "logo", "queries": ["globe"]}));
    let way = &both["error"]["try_call"];
    assert_eq!(way["arguments"], json!({"queries": ["logo", "globe"]}), "{both:#}");
    assert_eq!(call(&s, "ppt_find_asset", way["arguments"].clone())["ok"], json!(true));
}

#[test]
fn a_call_that_names_no_document_is_answered_or_told_how_to_ask() {
    let s = session();
    let none = json!({"tool": "describe", "arguments": {}});
    let read = call(&s, "read_batch", json!({"ops": [none]}));
    assert!(read["data"]["ops"][0].get("error").is_none(), "{read:#}");
    let ops = ran(&s, &[none.clone(), say("s:256.2", "Plans"), none]);
    let error = &ops[0]["error"];
    assert_eq!(
        (&error["code"], &error["field"]),
        (&json!("invalid_arguments"), &json!("arguments.doc")),
        "{error:#}"
    );
    assert!(error["message"].as_str().unwrap().contains("give doc"), "{error:#}");
    assert!(ops[2].get("error").is_none(), "{ops:#?}");
}

#[test]
fn a_search_in_a_read_batch_keeps_to_one_reply() {
    let s = session_limited(2_000);
    let ops = json!([op("ppt_find_asset", json!({"query": "many", "limit": 50}))]);
    let read = call(&s, "read_batch", json!({"ops": ops}));
    let answer = &read["data"]["ops"][0];
    assert!(answer.get("error").is_none(), "{read:#}");
    assert!(answer.to_string().chars().count() < 2_500, "{read:#}");
}
