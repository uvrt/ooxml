#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use serde_json::json;

const PT: f64 = 12700.0;
const SLIDE: (f64, f64) = (9_144_000.0, 6_858_000.0);

/// A shape at `x, y, w, h` points, the `n`th back to front.
fn at(address: &str, n: usize, (x, y, w, h): (f64, f64, f64, f64), container: bool) -> Boxed {
    let rect = (x * PT, y * PT, (x + w) * PT, (y + h) * PT);
    Boxed {
        address: address.into(),
        order: n,
        extent: rect,
        bounds: rect,
        container,
        frame: None,
        own_place: true,
        text: false,
    }
}

fn listed(found: &[Spacing]) -> Vec<Value> {
    found.iter().map(Spacing::to_json).collect()
}

#[test]
fn neighbours_closer_than_the_threshold_are_measured_nearest_first() {
    let boxes = [
        at("256.2", 0, (100.0, 100.0, 100.0, 50.0), false),
        at("256.3", 1, (100.0, 154.0, 100.0, 50.0), false),
        at("256.4", 2, (202.5, 100.0, 50.0, 50.0), false),
    ];
    let found = spacings(&boxes, SLIDE, None, 8.0 * PT);
    assert_eq!(
        listed(&found),
        [
            json!({"between": ["256.2", "256.4"], "axis": "x", "gap": 2.5}),
            json!({"between": ["256.2", "256.3"], "axis": "y", "gap": 4.0}),
        ]
    );
    // below a tighter threshold only the nearest stays
    assert_eq!(spacings(&boxes, SLIDE, None, 3.0 * PT).len(), 1);
}

#[test]
fn content_is_measured_to_its_innermost_container_only() {
    let boxes = [
        at("256.2", 0, (50.0, 50.0, 400.0, 300.0), true),
        at("256.3", 1, (100.0, 100.0, 200.0, 100.0), true),
        at("256.4", 2, (103.0, 150.0, 50.0, 46.0), false),
        at("256.5", 3, (103.5, 104.0, 50.0, 20.0), false),
    ];
    let found = listed(&spacings(&boxes, SLIDE, None, 8.0 * PT));
    assert!(found
        .contains(&json!({"inside": "256.3", "shape": "256.4", "edge": "left", "padding": 3.0, "also": ["256.5"]})));
    assert!(found.contains(&json!({"inside": "256.3", "shape": "256.4", "edge": "bottom", "padding": 4.0})));
    // the card is not measured to the panel around it, nor the panel to what the card holds
    assert!(!found.iter().any(|f| f["inside"] == "256.2" && f["shape"] != "256.3"));
}

#[test]
fn overlaps_and_a_background_are_left_out() {
    let boxes = [
        at("256.2", 0, (0.0, 0.0, 720.0, 540.0), true),
        at("256.3", 1, (100.0, 100.0, 100.0, 50.0), false),
        at("256.4", 2, (150.0, 120.0, 100.0, 50.0), false),
    ];
    assert!(spacings(&boxes, SLIDE, None, 8.0 * PT).is_empty());
}

#[test]
fn a_footer_is_cleared_and_content_past_the_area_is_said_negative() {
    let mut footer = at("256.9", 0, (100.0, 500.0, 200.0, 20.0), false);
    footer.frame = Some("footer");
    let text = at("256.3", 1, (100.0, 80.0, 200.0, 415.0), false);
    let mut placed = at("256.4", 2, (400.0, 80.0, 100.0, 20.0), false);
    placed.own_place = false;
    let area = (100.0 * PT, 100.0 * PT, 700.0 * PT, 520.0 * PT);
    let found = listed(&spacings(&[footer, text, placed], SLIDE, Some(area), 8.0 * PT));
    assert_eq!(
        found,
        [
            json!({"clearance": "content_area", "shape": "256.3", "edge": "top", "gap": -20.0}),
            json!({"clearance": "footer", "shape": "256.3", "gap": 5.0}),
        ]
    );
}
