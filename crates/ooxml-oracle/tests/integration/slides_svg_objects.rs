//! Shapes the slide has already placed by a drawing (`<use href="$gaps"/>` in `ppt_add_svg`) through a host, on
//! made-up slides: a table as wide as its place and as tall as its text, what is below it moved down, a chart
//! and a picture sized with the others, what a group too small says, what is refused; and a table without a
//! box, which waits in the content area.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_add_svg::{add, row, slide, svg};
use crate::slides_cell_icons::{after, run, said, MARKS, TABLE};
use crate::slides_host::{call, session};
use crate::slides_icons_follow::icons;
use crate::slides_tiles::{ok, part, DECK};
use ooxml_host::HostSession;
use serde_json::{json, Value};

/// A column 400 wide at (60, 100): a head, `inner` and a note 16 below it.
fn column(more: &str, inner: &str) -> String {
    svg(&format!(
        "<g id='col' transform='translate(60 100)' style='display:flex; flex-direction:column; gap:16px; width:400px; \
         {more}'><rect id='head' height='20' fill='#eee'/>{inner}<rect id='note' height='30' fill='#eee'/></g>"
    ))
}

/// `placed` of `reply`: the row of the shape at `address`.
fn frame(reply: &Value, address: &str) -> [f64; 4] {
    let rows = said(reply, "/data/placed")
        .as_array()
        .unwrap_or_else(|| panic!("{reply:#}"));
    let row = rows.iter().find(|r| r[1] == address).unwrap();
    [0, 1, 2, 3].map(|n| row[3][n].as_f64().unwrap())
}

fn top(reply: &Value, name: &str) -> f64 {
    row(reply, name)[3][1].as_f64().unwrap()
}

/// The refusal of a drawing with `inner` on `$s`: its message.
fn refused(s: &HostSession, inner: &str) -> String {
    let before = slide(s);
    let reply = add(s, &svg(inner), json!({}));
    assert_eq!(reply["ok"], json!(false), "{reply:#}");
    assert_eq!(slide(s), before);
    reply["error"]["message"].as_str().unwrap().to_owned()
}

/// The table of three rows on `$s`, wider than it will be.
fn table() -> HostSession {
    after(DECK, &[TABLE])
}

#[test]
fn a_table_gets_its_place_and_the_note_goes_below_it() {
    let s = table();
    let before = slide(&s);
    let reply = add(&s, &column("", "<use href='$t'/>"), json!({"key": "k1"}));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(said(&reply, "/changed"), &json!(["259.4"]));
    assert_eq!(
        said(&reply, "/data/placed/0"),
        &json!(["$t", "259.4", "table", [60, 136, 400, 86.4]])
    );
    assert_eq!(top(&reply, "$note"), 136.0 + 86.4 + 16.0);
    assert_eq!(reply["created"].as_array().unwrap().len(), 3, "{reply:#}");
    assert!(!reply["created"].to_string().contains("259.4\""));
    let after = slide(&s);
    assert_eq!(after.matches("<a:tbl>").count(), 1);
    // the columns in their shares, one to five; still below what is drawn after it
    let widths = ["846667", "4233333"];
    assert!(
        widths.iter().all(|w| after.contains(&format!("<a:gridCol w=\"{w}\""))),
        "{after}"
    );
    assert!(after.find("<a:tbl>") < after.find("name=\"head\""));
    let again = add(&s, &column("", "<use href='$t'/>"), json!({"key": "k1"}));
    assert_eq!(again["changed"], reply["changed"], "{again:#}");
    assert!(slide(&s) == after, "the same key does nothing again");
    ok(&s, "undo", json!({"doc": "d1"}));
    assert!(slide(&s) == before, "one step");
}

#[test]
fn a_narrow_table_is_as_tall_as_its_lines_and_its_icons_go_along() {
    let words = "Check every door on the ground floor and write down which of them does not close";
    let s = after(DECK, &[TABLE, MARKS]);
    let text = json!({"doc": "d1", "items": [{"target": "$t/cell2,1", "text": words}]});
    ok(&s, "ppt_set_text", text);
    let was = icons(&s);
    let place = |width: u32| {
        let reply = add(&s, &column("", &format!("<use href='$t' width='{width}'/>")), json!({}));
        let [.., w, h] = frame(&reply, "259.4");
        assert_eq!(w, f64::from(width));
        assert!((top(&reply, "$note") - (136.0 + h + 16.0)).abs() < 0.11, "{reply:#}");
        h
    };
    // (a second drawing places it again)
    let (wide, narrow) = (place(400), place(180));
    assert!(narrow > wide + 20.0, "{wide} {narrow}");
    assert_ne!(icons(&s), was);
    assert_eq!(slide(&s).matches("<a:tbl>").count(), 1);
}

