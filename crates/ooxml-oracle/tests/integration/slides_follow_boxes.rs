//! `ppt_follow_sample` and the boxes a copy set itself, through a host (made-up data, main's
//! ruling `follow-own-boxes-2026-12-24`): a value drawn as a bar, a column, a gauge, a line, a
//! crop or a table's rows keeps its size on each copy while what the sample's revision moved
//! follows; what is kept of a number the sample changed, or that nothing records, is said once
//! per shape of the sample, and `take` gives the copies the sample's.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_follow::{follow, ok, on, package, reopened, save, with_record, DECK};
use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use ooxml_opc::Package;
use ooxml_session::DocKind;
use ooxml_slides::provenance::tags::{slide_stored, slide_value};
use ooxml_slides::sample_colours::{LIMIT, SAMPLE_TAG};
use ooxml_slides::slide_list::with_copied;
use ooxml_slides::Deck;
use serde_json::{json, Value};

const SAMPLE: u32 = 258;

/// The deck with `items` on the sample (slide 258) and `copies` duplicates of it (slides 259
/// on); the items' ids.
pub(crate) fn deck(items: &Value, copies: usize) -> (HostSession, Vec<String>) {
    let s = session(DECK);
    let made = ok(&s, "ppt_add_shape", json!({"slide": "s:258", "items": items}));
    let ids = local_ids(&made);
    duplicate(&s, copies);
    (s, ids)
}

pub(crate) fn local_ids(made: &Value) -> Vec<String> {
    let created = made["created"].as_array().unwrap().iter();
    created
        .map(|a| a.as_str().unwrap().split('.').nth(1).unwrap().to_owned())
        .collect()
}

pub(crate) fn duplicate(s: &HostSession, copies: usize) {
    for _ in 0..copies {
        ok(s, "ppt_manage_slides", json!({"action": "duplicate", "slide": "s:258"}));
    }
}

pub(crate) fn rect(text: &str, [x, y, w, h]: [f64; 4]) -> Value {
    json!({"preset": "rect", "name": format!("Item {text}"), "text": text, "fill": "#223344", "box": {"x": x, "y": y, "w": w, "h": h}})
}

/// Three bars from x 100, a label over the first.
pub(crate) fn bars() -> Value {
    json!([
        rect("0.5", [100.0, 100.0, 140.0, 20.0]),
        rect("0.6", [100.0, 140.0, 160.0, 20.0]),
        rect("0.8", [100.0, 180.0, 230.0, 20.0]),
        rect("Scores", [100.0, 70.0, 90.0, 20.0])
    ])
}

pub(crate) fn set(s: &HostSession, target: &str, mut change: Value) {
    change["target"] = json!(target);
    ok(s, "ppt_set_shape", json!({"items": [change]}));
}

/// The copy's bars drawn for its own values.
pub(crate) fn own_widths(s: &HostSession, slide: u32, ids: &[String], widths: [f64; 3]) {
    for (id, w) in ids.iter().zip(widths) {
        set(s, &on(slide, id), json!({"w": w}));
        ok(
            s,
            "ppt_set_text",
            json!({"items": [{"target": on(slide, id), "text": format!("v{w}")}]}),
        );
    }
}

/// The XML of the shape `local` on `slide`, from its id to its end (its members too).
fn xml(s: &HostSession, slide: u32, local: &str) -> String {
    let deck = Deck::read(package(&save(s))).unwrap();
    let part = &deck.slide(slide).unwrap().part;
    let xml = String::from_utf8(deck.package().read(part).unwrap().unwrap().to_vec()).unwrap();
    let from = xml.find(&format!("<p:cNvPr id=\"{local}\"")).unwrap();
    let rest = &xml[from..];
    let next = rest[1..].find("<p:cNvPr ").map_or(rest.len(), |at| at + 1);
    rest[..next].to_owned()
}

