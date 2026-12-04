#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::float_cmp)]

use super::*;
use serde_json::Value;

/// pptx-agent 0.1.27's routes and frames for made-up ends, and its endpoints of some frames
/// (recorded by ph4-t2/t3d/ref/ref_routes.py).
const REFERENCE: &str = include_str!("routes-0.1.json");

fn end(value: &Value) -> End {
    let pair = |v: &Value| (v[0].as_f64().unwrap(), v[1].as_f64().unwrap());
    #[allow(clippy::cast_possible_truncation)]
    let direction = value["direction"]
        .as_array()
        .map(|d| (d[0].as_i64().unwrap() as i32, d[1].as_i64().unwrap() as i32));
    let bounds = value["bounds"].as_array().map(|b| {
        let n = |i: usize| b[i].as_f64().unwrap();
        (n(0), n(1), n(2), n(3))
    });
    End {
        point: pair(&value["point"]),
        direction,
        bounds,
    }
}

/// Whether an end on a shape is on its box's edge on the side it faces (where 0.1 and
/// PowerPoint step out of it alike).
fn on_its_edge(end: &End) -> bool {
    match (end.direction, end.bounds) {
        (Some(d), Some(b)) => match d {
            (1, 0) => end.point.0 == b.2,
            (-1, 0) => end.point.0 == b.0,
            (0, 1) => end.point.1 == b.3,
            _ => end.point.1 == b.1,
        },
        _ => true,
    }
}

/// 0.1's routes and frames, but where an end is off its box's edge on the side it faces
/// (made-up ends: one shape's site facing into it), which the departure may route otherwise.
#[test]
fn routes_and_frames_are_0_1s() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    let (mut checked, mut departed) = (0, 0);
    for (index, case) in cases.iter().enumerate() {
        if let Some(given) = case.get("endpoints") {
            let n = |i: usize| given[i].as_f64().unwrap();
            let (a, b) = endpoints(
                (n(0), n(1), n(2), n(3)),
                n(4),
                given[5].as_bool().unwrap(),
                given[6].as_bool().unwrap(),
            );
            let expected = &case["ends"];
            let near = |p: Point, e: &Value| {
                (p.0 - e[0].as_f64().unwrap()).abs() < 1e-6 && (p.1 - e[1].as_f64().unwrap()).abs() < 1e-6
            };
            assert!(near(a, &expected[0]) && near(b, &expected[1]), "endpoints {index}");
            continue;
        }
        let (start, finish) = (end(&case["start"]), end(&case["end"]));
        let routed = route(&start, &finish);
        if !on_its_edge(&finish) {
            // the departure: an end facing back is stepped out of from its site, not its box
            assert_eq!(
                (routed.first(), routed.last()),
                (Some(&start.point), Some(&finish.point)),
                "{index}"
            );
            departed += 1;
            continue;
        }
        let points: Vec<Value> = routed.iter().map(|p| serde_json::json!([p.0, p.1])).collect();
        assert_eq!(Value::from(points), case["route"], "route {index}");
        let kind = match case["kind"].as_str().unwrap() {
            "straight" => Kind::Straight,
            "elbow" => Kind::Elbow,
            _ => Kind::Curved,
        };
        let frame = frame_for(kind, &start, &finish).unwrap();
        let written = serde_json::json!({"preset": frame.preset, "x": frame.x, "y": frame.y, "cx": frame.cx,
            "cy": frame.cy, "rot": frame.rot, "flip_h": frame.flip_h, "flip_v": frame.flip_v,
            "adjustments": frame.adjustments.iter().map(|(n, v)| serde_json::json!([n, v])).collect::<Vec<_>>()});
        assert_eq!(written, case["frame"], "frame {index}");
        checked += 1;
    }
    assert_eq!((checked, departed), (245, 5));
}

#[test]
fn a_preset_names_its_kind() {
    assert_eq!(Kind::of_preset("line"), Some(Kind::Straight));
    assert_eq!(Kind::of_preset("bentConnector3"), Some(Kind::Elbow));
    assert_eq!(Kind::of_preset("curvedConnector5"), Some(Kind::Curved));
    assert_eq!(Kind::of_preset("bentConnector6"), None);
    assert_eq!(axis(-5_400_000.0), (0, -1));
}

