//! What `ppt_add_svg` says it made (made-up drawings; decision svg-reply-lists-2026-12-26): a row
//! per shape, the texts at an edge; and the weight a read then gives (text-weight-read-2026-12-26)
//! and the faces with no bold a changing call tells (no-bold-fact-2026-12-26).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_add_svg::{add, made, row, svg};
use crate::slides_tiles::ok;
use serde_json::{json, Value};

/// Each shape made: its ref or its text's start, its id, what it is, its box, its text's look; as
/// geometry then reads it.
#[test]
fn each_shape_made_has_a_row_in_drawing_order() {
    let (s, reply) = made(
        "<rect id='band' x='60' y='150' width='380' height='70' fill='#156082'/><circle cx='600' cy='200' r='40' \
         fill='red'/><text x='70' y='300' font-size='16' font-weight='bold'>Room bookings for the second floor</text>\
         <text id='part' x='70' y='340' font-size='14'>Free <tspan font-weight='bold' font-size='11'>today</tspan>\
         </text><g id='both'><line x1='500' y1='300' x2='600' y2='320' stroke='#000'/><path d='M500 400 L560 400 \
         L530 440 L510 440 Z' fill='blue'/></g><text x='70' y='400' font-size='12'>One<tspan x='70' dy='14'>two\
         </tspan></text>",
    );
    let rows = reply["data"]["made"].as_array().unwrap();
    let column = |n: usize| -> Vec<&Value> { rows.iter().map(|r| &r[n]).collect() };
    assert_eq!(
        column(0),
        [
            "$band",
            "",
            "Room bookings for the se\u{2026}",
            "$part",
            "$both",
            "",
            "",
            "One two"
        ]
    );
    assert_eq!(json!(column(1)), reply["created"]);
    assert_eq!(
        column(2),
        ["rect", "ellipse", "text", "text", "group", "line", "freeform", "text"]
    );
    let looks: Vec<Option<&str>> = rows.iter().map(|r| r.get(4).and_then(Value::as_str)).collect();
    let texts = [Some("16 bold"), Some("11/14 part bold"), Some("12, 2 lines")];
    assert_eq!(looks, [None, None, texts[0], texts[1], None, None, None, texts[2]]);
    // the boxes are the ones a read gives, to a tenth
    let read = ok(
        &s,
        "ppt_read_slides",
        json!({"doc": "d1", "detail": "geometry", "slides": ["$s"]}),
    );
    let entries = read["data"].as_array().unwrap();
    for made in rows {
        let entry = entries.iter().find(|e| e["id"] == made[1]).unwrap();
        for (n, side) in ["x", "y", "w", "h"].iter().enumerate() {
            let (said, read) = (made[3][n].as_f64().unwrap(), entry["box"][side].as_f64().unwrap());
            assert!((said - read).abs() < 0.07, "{made} {entry}");
        }
    }
    // a text that begins as a ref does is not one
    let (_, price) = made("<text x='70' y='300' font-size='16'>$revenue</text>");
    assert_eq!(price["data"]["made"][0][0], "'$revenue'");
    // and says their weight, nothing of a text that is not bold
    let weight = |name: &str| {
        entries
            .iter()
            .find(|e| e["id"] == row(&reply, name)[1])
            .unwrap()
            .get("bold")
    };
    assert_eq!(weight("Room bookings for the se\u{2026}"), Some(&json!(true)));
    assert_eq!(weight("$part"), Some(&json!("mixed")));
    assert_eq!((weight("One two"), weight("$band")), (None, None));
}

/// Of a drawing of more shapes than the reply lists the texts stay first, then the shapes with an
/// id; the rest is counted, with the call that reads it.
#[test]
fn a_large_drawing_keeps_its_texts_and_counts_the_rest() {
    let mut inner = String::new();
    for n in 0..70 {
        inner.push_str(&format!(
            "<rect x='{}' y='20' width='5' height='5' fill='red'/>",
            n * 10
        ));
    }
    inner.push_str("<rect id='last' x='20' y='60' width='50' height='5' fill='red'/>");
    inner.push_str("<text x='20' y='200' font-size='12'>Water</text>");
    let (s, reply) = made(&inner);
    assert_eq!(reply["created"].as_array().unwrap().len(), 72);
    assert_eq!(reply["data"]["made"].as_array().unwrap().len(), 60);
    let (last, water) = (&row(&reply, "$last")[1], &row(&reply, "Water")[1]);
    assert_eq!((last, water), (&reply["created"][70], &reply["created"][71]));
    let more = &reply["data"]["made_left_out"];
    assert_eq!(more["shapes"], json!(12));
    let call = &more["try_call"];
    ok(&s, call["tool"].as_str().unwrap(), call["arguments"].clone());
}

const BAND: &str = "<rect id='band' x='100' y='100' width='200' height='60' fill='#eee'/>";

fn edges(inner: &str) -> Value {
    made(inner).1["data"].get("edges").cloned().unwrap_or(json!([]))
}

