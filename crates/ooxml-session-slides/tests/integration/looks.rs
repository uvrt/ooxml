//! `ppt_set_theme`'s `looks` (decision shape-looks-2026-12-31): named looks for shapes kept in the
//! first master's theme, made, changed piece by piece, listed by `describe`; a deck without them is
//! as it was; an object is refused with the words that say the same.

use crate::common::{call, session};
use ooxml_opc::{Limits, Package};
use ooxml_session::{DocId, DocKind, Session};
use serde_json::{json, Value};
use std::sync::Arc;

/// Three slides, two masters, each with a theme of its own.
const DECK: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");
const THEMES: [&str; 2] = ["ppt/theme/theme1.xml", "ppt/theme/theme2.xml"];
const CARD: &str = "fill bg1; line #DDE5DF 0.75; corner 6; shadow #000000 alpha=16% blur 10 distance 3 angle 90";

fn opened(s: &Session, bytes: &[u8]) -> String {
    let doc = s.open(Arc::from(bytes), DocKind::Pptx, "deck.pptx").unwrap();
    doc.to_string()
}

fn saved(s: &Session, doc: &str) -> Vec<u8> {
    s.save(&DocId::parse(doc).unwrap()).unwrap()
}

fn part(bytes: &[u8], name: &str) -> String {
    let package = Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap()
}

fn set(s: &Session, doc: &str, looks: Value) -> Value {
    call(s, "ppt_set_theme", json!({"doc": doc, "looks": looks}))
}

#[track_caller]
fn done(reply: Value) -> Value {
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

#[track_caller]
fn refused(reply: &Value, says: &str) {
    assert_eq!(reply["ok"], json!(false), "{reply}");
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains(says), "{message}");
}

fn described(s: &Session, doc: &str) -> Value {
    done(call(s, "describe", json!({"doc": doc})))["data"]["theme"]["looks"].clone()
}

#[test]
fn looks_are_kept_in_the_first_masters_theme_and_changed_piece_by_piece() {
    let s = session();
    let doc = opened(&s, DECK);
    assert_eq!(described(&s, &doc), Value::Null);
    let looks = json!([{"name": "card", "look": CARD}, {"name": "Big figure", "look": "text accent2 32 bold"}]);
    let reply = done(set(&s, &doc, looks.clone()));
    assert_eq!(
        reply["data"]["looks"],
        json!({"card": CARD, "Big figure": "text accent2 32 bold"})
    );
    assert_eq!(reply["changed"], json!(["looks"]), "{reply}");
    assert!(reply["data"].get("colors").is_none(), "{reply}");
    // a change says only what it changes; shapes there are not promised to follow
    let reply = done(set(
        &s,
        &doc,
        json!([{"name": "CARD", "look": "corner 4; shadow none"}]),
    ));
    let card = "fill bg1; line #DDE5DF 0.75; corner 4; shadow none";
    assert_eq!(reply["data"]["looks"], json!({"card": card}));
    assert!(
        reply["warnings"].to_string().contains("keep what it gave them"),
        "{reply}"
    );
    // kept through a save, in one theme, and nothing else written
    let bytes = saved(&s, &doc);
    assert!(part(&bytes, THEMES[0]).contains("urn:uvrt:pptx-agent:looks:v1"));
    assert_eq!(part(&bytes, THEMES[1]), part(DECK, THEMES[1]));
    let again = opened(&s, &bytes);
    assert_eq!(
        described(&s, &again),
        json!({"card": card, "Big figure": "text accent2 32 bold"})
    );
    // the same again changes nothing
    let reply = done(set(&s, &again, json!([{"name": "card", "look": "corner 4"}])));
    assert!(reply["changed"].as_array().is_none_or(Vec::is_empty), "{reply}");
    assert!(reply["warnings"].as_array().is_none_or(Vec::is_empty), "{reply}");
    assert_eq!(saved(&s, &again), bytes);
    done(call(&s, "undo", json!({"doc": doc})));
    assert_eq!(described(&s, &doc)["card"], json!(CARD));
}

