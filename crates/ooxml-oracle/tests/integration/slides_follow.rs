//! `ppt_follow_sample` and the colours of a copy's own values, through a host (made-up data,
//! main's ruling `follow-own-colours-2026-12-24`): a revised sample leaves the colour of each
//! value on its copies -- tiles, a group's, table cells, text -- while what the sample changed
//! follows; what is kept, and why, is said; the record behind it lasts a save and an undo and
//! is no change of its own.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::{DocId, DocKind};
use ooxml_slides::provenance::tags::slide_stored;
use ooxml_slides::sample_colours::{records, LIMIT, SAMPLE_TAG};
use ooxml_slides::Deck;
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) const DECK: &[u8] = include_bytes!("../data/scales-values.pptx");
const LOW: &str = "F8696B";
const MIDDLE: &str = "FFEB84";
const HIGH: &str = "63BE7B";

pub(crate) fn ok(s: &HostSession, name: &str, mut arguments: Value) -> Value {
    if arguments.get("doc").is_none() {
        arguments["doc"] = json!("d1");
    }
    let reply = call(s, name, arguments);
    assert_eq!(reply["ok"], json!(true), "{name}: {reply:#}");
    reply
}

/// The shape `local` on `slide`.
pub(crate) fn on(slide: u32, local: &str) -> String {
    format!("{slide}.{local}")
}

pub(crate) fn save(s: &HostSession) -> Vec<u8> {
    s.save(&DocId::parse("d1").unwrap()).unwrap().data
}

pub(crate) fn package(bytes: &[u8]) -> Package {
    Package::open(Arc::from(bytes), &Limits::default()).unwrap()
}

/// A scale of three steps, `text` its values' colour, over `targets`.
fn scale(targets: &[String], text: &str) -> Value {
    let step = |min: i64, fill: &str| json!({"min": min, "fill": fill, "text": text});
    json!({"targets": targets, "steps": [step(0, LOW), step(40, MIDDLE), step(70, HIGH)]})
}

fn style(s: &HostSession, targets: &[String], text: &str) {
    ok(s, "style_by_value", json!({"scale": scale(targets, text)}));
}

/// How many of `targets` have their step's colours, by `check`.
fn right(s: &HostSession, targets: &[String], text: &str) -> Value {
    let checked = ok(s, "check", json!({"scale": scale(targets, text)}));
    checked["data"]["scale"]["right"].clone()
}

pub(crate) fn follow(s: &HostSession, more: Value) -> Value {
    let mut arguments = json!({"sample": "s:258"});
    for (key, value) in more.as_object().unwrap() {
        arguments[key] = value.clone();
    }
    ok(s, "ppt_follow_sample", arguments)
}

/// Each `not_followed` entry of kind `colours` in a reply: its slide, and why.
fn kept(reply: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for copy in reply["data"]["copies"].as_array().unwrap() {
        for entry in copy["not_followed"].as_array().into_iter().flatten() {
            if entry["kind"] == json!("colours") {
                let text = |v: &Value| v.as_str().unwrap().to_owned();
                out.push((text(&copy["slide"]), text(&entry["why"])));
            }
        }
    }
    out.sort();
    out
}

/// What the shape of `cNvPr` id `local` on slide `id` of the deck `s` holds is as XML.
pub(crate) fn xml(s: &HostSession, id: u32, local: &str) -> String {
    let deck = Deck::read(package(&save(s))).unwrap();
    let part = deck.slide(id).unwrap().part.clone();
    let xml = String::from_utf8(deck.package().read(&part).unwrap().unwrap().to_vec()).unwrap();
    let from = xml.find(&format!("<p:cNvPr id=\"{local}\"")).unwrap();
    let rest = &xml[from..];
    rest[..rest.find("</p:txBody></p:sp>").unwrap_or(rest.len())].to_owned()
}