/// The number in points the attribute `name` of `tag` first has in `xml`.
fn points(xml: &str, tag: &str, name: &str) -> f64 {
    let element = &xml[xml.find(&format!("<{tag}")).unwrap()..];
    let value = &element[element.find(&format!(" {name}=\"")).unwrap() + name.len() + 3..];
    value[..value.find('"').unwrap()].parse::<f64>().unwrap() / 12700.0
}

pub(crate) fn box_of(s: &HostSession, slide: u32, local: &str) -> [f64; 4] {
    let xml = xml(s, slide, local);
    [("a:off", "x"), ("a:off", "y"), ("a:ext", "cx"), ("a:ext", "cy")].map(|(tag, name)| points(&xml, tag, name))
}

fn shifted(s: &HostSession, targets: &[String], dx: f64, dy: f64) {
    ok(
        s,
        "ppt_arrange",
        json!({"targets": targets, "action": "move", "dx": dx, "dy": dy}),
    );
}

fn sample_shapes(ids: &[String]) -> Vec<String> {
    ids.iter().map(|id| on(SAMPLE, id)).collect()
}

pub(crate) fn kept(reply: &Value) -> &[Value] {
    reply["data"]["kept_boxes"].as_array().map_or(&[], Vec::as_slice)
}

/// Each copy's `not_followed` entries of kind `boxes`: its slide and how many shapes.
fn counted(reply: &Value) -> Vec<(String, u64)> {
    let copies = reply["data"]["copies"].as_array().unwrap().iter();
    let mut out: Vec<(String, u64)> = copies
        .flat_map(|c| c["not_followed"].as_array().into_iter().flatten().map(move |e| (c, e)))
        .filter(|(_, e)| e["kind"] == json!("boxes"))
        .map(|(c, e)| (c["slide"].as_str().unwrap().to_owned(), e["count"].as_u64().unwrap()))
        .collect();
    out.sort();
    out
}

#[test]
fn bars_keep_their_values_widths_when_the_sample_gains_a_text_box() {
    let (s, ids) = deck(&bars(), 2);
    own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
    own_widths(&s, 260, &ids, [20.0, 30.0, 40.0]);
    let s = reopened(&s);
    let note = json!([{"preset": "textbox", "text": "Source: survey", "box": {"x": 40, "y": 480, "w": 200, "h": 20}}]);
    ok(&s, "ppt_add_shape", json!({"slide": "s:258", "items": note}));
    let mut preview = follow(&s, json!({"preview": true}));
    let mut reply = follow(&s, json!({}));
    for (slide, widths) in [(259, [90.0, 150.0, 194.0]), (260, [20.0, 30.0, 40.0])] {
        for (id, w) in ids.iter().zip(widths) {
            let [x, _, width, _] = box_of(&s, slide, id);
            assert_eq!([x, width], [100.0, w], "{slide}.{id}");
            // the bar's text is the copy's own, beside its own width
            assert!(xml(&s, slide, id).contains(&format!("<a:t>v{w}</a:t>")));
        }
    }
    assert_eq!((kept(&reply).len(), counted(&reply)), (0, vec![]), "{reply:#}");
    assert_eq!(reply["warnings"], json!([]));
    assert_eq!(reply["data"]["copies"][0]["added"].as_array().unwrap().len(), 1);
    reply["data"]["preview"] = json!(true);
    // (but for the new shapes' ids, which each draws)
    for said in [&mut preview, &mut reply] {
        for copy in said["data"]["copies"].as_array_mut().unwrap() {
            for drawn in ["added", "overflows"] {
                copy.as_object_mut().unwrap().remove(drawn).unwrap();
            }
        }
    }
    assert_eq!(preview["data"], reply["data"]);
}

