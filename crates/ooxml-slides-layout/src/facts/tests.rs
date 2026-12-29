#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;

fn leaf(id: &str, order: usize, bounds: Rect) -> Leaf {
    Leaf {
        id: id.into(),
        item: Item {
            path: vec![order],
            kind: ItemKind::Shape,
            order,
            bounds,
            opaque: true,
            outlined: false,
            text: false,
            region: None,
            area: None,
            ink: None,
            line_boxes: None,
            route: None,
            placeholder: false,
        },
        text: String::new(),
        preset: Some("rect".into()),
        placeholder: false,
        turned: false,
        title: false,
        fill: None,
        colours: Vec::new(),
        outline: None,
        adjustment: None,
        sizes: Vec::new(),
    }
}

fn rgb(hex: &str) -> Colour {
    Colour {
        text: hex.into(),
        hex: Some(hex.into()),
        slot: None,
        raw: format!("rgb {}", hex.trim_start_matches('#')),
    }
}

const ALL: Kinds = Kinds {
    palette: true,
    groups: true,
    empty: true,
    alignment: true,
    vocabulary: true,
    text_sizes: true,
    z_order: true,
};

#[test]
fn hls_is_colorsys() {
    let (h, l, s) = hls(Some("#315EFB")).unwrap();
    assert!((h - 0.629_537_953_795_379_6).abs() < 1e-15, "{h}");
    assert!((l - 0.588_235_294_117_647_1).abs() < 1e-15, "{l}");
    assert!((s - 0.961_904_761_904_761_9).abs() < 1e-15, "{s}");
    assert_eq!(hls(Some("#FFFFFF")), Some((0.0, 1.0, 0.0)));
    assert_eq!(hls(Some("#12")), None);
}

#[test]
fn like_boxes_of_four_hues_are_one_set_and_their_rgb_fills_hue_families() {
    let fills = ["#C00000", "#00B050", "#0070C0", "#FFC000"];
    let leaves: Vec<Leaf> = fills
        .iter()
        .enumerate()
        .map(|(k, hex)| {
            let x = 1_000_000.0 * k as f64;
            let mut l = leaf(&format!("256.{}", k + 2), k, (x, 0.0, x + 900_000.0, 500_000.0));
            l.fill = Some(rgb(hex));
            l.colours = vec![(Use::Fill, rgb(hex))];
            l
        })
        .collect();
    let facts = design_facts(
        &leaves,
        (0.0, 0.0, 9_144_000.0, 6_858_000.0),
        ALL,
        Tolerances::new(25_400.0),
    );
    let (groups, legends) = facts.groups.unwrap();
    assert!(legends.is_empty());
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].shapes, ["256.2", "256.3", "256.4", "256.5"]);
    assert_eq!(groups[0].hues, ["hue 0", "hue 140", "hue 200", "hue 40"]);
    let (families, non_theme) = facts.palette.unwrap();
    assert_eq!(families.len(), 4);
    assert_eq!(non_theme.len(), 4);
    let (lines, misses) = facts.alignment.unwrap();
    assert_eq!(lines[0].edge, "bottom");
    assert_eq!(lines[0].ids.len(), 4);
    assert!(misses.is_empty());
    assert_eq!(facts.vocabulary.unwrap().square, 4);
}

#[test]
fn an_edge_close_to_a_line_is_a_near_miss() {
    let leaves = vec![
        leaf("256.2", 0, (0.0, 0.0, 100_000.0, 100_000.0)),
        leaf("256.3", 1, (0.0, 200_000.0, 100_000.0, 300_000.0)),
        leaf("256.4", 2, (12_700.0, 400_000.0, 112_700.0, 500_000.0)),
    ];
    let (_, misses) = alignment(&leaves, 25_400.0);
    let left: Vec<&NearMiss> = misses.iter().filter(|m| m.edge == "left").collect();
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].id.as_str(), left[0].other.as_str()), ("256.4", "256.2"));
    assert!((left[0].offset - 12_700.0).abs() < 1e-9);
}

#[test]
fn the_largest_empty_region_is_beside_the_obstacles() {
    let area = (0.0, 0.0, 1000.0, 500.0);
    let best = largest_empty(&[(0.0, 0.0, 400.0, 500.0)], area).unwrap();
    assert_eq!(best, (400.0, 0.0, 1000.0, 500.0));
    let best = largest_empty(&[(0.0, 0.0, 400.0, 500.0), (400.0, 0.0, 1000.0, 100.0)], area).unwrap();
    assert_eq!(best, (400.0, 100.0, 1000.0, 500.0));
}

#[test]
fn a_line_across_text_is_reported_with_its_order() {
    let mut text = leaf("256.2", 0, (0.0, 0.0, 100_000.0, 100_000.0));
    text.item.text = true;
    text.item.opaque = false;
    text.item.region = Some((0.0, 0.0, 100_000.0, 100_000.0));
    let mut line = leaf("256.3", 1, (0.0, 50_000.0, 100_000.0, 50_000.0));
    line.item.kind = ItemKind::Connector;
    line.item.route = Some(vec![(-10_000.0, 50_000.0), (110_000.0, 50_000.0)]);
    let crossings = lines_over_text(&[text, line]);
    assert_eq!(crossings.len(), 1);
    assert_eq!((crossings[0].line_z, crossings[0].shape_z), (1, 0));
    assert!((crossings[0].crossing - 100_000.0).abs() < 1e-6);
}

#[test]
fn round_to_is_pythons_round() {
    assert!((round_to(2.675, 2) - 2.67).abs() < 1e-12);
    assert!((round_to(10.05, 1) - 10.1).abs() < 1e-12);
}
