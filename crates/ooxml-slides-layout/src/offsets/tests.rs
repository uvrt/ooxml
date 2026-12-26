#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;

const BAND: f64 = 8.0 * PT;

fn placed(fill: Option<&'static str>, x: f64, y: f64, w: f64, h: f64) -> Placed<'static> {
    Placed {
        bounds: (x * PT, y * PT, (x + w) * PT, (y + h) * PT),
        preset: Some("rect"),
        fill,
        plain: true,
    }
}

/// A row of boxes, then a label over each, `offsets` points in from it.
fn labelled(offsets: &[f64]) -> Vec<Placed<'static>> {
    let x = |i: usize| 40.0 + 220.0 * f64::from(u8::try_from(i).unwrap());
    let boxes = (0..offsets.len()).map(|i| placed(Some("accent1"), x(i), 80.0, 200.0, 90.0));
    let labels = offsets
        .iter()
        .enumerate()
        .map(|(i, by)| placed(None, x(i) + by, 50.0, 150.0, 24.0));
    boxes.chain(labels).collect()
}

type Found = (f64, Vec<usize>, Vec<(usize, f64)>);

/// The shared offset of the label over box 0, points, with who has it and who departs.
fn of_first_label(shapes: &[Placed<'_>], boxes: usize) -> Option<Found> {
    let found = shared(shapes, boxes, 0, "left", BAND)?;
    Some((
        found.by / PT,
        found.members.iter().map(|s| s.shape - boxes).collect(),
        found
            .departing
            .iter()
            .map(|s| (s.shape - boxes, (s.by / PT).round()))
            .collect(),
    ))
}

#[test]
fn labels_all_in_from_their_boxes_share_one_offset() {
    assert_eq!(
        of_first_label(&labelled(&[4.0; 4]), 4),
        Some((4.0, vec![0, 1, 2, 3], vec![]))
    );
    // two are no pattern
    assert_eq!(of_first_label(&labelled(&[4.0; 2]), 2), None);
}

#[test]
fn one_flush_among_four_departs_and_one_placed_elsewhere_does_not() {
    let flush = labelled(&[4.0, 4.0, 4.0, 4.0, 0.0]);
    assert_eq!(of_first_label(&flush, 5), Some((4.0, vec![0, 1, 2, 3], vec![(4, 0.0)])));
    let elsewhere = labelled(&[4.0, 4.0, 4.0, 4.0, 60.0]);
    assert_eq!(of_first_label(&elsewhere, 5), Some((4.0, vec![0, 1, 2, 3], vec![])));
    // near the shared offset, if not its box's edge
    let near = labelled(&[4.0, 4.0, 4.0, 11.0]);
    assert_eq!(of_first_label(&near, 4), Some((4.0, vec![0, 1, 2], vec![(3, 11.0)])));
}

#[test]
fn three_of_four_are_a_pattern_and_three_of_five_or_two_halves_are_not() {
    let three = labelled(&[4.0, 4.0, 4.0, 0.0]);
    assert_eq!(of_first_label(&three, 4), Some((4.0, vec![0, 1, 2], vec![(3, 0.0)])));
    assert_eq!(of_first_label(&labelled(&[4.0, 4.0, 4.0, 0.0, 0.0]), 5), None);
    assert_eq!(of_first_label(&labelled(&[4.0, 4.0, 4.0, 6.0, 6.0, 6.0]), 6), None);
}

#[test]
fn groups_of_other_shapes_have_offsets_of_their_own() {
    let mut shapes = labelled(&[4.0; 3]);
    for i in 0..3 {
        // a taller filled tag under each box, 6 pt in
        shapes.push(placed(Some("accent2"), 46.0 + 220.0 * f64::from(i), 180.0, 100.0, 60.0));
    }
    assert_eq!(of_first_label(&shapes, 3), Some((4.0, vec![0, 1, 2], vec![])));
    let tags = shared(&shapes, 6, 0, "left", BAND).unwrap();
    assert_eq!((tags.by / PT, tags.members.len(), tags.departing.len()), (6.0, 3, 0));
}

#[test]
fn turned_and_grouped_shapes_are_in_no_pattern() {
    let mut shapes = labelled(&[4.0; 4]);
    shapes[7].plain = false;
    assert_eq!(of_first_label(&shapes, 4), Some((4.0, vec![0, 1, 2], vec![])));
    shapes[4].plain = false;
    assert_eq!(of_first_label(&shapes, 4), None);
}

#[test]
fn like_shapes_are_alike_by_their_place_in_the_line() {
    // columns of three bars, the third 2 pt in; then steps each 2 pt further in
    let column = |x: f64, by: [f64; 3]| {
        let bars = by.into_iter().enumerate();
        bars.map(move |(i, b)| {
            placed(
                Some("a"),
                x + b,
                60.0 + 40.0 * f64::from(u8::try_from(i).unwrap()),
                200.0,
                30.0,
            )
        })
    };
    let shapes: Vec<_> = [40.0, 260.0, 480.0]
        .into_iter()
        .flat_map(|x| column(x, [0.0, 0.0, 2.0]))
        .collect();
    let found = shared(&shapes, 2, 0, "left", BAND).unwrap();
    let members: Vec<usize> = found.members.iter().map(|s| s.shape).collect();
    assert_eq!((found.by / PT, members), (2.0, vec![2, 5, 8]));
    let steps: Vec<_> = (0..5)
        .map(|i| {
            placed(
                Some("a"),
                40.0 + 2.0 * f64::from(i),
                60.0 + 40.0 * f64::from(i),
                200.0,
                30.0,
            )
        })
        .collect();
    for i in 1..5 {
        assert_eq!(shared(&steps, i, i - 1, "left", BAND), None);
    }
}