#[test]
fn a_bar_follows_the_sample_s_move_with_its_own_width_and_a_column_stands_on_its_base() {
    let mut items = bars();
    items
        .as_array_mut()
        .unwrap()
        .push(rect("", [400.0, 200.0, 30.0, 100.0]));
    items.as_array_mut().unwrap().push(json!({"preset": "ellipse",
        "box": {"x": 500, "y": 200, "w": 40, "h": 40}}));
    let (s, ids) = deck(&items, 2);
    own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
    // a column of 60 on the same base, a bubble of 80 about the same middle
    set(&s, &on(259, &ids[4]), json!({"y": 240, "h": 60}));
    set(&s, &on(259, &ids[5]), json!({"x": 480, "y": 180, "w": 80, "h": 80}));
    shifted(&s, &sample_shapes(&ids), 10.0, 25.0);
    let reply = follow(&s, json!({}));
    assert_eq!(box_of(&s, 259, &ids[0]), [110.0, 125.0, 90.0, 20.0]);
    assert_eq!(box_of(&s, 259, &ids[3]), [110.0, 95.0, 90.0, 20.0]);
    assert_eq!(box_of(&s, 259, &ids[4]), [410.0, 265.0, 30.0, 60.0]);
    assert_eq!(box_of(&s, 259, &ids[5]), [490.0, 205.0, 80.0, 80.0]);
    // the copy with no value of its own is the sample's
    assert_eq!(box_of(&s, 260, &ids[4]), [410.0, 225.0, 30.0, 100.0]);
    assert_eq!(kept(&reply).len(), 0, "{reply:#}");
    assert_eq!(follow(&s, json!({}))["data"]["followed"], json!(0));
}

#[test]
fn a_number_both_changed_is_kept_on_every_copy_said_once_and_taken_on_request() {
    let (s, ids) = deck(&bars(), 3);
    own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
    // s:260's first value is the sample's example; s:261 is untouched
    set(&s, &on(260, &ids[1]), json!({"w": 33}));
    set(&s, &on(SAMPLE, &ids[0]), json!({"w": 200, "h": 24}));
    let reply = follow(&s, json!({"report": "actionable"}));
    assert_eq!(box_of(&s, 259, &ids[0]), [100.0, 100.0, 90.0, 24.0]);
    assert_eq!(box_of(&s, 261, &ids[0]), [100.0, 100.0, 140.0, 24.0]);
    let entry = &kept(&reply)[0];
    assert_eq!(kept(&reply).len(), 1, "{reply:#}");
    assert_eq!(entry["shape"], json!(on(SAMPLE, &ids[0])));
    assert_eq!(entry["sample"], json!({"w": 200}));
    let copies = json!({"w": {"s:259": 90, "s:260": 140, "s:261": 140}});
    assert_eq!(entry["copies"], copies, "{entry:#}");
    let why = entry["why"].as_str().unwrap();
    let way_out = format!("s:259 has its own w; take: [\"{}\"] moves all", on(SAMPLE, &ids[0]));
    assert!(why.contains(&way_out), "{why}");
    let each = |n: u32| (format!("s:{n}"), 1);
    assert_eq!(counted(&reply), [each(259), each(260), each(261)]);
    // taken: box and colours, and how many lost a value of their own
    set(&s, &on(259, &ids[0]), json!({"fill": "#FF0000"}));
    let taken = follow(&s, json!({"take": [on(SAMPLE, &ids[0])]}));
    for slide in [259, 260, 261] {
        assert_eq!(box_of(&s, slide, &ids[0]), [100.0, 100.0, 200.0, 24.0]);
        assert!(xml(&s, slide, &ids[0]).contains("223344"));
    }
    assert_eq!(box_of(&s, 259, &ids[1])[2], 150.0);
    assert_eq!(kept(&taken).len(), 0, "{taken:#}");
    let warnings = taken["warnings"].to_string();
    assert!(warnings.contains("3 copies lost"), "{warnings}");
    // the record is the sample's as it is: nothing more to say
    let again = follow(&s, json!({}));
    assert_eq!((kept(&again).len(), &again["data"]["followed"]), (0, &json!(0)));
}

