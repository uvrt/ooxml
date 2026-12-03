#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
use super::*;

fn boxed(id: &str, x: f64, y: f64, w: f64, h: f64) -> LayoutBox {
    LayoutBox {
        id: id.into(),
        kind: BoxKind::Shape,
        bounds: (x * PT, y * PT, (x + w) * PT, (y + h) * PT),
        text: String::new(),
        preset: Some("rect".into()),
        placeholder: false,
        filled: true,
        sizes: None,
        explicit_size: false,
        fill: Some("accent1".into()),
        groups: Vec::new(),
    }
}

fn texted(mut b: LayoutBox, size: f64, explicit: bool) -> LayoutBox {
    b.text = "Text".into();
    b.sizes = Some(vec![Some(size)]);
    b.explicit_size = explicit;
    b
}

fn touched(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn a_size_unlike_its_like_shapes_is_a_text_size_fact() {
    // test_feedback: four like boxes, all sizes set, one 16 where the others are 14
    let boxes = vec![
        texted(boxed("256.3", 40.0, 100.0, 120.0, 60.0), 14.0, true),
        texted(boxed("256.4", 180.0, 100.0, 120.0, 60.0), 14.0, true),
        texted(boxed("256.5", 320.0, 100.0, 120.0, 60.0), 16.0, true),
        texted(boxed("256.6", 460.0, 100.0, 120.0, 60.0), 14.0, true),
    ];
    let facts = layout_facts(&boxes, &[], &touched(&["256.3", "256.4", "256.5", "256.6"]), 5);
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].kind.name(), "text_size");
    assert_eq!(facts[0].text, "256.5: text 16 pt where its 3 like shapes have 14 pt");
    assert_eq!(facts[0].fix_text(), "ppt_format_text 256.5 size=14");
}

#[test]
fn a_size_just_set_among_inherited_ones_is_no_fact() {
    let boxes = vec![
        texted(boxed("256.3", 40.0, 100.0, 120.0, 60.0), 14.0, false),
        texted(boxed("256.4", 180.0, 100.0, 120.0, 60.0), 14.0, false),
        texted(boxed("256.5", 320.0, 100.0, 120.0, 60.0), 16.0, true),
    ];
    assert!(layout_facts(&boxes, &[], &touched(&["256.5"]), 5).is_empty());
}

#[test]
fn a_box_two_points_off_a_line_is_a_near_alignment_fact() {
    let boxes = vec![
        boxed("257.9", 100.0, 100.0, 80.0, 40.0),
        boxed("257.10", 100.0, 160.0, 80.0, 40.0),
        boxed("257.12", 102.0, 220.0, 80.0, 40.0),
    ];
    let facts = layout_facts(&boxes, &[], &touched(&["257.12"]), 5);
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].kind, FactKind::NearAlignment);
    assert_eq!(
        facts[0].text,
        "257.12: left edge 2.0 pt right of the line 257.9, 257.10 are on"
    );
    assert_eq!(facts[0].fix_text(), "ppt_set_shape 257.12 x=100");
}

#[test]
fn one_uneven_gap_in_a_row_moves_the_touched_last_box() {
    let boxes = vec![
        boxed("1.2", 0.0, 0.0, 50.0, 30.0),
        boxed("1.3", 60.0, 0.0, 50.0, 30.0),
        boxed("1.4", 120.0, 0.0, 50.0, 30.0),
        boxed("1.5", 183.0, 0.0, 50.0, 30.0),
    ];
    let facts = layout_facts(&boxes, &[], &touched(&["1.5"]), 5);
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].kind, FactKind::UnevenGap);
    assert_eq!(facts[0].text, "1.5: gap 13.0 pt where its 4 like shapes have 10.0 pt");
    assert_eq!(facts[0].fix_text(), "ppt_set_shape 1.5 x=180");
    // untouched, no fact
    assert!(layout_facts(&boxes, &[], &touched(&["1.3"]), 5).is_empty());
}

#[test]
fn a_touched_group_counts_its_members() {
    let mut boxes = vec![
        boxed("257.9", 100.0, 100.0, 80.0, 40.0),
        boxed("257.10", 100.0, 160.0, 80.0, 40.0),
        boxed("257.12", 102.0, 220.0, 80.0, 40.0),
    ];
    boxes[2].groups = vec!["257.11".into()];
    assert_eq!(layout_facts(&boxes, &[], &touched(&["257.11"]), 5).len(), 1);
    assert!(layout_facts(&boxes, &[], &touched(&["257.99"]), 5).is_empty());
}

#[test]
fn a_far_label_moves_toward_its_marker() {
    let mut boxes = Vec::new();
    for (k, x) in [0.0, 100.0, 200.0, 300.0].iter().enumerate() {
        boxes.push(boxed(&format!("2.{}", 10 + k), *x, 100.0, 10.0, 10.0));
        let mut label = texted(boxed(&format!("2.{}", 20 + k), *x, 114.0, 40.0, 20.0), 12.0, false);
        label.filled = false;
        label.preset = Some("rect".into());
        boxes.push(label);
    }
    // the last label 40 pt below its marker, the others 4 pt
    boxes.last_mut().unwrap().bounds.1 = 150.0 * PT;
    boxes.last_mut().unwrap().bounds.3 = 170.0 * PT;
    let facts = layout_facts(&boxes, &[], &touched(&["2.23"]), 5);
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].kind, FactKind::LabelDistance);
    assert!(
        facts[0].text.starts_with("2.23: 40.0 pt from its marker 2.13"),
        "{}",
        facts[0].text
    );
    // a line ending nearer: it may label the line
    assert!(layout_facts(&boxes, &[(320.0 * PT, 160.0 * PT)], &touched(&["2.23"]), 5).is_empty());
}