/// A site of `shape` (preset, x, y, cx, cy) turned by `turn` (rot, flips) as 0.1's
/// `shape_sites` places it: the way out and the box of the turned corners.
fn placed(shape: &Value, site: &Value, turn: &Value) -> End {
    let n = |i: usize| shape[i].as_f64().unwrap();
    let (left, top, width, height) = (n(1), n(2), n(3), n(4));
    let rotation = turn["rot"].as_f64().unwrap_or(0.0) / 60_000.0;
    let (flip_h, flip_v) = (
        turn["flip_h"].as_bool().unwrap_or(false),
        turn["flip_v"].as_bool().unwrap_or(false),
    );
    let (cx, cy) = (left + width / 2.0, top + height / 2.0);
    let (sin, cos) = rotation.to_radians().sin_cos();
    let place = |x: f64, y: f64| {
        (
            cx + (x - cx) * cos - (y - cy) * sin,
            cy + (x - cx) * sin + (y - cy) * cos,
        )
    };
    let corners = [
        place(left, top),
        place(left + width, top),
        place(left, top + height),
        place(left + width, top + height),
    ];
    let low = |f: fn(&Point) -> f64| corners.iter().map(f).fold(f64::INFINITY, f64::min);
    let high = |f: fn(&Point) -> f64| corners.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
    let bounds = (low(|p| p.0), low(|p| p.1), high(|p| p.0), high(|p| p.1));
    let sites = crate::presets::connection_sites(shape[0].as_str().unwrap(), width, height, &[]);
    #[allow(clippy::cast_possible_truncation)]
    let (mut angle, mut x, mut y) = sites[site.as_u64().unwrap() as usize];
    if flip_h {
        (x, angle) = (width - x, 10_800_000.0 - angle);
    }
    if flip_v {
        (y, angle) = (height - y, -angle);
    }
    End {
        point: place(left + x, top + y),
        direction: Some(axis(angle + rotation * 60_000.0)),
        bounds: Some(bounds),
    }
}

/// What PowerPoint wrote for connectors glued to two shapes' sites (the oracle's probe
/// `connector_routing_probe.py`): each kind's frame, which the router writes to within 2 EMU
/// of every value -- an adjustment PowerPoint leaves unwritten at its default, 50000 -- in all
/// but the cases listed: of shapes neither turned nor flipped, where PowerPoint's detour round
/// overlapping or level shapes is another (and round an ellipse from a diagonal site, or a
/// chevron); of turned or flipped ones, most elbows and curves (the router knows the turned
/// box no better than 0.1 did). A straight connector is always PowerPoint's.
#[test]
fn routes_are_powerpoints() {
    const DIVERGENT: [usize; 22] = [
        69, 78, 89, 90, 116, 117, 129, 131, 168, 169, 171, 173, 203, 205, 217, 223, 243, 253, 261, 268, 269, 274,
    ];
    const TURNED_DIVERGENT: [usize; 45] = [
        280, 281, 282, 284, 285, 287, 288, 289, 290, 292, 293, 295, 297, 298, 299, 301, 303, 304, 306, 307, 308, 309,
        310, 311, 313, 314, 315, 316, 317, 318, 319, 320, 321, 322, 323, 324, 325, 331, 332, 333, 334, 335, 336, 337,
        339,
    ];
    let observed: Value = serde_json::from_str(include_str!(
        "../../../ooxml-oracle/powerpoint/observations/connector-routing.json"
    ))
    .unwrap();
    let close = |a: i64, b: i64| (a - b).abs() <= 2;
    let mut diverged = Vec::new();
    for (index, case) in observed["cases"].as_array().unwrap().iter().enumerate() {
        let start = placed(&case["start"], &case["start_site"], &case["start_turn"]);
        let finish = placed(&case["end"], &case["end_site"], &case["end_turn"]);
        for (name, kind) in [
            ("straight", Kind::Straight),
            ("elbow", Kind::Elbow),
            ("curved", Kind::Curved),
        ] {
            let theirs = &case["powerpoint"][name];
            assert_eq!(theirs["glued"], Value::Bool(true), "{index} {name}");
            let ours = frame_for(kind, &start, &finish).unwrap();
            let number = |key: &str| theirs[key].as_i64().unwrap();
            let preset = theirs["preset"].as_str().unwrap();
            let mut adjustments: Vec<i64> = theirs["adjustments"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap())
                .collect();
            if adjustments.is_empty() {
                let bends = preset.chars().last().and_then(|c| c.to_digit(10)).unwrap_or(2);
                adjustments = vec![50_000; bends.saturating_sub(2) as usize];
            }
            let same = ours.preset == preset
                && (ours.rot, ours.flip_h, ours.flip_v)
                    == (
                        number("rot"),
                        theirs["flip_h"].as_bool().unwrap(),
                        theirs["flip_v"].as_bool().unwrap(),
                    )
                && close(ours.x, number("x"))
                && close(ours.y, number("y"))
                && close(ours.cx, number("cx"))
                && close(ours.cy, number("cy"))
                && ours.adjustments.len() == adjustments.len()
                && ours
                    .adjustments
                    .iter()
                    .zip(&adjustments)
                    .all(|((_, a), b)| close(*a, *b));
            if !same {
                assert_ne!(kind, Kind::Straight, "{index}: a straight connector is PowerPoint's");
                diverged.push((index, kind));
            }
        }
    }
    let expected: Vec<(usize, Kind)> = DIVERGENT
        .iter()
        .chain(&TURNED_DIVERGENT)
        .flat_map(|i| [(*i, Kind::Elbow), (*i, Kind::Curved)])
        .collect();
    assert_eq!(diverged, expected);
}
