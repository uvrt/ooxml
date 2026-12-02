#![allow(clippy::unwrap_used, clippy::float_cmp)]

use super::*;

fn xfrm(x: f64, y: f64, width: f64, height: f64) -> Xfrm {
    Xfrm {
        x,
        y,
        width,
        height,
        ..Xfrm::default()
    }
}

fn placed(frame: Xfrm) -> Placement {
    Placement {
        frame: Some(frame.clone()),
        own: Some(frame),
        line: None,
        connector: false,
        groups: Vec::new(),
    }
}

fn close(a: Option<Bounds>, b: Bounds) {
    let a = a.unwrap();
    for (x, y) in [(a.0, b.0), (a.1, b.1), (a.2, b.2), (a.3, b.3)] {
        assert!((x - y).abs() < 1e-6, "{a:?} != {b:?}");
    }
}

#[test]
fn a_shape_turned_a_quarter_draws_its_frame_turned_about_its_centre() {
    let mut frame = xfrm(100.0, 100.0, 200.0, 50.0);
    frame.rotation = 90.0 * 60_000.0;
    close(placed(frame).drawn_bounds(None), (175.0, 25.0, 50.0, 200.0));
}

#[test]
fn a_group_maps_its_child_space_onto_its_frame() {
    let mut shape = placed(xfrm(10.0, 10.0, 10.0, 10.0));
    shape
        .groups
        .push((xfrm(100.0, 100.0, 200.0, 200.0), Some(xfrm(0.0, 0.0, 100.0, 100.0))));
    close(shape.drawn_bounds(None), (120.0, 120.0, 20.0, 20.0));
}

#[test]
fn an_elbow_connector_turned_and_its_crossing() {
    let mut frame = xfrm(0.0, 0.0, 100.0, 40.0);
    frame.rotation = 5_400_000.0;
    let connector = Placement {
        line: Some(("bentConnector3".into(), [0.5, 0.5, 0.5])),
        connector: true,
        ..placed(frame)
    };
    let route = connector.route().unwrap();
    assert_eq!(route.len(), 4);
    close(connector.drawn_bounds(None), (30.0, -30.0, 40.0, 100.0));
    // legs (70,-30)-(70,0), (70,0)-(30,0), (30,0)-(30,70): 30 + 40 + 20 inside the box
    let inside = length_inside(&route, (0.0, -50.0, 100.0, 20.0));
    assert!((inside - 90.0).abs() < 1e-6, "{inside}");
}

#[test]
fn a_table_is_as_wide_and_high_as_its_grid() {
    close(
        placed(xfrm(0.0, 0.0, 100.0, 40.0)).drawn_bounds(Some((120.0, 0.0))),
        (0.0, 0.0, 120.0, 40.0),
    );
}