#[test]
fn a_name_that_is_no_shape_of_the_sample_is_refused_with_its_place() {
    let (s, ids) = deck(&bars(), 1);
    for (wrong, code) in [("258.99", "not_found"), ("259.2", "invalid_arguments")] {
        let take = json!([on(SAMPLE, &ids[0]), wrong]);
        let reply = call(
            &s,
            "ppt_follow_sample",
            json!({"doc": "d1", "sample": "s:258", "take": take}),
        );
        assert_eq!(reply["ok"], json!(false), "{reply:#}");
        assert_eq!(reply["error"]["code"], json!(code), "{reply:#}");
        assert!(reply["error"].to_string().contains("take[1]"), "{reply:#}");
    }
}

#[test]
fn a_box_rounded_by_less_than_a_tenth_of_a_point_is_not_the_copy_s_own() {
    let (s, ids) = deck(&bars(), 2);
    set(&s, &on(259, &ids[0]), json!({"w": 140.09, "x": 99.95}));
    set(&s, &on(SAMPLE, &ids[0]), json!({"w": 200, "x": 50}));
    let reply = follow(&s, json!({}));
    assert_eq!(box_of(&s, 259, &ids[0]), [50.0, 100.0, 200.0, 20.0]);
    assert_eq!(kept(&reply).len(), 0, "{reply:#}");
    // at a tenth of a point it is
    set(&s, &on(259, &ids[0]), json!({"w": 200.1}));
    set(&s, &on(SAMPLE, &ids[0]), json!({"w": 230}));
    assert_eq!(kept(&follow(&s, json!({}))).len(), 1);
}

#[test]
fn a_gauge_keeps_its_angle_a_line_its_ends_a_turned_shape_its_angle() {
    let gauge = json!({"preset": "other", "preset_name": "blockArc", "fill": "#223344",
        "box": {"x": 100, "y": 100, "w": 100, "h": 100}});
    let line = json!({"preset": "line", "box": {"x": 300, "y": 100, "w": 100, "h": 50}});
    let needle = rect("", [500.0, 100.0, 80.0, 6.0]);
    let (s, ids) = deck(&json!([gauge, line, needle]), 2);
    let adjusted = |slide: u32, name: &str, value: i64| {
        let change = json!({"adjustments": [{"name": name, "value": value}]});
        set(&s, &on(slide, &ids[0]), change);
    };
    adjusted(259, "adj2", 90_000);
    set(
        &s,
        &on(259, &ids[1]),
        json!({"flip_v": true, "h": 20, "line": {"end": "triangle"}}),
    );
    set(&s, &on(259, &ids[2]), json!({"rotation": 30}));
    // the sample: a thinner ring, all three moved, a thicker line
    adjusted(SAMPLE, "adj3", 12_000);
    set(&s, &on(SAMPLE, &ids[1]), json!({"line": {"width": 4}}));
    shifted(&s, &sample_shapes(&ids), 0.0, 40.0);
    let reply = follow(&s, json!({}));
    let arc = xml(&s, 259, &ids[0]);
    assert!(
        arc.contains("fmla=\"val 90000\"") && arc.contains("fmla=\"val 12000\""),
        "{arc}"
    );
    let drawn = xml(&s, 259, &ids[1]);
    assert!(
        drawn.contains("flipV=\"1\"") && drawn.contains("w=\"50800\""),
        "{drawn}"
    );
    assert!(drawn.contains("tailEnd type=\"triangle\""), "{drawn}");
    assert_eq!(box_of(&s, 259, &ids[0])[1], 140.0);
    assert!(xml(&s, 259, &ids[2]).contains("rot=\"1800000\""));
    assert_eq!(box_of(&s, 259, &ids[2]), [500.0, 140.0, 80.0, 6.0]);
    // the flipped line's height and top are compared whole: its own, and said
    assert_eq!(box_of(&s, 259, &ids[1])[3], 20.0);
    assert_eq!(kept(&reply).len(), 1, "{reply:#}");
    assert_eq!(kept(&reply)[0]["shape"], json!(on(SAMPLE, &ids[1])));
}