#[test]
fn a_table_with_a_share_fills_it_and_none_is_lower_than_its_text() {
    let s = table();
    // stated heights of its rows give way: each its text's, then the rest shared below the header
    let tall = json!({"doc": "d1", "target": "$t", "action": "set_heights", "rows": [1], "sizes": [60]});
    ok(&s, "ppt_edit_table", tall);
    let before = slide(&s);
    assert!(before.contains("<a:tr h=\"762000\""), "{before}");
    add(
        &s,
        &column("height:248px", "<use href='$t' style='flex:1'/>"),
        json!({}),
    );
    assert!(slide(&s) != before);
    ok(&s, "undo", json!({"doc": "d1"}));
    assert!(slide(&s) == before, "its place and its rows' heights are back");
    let reply = add(
        &s,
        &column("height:248px", "<use href='$t' style='flex:1'/>"),
        json!({}),
    );
    assert_eq!(frame(&reply, "259.4"), [60.0, 136.0, 400.0, 166.0]);
    let xml = slide(&s);
    let rows: Vec<&str> = xml
        .split("<a:tr h=\"")
        .skip(1)
        .map(|r| r.split('"').next().unwrap())
        .collect();
    assert_eq!(rows[0], "274320", "{rows:?}");
    assert!(rows[1..].iter().all(|r| *r == "611293" || *r == "611294"), "{rows:?}");
    assert!(said(&reply, "/data/overflow").is_null());
    for inner in ["<use href='$t' style='flex:1'/>", "<use href='$t' height='30'/>"] {
        let reply = add(&s, &column("height:120px", inner), json!({}));
        assert_eq!(frame(&reply, "259.4")[3], 86.4, "{inner}");
        let told = said(&reply, "/data/overflow/0");
        assert_eq!(
            (&told["needs"], &told["has"]),
            (&json!([400, 168.4]), &json!([400, 120])),
            "{reply:#}"
        );
        let largest = json!({"part": "259.4", "size": [400, 86.4], "tallest_row": [1, 21.6]});
        assert_eq!(told["largest"], largest);
    }
}

#[test]
fn a_chart_a_picture_and_a_shape_are_placed_too() {
    let s = table();
    let chart = json!({"doc": "d1", "target": "$s", "action": "add", "chart_type": "column", "box": {"x": 500, "y": 20, "w": 300, "h": 200},
        "categories": ["A", "B"], "data": [{"name": "Doors", "values": [3, 4]}], "ref": "chart"});
    ok(&s, "edit_chart", chart);
    run(
        &s,
        r#"ppt_add_picture {"slide": "$s", "items": [{"image": "b2", "box": {"x": 5, "y": 5, "w": 20, "h": 40}, "ref": "pin"}]}
        ppt_add_shape {"slide": "$s", "items": [{"preset": "rect", "box": {"x": 5, "y": 5, "w": 90, "h": 40}, "ref": "tile"},
         {"preset": "rect", "box": {"x": 700, "y": 400, "w": 90, "h": 40}, "ref": "far"}]}
        ppt_add_connector {"slide": "$s", "items": [{"kind": "straight", "from": {"shape": "$tile"}, "to": {"shape": "$far"}}]}"#,
    );
    let line = |s: &HostSession| {
        let xml = slide(s);
        let own = xml.split("<p:cxnSp>").nth(1).unwrap().to_owned();
        own[own.find("<a:xfrm").unwrap()..own.find("</a:xfrm>").unwrap()].to_owned()
    };
    let was = line(&s);
    let inner = "<g transform='translate(40 200)' style='display:flex; gap:20px; width:620px; height:180px'><use \
                 href='$chart' style='flex:2'/><use href='$tile' style='flex:1'/><use href='$pin' height='100'/></g>";
    let reply = add(&s, &svg(inner), json!({}));
    let at = |name: &str| {
        let rows = said(&reply, "/data/placed").as_array().unwrap();
        rows.iter()
            .find(|r| r[0] == name)
            .unwrap_or_else(|| panic!("{reply:#}"))
            .clone()
    };
    // (50 for the picture, 40 of gaps: 530 shared two to one)
    assert_eq!(at("$chart")[2], "chart");
    assert_eq!(at("$chart")[3], json!([40, 200, 353.3, 180]));
    assert_eq!(at("$tile")[3], json!([413.3, 200, 176.7, 180]));
    assert_eq!(at("$pin")[3], json!([610, 200, 50, 100]));
    assert!(
        reply["summary"].as_str().unwrap().starts_with("Placed 3 shape(s)"),
        "{reply:#}"
    );
    assert_ne!(line(&s), was, "its connector follows");
}

