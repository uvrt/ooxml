#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

//! A target found again on the version a prepare runs on (the CF audit): each tool called on
//! the deck as the call read it, its edit prepared on the version another writer left
//! meanwhile -- a slide, layout or frame taken out, the list shortened, a colour map changed
//! -- is refused as where the call read it so, with no id drawn, or works on what is there now.

use crate::args::{
    AddSlide, AddTable, DraftSlides, EditMaster, FollowSample, FormatText, ManageSlides, SetText, SetTheme,
};
use crate::call::DeckCall;
use crate::recorder::Recorder;
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, Seen};
use ooxml_tools::{Outcome, ToolArgs, ToolError, ToolResult};
use ooxml_tools_chart::EditChart;
use ooxml_tools_shared::EditSmartArt;
use serde_json::{json, Value};
use std::sync::Arc;

/// test_golden's pilot-retrospective.pptx: four slides (256-259, 258 with notes) on the
/// default Office layouts.
const DECK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/ea2c5453e264914b79f4286ed5bd13b1e8426687424b16ff42f75b438b19b03f.pptx"
);
/// test_touched's plan.pptx (three slides).
const PLAN: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);
/// test_chart_cases' smartart.pptx: a three-node list (256.3) and a two-level list (257.3).
const SMARTART: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/e1258408478858ac17395b476a206a3b81bc83a2f77531076c4e5cd3a9009fe5.pptx"
);

fn opened(bytes: &'static [u8]) -> Package {
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

/// What a call did: its reply (or refusal), the package as it left it, the ids it drew.
struct Called {
    reply: Result<Value, ToolError>,
    after: Package,
    drawn: Seen,
}

/// `tool` called with `arguments` on `read` (the deck as the call read it), its edit prepared
/// on `now` (the version another writer left meanwhile).
fn on_later(read: &Package, now: &Package, tool: &str, arguments: &Value) -> Called {
    let deck = Deck::read(read.clone()).unwrap();
    let recorder = Recorder::new(now.clone());
    let given = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        editor: Some(&recorder),
        ..DeckCall::bare(&deck, tool, &given)
    };
    let result = handled(tool, arguments, &call);
    let reply = match result.outcome {
        Outcome::Done(done) => Ok(json!({"created": done.created, "data": done.data})),
        Outcome::Failed(error) => Err(error),
    };
    let mut after = now.clone();
    if reply.is_ok() {
        for (name, bytes) in recorder.parts() {
            after = match bytes {
                Some(bytes) => after.with_bytes(&name, Arc::from(bytes)),
                None => after.without(&name).unwrap(),
            };
        }
    }
    Called {
        reply,
        after,
        drawn: recorder.drawn(),
    }
}

/// `tool` called on `package` as it is: the package it left (it must succeed).
fn step(package: &Package, tool: &str, arguments: &Value) -> Package {
    let called = on_later(package, package, tool, arguments);
    assert!(called.reply.is_ok(), "{tool} {arguments}: {:?}", called.reply.err());
    called.after
}

fn handled(tool: &str, arguments: &Value, call: &DeckCall<'_>) -> ToolResult {
    fn with<A: ToolArgs>(arguments: &Value, run: impl FnOnce(&A) -> ToolResult) -> ToolResult {
        let (args, _) = A::accept(arguments.clone(), Some("pptx")).unwrap();
        run(&args)
    }
    match tool {
        "ppt_add_slide" => with(arguments, |a: &AddSlide| crate::slides::add_slide(a, call)),
        "ppt_manage_slides" => with(arguments, |a: &ManageSlides| crate::slides::manage_slides(a, call)),
        "ppt_draft_slides" => with(arguments, |a: &DraftSlides| crate::slides::draft_slides(a, call)),
        "ppt_edit_master" => with(arguments, |a: &EditMaster| crate::slides::edit_master(a, call)),
        "ppt_set_theme" => with(arguments, |a: &SetTheme| crate::slides::set_theme(a, call)),
        "ppt_follow_sample" => with(arguments, |a: &FollowSample| {
            crate::slides::follow_sample::follow_sample(a, call)
        }),
        "ppt_add_table" => with(arguments, |a: &AddTable| crate::tables::add_table(a, call)),
        "ppt_set_text" => with(arguments, |a: &SetText| crate::text::set_text(a, call)),
        "ppt_format_text" => with(arguments, |a: &FormatText| {
            crate::text::format_text::format_text(a, call)
        }),
        "edit_chart" => with(arguments, |a: &EditChart| crate::charts::edit_chart(a, call)),
        "edit_smartart" => with(arguments, |a: &EditSmartArt| crate::smartart::edit_smartart(a, call)),
        other => panic!("no tool {other}"),
    }
}

