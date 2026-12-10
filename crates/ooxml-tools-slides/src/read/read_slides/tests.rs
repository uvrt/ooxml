#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use ooxml_tools::ToolArgs;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// The reply of `ppt_read_slides` with `arguments` on the fixture, as JSON.
fn read(arguments: Value) -> Value {
    let deck = Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let map = arguments.as_object().unwrap().clone();
    let call = DeckCall::bare(&deck, "ppt_read_slides", &map);
    let (args, _) = ReadSlides::accept(arguments, Some("pptx")).unwrap();
    match read_slides(&args, &call, &Never) {
        Ok(done) => json!({"summary": done.summary, "data": done.data}),
        Err(error) => error.to_json(),
    }
}

/// The refusals pptx-agent 0.1.27 gives (its frozen `test_tools` stream).
#[test]
fn slides_the_deck_does_not_have_are_refused_as_0_1_refuses_them() {
    let cases = [
        (json!([9]), "not_found", "no slide 9 (the deck has 1)"),
        (
            json!([256]),
            "not_found",
            "no slide 256 (the deck has 1); slide id 256 is slide 1: write 's:256' or 1",
        ),
        (json!(["s:2"]), "not_found", "no slide 's:2'"),
        (
            json!(["slide two"]),
            "invalid_arguments",
            "slides[0] is 'slide two': give a slide number from 1 or a slide's id, s:<id>",
        ),
        (
            json!([1, "slide two"]),
            "invalid_arguments",
            "slides[0] is 'slide two': give a slide number from 1 or a slide's id, s:<id>",
        ),
        (
            json!([1, "L99"]),
            "not_found",
            "no layout or master 'L99'; the deck has M0, L1",
        ),
    ];
    for (slides, code, message) in cases {
        let reply = read(json!({"doc": "d1", "detail": "compact", "slides": slides}));
        assert_eq!(reply["code"], code, "{reply}");
        assert_eq!(reply["message"], message, "{reply}");
    }
}

#[test]
fn outline_and_svg_read_slides_only() {
    for detail in ["outline", "svg"] {
        let reply = read(json!({"doc": "d1", "detail": detail, "slides": [1, "L1"]}));
        assert_eq!(reply["code"], "refused");
        assert_eq!(reply["field"], "detail");
    }
    let outline = read(json!({"doc": "d1", "detail": "outline", "slides": ["s:256", 1]}));
    assert_eq!(outline["summary"], "Outline of slide(s) 1");
    assert!(outline["data"]
        .as_str()
        .unwrap()
        .starts_with("<!-- s:256 layout: Authoring Contract Layout -->\n#\n"));
}

/// `svg`: each slide's agent view, its shapes addressed by the tools' ids (`data-id`), paged
/// by slide; a cursor past the end refused with the first page's call.
#[test]
fn svg_gives_each_slide_s_agent_view_addressed_by_the_tools_ids() {
    let reply = read(json!({"doc": "d1", "detail": "svg"}));
    assert_eq!(reply["summary"], "SVG view of slide(s) 1", "{reply}");
    let page = &reply["data"][0];
    assert_eq!(page["slide"], "s:256");
    assert_eq!(page["n"], 1);
    let svg = page["svg"].as_str().unwrap();
    assert_eq!(page["chars"], svg.chars().count());
    assert!(
        svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 "#),
        "{svg}"
    );
    assert!(svg.contains(r#"data-id="256."#), "{svg}");
    assert!(!svg.contains("data-pptx-id"), "{svg}");
    let past = read(json!({"doc": "d1", "detail": "svg", "cursor": "c1"}));
    assert_eq!(past["code"], "invalid_arguments", "{past}");
    assert_eq!(past["message"], "cursor 'c1' is past the end");
    assert_eq!(past["try_call"]["arguments"]["detail"], "svg", "{past}");
}

/// `geometry`: an entry per shape as 0.1's `_shape_json`, the sheet named in each.
#[test]
fn geometry_lists_each_shape_with_its_place_frame_and_look() {
    let reply = read(json!({"doc": "d1", "detail": "geometry", "slides": [1]}));
    assert_eq!(reply["summary"], "Geometry of slide(s) 1: 6 shape(s)");
    let entries = reply["data"].as_array().unwrap();
    let title = &entries[0];
    assert_eq!(title["slide"], "s:256");
    assert_eq!(
        (title["id"].as_str(), title["kind"].as_str(), title["z"].as_i64()),
        (Some("256.1"), Some("shape"), Some(0))
    );
    assert_eq!(title["box"], json!({"x": 35.43, "y": 43.31, "w": 393.7, "h": 43.31}));
    assert_eq!(title["fill"], json!({"kind": "none"}));
    assert_eq!(title["line"], json!({"visible": false}));
    assert_eq!(
        title["frame"],
        json!({"insets": [9.45, 6.3, 9.45, 6.3], "anchor": "top", "autofit": "none", "wrap": true})
    );
    assert_eq!(
        (title["text_color"].as_str(), title["color_source"].as_str()),
        (Some("#000000"), Some("default"))
    );
    // a solid fill as written and as drawn
    assert_eq!(entries[1]["fill"], json!({"color": "#2563EB", "hex": "#2563EB"}));
    assert_eq!(entries[1]["z"], 1);
}