fn values(s: &HostSession, slide: u32, tiles: &[String], values: [&str; 3]) -> Vec<String> {
    let targets: Vec<String> = tiles.iter().map(|t| on(slide, t)).collect();
    let items: Vec<Value> = targets
        .iter()
        .zip(values)
        .map(|(t, v)| json!({"target": t, "text": v}))
        .collect();
    ok(s, "ppt_set_text", json!({"items": items}));
    targets
}

/// The deck with a sample (slide 258) of a title and three tiles, styled on the scale with
/// white text, and `copies` of it with values of their own, styled too; the title's id, the
/// tiles', and the copies' tiles' addresses.
fn heatmap(copies: &[[&str; 3]]) -> (HostSession, String, Vec<String>, Vec<Vec<String>>) {
    let s = session(DECK);
    let shape = |text: &str, x: i64, w: i64| {
        json!({"preset": "rect", "text": text, "fill": "#223344",
        "box": {"x": x, "y": 300, "w": w, "h": 40}})
    };
    let items = json!([
        shape("Scores", 20, 90),
        shape("82", 120, 60),
        shape("30", 190, 60),
        shape("55", 260, 60)
    ]);
    let made = ok(&s, "ppt_add_shape", json!({"slide": "s:258", "items": items}));
    let mut ids: Vec<String> = made["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().split('.').nth(1).unwrap().to_owned())
        .collect();
    let title = ids.remove(0);
    ok(
        &s,
        "ppt_format_text",
        json!({"items": [{"target": on(258, &title), "color": "#FFFFFF"}]}),
    );
    let sample: Vec<String> = ids.iter().map(|t| on(258, t)).collect();
    style(&s, &sample, "white");
    let mut made = Vec::new();
    for (n, own) in (259..).zip(copies) {
        ok(
            &s,
            "ppt_manage_slides",
            json!({"action": "duplicate", "slide": "s:258"}),
        );
        let targets = values(&s, n, &ids, *own);
        style(&s, &targets, "white");
        made.push(targets);
    }
    (s, title, ids, made)
}

const VALUES: [[&str; 3]; 2] = [["12", "90", "20"], ["45", "15", "85"]];

fn outlined(s: &HostSession, target: &str) {
    let line = json!({"color": "#112233", "width": 2});
    ok(s, "ppt_set_shape", json!({"items": [{"target": target, "line": line}]}));
}

#[test]
fn a_tile_keeps_its_value_s_colour_when_the_sample_gains_an_outline() {
    let (s, title, tiles, copies) = heatmap(&VALUES);
    outlined(&s, &on(258, &tiles[0]));
    let color = json!({"target": on(258, &title), "color": "#FFCC00"});
    ok(&s, "ppt_format_text", json!({"items": [color]}));
    let preview = follow(&s, json!({"preview": true}));
    let mut reply = follow(&s, json!({}));
    for (n, targets) in (259..).zip(&copies) {
        assert_eq!(right(&s, targets, "white"), json!(3), "s:{n}");
        assert!(
            xml(&s, n, &tiles[0]).contains("<a:ln w=\"25400\">"),
            "the outline follows"
        );
        // the title says the same on each: its text's new colour follows
        assert!(xml(&s, n, &title).contains("FFCC00"), "{}", xml(&s, n, &title));
    }
    assert_eq!(kept(&reply), [], "{reply:#}");
    assert_eq!(reply["warnings"], json!([]));
    // the preview said the same
    reply["data"]["preview"] = json!(true);
    assert_eq!(preview["data"], reply["data"]);
    // and a second follow finds nothing to do
    let again = follow(&s, json!({}));
    assert_eq!(again["data"]["followed"], json!(0), "{again:#}");
}

/// The deck `s` saved and opened again by another host.
pub(crate) fn reopened(s: &HostSession) -> HostSession {
    session(&save(s))
}

fn fill(s: &HostSession, target: &str, colour: &str) {
    ok(
        s,
        "ppt_set_shape",
        json!({"items": [{"target": target, "fill": colour}]}),
    );
}

#[test]
fn a_changed_scale_colour_is_kept_said_and_set_by_one_style_by_value() {
    let (s, _, tiles, copies) = heatmap(&VALUES);
    let s = reopened(&s);
    // the sample's example takes a new palette's colours
    for tile in &tiles {
        fill(&s, &on(258, tile), "#7030A0");
    }
    let reply = follow(&s, json!({"report": "actionable"}));
    for (n, targets) in (259..).zip(&copies) {
        assert_eq!(right(&s, targets, "white"), json!(3), "s:{n}");
    }
    let listed = |t: &[String]| t.join(", ");
    let why = |n: usize| {
        let said = "the sample changed them and copies have their own: colours kept on 3";
        (format!("s:{}", 259 + n), format!("{said} ({})", listed(&copies[n])))
    };
    assert_eq!(kept(&reply), [why(0), why(1)], "{reply:#}");
    let warnings = reply["warnings"].to_string();
    assert!(
        warnings.contains("style_by_value") && !warnings.contains("nothing records"),
        "{warnings}"
    );
    // the new scale sets every value, and the next follow has nothing to say
    let mut new = scale(&copies.concat(), "black");
    new["steps"][0]["fill"] = json!("D9C2E9");
    ok(&s, "style_by_value", json!({"scale": new.clone()}));
    let again = follow(&s, json!({}));
    assert_eq!(
        (kept(&again), &again["data"]["followed"]),
        (vec![], &json!(0)),
        "{again:#}"
    );
    let checked = ok(&s, "check", json!({"scale": new}));
    assert_eq!(checked["data"]["scale"]["right"], json!(6), "{checked:#}");
}

#[test]
fn a_value_that_shares_the_sample_s_old_step_is_told_by_the_other_copies() {
    // the first copy's first value is in the sample's step (82: high): its colour is the
    // recorded one, yet a value's, as the second copy's shows
    let (s, _, tiles, copies) = heatmap(&[["90", "10", "50"], ["5", "35", "60"]]);
    fill(&s, &on(258, &tiles[0]), "#F8696B");
    let reply = follow(&s, json!({"copies": ["s:259"]}));
    assert_eq!(right(&s, &copies[0], "white"), json!(3));
    assert_eq!(kept(&reply).len(), 1, "{reply:#}");
    // a step no copy left is the design's: both take it
    fill(&s, &on(258, &tiles[1]), "#7030A0");
    let reply = follow(&s, json!({}));
    assert_eq!(kept(&reply), [], "{reply:#}");
    for n in [259, 260] {
        assert!(xml(&s, n, &tiles[1]).contains("7030A0"));
    }
}

#[test]
fn the_only_copy_takes_a_changed_colour_and_the_reply_says_so() {
    let (s, title, _, copies) = heatmap(&[["90", "10", "50"]]);
    fill(&s, &on(258, &title), "#7030A0");
    let reply = follow(&s, json!({}));
    assert!(xml(&s, 259, &title).contains("7030A0"));
    assert_eq!(right(&s, &copies[0], "white"), json!(3));
    let warnings = reply["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].as_str().unwrap().contains("no other copy"), "{warnings:?}");
}

/// The deck of `s` with the record of slide `id` made `record` (`None`: taken off), as an old
/// deck, PowerPoint's copy or another's hand leaves it.
pub(crate) fn with_record(s: &HostSession, id: u32, record: Option<&str>) -> HostSession {
    let package = package(&save(s));
    let part = Deck::read(package.clone()).unwrap().slide(id).unwrap().part.clone();
    let stored = slide_stored(&package, &part, SAMPLE_TAG, record).unwrap();
    session(&stored.package.unwrap_or(package).save().unwrap())
}

#[test]
fn a_copy_without_a_record_keeps_its_colours_says_so_and_has_one_next() {
    let gone = r#"{"v":1,"of":[{"id":258,"shapes":{"99":"ABCDEF//"}}]}"#;
    for record in [None, Some("not a record"), Some(gone), Some(r#"{"v":9}"#)] {
        let (s, title, tiles, copies) = heatmap(&VALUES);
        let s = with_record(&s, 259, record);
        outlined(&s, &on(258, &tiles[0]));
        let reply = follow(&s, json!({"copies": ["s:259"]}));
        assert_eq!(right(&s, &copies[0], "white"), json!(3), "{record:?}");
        assert!(xml(&s, 259, &tiles[0]).contains("<a:ln w=\"25400\">"));
        let why = format!(
            "nothing records what the sample had: colours kept on 3 ({})",
            copies[0].join(", ")
        );
        assert_eq!(kept(&reply), [("s:259".to_owned(), why)], "{record:?}: {reply:#}");
        assert!(reply["warnings"].to_string().contains("nothing records"), "{reply:#}");
        // it has a record now: the title's new fill follows, the tiles stay, nothing is said
        fill(&s, &on(258, &title), "#7030A0");
        let reply = follow(&s, json!({}));
        assert_eq!(kept(&reply), [], "{record:?}: {reply:#}");
        assert!(xml(&s, 259, &title).contains("7030A0"));
        assert_eq!(right(&s, &copies[0], "white"), json!(3), "{record:?}");
    }
}

#[test]
fn a_table_s_cells_keep_their_values_colours_and_take_the_rest() {
    let s = session(DECK);
    let data = json!([["Area", "Score"], ["North", "82"], ["South", "30"], ["West", "55"]]);
    let made = ok(
        &s,
        "ppt_add_table",
        json!({"slide": "s:258", "rows": 4, "columns": 2, "data": data,
        "box": {"x": 40, "y": 280, "w": 300, "h": 0}}),
    );
    let table = made["created"][0]
        .as_str()
        .unwrap()
        .split('.')
        .nth(1)
        .unwrap()
        .to_owned();
    let cells = |n: u32| -> Vec<String> { (1..4).map(|r| format!("{n}.{table}/cell{r},1")).collect() };
    style(&s, &cells(258), "white");
    for (n, values) in [(259, ["12", "90", "20"]), (260, ["45", "15", "85"])] {
        ok(
            &s,
            "ppt_manage_slides",
            json!({"action": "duplicate", "slide": "s:258"}),
        );
        let set: Vec<Value> = (1..4)
            .zip(values)
            .map(|(r, v)| json!({"row": r, "col": 1, "text": v}))
            .collect();
        ok(
            &s,
            "ppt_edit_table",
            json!({"target": on(n, &table), "action": "set_cells", "cells": set}),
        );
        style(&s, &cells(n), "white");
    }
    let format = |more: Value| {
        let mut arguments = json!({"target": on(258, &table), "action": "format_cells"});
        for (key, value) in more.as_object().unwrap() {
            arguments[key] = value.clone();
        }
        ok(&s, "ppt_edit_table", arguments);
    };
    // the sample: a border under each score, the header row filled
    format(json!({"columns": [1], "borders": [{"side": "bottom", "width": 3, "color": "#112233"}]}));
    format(json!({"rows": [0], "fill": "#7030A0"}));
    let reply = follow(&s, json!({}));
    for n in [259, 260] {
        assert_eq!(right(&s, &cells(n), "white"), json!(3), "s:{n}");
        let xml = xml(&s, n, &table);
        assert_eq!(xml.matches("<a:lnB w=\"38100\"").count(), 4, "{xml}");
        assert_eq!(xml.matches("7030A0").count(), 2, "{xml}");
    }
    assert_eq!(kept(&reply), [], "{reply:#}");
    // a changed score's fill is kept, named by its cell
    ok(
        &s,
        "ppt_edit_table",
        json!({"target": on(258, &table), "action": "format_cells", "rows": [1],
        "columns": [1], "fill": "#7030A0"}),
    );
    let reply = follow(&s, json!({}));
    assert!(
        kept(&reply)[0].1.ends_with(&format!("kept on 1 ({})", cells(259)[0])),
        "{reply:#}"
    );
    assert_eq!(right(&s, &cells(259), "white"), json!(3));
}

#[test]
fn a_group_s_values_keep_theirs_and_a_value_s_text_colour_stays() {
    let (s, _, tiles, _) = heatmap(&[]);
    let targets: Vec<String> = tiles.iter().map(|t| on(258, t)).collect();
    ok(&s, "ppt_arrange", json!({"targets": targets, "action": "group"}));
    let mut copies = Vec::new();
    for (n, own) in [(259, VALUES[0]), (260, VALUES[1])] {
        ok(
            &s,
            "ppt_manage_slides",
            json!({"action": "duplicate", "slide": "s:258"}),
        );
        let targets = values(&s, n, &tiles, own);
        // the copies' steps write black, the sample's example white
        style(&s, &targets, "black");
        copies.push(targets);
    }
    let bold: Vec<Value> = targets.iter().map(|t| json!({"target": t, "bold": true})).collect();
    ok(&s, "ppt_format_text", json!({"items": bold}));
    outlined(&s, &targets[1]);
    let reply = follow(&s, json!({}));
    assert_eq!(kept(&reply), [], "{reply:#}");
    for (n, targets) in (259..).zip(&copies) {
        assert_eq!(right(&s, targets, "black"), json!(3), "s:{n}");
        assert!(xml(&s, n, &tiles[1]).contains("<a:ln w=\"25400\">"));
        assert!(xml(&s, n, &tiles[0]).contains("b=\"1\""));
    }
}

#[test]
fn a_batch_duplicates_fills_and_follows_in_one_step() {
    let (s, _, tiles, _) = heatmap(&VALUES);
    let before = save(&s);
    let targets: Vec<String> = tiles.iter().map(|t| on(261, t)).collect();
    let text: Vec<Value> = targets
        .iter()
        .zip(["5", "50", "95"])
        .map(|(t, v)| json!({"target": t, "text": v}))
        .collect();
    let op = |tool: &str, mut arguments: Value| {
        arguments["doc"] = json!("d1");
        json!({"tool": tool, "arguments": arguments})
    };
    let line = json!({"color": "#112233", "width": 2});
    let ops = json!([
        op(
            "ppt_manage_slides",
            json!({"action": "duplicate", "slide": "s:258", "to": 6})
        ),
        op("ppt_set_text", json!({"items": text})),
        op("style_by_value", json!({"scale": scale(&targets, "white")})),
        op(
            "ppt_set_shape",
            json!({"items": [{"target": on(258, &tiles[2]), "line": line}]})
        ),
        op("ppt_follow_sample", json!({"sample": "s:258"})),
    ]);
    let reply = call(&s, "batch", json!({"ops": ops}));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(right(&s, &targets, "white"), json!(3));
    assert!(xml(&s, 261, &tiles[2]).contains("<a:ln w=\"25400\">"));
    ok(&s, "undo", json!({}));
    assert!(package(&save(&s))
        .changed_parts(&package(&before))
        .iter()
        .all(|p| p.starts_with("docProps/")));
}

#[test]
fn an_imported_slide_follows_its_sample_in_the_other_deck() {
    let (sample, title, tiles, _) = heatmap(&[]);
    let s = session(DECK);
    let other = |bytes: Vec<u8>| {
        s.open(Arc::from(bytes), DocKind::Pptx, "sample.pptx").unwrap();
    };
    other(save(&sample));
    let mut copies = Vec::new();
    for (n, own) in [(259, VALUES[0]), (260, VALUES[1])] {
        ok(
            &s,
            "ppt_manage_slides",
            json!({"action": "import", "slide": "s:258", "source_doc": "d2"}),
        );
        copies.push(values(&s, n, &tiles, own));
        style(&s, &copies[copies.len() - 1], "white");
    }
    for (target, colour) in [(&title, "#7030A0"), (&tiles[0], "#7030A0")] {
        let items = json!([{"target": on(258, target), "fill": colour}]);
        ok(&s, "ppt_set_shape", json!({"doc": "d2", "items": items}));
    }
    let reply = follow(&s, json!({"sample_doc": "d2"}));
    for (n, targets) in (259..).zip(&copies) {
        assert_eq!(right(&s, targets, "white"), json!(3), "s:{n}");
        assert!(xml(&s, n, &title).contains("7030A0"));
    }
    assert_eq!(kept(&reply).len(), 2, "{reply:#}");
}

#[test]
fn the_record_follows_undo_and_is_no_change_of_its_own() {
    let (s, _, tiles, copies) = heatmap(&VALUES);
    let record = |s: &HostSession| {
        let deck = Deck::read(package(&save(s))).unwrap();
        records(&deck, deck.slide(259).unwrap()).0
    };
    let made = record(&s);
    assert_eq!(made.len(), 1);
    fill(&s, &on(258, &tiles[0]), "#7030A0");
    // every colour is kept: the follow writes only the records, a version that changes no slide
    let version = |reply: &Value| reply["version"].as_i64().unwrap();
    let unchanged = |reply: &Value| {
        assert_eq!(
            (&reply["changed"], &reply["data"]["followed"]),
            (&json!([]), &json!(0)),
            "{reply:#}"
        );
        assert_eq!(reply["checks"]["slides"], json!([]), "{reply:#}");
    };
    let before = version(&follow(&s, json!({"preview": true})));
    let reply = follow(&s, json!({}));
    unchanged(&reply);
    assert_eq!(version(&reply), before + 1, "{reply:#}");
    // followed again, the records are as they were too: no version, no step to undo
    let again = follow(&s, json!({}));
    unchanged(&again);
    assert_eq!((version(&again), kept(&again).len()), (before + 1, 0), "{again:#}");
    assert_ne!(record(&s), made);
    ok(&s, "undo", json!({}));
    assert_eq!(record(&s), made);
    // so the next follow says it again
    assert_eq!(kept(&follow(&s, json!({}))).len(), 2);
    assert_eq!(right(&s, &copies[1], "white"), json!(3));
    // nor does any reading tool tell of it, and a slide that differs by it alone is alike
    let slides = json!(["s:259"]);
    for (tool, arguments) in [
        ("ppt_read_slides", json!({"detail": "geometry", "slides": slides})),
        ("describe", json!({"doc": "d1"})),
        ("check", json!({})),
        ("ppt_compare_slides", json!({"slides": ["s:258", "s:259"]})),
    ] {
        let reply = ok(&s, tool, arguments).to_string();
        assert!(
            !reply.contains("UVRT_") && !reply.contains("custDataLst"),
            "{tool}: {reply}"
        );
    }
}

#[test]
fn a_preview_says_what_the_write_says_and_records_nothing() {
    let (s, _, tiles, _) = heatmap(&VALUES);
    fill(&s, &on(258, &tiles[0]), "#7030A0");
    outlined(&s, &on(258, &tiles[1]));
    let before = save(&s);
    let preview = follow(&s, json!({"preview": true}));
    assert!(package(&save(&s)).changed_parts(&package(&before)).is_empty());
    let written = follow(&s, json!({}));
    assert_eq!(preview["data"]["copies"], written["data"]["copies"]);
    assert_eq!(kept(&written).len(), 2, "{written:#}");
    assert_eq!(preview["warnings"], written["warnings"]);
}

/// The deck `powerpoint/probes/sample_record_probe.py` has PowerPoint duplicate slides of: a
/// sample (its third slide) and thirty copies, each with its record, the last's as long as one
/// may be.
///
///     OOXML_FOLLOW_DECK=<file> cargo test -p ooxml-oracle --test integration -- --ignored sample_record_deck
#[test]
#[ignore = "writes the probe's deck; run by hand before the probe"]
fn sample_record_deck_for_the_probe() {
    let copies = [["12", "90", "20"]; 30];
    let (s, ..) = heatmap(&copies);
    let head = r#"{"v":1,"of":[{"id":258,"shapes":{"99":"//"#;
    let long = format!("{head}{}\"}}}}]}}", "FF0000.".repeat((LIMIT - head.len() - 5) / 7));
    let s = with_record(&s, 288, Some(&long));
    std::fs::write(std::env::var("OOXML_FOLLOW_DECK").unwrap(), save(&s)).unwrap();
}