/// `package` with the slide `slide` deleted, as another writer deletes it.
fn without_slide(package: &Package, slide: &str) -> Package {
    step(
        package,
        "ppt_manage_slides",
        &json!({"doc": "d1", "action": "delete", "slide": slide}),
    )
}

/// `package` with the layout `name` deleted, as another writer deletes it (its slides moved
/// to Blank).
fn without_layout(package: &Package, name: &str) -> Package {
    let (key, blank) = (layout_key(package, name), layout_key(package, "Blank"));
    step(
        package,
        "ppt_edit_master",
        &json!({"doc": "d1", "action": "delete_layout", "target": key, "reassign_to": blank}),
    )
}

fn layout_key(package: &Package, name: &str) -> String {
    let deck = Deck::read(package.clone()).unwrap();
    let layouts = deck.layouts().unwrap();
    layouts.iter().find(|l| l.name == name).unwrap().key.to_string()
}

/// The call refused with `code` at `field`, no id drawn.
fn refused(called: &Called, code: &str, field: &str, case: &str) {
    let error = called.reply.as_ref().expect_err(case);
    assert_eq!(error.code().as_str(), code, "{case}: {}", error.message());
    assert_eq!(error.field(), Some(field), "{case}: {}", error.message());
    assert_eq!(called.drawn, Seen::default(), "{case}: an id drawn before the refusal");
}

#[test]
fn a_slide_another_writer_took_out_is_refused_with_nothing_drawn() {
    let read = opened(DECK);
    let now = without_slide(&read, "s:257");
    let table = json!({"doc": "d1", "slide": "s:257", "rows": 2, "columns": 2,
                       "box": {"x": 40, "y": 160, "w": 400, "h": 90}});
    let cases = [
        ("ppt_add_table", table, "slide"),
        (
            "ppt_manage_slides",
            json!({"doc": "d1", "action": "set_layout", "slide": "s:257", "layout": "Title Only"}),
            "slide",
        ),
        (
            "ppt_manage_slides",
            json!({"doc": "d1", "action": "delete_empty_placeholders", "slide": "s:257"}),
            "slide",
        ),
        (
            "ppt_follow_sample",
            json!({"doc": "d1", "sample": "s:258", "copies": ["s:257"]}),
            "copies",
        ),
        (
            "ppt_edit_master",
            json!({"doc": "d1", "action": "add_placeholder", "target": layout_key(&read, "Title and Content"),
                   "type": "body", "box": {"x": 40, "y": 40, "w": 200, "h": 60}, "slides": ["s:257"]}),
            "slides",
        ),
    ];
    for (tool, arguments, field) in cases {
        refused(&on_later(&read, &now, tool, &arguments), "not_found", field, tool);
    }
    // speaker notes of a slide gone: not_found, not an internal error
    let now = without_slide(&read, "s:258");
    let notes = [
        (
            "ppt_set_text",
            json!({"doc": "d1", "items": [{"target": "258/notes", "text": "Said"}]}),
        ),
        (
            "ppt_format_text",
            json!({"doc": "d1", "items": [{"target": "258/notes", "bold": true}]}),
        ),
    ];
    for (tool, arguments) in notes {
        let called = on_later(&read, &now, tool, &arguments);
        let error = called.reply.as_ref().expect_err(tool);
        assert_eq!(error.code().as_str(), "not_found", "{tool}: {}", error.message());
    }
}

