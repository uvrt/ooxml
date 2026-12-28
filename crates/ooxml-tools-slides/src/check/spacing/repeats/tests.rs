#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use serde_json::json;

/// A gap between two neighbours, `gap` in hundredths of a point; `texts` of them hold text.
fn between(axis: &'static str, gap: i64, texts: u8, name: usize) -> Spacing {
    Spacing {
        kind: "between",
        shapes: vec![format!("1.{name}"), format!("1.{}", name + 100)],
        gap: gap * 127,
        place: Some(axis),
        frame: None,
        also: Vec::new(),
        texts,
    }
}

fn many(count: usize, axis: &'static str, gap: i64, texts: u8) -> Vec<Spacing> {
    (0..count).map(|n| between(axis, gap, texts, n)).collect()
}

fn of(mut found: Vec<Spacing>, slides: usize) -> Listed {
    found.sort_by_key(|s| s.gap);
    listed(&found, Caps::of(slides))
}

fn counts(listed: &Listed) -> Vec<(u64, f64)> {
    let one = |e: &Value| (e["count"].as_u64().unwrap_or(1), e["gap"].as_f64().unwrap());
    listed.entries.iter().map(one).collect()
}

#[test]
fn a_repeated_gap_is_one_entry_and_the_crowded_one_is_seen() {
    let mut found = many(16, "x", 300, 1);
    found.push(between("y", 500, 2, 50));
    let listed = of(found, 6);
    assert_eq!(
        listed.entries,
        [
            json!({"count": 16, "axis": "x", "gap": 3.0,
                   "pairs": [["1.0", "1.100"], ["1.1", "1.101"], ["1.2", "1.102"]]}),
            json!({"between": ["1.50", "1.150"], "axis": "y", "gap": 5.0}),
        ]
    );
    assert!(listed.repeated);
    assert_eq!(listed.left_out, 0);
}

#[test]
fn two_repeated_gaps_and_two_axes_are_entries_of_their_own() {
    let mut found = many(5, "x", 300, 1);
    found.extend(many(4, "x", 600, 1));
    found.extend(many(3, "y", 300, 1));
    assert_eq!(counts(&of(found, 6)), [(5, 3.0), (3, 3.0), (4, 6.0)]);
}

#[test]
fn the_same_gap_is_within_a_quarter_point_of_the_smallest() {
    let gaps = |all: &[i64]| all.iter().enumerate().map(|(n, g)| between("x", *g, 1, n)).collect();
    // no chain: 3.4 is near 3.2, and not the same as 3.0
    assert_eq!(counts(&of(gaps(&[300, 320, 325, 340]), 6)), [(3, 3.0), (1, 3.4)]);
    // twice is not a pattern: today's entries
    let twice = of(gaps(&[300, 300]), 6);
    assert_eq!(counts(&twice), [(1, 3.0), (1, 3.0)]);
    assert!(!twice.repeated && twice.entries[0].get("between").is_some());
}

#[test]
fn a_gap_between_two_texts_is_not_that_of_a_dot_and_its_text() {
    let mut found = many(16, "y", 300, 1);
    found.push(between("y", 300, 2, 50));
    found.extend(many(3, "y", 300, 0));
    let listed = of(found, 6);
    assert_eq!(counts(&listed), [(16, 3.0), (1, 3.0), (3, 3.0)]);
    assert_eq!(listed.entries[1]["between"], json!(["1.50", "1.150"]));
}

#[test]
fn the_caps_count_repeated_gaps_apart_and_one_slide_lists_more() {
    // 14 gaps that do not repeat, half a point apart, and 7 that do, all nearer
    let mut found: Vec<Spacing> = (0..14).map(|n| between("y", 400 + 50 * n, 2, 0)).collect();
    for group in 0..7 {
        found.extend(many(3, "x", 50 * group, 1));
    }
    let several = of(found.clone(), 2);
    assert_eq!(several.entries.len(), 12 + 6);
    assert_eq!(several.left_out, 2 + 3);
    let one = of(found, 1);
    assert_eq!(one.entries.len(), 14 + 7);
    assert_eq!(one.left_out, 0);
}

#[test]
fn padding_and_clearances_repeat_by_edge() {
    let one = |kind, frame, edge, shapes: &[&str], gap: i64| Spacing {
        kind,
        shapes: shapes.iter().map(|s| (*s).to_owned()).collect(),
        gap: gap * 127,
        place: edge,
        frame,
        also: Vec::new(),
        texts: 0,
    };
    let area = Some("content_area");
    let mut found: Vec<Spacing> = ["1.1", "1.2", "1.3", "1.4"]
        .iter()
        .map(|s| one("clearance", area, Some("top"), &[s], -320))
        .collect();
    found.push(one("clearance", area, Some("left"), &["1.1"], -320));
    found.push(one("clearance", Some("footer"), None, &["1.4"], 200));
    for holder in ["1.5", "1.6", "1.7"] {
        found.push(one("inside", None, Some("left"), &[holder, "1.9"], 400));
    }
    assert_eq!(
        of(found, 6).entries,
        [
            json!({"count": 4, "clearance": "content_area", "edge": "top", "gap": -3.2, "shapes": ["1.1", "1.2", "1.3"]}),
            json!({"clearance": "content_area", "shape": "1.1", "edge": "left", "gap": -3.2}),
            json!({"clearance": "footer", "shape": "1.4", "gap": 2.0}),
            json!({"count": 3, "edge": "left", "padding": 4.0, "pairs": [["1.5", "1.9"], ["1.6", "1.9"], ["1.7", "1.9"]]}),
        ]
    );
}