#[test]
fn outside_a_group_x_y_and_width_place_it() {
    let s = table();
    let reply = add(&s, &svg("<use href='259.4' x='30' y='40' width='200'/>"), json!({}));
    assert_eq!(
        said(&reply, "/data/placed/0"),
        &json!(["", "259.4", "table", [30, 40, 200, 86.4]])
    );
    // the box of the call places what is drawn in it
    let half = json!({"box": {"x": 480, "y": 270, "w": 480, "h": 270}});
    let reply = add(&s, &svg("<use href='$t' x='0' y='20' width='600'/>"), half);
    assert_eq!(frame(&reply, "259.4"), [480.0, 280.0, 300.0, 86.4]);
}

#[test]
fn what_cannot_be_placed_is_refused_with_a_way_out() {
    let s = table();
    run(
        &s,
        r#"ppt_add_shape {"slide": "$s", "items": [{"preset": "rect", "box": {"x": 5, "y": 5, "w": 90, "h": 40}, "ref": "a"},
         {"preset": "rect", "box": {"x": 105, "y": 5, "w": 90, "h": 40}, "ref": "b"},
         {"preset": "rect", "box": {"x": 205, "y": 5, "w": 90, "h": 40}, "ref": "turned"}]}
        ppt_set_shape {"items": [{"targets": ["$turned"], "rotation": 20}]}
        ppt_add_connector {"slide": "$s", "items": [{"kind": "straight", "from": {"shape": "$a"}, "to": {"shape": "$b"}, "ref": "line"}]}
        ppt_add_shape {"slide": "s:258", "items": [{"preset": "rect", "box": {"x": 5, "y": 5, "w": 90, "h": 40}, "ref": "other"}]}"#,
    );
    let group = |inner: &str| format!("<g style='display:flex; width:300px'>{inner}</g>");
    let says = |href: &str| refused(&s, &group(&format!("<use href='{href}'/>")));
    assert!(says("$gone").contains("$gone"), "{}", says("$gone"));
    assert!(says("259.99").contains("no shape"), "{}", says("259.99"));
    assert!(says("$other").contains("is not on s:259"), "{}", says("$other"));
    assert!(says("$turned").contains("is turned or mirrored"), "{}", says("$turned"));
    assert!(says("$line").contains("is a connector"), "{}", says("$line"));
    let twice = refused(&s, &group("<use href='$t'/><use href='259.4'/>"));
    assert!(twice.contains("is placed twice"), "{twice}");
    assert!(refused(&s, "<use href='$t'/>").contains("display:flex"));
    ok(
        &s,
        "ppt_arrange",
        json!({"doc": "d1", "action": "group", "targets": ["$a", "$b"], "ref": "both"}),
    );
    let inside = says("$a");
    assert!(inside.contains("is in the group 259."), "{inside}");
    // an SVG given as a blob has no refs
    let blob = s.add_blob(
        svg(&group("<use href='$t'/>")).into_bytes().into(),
        "a.svg",
        Some("image/svg+xml"),
    );
    let reply = call(
        &s,
        "ppt_add_svg",
        json!({"doc": "d1", "slide": "$s", "image": blob.unwrap().to_string()}),
    );
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("give its text as svg"),
        "{reply:#}"
    );
}

