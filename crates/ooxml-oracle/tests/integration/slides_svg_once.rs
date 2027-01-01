//! `ppt_add_svg` tells an overflow once (made-up drawings; decision
//! svg-overflow-told-once-2026-12-28): by `overflow`, else by `edges`, else by the collisions; a
//! second fault beside it stays told.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_add_svg::{made, row};
use crate::slides_host::call;
use crate::slides_tiles::ok;
use ooxml_host::HostSession;
use serde_json::{json, Value};

const ROOMS: &str = "Every room is open, clean and equipped with a screen, a table for six people and a telephone.";
const KEYS: &str = "No one has to ask for a key before nine, and the porter locks up after the last meeting.";

/// A group that puts its texts below each other on a panel, `style` its size.
fn card(id: &str, style: &str, inner: &str) -> String {
    format!(
        "<g id='{id}' style='display:flex; flex-direction:column; gap:4px; padding:10px; background:#EEF2F7; \
         {style}'>{inner}</g>"
    )
}

fn at(x: u32, y: u32, inner: &str) -> String {
    format!("<g transform='translate({x} {y})'>{inner}</g>")
}

fn text(id: &str, words: &str) -> String {
    format!("<text id='{id}' font-size='12'>{words}</text>")
}

/// A card too low for its text `long`.
fn low() -> String {
    let inner = text("head", "Rooms") + &text("long", ROOMS);
    at(60, 60, &card("low", "width:180px; height:60px", &inner))
}

/// What a reply tells: the groups too small; each text at an edge with what it stands on; each
/// collision's kind and its two shapes. A panel goes by `rect`.
#[derive(Debug, PartialEq)]
struct Faults(Vec<String>, Vec<String>, Vec<String>);

fn faults(reply: &Value) -> Faults {
    let name = |id: &Value| {
        let rows = reply["data"]["made"].as_array().unwrap();
        let row = rows.iter().find(|r| r[1] == *id).unwrap();
        let own = row[0].as_str().unwrap().trim_start_matches('$');
        if own.is_empty() { row[2].as_str().unwrap() } else { own }.to_owned()
    };
    let list = |v: &Value, each: &dyn Fn(&Value) -> String| {
        let mut all: Vec<String> = v.as_array().into_iter().flatten().map(each).collect();
        all.sort();
        all
    };
    Faults(
        list(&reply["data"]["overflow"], &|o| {
            o["group"].as_str().unwrap()[1..].to_owned()
        }),
        list(&reply["data"]["edges"], &|e| {
            format!("{} {}", name(&e["shape"]), name(&e["of"]))
        }),
        list(&reply["checks"]["collisions"], &|c| {
            let mut two = [name(&c["shape"]), name(&c["other"])];
            two.sort();
            format!("{} {}", c["detail"].as_str().unwrap(), two.join(" "))
        }),
    )
}

#[track_caller]
fn tells(drawing: &str, groups: &[&str], edges: &[&str], collisions: &[&str]) -> (HostSession, Value) {
    let (s, reply) = made(drawing);
    let owned = |all: &[&str]| all.iter().map(|t| (*t).to_owned()).collect();
    assert_eq!(
        faults(&reply),
        Faults(owned(groups), owned(edges), owned(collisions)),
        "{reply:#}"
    );
    (s, reply)
}

/// The collisions a `check` of the slide tells.
fn checked(s: &HostSession) -> Vec<Value> {
    let read = ok(
        s,
        "check",
        json!({"doc": "d1", "slides": ["$s"], "include": ["collisions"]}),
    );
    read["data"]["collisions"].as_array().unwrap().clone()
}

/// Four cards in two rows, the first too low for its text.
fn grid(more: &str) -> String {
    let small = |n: usize| {
        card(
            &format!("c{n}"),
            "height:60px",
            &text(&format!("t{n}"), "Nine to five."),
        )
    };
    let first = card("c0", "height:60px", &text("long", &format!("{ROOMS} {KEYS}")));
    format!(
        "<g id='grid' transform='translate(60 60)' style='display:grid; grid-template-columns:repeat(2,1fr); gap:12px; \
         width:420px; {more}'>{first}{}{}{}</g>",
        small(1),
        small(2),
        small(3)
    )
}