#[test]
fn a_layout_another_writer_deleted_is_refused_with_nothing_drawn() {
    let read = opened(DECK);
    let now = without_layout(&read, "Title Only");
    let prompt = format!("{}.2", layout_key(&read, "Title Only"));
    let cases = [
        ("ppt_add_slide", json!({"doc": "d1", "layout": "Title Only"}), "layout"),
        (
            "ppt_manage_slides",
            json!({"doc": "d1", "action": "set_layout", "slide": "s:257", "layout": "Title Only"}),
            "layout",
        ),
        (
            "ppt_edit_master",
            json!({"doc": "d1", "action": "rename_layout", "target": layout_key(&read, "Title Only"), "text": "Heading"}),
            "target",
        ),
    ];
    for (tool, arguments, field) in cases {
        refused(&on_later(&read, &now, tool, &arguments), "not_found", field, tool);
    }
    // a draft's layout, chosen as the call read the deck
    let draft = json!({"doc": "d1", "markdown": "# Plan\n\n- one\n- two"});
    let chosen = on_later(&read, &read, "ppt_draft_slides", &draft).reply.unwrap();
    let chosen = chosen["data"]["slides"][0]["layout"].as_str().unwrap().to_owned();
    let gone = without_layout(&read, &chosen);
    refused(
        &on_later(&read, &gone, "ppt_draft_slides", &draft),
        "not_found",
        "markdown",
        "ppt_draft_slides",
    );
    // a prompt on a placeholder of a layout gone: changed nowhere (its shape is not there)
    let set = json!({"doc": "d1", "action": "set_prompt", "target": prompt, "text": "Say it"});
    let called = on_later(&read, &now, "ppt_edit_master", &set);
    let error = called.reply.as_ref().expect_err("set_prompt");
    assert_eq!(error.code().as_str(), "not_found", "{}", error.message());
}

