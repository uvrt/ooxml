#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! The engine's own rules on made-up values; the comparisons of made-up decks against
//! pptx-agent 0.1.27 are `ooxml-tools-slides`' (compare_slides).

use super::*;

fn shape(address: &str, name: &str, y: f64, fill: &str) -> Shape {
    let mut values = BTreeMap::new();
    values.insert((1, 0), Measured::of(Measure::Number(y)));
    values.insert(
        (15, 0),
        Measured {
            value: Measure::Text(fill.into()),
            source: None,
            fix: Some(Value::from(fill)),
            rows: None,
        },
    );
    Shape {
        address: address.into(),
        name: Some(name.into()),
        values,
        paragraphs: Vec::new(),
        overrides: Vec::new(),
        table: None,
    }
}

#[test]
fn a_near_miss_is_fixed_toward_the_majority_and_a_far_one_is_listed_apart() {
    let (a, b, c, d) = (
        shape("256.2", "Box", 40.0, "#204080"),
        shape("257.2", "Box", 40.0, "#204080"),
        shape("258.2", "Box", 41.5, "#224182"),
        shape("259.2", "Box", 90.0, "#204080"),
    );
    let group = Group {
        by: By::Name,
        shapes: vec![(256, &a), (257, &b), (258, &c), (259, &d)],
    };
    let data = compare(&[group], &[256, 257, 258, 259], WITHIN, None).to_json();
    let differ = &data["shapes"][0]["differ"];
    assert_eq!(differ[0]["property"], "y");
    assert_eq!(differ[0]["near"][0]["shapes"], json!(["258.2"]));
    assert_eq!(differ[0]["other"][0]["value"], json!(90));
    assert_eq!(differ[0]["fix"]["items"], json!([{"targets": ["258.2"], "y": 40}]));
    assert_eq!(
        differ[1]["fix"]["items"],
        json!([{"targets": ["258.2"], "fill": "#204080"}])
    );
    assert_eq!(data["agree"], json!(0));
}

#[test]
fn against_a_reference_every_shape_that_differs_is_fixed_and_a_name_counts_once() {
    let expected = shape("256.2", "Box", 40.0, "#204080");
    let (b, mut c) = (
        shape("257.2", "Box", 40.0, "#FF0000"),
        shape("258.2", "Box", 40.0, "#204080"),
    );
    c.name = Some("Panel".into());
    let group = Group {
        by: By::Name,
        shapes: vec![(REFERENCE, &expected), (257, &b), (258, &c)],
    };
    let reference = Reference {
        slide: 256,
        prefix: "d2/",
    };
    let data = compare(&[group], &[257, 258], WITHIN, Some(reference)).to_json();
    let entry = &data["shapes"][0];
    assert_eq!(entry["reference_shape"], "d2/256.2");
    assert_eq!(
        entry["differ"][0],
        json!({"property": "name", "value": "Box", "on": 1,
        "other": [{"value": "Panel", "shapes": ["258.2"]}]})
    );
    assert_eq!(entry["differ"][1]["reference"], "#204080");
    assert_eq!(
        entry["differ"][1]["fix"]["items"],
        json!([{"targets": ["257.2"], "fill": "#204080"}])
    );
    assert_eq!(data["reference"], "d2/s:256");
}