/// A group too small is all that is said of a text that runs out of it: past its panel, across or
/// down, and over the next row, which a larger group moves away.
#[test]
fn a_group_too_small_is_told_once() {
    let (_, reply) = tells(&low(), &["low"], &[], &[]);
    assert!(reply["data"].get("edges").is_none(), "{reply:#}");
    tells(&grid(""), &["c0"], &[], &[]);
    tells(&grid("").replace("#EEF2F7", "none"), &["c0"], &[], &[]);
    let line = |id: &str, words: &str| text(id, words).replace("font-size", "style='white-space:nowrap' font-size");
    let row = card(
        "row",
        "width:150px",
        &(line("one", "Room bookings") + &line("two", "every morning")),
    );
    tells(&at(60, 60, &row.replace("column", "row")), &["row"], &[], &[]);
    let bordered = low().replace("height:60px", "height:60px; border:1px solid #9AA8BC");
    tells(&bordered, &["low"], &[], &[]);
    // (the row of a text still says so)
    let one = at(60, 60, &card("one", "width:180px; height:40px", &text("long", ROOMS)));
    let (_, reply) = tells(&one, &["one"], &[], &[]);
    assert!(row_look(&reply, "$long").ends_with("does not fit"), "{reply:#}");
}

fn row_look(reply: &Value, name: &str) -> String {
    row(reply, name)[4].as_str().unwrap().to_owned()
}

/// Without a group `edges` says it, by either side, with an outline too; a text it lies over is a
/// fault of its own. Past a round form `edges` goes by its box: how it is crossed stays told.
#[test]
fn a_text_past_a_form_is_told_by_edges() {
    let form = "<rect id='form' x='60' y='60' width='180' height='50' fill='#EEF2F7'/>";
    let line = format!("{form}<text id='line' x='70' y='88' font-size='16'>Bookings by the hour and by the day</text>");
    let wrapped = format!(
        "{form}<text id='long' x='70' y='80' font-size='12' style='inline-size:160px'>{ROOMS} {KEYS}</text><text \
         id='below' x='70' y='136' font-size='12'>Nine to five.</text>"
    );
    for stroke in ["", " stroke='#9AA8BC'"] {
        let drawn = |d: &str| d.replace("fill='#EEF2F7'", &format!("fill='#EEF2F7'{stroke}"));
        tells(&drawn(&line), &[], &["line form"], &[]);
        tells(&drawn(&wrapped), &[], &["long form"], &["text below long"]);
    }
    let square = "<rect id='form' x='60' y='60' width='180' height='50'";
    let round = line.replace(square, "<ellipse id='form' cx='150' cy='85' rx='90' ry='25'");
    tells(&round, &[], &["line form"], &["edge form line"]);
    // a rectangle drawn as a panel does not grow with the group on it
    let on_form = card(
        "col",
        "width:160px; height:40px",
        &(text("head", "Rooms") + &text("long", ROOMS)),
    );
    let on_form = on_form.replace("padding:10px; background:#EEF2F7;", "");
    tells(
        &format!("{form}{}", at(70, 70, &on_form)),
        &["col"],
        &["long form"],
        &[],
    );
}