#[test]
fn a_place_past_the_end_of_a_shorter_list_is_refused_with_nothing_drawn() {
    let read = opened(DECK);
    // the call read four slides; another writer took one out: the fifth place is past the end
    let now = without_slide(&read, "s:259");
    let cases = [
        ("ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "at": 5}), "at"),
        (
            "ppt_draft_slides",
            json!({"doc": "d1", "markdown": "# Plan", "at": 5}),
            "at",
        ),
        (
            "ppt_manage_slides",
            json!({"doc": "d1", "action": "duplicate", "slide": "s:256", "to": 5}),
            "to",
        ),
    ];
    for (tool, arguments, field) in cases {
        refused(
            &on_later(&read, &now, tool, &arguments),
            "invalid_arguments",
            field,
            tool,
        );
    }
    // no place given: last, wherever each prepare finds the end
    let called = on_later(&read, &now, "ppt_add_slide", &json!({"doc": "d1", "layout": "Blank"}));
    let reply = called.reply.unwrap();
    assert_eq!(reply["data"]["n"], json!(4), "{reply}");
}

#[test]
fn a_layout_another_writer_put_a_slide_on_is_not_deleted_from_under_it() {
    let read = opened(DECK);
    let now = step(&read, "ppt_add_slide", &json!({"doc": "d1", "layout": "Blank"}));
    let delete = json!({"doc": "d1", "action": "delete_layout", "target": layout_key(&read, "Blank")});
    let called = on_later(&read, &now, "ppt_edit_master", &delete);
    let error = called.reply.as_ref().expect_err("delete_layout");
    assert_eq!(error.code().as_str(), "invalid_arguments", "{}", error.message());
    assert!(
        error.message().contains("is in use by slide(s) s:260"),
        "{}",
        error.message()
    );
    // moved where the call says, the slides on it as the prepare finds them
    let onto = json!({"doc": "d1", "action": "delete_layout", "target": layout_key(&read, "Blank"),
                      "reassign_to": layout_key(&read, "Title Only")});
    let reply = on_later(&read, &now, "ppt_edit_master", &onto).reply.unwrap();
    assert_eq!(reply["data"]["moved"], json!(["s:260"]), "{reply}");
}

#[test]
fn a_theme_colour_named_by_the_colour_map_takes_the_slot_the_map_gives_now() {
    let read = opened(DECK);
    // another editor's version maps tx2 to lt2 (the call read dk2)
    let master = "ppt/slideMasters/slideMaster1.xml";
    let text = String::from_utf8(read.read(master).unwrap().unwrap().to_vec()).unwrap();
    assert!(text.contains(r#"tx2="dk2""#));
    let now = read.with_bytes(
        master,
        Arc::from(text.replacen(r#"tx2="dk2""#, r#"tx2="lt2""#, 1).into_bytes()),
    );
    let set = json!({"doc": "d1", "colors": [{"slot": "tx2", "hex": "#123456"}]});
    let called = on_later(&read, &now, "ppt_set_theme", &set);
    assert!(called.reply.is_ok(), "{:?}", called.reply.err());
    let theme = String::from_utf8(called.after.read("ppt/theme/theme1.xml").unwrap().unwrap().to_vec()).unwrap();
    let slot = |name: &str| {
        let at = theme.find(&format!("<a:{name}>")).unwrap();
        theme[at..at + 60].contains("123456")
    };
    assert!(slot("lt2") && !slot("dk2"), "{theme}");
}

#[test]
fn a_chart_or_diagram_whose_slide_another_writer_took_out_is_refused_with_nothing_drawn() {
    let plan = opened(PLAN);
    let add = json!({"doc": "d1", "action": "add", "target": "s:257", "chart_type": "column",
                     "box": {"x": 40, "y": 100, "w": 400, "h": 250},
                     "categories": ["Q1", "Q2"], "data": [{"name": "North", "values": [1, 2]}]});
    refused(
        &on_later(&plan, &without_slide(&plan, "s:257"), "edit_chart", &add),
        "not_found",
        "target",
        "edit_chart add",
    );
    let added = on_later(&plan, &plan, "edit_chart", &add);
    let frame = added.reply.as_ref().unwrap()["created"][0].as_str().unwrap().to_owned();
    let legend = json!({"doc": "d1", "action": "set_legend", "target": frame, "position": "top"});
    let now = without_slide(&added.after, "s:257");
    refused(
        &on_later(&added.after, &now, "edit_chart", &legend),
        "not_found",
        "target",
        "edit_chart set_legend",
    );
    let smartart = opened(SMARTART);
    let set = json!({"doc": "d1", "action": "set_text", "target": "256.3", "node": 0, "text": "First"});
    refused(
        &on_later(&smartart, &without_slide(&smartart, "s:256"), "edit_smartart", &set),
        "not_found",
        "target",
        "edit_smartart",
    );
}

/// `package` with the shape `local` of the part `part` made of `xml`, as another editor's
/// version holds another shape under the id (its new shapes take the lowest free ids, whatever
/// this session made there and had handed back).
fn with_shape_as(package: &Package, part: &str, local: &str, xml: &str) -> Package {
    let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let id = text.find(&format!("<p:cNvPr id=\"{local}\"")).unwrap();
    let start = text[..id].rfind("<p:sp>").unwrap();
    let end = id + text[id..].find("</p:sp>").unwrap() + "</p:sp>".len();
    let made = format!("{}{xml}{}", &text[..start], &text[end..]);
    package.with_bytes(part, Arc::from(made.into_bytes()))
}

/// A group, `local` its id.
fn group(local: &str) -> String {
    format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{local}" name="Theirs"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:grpSp>"#
    )
}

/// Text written, or formatted, on what the call read as a shape with text and another
/// editor's version holds as a group is refused as where the call reads it so: told "changed",
/// it would have put a text body in a group (in seed 346 of the writers, in the other editor's table),
/// which the schema does not allow.
#[test]
fn text_for_a_shape_that_is_another_kind_of_shape_now_is_refused() {
    let read = opened(DECK);
    let part = "ppt/slides/slide2.xml";
    let now = with_shape_as(&read, part, "2", &group("2"));
    let item = |more: Value| {
        let mut item = more;
        item["target"] = json!("257.2");
        json!({"doc": "d1", "items": [item]})
    };
    let cases = [
        ("ppt_set_text", item(json!({"text": "Said"}))),
        (
            "ppt_set_text",
            item(json!({"paragraphs": [{"runs": [{"text": "Said"}]}]})),
        ),
        ("ppt_format_text", item(json!({"bold": true}))),
        ("ppt_format_text", item(json!({"anchor": "middle"}))),
    ];
    for (tool, arguments) in cases {
        let there = on_later(&now, &now, tool, &arguments).reply.unwrap_err();
        let called = on_later(&read, &now, tool, &arguments);
        refused(&called, "invalid_arguments", "items[0].target", tool);
        assert_eq!(called.reply.unwrap_err().to_json(), there.to_json(), "{tool}");
    }
    // a layout's prompt
    let layout = layout_key(&read, "Title Only");
    let of_layout = Deck::read(read.clone())
        .unwrap()
        .layouts()
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Title Only")
        .unwrap()
        .part;
    let now = with_shape_as(&read, &of_layout, "2", &group("2"));
    let set = json!({"doc": "d1", "action": "set_prompt", "target": format!("{layout}.2"), "text": "Say it"});
    let there = on_later(&now, &now, "ppt_edit_master", &set).reply.unwrap_err();
    let error = on_later(&read, &now, "ppt_edit_master", &set)
        .reply
        .expect_err("set_prompt");
    assert_eq!(error.to_json(), there.to_json());
}

/// Text for a table's cell whose row another writer took out is refused, not told "changed"
/// with nothing written.
#[test]
fn text_for_a_cell_of_a_row_taken_out_is_refused() {
    let read = opened(DECK);
    let table = json!({"doc": "d1", "slide": "s:257", "rows": 3, "columns": 2,
                       "box": {"x": 40, "y": 160, "w": 400, "h": 90}});
    let added = on_later(&read, &read, "ppt_add_table", &table);
    let address = added.reply.as_ref().unwrap()["created"][0].as_str().unwrap().to_owned();
    let read = added.after;
    let part = "ppt/slides/slide2.xml";
    let text = String::from_utf8(read.read(part).unwrap().unwrap().to_vec()).unwrap();
    let (start, end) = (
        text.rfind("<a:tr ").unwrap(),
        text.rfind("</a:tr>").unwrap() + "</a:tr>".len(),
    );
    let now = read.with_bytes(
        part,
        Arc::from(format!("{}{}", &text[..start], &text[end..]).into_bytes()),
    );
    let target = format!("{address}/cell2,0");
    let cases = [
        (
            "ppt_set_text",
            json!({"doc": "d1", "items": [{"target": target, "text": "Said"}]}),
        ),
        (
            "ppt_format_text",
            json!({"doc": "d1", "items": [{"target": target, "anchor": "middle"}]}),
        ),
        (
            "ppt_format_text",
            json!({"doc": "d1", "items": [{"target": format!("{address}/row2"), "bold": true}]}),
        ),
    ];
    for (tool, arguments) in cases {
        refused(
            &on_later(&read, &now, tool, &arguments),
            "not_found",
            "items[0].target",
            tool,
        );
    }
}