#[test]
fn a_group_s_bars_keep_their_widths_and_the_group_fits_and_follows() {
    let (s, ids) = deck(&bars(), 0);
    let grouped = ok(
        &s,
        "ppt_arrange",
        json!({"targets": sample_shapes(&ids), "action": "group", "ref": "chart"}),
    );
    let group = local_ids(&grouped)[0].clone();
    set(&s, &on(SAMPLE, &group), json!({"name": "Chart"}));
    duplicate(&s, 2);
    // the longest bar shorter: the copy's group is narrower than the sample's
    own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
    assert_eq!(box_of(&s, 259, &group)[2], 194.0);
    shifted(&s, &[on(SAMPLE, &group)], 15.0, 30.0);
    set(&s, &on(SAMPLE, &ids[3]), json!({"h": 24}));
    let reply = follow(&s, json!({}));
    assert_eq!(kept(&reply).len(), 0, "{reply:#}");
    let [x, y, w, _] = box_of(&s, 259, &group);
    assert_eq!([x, y, w], [115.0, 100.0, 194.0]);
    assert_eq!(box_of(&s, 259, &ids[0])[2], 90.0);
    assert_eq!(box_of(&s, 259, &ids[3])[3], 24.0);
    assert_eq!(box_of(&s, 260, &group), box_of(&s, SAMPLE, &group));
    // a member's own number is said by the member's address, and taken with its group
    set(&s, &on(SAMPLE, &ids[0]), json!({"w": 120}));
    let reply = follow(&s, json!({"preview": true}));
    assert_eq!(kept(&reply)[0]["shape"], json!(on(SAMPLE, &ids[0])), "{reply:#}");
    follow(&s, json!({"take": [on(SAMPLE, &group)]}));
    assert_eq!(box_of(&s, 259, &ids[0])[2], 120.0);
    assert_eq!(box_of(&s, 259, &group), box_of(&s, SAMPLE, &group));
}

#[test]
fn a_table_keeps_its_own_columns_and_rows_and_takes_the_others() {
    let s = session(DECK);
    let made = ok(
        &s,
        "ppt_add_table",
        json!({"slide": "s:258", "rows": 3, "columns": 3, "box": {"x": 40, "y": 280, "w": 300, "h": 90}}),
    );
    let table = local_ids(&made)[0].clone();
    duplicate(&s, 2);
    let sized = |slide: u32, action: &str, axis: &str, at: usize, size: f64| {
        ok(
            &s,
            "ppt_edit_table",
            json!({"target": on(slide, &table), "action": action, axis: [at], "sizes": [size]}),
        );
    };
    sized(259, "set_widths", "columns", 1, 40.0);
    sized(259, "set_heights", "rows", 2, 50.0);
    sized(SAMPLE, "set_widths", "columns", 0, 120.0);
    sized(SAMPLE, "set_heights", "rows", 0, 44.0);
    shifted(&s, &[on(SAMPLE, &table)], 0.0, 10.0);
    let named = json!({"copies": ["s:259", "s:260"]});
    let reply = follow(&s, named.clone());
    let xml = xml(&s, 259, &table);
    let all = |tag: &str, name: &str| -> Vec<f64> {
        let tag_open = format!("<{tag} ");
        let found = xml.match_indices(tag_open.as_str());
        found.map(|(at, _)| points(&xml[at..], tag, name)).collect()
    };
    let (columns, rows) = (all("a:gridCol", "w"), all("a:tr", "h"));
    assert_eq!((columns[0], columns[1]), (120.0, 40.0), "{reply:#}");
    assert_eq!((rows[0], rows[2]), (44.0, 50.0));
    // the frame is its columns' and rows'
    let [_, y, w, h] = box_of(&s, 259, &table);
    assert_eq!(y, 290.0);
    assert!((w - columns.iter().sum::<f64>()).abs() < 0.01 && (h - rows.iter().sum::<f64>()).abs() < 0.01);
    assert_eq!(kept(&reply).len(), 0, "{reply:#}");
    sized(SAMPLE, "set_widths", "columns", 1, 90.0);
    let reply = follow(&s, named);
    assert_eq!(kept(&reply)[0]["sample"], json!({"column 1": 90}), "{reply:#}");
}