/// A second fault beside one that is told stays, whichever is drawn or listed first.
#[test]
fn a_second_fault_is_never_left_out() {
    // a line too wide in a card too low: the group needs more both ways, and says both
    let wide = text("wide", "Bookings by the hour and by the day")
        .replace("font-size", "style='white-space:nowrap' font-size");
    for inner in [wide.clone() + &text("long", ROOMS), text("long", ROOMS) + &wide] {
        let (_, reply) = tells(
            &at(60, 60, &card("two", "width:150px; height:60px", &inner)),
            &["two"],
            &[],
            &[],
        );
        let told = &reply["data"]["overflow"][0];
        for side in [0, 1] {
            assert!(told["needs"][side].as_f64() > told["has"][side].as_f64(), "{told}");
        }
    }
    // a label put over the card's text, or below the card where its text runs, before it or after
    for (y, on) in [(76, "text head stray"), (134, "text long stray")] {
        let stray = format!("<text id='stray' x='75' y='{y}' font-size='12'>Draft of today</text>");
        tells(&(low() + &stray), &["low"], &[], &[on]);
        let (_, reply) = made(&(stray + &low()));
        assert!(faults(&reply).2.contains(&on.to_owned()), "{reply:#}");
    }
    // a label that begins on the card and runs out of it by itself
    let stray = "<text id='stray' x='150' y='76' font-size='12'>A note that runs out at the right</text>";
    let (_, reply) = made(&(low() + stray));
    let told = faults(&reply);
    assert_eq!((told.0.len(), told.1), (1, vec!["stray rect".to_owned()]), "{reply:#}");
    // past the right edge, and struck through by the top one
    let struck =
        "<rect id='form' x='60' y='60' width='160' height='40' fill='#EEF2F7' stroke='#9AA8BC'/><text id='line' \
                  x='75' y='66' font-size='16'>Bookings by the hour and by the day</text>";
    let (_, reply) = made(struck);
    let told = faults(&reply);
    assert_eq!(
        (told.1, told.2),
        (vec!["line form".to_owned()], vec!["edge form line".to_owned()]),
        "{reply:#}"
    );
    // rows of a stated height do not move for a larger card, nor does a child with a place of its own
    let fixed = grid("grid-template-rows:60px 60px");
    tells(&fixed, &["c0"], &[], &["text long rect", "text long t2"]);
    let own = grid("").replace(
        "<g id='c1'",
        "<text id='own' x='10' y='100' font-size='12'>Draft of today</text><g id='c1'",
    );
    let (_, reply) = made(&own);
    assert!(faults(&reply).2.contains(&"text long own".to_owned()), "{reply:#}");
}

/// Of two groups too small, one in the other, `overflow` names the outer; the inner's text stays told.
#[test]
fn a_group_too_small_in_another_is_told() {
    let inner = card("inner", "height:40px; flex-shrink:0", &text("long", ROOMS));
    let outer = |more: &str| {
        at(
            60,
            60,
            &card(
                "outer",
                &format!("width:220px; {more}"),
                &(text("head", "Rooms") + &inner),
            ),
        )
    };
    tells(&outer("height:50px"), &["outer"], &["long rect"], &[]);
    tells(&outer(""), &["inner"], &[], &[]);
}

/// What is left out is left out of that reply only: a `check` right after it, a batch and the reply
/// of the next call tell it.
#[test]
fn a_check_after_it_tells_the_pair() {
    let (s, reply) = tells(&low(), &["low"], &[], &[]);
    let found = checked(&s);
    assert_eq!((found.len(), &found[0]["detail"]), (1, &json!("edge")), "{found:?}");
    assert_eq!(found[0]["other"], row(&reply, "$long")[1]);
    let next = ok(
        &s,
        "ppt_set_shape",
        json!({"doc": "d1", "items": [{"target": "$head", "x": 71}]}),
    );
    assert_eq!(next["checks"]["collisions"], json!(found), "{next:#}");
    let (s, _) = made(&grid(""));
    // (past its card, under the next one, and over the text of that)
    assert_eq!(checked(&s).len(), 3, "{:?}", checked(&s));
    // a batch's checks are of the deck after all its ops
    let (s, _) = made("<rect x='600' y='400' width='40' height='40' fill='#EEF2F7'/>");
    let svg = crate::slides_add_svg::svg(&low());
    let op = json!({"tool": "ppt_add_svg", "arguments": {"doc": "d1", "slide": "$s", "svg": svg}});
    let batch = call(&s, "batch", json!({"ops": [op]}));
    assert_eq!(batch["checks"]["collisions"].as_array().unwrap().len(), 1, "{batch:#}");
}