#[test]
fn a_hex_that_is_a_theme_colour_becomes_it_with_the_calls_own_colours() {
    let s = session();
    let doc = opened(&s, DECK);
    let reply = done(call(
        &s,
        "ppt_set_theme",
        json!({"doc": doc, "colors": [{"slot": "accent2", "hex": "#0B5A3C"}],
            "looks": {"tile": "fill #0B5A3C; text #123456 12"}}),
    ));
    assert_eq!(reply["data"]["looks"], json!({"tile": "fill accent2; text #123456 12"}));
    assert!(reply["data"]["colors"].is_object(), "{reply}");
    assert_eq!(reply["changed"], json!(["theme", "looks"]));
}

#[test]
fn an_object_is_refused_with_the_words_that_say_the_same() {
    let s = session();
    let doc = opened(&s, DECK);
    // (by name, as the request had it)
    let looks = json!({
        "card": {"fill": "bg1", "line": {"color": "#DDE5DF", "width": 0.75}, "corner": 6,
            "shadow": {"color": "000000 alpha=16%", "blur": 10, "distance": 3, "angle": 90}},
        "banner": {"gradient": {"stops": [{"position": 0, "color": "accent1"}, {"position": 60, "color": "accent2"}], "angle": 0}, "text": "bg1"},
        "tile": {"fill": "accent2", "size": 30, "picture": {"color": "bg1", "size": 20}, "glow": 3},
        "figure": {"text": "tx1", "size": 32, "bold": true},
        "plain": "line none"});
    let reply = set(&s, &doc, looks);
    refused(&reply, "a look is said in words, not as an object; a look has no glow");
    let retry = reply["error"]["try_call"]["arguments"]["looks"].clone();
    assert_eq!(
        retry,
        json!([
            {"name": "card", "look": CARD},
            {"name": "banner", "look": "fill accent1 0% > accent2 60% 0; text bg1"},
            {"name": "tile", "look": "fill accent2; text 30; icon bg1 20"},
            {"name": "figure", "look": "text tx1 32 bold"},
            {"name": "plain", "look": "line none"},
        ])
    );
    let warnings = done(set(&s, &doc, retry))["warnings"].to_string();
    assert!(warnings.contains("nothing uses it yet"), "{warnings}");
    let reply = set(&s, &doc, json!([{"name": "x", "look": {"fill": "mauve"}}]));
    refused(&reply, "'mauve' is neither a hex colour nor a theme colour");
}

#[test]
fn what_makes_no_look_is_refused_and_nothing_written() {
    let s = session();
    let doc = opened(&s, DECK);
    let before = saved(&s, &doc);
    let one = |name: &str, look: &str| json!([{"name": name, "look": look}]);
    refused(&set(&s, &doc, one(" ", CARD)), "a look has a name");
    refused(&set(&s, &doc, one("None", CARD)), "none is no name");
    refused(
        &set(&s, &doc, one(&"n".repeat(41), CARD)),
        "at most 40 characters; this has 41",
    );
    refused(&set(&s, &doc, one("card", "sound loud")), "a look says fill, line");
    refused(&set(&s, &doc, one("card", "fill inherit")), "would say nothing");
    let twice = json!([{"name": "card", "look": CARD}, {"name": "Card", "look": CARD}]);
    refused(&set(&s, &doc, twice), "is given twice");
    let many = |n: usize| -> Value {
        (0..n)
            .map(|k| json!({"name": format!("look {k}"), "look": "corner 3"}))
            .collect()
    };
    refused(&set(&s, &doc, many(25)), "at most 24 looks");
    assert_eq!(saved(&s, &doc), before);
    done(set(&s, &doc, many(24)));
    let reply = set(&s, &doc, one("one more", CARD));
    refused(&reply, "it would have 25");
    assert!(reply.to_string().contains("look 7"), "{reply}");
    done(set(&s, &doc, one("look 7", CARD)));
}

#[test]
fn a_gradient_line_of_one_number_is_mended_by_one_retry() {
    let s = session();
    let doc = opened(&s, DECK);
    let reply = set(
        &s,
        &doc,
        json!([{"name": "frame", "look": "line accent1 > accent2 90; corner 6"}]),
    );
    refused(&reply, "an angle, then the width");
    let mended = json!([{"name": "frame", "look": "line accent1 > accent2 90 0.75; corner 6"}]);
    assert_eq!(reply["error"]["valid_options"], json!([mended[0]["look"]]), "{reply}");
    done(set(&s, &doc, mended));
}