/// A text past the edge of what it stands on is named, or one with little to spare there; by the
/// side it grows towards.
#[test]
fn a_text_past_an_edge_or_nearly_is_named() {
    let long = "Bookings by the hour and by the day";
    let text = |at: &str, words: &str| format!("{BAND}<text {at} y='135' font-size='16'>{words}</text>");
    let past = edges(&text("x='120'", long));
    assert_eq!(past.as_array().unwrap().len(), 1, "{past}");
    assert!(
        past[0]["past"].as_f64().unwrap() > 20.0 && past[0].get("side").is_none(),
        "{past}"
    );
    let left = edges(&text("x='280' text-anchor='end'", long));
    assert_eq!(left[0]["side"], "left", "{left}");
    // a text far too long is still of the form it begins on, though its middle is off it
    assert_eq!(edges(&text("x='290'", long))[0]["of"], past[0]["of"]);
    // little to spare: measured, then put 3 points before the edge
    let (_, reply) = made(&text("x='110'", "Bookings"));
    let width = row(&reply, "Bookings")[3][2].as_f64().unwrap();
    assert!(reply["data"].get("edges").is_none(), "{reply:#}");
    let near = edges(&text(&format!("x='{}'", 297.0 - width), "Bookings"));
    assert!((near[0]["spare"].as_f64().unwrap() - 3.0).abs() < 0.2, "{near}");
    // and before the slide's edge; past that the checks say it
    let alone = |x: f64| made(&format!("<text x='{x}' y='300' font-size='16'>Bookings</text>")).1;
    let near = alone(957.0 - width);
    assert_eq!(near["data"]["edges"][0]["of"], "slide", "{near:#}");
    let past = alone(970.0 - width);
    assert!(past["data"].get("edges").is_none(), "{past:#}");
    assert_eq!(past["checks"]["off_slide"].as_array().unwrap().len(), 1, "{past:#}");
}

/// What is meant to be near an edge is not named: text that ends at its place by a card's or a
/// column's right side, text in the middle with even margins, a tile's large number.
#[test]
fn a_card_a_table_and_tiles_name_no_edge() {
    let card = format!(
        "{BAND}<rect x='100' y='100' width='6' height='60' fill='red'/><text x='112' y='120' font-size='14' \
         font-weight='bold'>Room bookings</text><text x='112' y='150' font-size='10'>Every morning</text><text \
         x='298' y='150' font-size='10' text-anchor='end'>Week 12</text><text x='300' y='120' font-size='10' \
         text-anchor='end'>12 %</text>"
    );
    assert_eq!(edges(&card), json!([]));
    let mut table = String::new();
    for (n, name) in ["Upper hall", "Lower hall", "Library", "Garden room"]
        .iter()
        .enumerate()
    {
        let y = 60 + n * 26;
        table.push_str(&format!(
            "<rect x='60' y='{y}' width='400' height='26' fill='#eee'/><text x='66' y='{0}' font-size='12'>{name}\
             </text><text x='300' y='{0}' font-size='12' text-anchor='end'>{n}20</text><text x='456' y='{0}' \
             font-size='12' text-anchor='end'>{n}4 %</text>",
            y + 17
        ));
    }
    assert_eq!(edges(&table), json!([]));
    let tile = "<rect x='60' y='60' width='110' height='90' rx='8' fill='#eee'/><text x='115' y='108' font-size='36' \
                font-weight='bold' text-anchor='middle'>1,284</text><text x='115' y='134' font-size='11' \
                text-anchor='middle'>bookings this month</text>";
    assert_eq!(edges(tile), json!([]));
}

/// The texts named are at most twelve, the others counted.
#[test]
fn many_edges_are_counted() {
    let one = |n: usize| {
        let y = 10 + n * 30;
        format!(
            "<rect x='60' y='{y}' width='60' height='20' fill='#eee'/><text x='64' y='{}' font-size='12'>Bookings \
             by the hour</text>",
            y + 14
        )
    };
    let (_, reply) = made(&(0..15).map(one).collect::<String>());
    assert_eq!(reply["data"]["edges"].as_array().unwrap().len(), 12);
    assert_eq!(reply["data"]["edges_left_out"], json!(3));
}

/// Bold in a face with no bold is told once a reply, by the shapes touched; a face that has one,
/// one heavy as it is and one not known are not.
#[test]
fn bold_in_a_face_with_no_bold_is_told() {
    let text = |y: u32, face: &str, weight: &str| {
        format!(
            "<text id='t{y}' x='60' y='{y}' font-size='16' font-family='{face}' font-weight='{weight}'>Water</text>"
        )
    };
    let (s, reply) = made(&format!(
        "{}{}{}{}{}{}",
        text(60, "Calibri Light", "bold"),
        text(90, "Calibri Light", "bold"),
        text(120, "Calibri Light", "normal"),
        text(150, "Calibri", "bold"),
        text(180, "Segoe UI Black", "bold"),
        text(210, "Nosuchface", "bold"),
    ));
    let id = |y: u32| row(&reply, &format!("$t{y}"))[1].clone();
    let both = json!({"Calibri Light": [id(60), id(90)]});
    assert_eq!(reply["checks"]["no_bold"], both, "{reply:#}");
    assert!(reply["checks"]["no_bold_note"].is_string());
    // another shape's is not told again; check tells every shape's
    let again = add(&s, &svg(&text(300, "Calibri", "bold")), json!({}));
    assert!(again["checks"].get("no_bold").is_none(), "{again:#}");
    let checked = ok(&s, "check", json!({"doc": "d1", "slides": ["$s"]}));
    assert_eq!(checked["data"]["no_bold"], both);
    // made bold by another tool
    let item = json!({"target": "$t120", "bold": true});
    let bold = ok(&s, "ppt_format_text", json!({"doc": "d1", "items": [item]}));
    assert_eq!(bold["checks"]["no_bold"], json!({"Calibri Light": [id(120)]}));
}
