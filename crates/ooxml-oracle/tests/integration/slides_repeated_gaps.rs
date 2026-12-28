//! `check`'s spacing on a drawing where a small gap repeats (made-up; decision
//! spacing-repeats-2026-12-28): the one crowded gap between two texts is listed, the dots and
//! their texts are one entry.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_add_svg::made;
use crate::slides_tiles::ok;
use serde_json::{json, Value};

/// An explanation, a heading close below it, and 4 by 4 dots with a text under each.
fn drawing() -> String {
    let mut out = "<text x='40' y='60' font-size='12'>How the four regions did this year</text>\
                   <text x='40' y='78' font-size='14' font-weight='bold'>Sites by region</text>"
        .to_owned();
    for n in 0..16 {
        let (x, y) = (120 + 200 * (n % 4), 140 + 90 * (n / 4));
        out.push_str(&format!(
            "<circle cx='{x}' cy='{y}' r='6' fill='#156082'/>\
             <text x='{x}' y='{}' font-size='12' text-anchor='middle'>Site {}</text>",
            y + 20,
            n + 1
        ));
    }
    out
}

#[test]
fn the_crowded_gap_is_listed_beside_sixteen_dots_and_their_texts() {
    let (session, reply) = made(&drawing());
    let shapes = reply["data"]["made"].as_array().unwrap();
    let named = |start: &str| {
        let row = shapes.iter().find(|r| r[0].as_str().unwrap().contains(start)).unwrap();
        row[1].clone()
    };
    let checked = ok(
        &session,
        "check",
        json!({"doc": "d1", "slides": ["$s"], "include": [], "spacing": 8}),
    );
    let data = &checked["data"];
    println!("{:#}", data["spacing"]);
    let found = data["spacing"].as_array().unwrap();
    let crowded = json!([named("How the four"), named("Sites by")]);
    assert!(found.iter().any(|e| e["between"] == crowded), "{data:#}");
    let dots: Vec<&Value> = found.iter().filter(|e| e.get("count").is_some()).collect();
    assert_eq!(dots.len(), 1, "{data:#}");
    assert_eq!((&dots[0]["count"], &dots[0]["axis"]), (&json!(16), &json!("y")));
    assert_eq!(dots[0]["pairs"].as_array().unwrap().len(), 3);
    assert_eq!(found.len(), 2, "{data:#}");
    assert!(data.get("spacing_left_out").is_none());
    assert!(data["spacing_note"].as_str().unwrap().contains("; count: how often"));
}