#[test]
fn a_copy_without_a_record_of_boxes_keeps_its_own_says_so_and_has_one_next() {
    // a record the released version wrote has colours only
    for whole in [true, false] {
        let (s, ids) = deck(&bars(), 2);
        own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
        let record = record_of(&s, 259);
        let mut old: Value = serde_json::from_str(&record).unwrap();
        old["of"][0].as_object_mut().unwrap().remove("boxes").unwrap();
        let old = old.to_string();
        let s = with_record(&s, 259, (!whole).then_some(old.as_str()));
        shifted(&s, &sample_shapes(&ids), 0.0, 25.0);
        let reply = follow(&s, json!({}));
        assert_eq!(box_of(&s, 259, &ids[0]), [100.0, 100.0, 90.0, 20.0]);
        // the copy with a record follows
        assert_eq!(box_of(&s, 260, &ids[0]), [100.0, 125.0, 140.0, 20.0]);
        let first = &kept(&reply)[0];
        assert_eq!(kept(&reply).len(), 4, "{reply:#}");
        assert_eq!(first["sample"], json!({"y": 125, "w": 140}));
        assert_eq!(first["copies"], json!({"y": {"s:259": 100}, "w": {"s:259": 90}}));
        assert!(first["why"].as_str().unwrap().contains("nothing records"), "{first:#}");
        let summary = reply["summary"].as_str().unwrap();
        assert!(summary.contains("no record") && summary.contains("take"), "{summary}");
        // the label is taken by name, the bars stay; the next move is followed
        follow(&s, json!({"take": [on(SAMPLE, &ids[3])]}));
        assert_eq!(box_of(&s, 259, &ids[3]), [100.0, 95.0, 90.0, 20.0]);
        shifted(&s, &sample_shapes(&ids), 30.0, 0.0);
        let reply = follow(&s, json!({}));
        assert_eq!(box_of(&s, 259, &ids[0]), [130.0, 100.0, 90.0, 20.0]);
        assert_eq!(kept(&reply).len(), 0, "{reply:#}");
    }
}

/// The record slide `id` keeps, as stored.
fn record_of(s: &HostSession, id: u32) -> String {
    let deck = Deck::read(package(&save(s))).unwrap();
    let part = &deck.slide(id).unwrap().part;
    slide_value(deck.package(), part, SAMPLE_TAG).unwrap().unwrap()
}

#[test]
fn a_copy_of_a_copy_follows_the_first_sample_and_undo_puts_the_record_back() {
    let (s, ids) = deck(&bars(), 1);
    own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
    ok(
        &s,
        "ppt_manage_slides",
        json!({"action": "duplicate", "slide": "s:259"}),
    );
    set(&s, &on(260, &ids[0]), json!({"w": 77}));
    shifted(&s, &sample_shapes(&ids), 0.0, 25.0);
    let before = record_of(&s, 260);
    let reply = follow(&s, json!({}));
    assert_eq!(kept(&reply).len(), 0, "{reply:#}");
    assert_eq!(box_of(&s, 260, &ids[0]), [100.0, 125.0, 77.0, 20.0]);
    assert_eq!(box_of(&s, 260, &ids[1]), [100.0, 165.0, 150.0, 20.0]);
    assert_ne!(record_of(&s, 260), before);
    ok(&s, "undo", json!({}));
    assert_eq!(record_of(&s, 260), before);
    assert_eq!(box_of(&s, 260, &ids[0])[1], 100.0);
    // and it follows the copy it was made from as well
    set(&s, &on(259, &ids[1]), json!({"y": 300}));
    ok(&s, "ppt_follow_sample", json!({"sample": "s:259", "copies": ["s:260"]}));
    assert_eq!(box_of(&s, 260, &ids[1]), [100.0, 300.0, 150.0, 20.0]);
    assert_eq!(box_of(&s, 260, &ids[0])[2], 77.0);
}

