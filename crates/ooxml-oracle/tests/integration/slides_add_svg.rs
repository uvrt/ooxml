//! `ppt_add_svg` through a host (made-up drawings): what single elements become, and
//! what the reply says.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use crate::slides_tiles::{ok, part, DECK};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use serde_json::{json, Value};
use std::sync::Arc;

/// A deck with a blank slide `$s` last.
fn host() -> HostSession {
    let s = session(DECK);
    ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "ref": "s"}));
    s
}

fn add(s: &HostSession, svg: &str, more: Value) -> Value {
    let mut arguments = json!({"doc": "d1", "slide": "$s", "svg": svg});
    for (key, value) in more.as_object().unwrap() {
        arguments[key] = value.clone();
    }
    call(s, "ppt_add_svg", arguments)
}

fn svg(inner: &str) -> String {
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 960 540'>{inner}</svg>")
}

/// What `inner` makes on the blank slide of a deck of its own: the host and the reply.
fn made(inner: &str) -> (HostSession, Value) {
    let s = host();
    let reply = add(&s, &svg(inner), json!({}));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    (s, reply)
}

/// The blank slide's part.
fn slide(s: &HostSession) -> String {
    let own = part(s, "/slides/");
    own.rsplit("<p:sld ").next().unwrap().to_owned()
}

/// The shape of `xml` named `name`, from its name to the end of it.
fn named<'x>(xml: &'x str, name: &str) -> &'x str {
    let from = xml.find(&format!(" name=\"{name}\"")).unwrap();
    let rest = &xml[from..];
    &rest[..rest.find("</p:sp>").unwrap_or(rest.len())]
}

/// Whether one of the reply's warnings holds `what`.
fn warned(reply: &Value, what: &str) -> bool {
    let warnings = reply["warnings"].as_array();
    warnings
        .into_iter()
        .flatten()
        .any(|w| w.as_str().unwrap().contains(what))
}

/// A hex that is one theme colour's is that colour; one no slot has stays; text the SVG gives
/// no colour is the slide's text colour, and shapes keep the SVG's black and white.
#[test]
fn colours_are_the_themes_where_they_are_the_same() {
    let inner = "<rect id='same' width='50' height='50' fill='#156082'/><rect id='near' x='100' width='50' \
                 height='50' fill='#156083'/><rect id='named' x='200' width='50' height='50' fill='var(--accent2)' \
                 fill-opacity='.5'/><text id='plain' y='300'>Words</text>";
    let (s, reply) = made(inner);
    let xml = slide(&s);
    assert!(named(&xml, "same").contains("<a:schemeClr val=\"accent1\"/>"));
    assert!(named(&xml, "near").contains("<a:srgbClr val=\"156083\"/>"));
    assert!(named(&xml, "named").contains("<a:schemeClr val=\"accent2\"><a:alpha val=\"50000\"/></a:schemeClr>"));
    assert!(named(&xml, "plain").contains("<a:schemeClr val=\"tx1\"/>"));
    assert_eq!(reply["data"]["theme_colours"], json!(2));
}

/// On a dark deck text without a fill is the deck's light text, but black, as the SVG draws it,
/// over a shape of the drawing; a stated black or white stays that.
#[test]
fn a_dark_deck_keeps_the_drawing_readable() {
    let deck = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let name = "ppt/slideMasters/slideMaster1.xml";
    let name = deck.part_names().into_iter().find(|n| n.ends_with(name)).unwrap();
    let master = String::from_utf8(deck.read(&name).unwrap().unwrap().to_vec()).unwrap();
    let dark = master.replace("bg1=\"lt1\" tx1=\"dk1\"", "bg1=\"dk1\" tx1=\"lt1\"");
    assert_ne!(dark, master);
    let s = session(&deck.with_bytes(&name, Arc::from(dark.as_bytes())).save().unwrap());
    ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "ref": "s"}));
    let inner = "<text id='free' x='20' y='40'>Free</text><rect id='pale' y='100' width='200' height='90' \
                 fill='#FFF8E7'/><text id='on' x='20' y='140'>On it</text><text id='said' x='20' y='300' \
                 fill='white'>Said</text>";
    assert_eq!(add(&s, &svg(inner), json!({}))["ok"], json!(true));
    let xml = slide(&s);
    let has = |shape: &str, slot: &str| named(&xml, shape).contains(&format!("<a:schemeClr val=\"{slot}\"/>"));
    assert!(has("free", "tx1") && has("on", "bg1") && has("said", "tx1"), "{xml}");
}

/// What was not made, or not exactly, and each family the deck has not is in the reply by the
/// element's id or place.
#[test]
fn the_reply_says_what_the_slide_has_not() {
    let inner = "<rect id='back' width='960' height='540' fill='#fee'/><image id='logo' width='9' height='9'/><rect \
                 x='20' width='50' height='50' clip-path='url(#c)'/><text y='300' font-family='Nosuchface, Arial' \
                 letter-spacing='2'>Words</text>";
    let (_, reply) = made(inner);
    assert_eq!(
        reply["data"]["not_made"]["pictures are not made: ppt_add_picture places one"],
        json!("logo")
    );
    assert_eq!(
        reply["data"]["not_made"]["clip-path is not made: the shape is whole"],
        json!("rect 2")
    );
    assert_eq!(
        reply["data"]["approximated"]["letter-spacing is left out"],
        json!("text 1")
    );
    assert!(reply["data"]["fonts"]["Nosuchface"].is_string(), "{reply:#}");
    assert!(warned(&reply, "covers the whole slide"), "{reply:#}");
}

/// The view box goes where `box` says; what cannot be drawn is refused with an SVG that can,
/// and changes nothing.
#[test]
fn a_box_places_it_and_a_refusal_changes_nothing() {
    let s = host();
    let square = "<svg viewBox='0 0 100 100'><rect id='all' width='100' height='100'/></svg>";
    ok(
        &s,
        "ppt_add_svg",
        json!({"doc": "d1", "slide": "$s", "svg": square, "box": {"x": 100, "y": 50, "w": 400, "h": 200}}),
    );
    let place = "<a:off x=\"2540000\" y=\"635000\"/><a:ext cx=\"2540000\" cy=\"2540000\"/>";
    assert!(named(&slide(&s), "all").contains(place));
    let before = slide(&s);
    let long = format!("<svg><!--{}--></svg>", "a".repeat(1024 * 1024));
    for (markup, why) in [
        ("a rectangle", "not an SVG"),
        ("<svg viewBox='0 0 9 9'><rect></svg>", "not well-formed"),
        (
            "<!DOCTYPE svg [<!ENTITY a 'b'>]><svg viewBox='0 0 9 9'/>",
            "document type or entity",
        ),
        ("<svg viewBox='0 0 9 9'/>", "draws nothing"),
        ("<svg><rect width='9' height='9'/></svg>", "states no size"),
        (long.as_str(), "the limit is 1048576"),
    ] {
        let reply = add(&s, markup, json!({}));
        assert!(
            reply["error"]["message"].as_str().unwrap().contains(why),
            "{why}: {reply:#}"
        );
        assert_eq!(reply["error"]["field"], json!("svg"));
    }
    assert_eq!(slide(&s), before);
}
