#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss
)]
use super::*;

fn boxed(id: &str, x: f64, y: f64, w: f64, h: f64) -> LayoutBox {
    LayoutBox {
        id: id.into(),
        kind: BoxKind::Shape,
        bounds: (x * PT, y * PT, (x + w) * PT, (y + h) * PT),
        text: String::new(),
        preset: Some("rect".into()),
        placeholder: false,
        turned: false,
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

/// Columns of three bars, the third `by` points in.
fn columns(by: &[f64]) -> Vec<LayoutBox> {
    let mut boxes = Vec::new();
    for (c, by) in by.iter().enumerate() {
        for r in 0..3 {
            let (x, y) = (40.0 + 220.0 * c as f64, 60.0 + 150.0 * f64::from(r));
            let x = if r == 2 { x + by } else { x };
            boxes.push(boxed(&format!("1.{c}{r}"), x, y, 200.0, 120.0));
        }
    }
    boxes
}

fn told(boxes: &[LayoutBox], ids: &[&str]) -> Vec<(String, usize, String)> {
    let facts = layout_facts(boxes, &[], &touched(ids), 5);
    let said = facts.iter().map(|f| {
        let fix = if f.more > 0 { String::new() } else { f.fix_text() };
        (f.text.clone(), f.more, fix)
    });
    said.collect()
}

#[test]
fn a_near_alignment_every_column_has_is_one_fact_without_a_fix() {
    let boxes = columns(&[2.0; 4]);
    let all: Vec<&str> = boxes.iter().map(|b| b.id.as_str()).collect();
    let text = |id: &str, line: &str| {
        format!("{id}: left edge 2.0 pt right of {line}'s, others like it too: likely the design, leave it")
    };
    assert_eq!(told(&boxes, &all), [(text("1.02", "1.01"), 3, String::new())]);
    // the untouched ones make the pattern too
    assert_eq!(told(&boxes, &["1.22"]), [(text("1.22", "1.21"), 3, String::new())]);
    assert!(told(&boxes, &["1.00"]).is_empty());
}

#[test]
fn a_touched_shape_off_the_shared_offset_is_told_with_the_fix_that_shares_it() {
    for (own, said) in [(3.0, "3.0 pt right of"), (0.0, "level with")] {
        let boxes = columns(&[2.0, own, 2.0, 2.0]);
        let fact = format!("1.12: left edge {said} 1.11's, where 3 like it are 2.0 pt right of theirs");
        assert_eq!(
            told(&boxes, &["1.12"]),
            [(fact, 0, "ppt_set_shape 1.12 x=262".to_owned())]
        );
        // no fact about a shape the call did not touch
        assert!(told(&boxes, &["1.01"]).is_empty());
    }
}

#[test]
fn turned_and_grouped_boxes_keep_a_fact_of_their_own() {
    let mut boxes = columns(&[2.0; 4]);
    boxes[2].turned = true;
    boxes[5].groups = vec!["1.90".into()];
    let found = told(&boxes, &["1.02", "1.12"]);
    assert_eq!(found.len(), 2);
    assert!(
        found.iter().all(|(_, more, fix)| *more == 0 && !fix.is_empty()),
        "{found:?}"
    );
}

#[test]
fn an_uneven_gap_every_row_has_is_one_fact_and_the_row_without_it_is_told() {
    let rows = |last: [f64; 4]| {
        let mut boxes = Vec::new();
        for (r, by) in last.iter().enumerate() {
            for c in 0..4 {
                let x = 40.0 + 220.0 * f64::from(c) + if c == 3 { *by } else { 0.0 };
                boxes.push(boxed(&format!("1.{r}{c}"), x, 40.0 + 100.0 * r as f64, 200.0, 60.0));
            }
        }
        boxes
    };
    let found = told(&rows([6.0; 4]), &["1.03", "1.13", "1.23", "1.33"]);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].1, found[0].2.as_str()), (3, ""));
    assert!(
        found[0]
            .0
            .starts_with("1.03: gap 26.0 pt where the others in its line are 20.0 pt"),
        "{found:?}"
    );
    for (by, gap) in [(9.0, "29.0"), (0.0, "20.0")] {
        let fact = format!("1.23: gap {gap} pt where 3 rows like its own have 26.0 pt there");
        let found = told(&rows([6.0, 6.0, by, 6.0]), &["1.23"]);
        assert_eq!(found[0], (fact, 0, "ppt_set_shape 1.23 x=706".to_owned()));
    }
}

#[test]
fn a_shared_offset_hides_no_fact_of_the_shape_it_names() {
    // the third bars are all 2 pt in, and the first of them 2 pt low in its row
    let mut boxes = columns(&[2.0; 4]);
    boxes[2].bounds.1 += 2.0 * PT;
    boxes[2].bounds.3 += 2.0 * PT;
    let found = told(&boxes, &["1.02", "1.12", "1.22", "1.32"]);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|(_, more, _)| *more == 3));
    assert!(found.iter().any(|(_, _, fix)| fix == "ppt_set_shape 1.02 y=360"));
}

#[test]
fn one_edit_among_many_shapes_near_a_line_looks_at_each_once_a_shape() {
    let count = 300;
    let bars: Vec<LayoutBox> = (0..count)
        .map(|i| {
            let jitter = f64::from(u16::try_from((i * 7919 + 13) % 301).unwrap()) / 100.0;
            let x = 3.0 * f64::from(u16::try_from(i).unwrap());
            boxed(&format!("1.{i}"), x, 100.0 + jitter, 2.5, 200.0)
        })
        .collect();
    let looked = crate::offsets::work::done(|| {
        let _ = layout_facts(&bars, &[], &touched(&["1.150"]), 5);
    });
    let bound = 24 * count * count; // the cube is 300 times count * count
    assert!(looked < bound, "{looked} looks");
}