#[test]
fn forty_five_copies_are_said_once_per_bar_and_two_hundred_shapes_are_recorded() {
    let (s, ids) = deck(&bars(), 45);
    for slide in 259..304 {
        let w = f64::from(slide - 200);
        own_widths(&s, slide, &ids, [w, w + 1.0, w + 2.0]);
    }
    for id in &ids[..3] {
        set(&s, &on(SAMPLE, id), json!({"w": 300}));
    }
    let reply = follow(&s, json!({"report": "actionable"}));
    assert_eq!(kept(&reply).len(), 3);
    assert_eq!(kept(&reply)[0]["copies"]["w"].as_object().unwrap().len(), 45);
    assert_eq!(counted(&reply).len(), 45);
    assert!(reply["data"].get("left_out").is_none(), "{reply:#}");
    let size = reply["data"].to_string().len();
    println!("45 copies x 3 bars: {size} characters");
    assert!(size < 12_000, "{size}");
    // 200 shapes, their boxes and colours, fit the record
    let many: Vec<Value> = (0..200)
        .map(|n| rect("1", [f64::from(n % 20) * 33.3, f64::from(n / 20) * 41.7, 27.77, 13.33]))
        .collect();
    let (s, _) = deck(&Value::from(many), 1);
    let record = record_of(&s, 259);
    println!("200 shapes: {} characters", record.len());
    assert!(record.contains("\"boxes\"") && record.len() < LIMIT, "{}", record.len());
}

/// The slide `from` of `s` in the deck `to` as slide `id`, as PowerPoint pastes it (measured,
/// 16.106: the shapes' ids and the record as they are, another creation id where it has one)
/// -- here a copy of `to`'s own `twin` given its shapes and record -- or, `to` being `s`, as its
/// Duplicate Slide leaves one.
pub(crate) fn pasted(from: &Package, slide: u32, to: &Package, twin: u32, id: u32) -> HostSession {
    let (source, deck) = (Deck::read(from.clone()).unwrap(), Deck::read(to.clone()).unwrap());
    let part = &source.slide(slide).unwrap().part;
    let text = |p: &Package, part: &str| String::from_utf8(p.read(part).unwrap().unwrap().to_vec()).unwrap();
    let tree = |xml: &str| {
        let at = |mark: &str| xml.find(mark).unwrap();
        (at("<p:spTree>"), at("</p:spTree>"))
    };
    let shapes = text(from, part);
    let record = slide_value(from, part, SAMPLE_TAG).unwrap();
    let copied = with_copied(to, deck.presentation(), &deck.slide(twin).unwrap().part, id, None).unwrap();
    let new = text(&copied.package, &copied.part);
    let ((a, b), (c, d)) = (tree(&shapes), tree(&new));
    let xml = format!("{}{}{}", &new[..c], &shapes[a..b], &new[d..]);
    let package = copied.package.with_bytes(&copied.part, xml.into_bytes().into());
    let stored = slide_stored(&package, &copied.part, SAMPLE_TAG, record.as_deref()).unwrap();
    session(&stored.package.unwrap_or(package).save().unwrap())
}

/// A deck of its own of the same shapes (ids and all) as [`bars`] on its slide 258, elsewhere.
fn other_deck(copies: usize) -> (HostSession, Vec<String>) {
    let (s, ids) = deck(&bars(), 0);
    shifted(&s, &sample_shapes(&ids), 0.0, 200.0);
    duplicate(&s, copies);
    (s, ids)
}