/// The brief of it all: one batch adds the table without a box and the drawing around it.
#[test]
fn one_batch_adds_a_table_and_the_drawing_that_places_it() {
    let s = session(DECK);
    ok(
        &s,
        "ppt_add_slide",
        json!({"doc": "d1", "layout": "Title and Content", "ref": "s"}),
    );
    let (before, body) = (part(&s, "/slides/"), slide(&s));
    let data = json!([["Door", "State"], ["North", "Closed"], ["South", "Open"]]);
    let ops = json!([
        {"tool": "ppt_add_table", "arguments": {"doc": "d1", "slide": "$s", "data": data, "ref": "gaps"}},
        {"tool": "ppt_add_svg", "arguments": {"doc": "d1", "slide": "$s", "svg": column("", "<use href='$gaps'/>")}},
    ]);
    let reply = ok(&s, "batch", json!({"ops": ops}));
    let xml = slide(&s);
    assert_eq!(xml.matches("<a:tbl>").count(), 1, "{reply:#}");
    assert!(xml.contains("<a:off x=\"762000\" y=\"1727200\"/>"), "{xml}");
    // the empty body is gone, the empty title stays
    let (had, has) = (body.matches("<p:ph").count(), xml.matches("<p:ph").count());
    assert_eq!((has, xml.contains("type=\"title\"")), (had - 1, true), "{xml}");
    ok(&s, "undo", json!({"doc": "d1"}));
    assert!(part(&s, "/slides/") == before, "one step");
    // the table's op refused, the drawing says so
    let ops = json!([
        {"tool": "ppt_add_table", "arguments": {"doc": "d1", "slide": "$s", "data": data, "style": "No such", "ref": "late"}},
        {"tool": "ppt_add_svg", "arguments": {"doc": "d1", "slide": "$s", "svg": column("", "<use href='$late'/>")}},
    ]);
    let reply = call(&s, "batch", json!({"ops": ops, "atomic": true}));
    assert_eq!(reply["ok"], json!(false), "{reply:#}");
    assert!(part(&s, "/slides/") == before, "{reply:#}");
    let reply = call(&s, "batch", json!({"ops": ops, "atomic": false}));
    assert!(reply.to_string().contains("ops[0]"), "{reply:#}");
    assert!(part(&s, "/slides/") == before, "{reply:#}");
}

#[test]
fn a_table_without_a_box_says_where_it_is() {
    let s = session(DECK);
    ok(
        &s,
        "ppt_add_slide",
        json!({"doc": "d1", "layout": "Title and Content", "ref": "s"}),
    );
    let table = json!({"doc": "d1", "slide": "$s", "data": [["Door", "State"], ["North", "Closed"]]});
    let mut measured = table.clone();
    measured["measure"] = json!(true);
    assert!(said(&ok(&s, "ppt_add_table", measured), "/data/fits") == &json!(true));
    let reply = ok(&s, "ppt_add_table", table.clone());
    let summary = reply["summary"].as_str().unwrap();
    assert!(
        summary.contains("no box given: put in the content area, from x "),
        "{summary}"
    );
    assert_eq!(reply["removed"].as_array().unwrap().len(), 1, "{reply:#}");
    // a batch's short reply says it too
    let ops = json!([{"tool": "ppt_add_table", "arguments": table}]);
    let short = ok(&s, "batch", json!({"ops": ops}));
    assert!(short.to_string().contains("no box given"), "{short:#}");
    // no empty placeholder is there now, and none is taken for one
    assert!(!short.to_string().contains("removed"), "{short:#}");
    let on = json!({"doc": "d1", "slide": "L1", "rows": 2, "columns": 2});
    let refused = call(&s, "ppt_add_table", on);
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no content area"),
        "{refused:#}"
    );
}

#[test]
fn a_table_below_a_card_with_a_look_is_where_it_is_below_the_same_card_written_out() {
    let drawn = |card: &str| {
        let s = table();
        let look = "fill #123456; line #FF0000 0.75; text 20";
        let looks = json!([{"name": "card", "look": look}]);
        ok(&s, "ppt_set_theme", json!({"doc": "d1", "looks": looks}));
        let card = format!("<g id='card' {card}><text>A made-up title</text></g><use href='$t'/>");
        let reply = add(&s, &column("", &card), json!({}));
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
        (
            frame(&reply, "259.4"),
            top(&reply, "$note"),
            slide(&s).contains("gave=\""),
        )
    };
    let look = drawn("look='card' style='display:flex; padding:10px'");
    let out = "display:flex; padding:10px; background:#123456; border:0.75px solid red; font-size:20px";
    let stated = drawn(&format!("style='{out}'"));
    assert!(look.2 && !stated.2);
    assert_eq!((look.0, look.1), (stated.0, stated.1));
    assert!(look.0[1] > 136.0 + 20.0 + 20.0, "{look:?}");
}