#[test]
fn a_slide_powerpoint_duplicated_follows_and_one_pasted_into_another_deck_is_not_recorded() {
    let (s, ids) = deck(&bars(), 1);
    own_widths(&s, 259, &ids, [90.0, 150.0, 194.0]);
    let from = package(&save(&s));
    // duplicated in its own deck: the same record, trusted for the slide it was made of
    let own = pasted(&from, 259, &from, 259, 270);
    shifted(&own, &sample_shapes(&ids), 0.0, 25.0);
    let reply = follow(&own, json!({}));
    assert_eq!(box_of(&own, 270, &ids[0]), [100.0, 125.0, 90.0, 20.0]);
    assert_eq!(kept(&reply).len(), 0, "{reply:#}");
    // pasted into a deck with another slide 258: under a new id beside a slide 259 of another
    // record, under a new id without one, and under the very id recorded
    for (copies, id) in [(1, 270), (0, 270), (0, 259)] {
        let (other, _) = other_deck(copies);
        let to = pasted(&from, 259, &package(&save(&other)), 258, id);
        let named = json!({"copies": [format!("s:{id}")]});
        let reply = follow(&to, named);
        assert_eq!(box_of(&to, id, &ids[0]), [100.0, 100.0, 90.0, 20.0], "{copies} {id}");
        let why = kept(&reply)[0]["why"].as_str().unwrap();
        assert!(why.contains("nothing records"), "{copies} {id}: {reply:#}");
    }
}

#[test]
fn a_bar_without_text_and_of_its_own_width_is_not_given_the_sample_s_text() {
    let (s, ids) = deck(&bars(), 1);
    set(&s, &on(259, &ids[0]), json!({"w": 90}));
    let saved = package(&save(&s));
    let part = Deck::read(saved.clone()).unwrap().slide(259).unwrap().part.clone();
    let text = String::from_utf8(saved.read(&part).unwrap().unwrap().to_vec()).unwrap();
    // (every shape's text body goes)
    let bare = text.split("<p:txBody>");
    let bare = bare.map(|p| p.split_once("</p:txBody>").map_or(p, |(_, rest)| rest));
    let bare = saved.with_bytes(&part, bare.collect::<String>().into_bytes().into());
    let s = session(&bare.save().unwrap());
    let reply = follow(&s, json!({}));
    assert!(!xml(&s, 259, &ids[0]).contains("<a:t>"), "{reply:#}");
    assert!(
        reply["data"].to_string().contains("the sample's text not put in"),
        "{reply:#}"
    );
    // one as wide as the sample's is given it, as before
    assert!(xml(&s, 259, &ids[1]).contains("<a:t>0.6"), "{reply:#}");
}

#[test]
fn an_imported_slide_s_bars_follow_their_sample_in_the_other_deck() {
    let (sample, ids) = deck(&bars(), 0);
    let s = session(DECK);
    s.open(save(&sample).into(), DocKind::Pptx, "sample.pptx").unwrap();
    let import = json!({"action": "import", "slide": "s:258", "source_doc": "d2"});
    ok(&s, "ppt_manage_slides", import);
    set(&s, &on(259, &ids[0]), json!({"w": 90}));
    let items: Vec<Value> = ids[..2]
        .iter()
        .map(|id| json!({"target": on(258, id), "y": 300, "w": 170}))
        .collect();
    ok(&s, "ppt_set_shape", json!({"doc": "d2", "items": items}));
    let reply = follow(&s, json!({"sample_doc": "d2"}));
    assert_eq!(box_of(&s, 259, &ids[0])[1..3], [300.0, 90.0]);
    assert_eq!(kept(&reply)[0]["copies"], json!({"w": {"s:259": 90}}), "{reply:#}");
    // that copy has a width of its own, so of the next bar its only copy takes the sample's
    assert_eq!(box_of(&s, 259, &ids[1])[1..3], [300.0, 170.0]);
}

#[test]
fn a_slide_of_placeholders_with_a_box_of_their_own_is_recorded() {
    let s = session(DECK);
    set(&s, &on(SAMPLE, "2"), json!({"x": 40, "y": 20, "w": 600, "h": 40}));
    duplicate(&s, 1);
    set(&s, &on(259, "2"), json!({"w": 300}));
    set(&s, &on(SAMPLE, "2"), json!({"y": 30}));
    let reply = follow(&s, json!({"copies": ["s:259"]}));
    assert_eq!(box_of(&s, 259, "2"), [40.0, 30.0, 300.0, 40.0]);
    assert_eq!(kept(&reply).len(), 0, "{reply:#}");
}
