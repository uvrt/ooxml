//! How outlines, radial gradients and blurs of made-up SVGs are painted.

use super::tests::{design, notes, shape};
use super::*;

/// What the first shape's outline is dashed with, times its width, two decimals.
fn lengths(inner: &str) -> Vec<(f64, f64)> {
    let two = |v: f64| (v * 100.0).round() / 100.0;
    match shape(inner).stroke.unwrap().dash {
        Some(Dash::Lengths(pairs)) => pairs.iter().map(|(d, g)| (two(*d), two(*g))).collect(),
        other => panic!("{other:?}"),
    }
}

/// Where the arc begins and ends, degrees, and how its frame is turned.
fn arc(inner: &str) -> ([f64; 2], f64) {
    let made = shape(inner);
    assert!(made.fill.is_none() && made.stroke.unwrap().dash.is_none());
    match made.form {
        Form::Preset {
            name: "arc",
            sweep: Some(ends),
            degrees,
            ..
        } => {
            #[allow(clippy::cast_precision_loss, reason = "an angle")]
            let ends = ends.map(|v| (v as f64 / 60_000.0).round());
            (ends, degrees)
        }
        other => panic!("{other:?}"),
    }
}

const RING: &str = "fill='none' stroke='red' stroke-width='12'";

#[test]
fn one_dash_on_a_ring_is_an_arc() {
    let ring = |more: &str| arc(&format!("<circle cx='100' cy='100' r='50' {RING} {more}/>"));
    // a quarter from the right, clockwise; from the top as rings are drawn, two ways
    assert_eq!(ring("pathLength='100' stroke-dasharray='25 75'"), ([0.0, 90.0], 0.0));
    let turned = ring("pathLength='100' stroke-dasharray='25 75' transform='rotate(-90 100 100)'");
    assert_eq!(turned, ([270.0, 0.0], 0.0));
    assert_eq!(
        ring("pathLength='100' stroke-dasharray='25 75' stroke-dashoffset='25'"),
        ([270.0, 0.0], 0.0)
    );
    // in the drawing's units, the gap far longer than the ring
    assert_eq!(ring("stroke-dasharray='157.08 999'"), ([0.0, 180.0], 0.0));
    // mirrored it runs the other way round: the same arc from its other end
    let mirrored = ring("pathLength='100' stroke-dasharray='25 75' transform='translate(200 0) scale(-1 1)'");
    assert_eq!(mirrored, ([90.0, 180.0], 0.0));
    // an ellipse by its own angles, turned as its frame
    let (ends, degrees) = arc(&format!(
        "<ellipse cx='100' cy='100' rx='80' ry='40' {RING} pathLength='4' stroke-dasharray='1 3' \
         transform='rotate(30 100 100)'/>"
    ));
    assert_eq!((ends, degrees.round()), ([0.0, 90.0], 30.0));
}

#[test]
fn a_whole_ring_is_whole_and_none_of_it_is_said() {
    let whole = shape(&format!(
        "<circle r='50' {RING} pathLength='100' stroke-dasharray='100 0'/>"
    ));
    assert!(matches!(whole.form, Form::Preset { name: "ellipse", .. }));
    assert_eq!(whole.stroke.unwrap().dash, None);
    let none = format!(
        "<rect width='9' height='9'/><circle id='west' r='50' {RING} pathLength='100' stroke-dasharray='0 100'/>"
    );
    assert_eq!(design(&none).items.len(), 1);
    let said = design(&none).notes.remove(0);
    assert!(said.label.contains("west"), "{}", said.label);
    assert_eq!(
        (said.what.as_ref(), said.missing),
        ("its dash is 0 long: its outline is not made", true)
    );
}

#[test]
fn a_filled_ring_keeps_its_fill_under_the_arc() {
    let made = design(
        "<circle id='r' r='50' fill='blue' stroke='red' stroke-width='8' pathLength='4' stroke-dasharray='1 3'/>",
    );
    let Made::Group(parts) = &made.items[0].made else {
        panic!("{made:?}")
    };
    let part = |n: usize| match &parts[n].made {
        Made::Shape(s) => (s.fill.is_some(), s.stroke.is_some()),
        other => panic!("{other:?}"),
    };
    assert_eq!([part(0), part(1)], [(true, false), (false, true)]);
}

#[test]
fn other_dashes_keep_their_lengths() {
    let line = |more: &str| lengths(&format!("<line x2='300' stroke='red' stroke-width='2' {more}/>"));
    assert_eq!(line("stroke-dasharray='20 4 2 4'"), [(10.0, 2.0), (1.0, 2.0)]);
    // begun within its first line, and within its gap
    assert_eq!(
        line("stroke-dasharray='20 10' stroke-dashoffset='10'"),
        [(5.0, 5.0), (5.0, 0.0)]
    );
    assert_eq!(
        line("stroke-dasharray='20 10' stroke-dashoffset='25'"),
        [(0.0, 2.5), (10.0, 2.5)]
    );
    // a line with round ends is stated as long as it is drawn
    assert_eq!(line("stroke-dasharray='0 10' stroke-linecap='round'"), [(1.0, 4.0)]);
    let dots = "<circle r='50' fill='none' stroke='red' stroke-width='10' pathLength='20.02' stroke-dasharray='.001 1' stroke-linecap='round'/>";
    assert_eq!(lengths(dots), [(1.0, 0.57)]);
    // an ellipse on a slide begins at its left, an SVG's at its right: half a turn on
    let round = lengths(
        "<circle r='50' fill='none' stroke='red' stroke-width='31.4159' pathLength='10' stroke-dasharray='2 1'/>",
    );
    // the pattern is cut off where the SVG's ring ends: its last line and its first are one there
    assert_eq!(round, [(0.0, 1.0), (2.0, 1.0), (3.0, 1.0), (2.0, 0.0)]);
    assert_eq!(
        notes("<line x2='90' stroke='red' stroke-dasharray='9 4' stroke-linecap='round' stroke-dashoffset='3'/>")[0].1,
        "its dashes begin with the line"
    );
}

#[test]
fn an_outline_has_a_gradient() {
    let stops = "<stop stop-color='red'/><stop offset='1' stop-color='red' stop-opacity='0'/>";
    let made = |more: &str, element: &str| {
        let def = format!("<linearGradient id='g' {more}>{stops}</linearGradient>");
        shape(&format!("{def}{element}")).stroke.unwrap().paint
    };
    let way = |paint: &Fill| match paint {
        Fill::Gradient {
            way: Way::Along(d),
            stops,
        } => (d.round(), stops.first().unwrap().1.alpha > 0.9),
        other => panic!("{other:?}"),
    };
    // along the line, whichever way it is drawn, though it has no box to be a share of
    assert_eq!(way(&made("", "<line x2='90' stroke='url(#g)'/>")), (0.0, true));
    let user = "gradientUnits='userSpaceOnUse' x1='90' y1='9' x2='0' y2='9'";
    assert_eq!(
        way(&made(user, "<line x1='90' y1='9' y2='9' stroke='url(#g)'/>")).0,
        0.0
    );
    assert_eq!(
        way(&made(
            "x2='0' y2='1'",
            "<rect width='90' height='50' stroke='url(#g)'/>"
        )),
        (90.0, true)
    );
    let headed = format!(
        "<linearGradient id='g'>{stops}</linearGradient><marker id='m'><path d='M0 0L9 5L0 9z'/></marker>\
         <line x2='90' stroke='url(#g)' marker-end='url(#m)'/>"
    );
    assert_eq!(notes(&headed)[0].1, "its gradient runs on past the arrowhead");
}

#[test]
fn a_radial_gradient_lies_where_the_svg_has_it() {
    let made = |more: &str, element: &str| {
        let def = format!(
            "<radialGradient id='g' {more}><stop stop-color='red'/><stop offset='1' stop-color='blue'/></radialGradient>"
        );
        match shape(&format!("{def}{element}")).fill {
            Some(Fill::Gradient { stops, way }) => (stops, way),
            other => panic!("{other:?}"),
        }
    };
    let square = "<rect width='100' height='100' fill='url(#g)'/>";
    let (stops, way) = made("cx='0.25' cy='0.25' r='0.5'", square);
    let Way::Around { point, reach } = way else {
        panic!("{way:?}")
    };
    assert_eq!(point, (0.25, 0.25));
    // the box around it reaches the far sides and is as far beyond the near ones
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    assert!(near(reach[0], -0.5) && near(reach[2], 0.0), "{reach:?}");
    // red in the middle, blue from the gradient's radius on
    let edge = stops[1].0;
    assert!((edge - 50.0 / (75.0 * std::f64::consts::SQRT_2)).abs() < 1e-3, "{edge}");
    assert_eq!(stops[1].1.rgb, [0, 0, 255]);
    // a focus off its middle
    let (_, way) = made("fx='0.3' fy='0.4'", square);
    assert!(
        matches!(way, Way::Around { point, .. } if point == (0.3, 0.4)),
        "{way:?}"
    );
    // one too near its edge as near as it can be
    let (_, way) = made("fx='0.5' fy='0.95'", square);
    assert!(
        matches!(way, Way::Around { point: (x, y), .. } if x == 0.5 && y > 0.7),
        "{way:?}"
    );
    // an ellipse filled as it is drawn; its rings on any other shape are circles
    assert_eq!(made("", "<ellipse rx='90' ry='40' fill='url(#g)'/>").1, Way::Outlines);
    let wide = "<radialGradient id='g'><stop/><stop offset='1' stop-color='blue'/></radialGradient>\
                <rect width='200' height='90' fill='url(#g)'/>";
    assert_eq!(notes(wide)[0].1, "its elliptical gradient is made of circles");
}

#[test]
fn a_blur_is_a_soft_edge_on_a_larger_shape() {
    let blur = "<filter id='f'><feGaussianBlur stdDeviation='4'/></filter>";
    let made = shape(&format!(
        "{blur}<circle cx='50' cy='50' r='30' fill='red' filter='url(#f)'/>"
    ));
    assert_eq!(made.soft_edge, Some(12.0));
    let Form::Preset {
        name: "ellipse", frame, ..
    } = made.form
    else {
        panic!("{:?}", made.form)
    };
    assert!((frame[2] - 82.56).abs() < 1e-9, "{frame:?}");
    assert_eq!(
        notes(&format!("{blur}<rect width='50' height='30' filter='blur(4px)'/>"))[0].1,
        "its blur is a soft edge: the shape is larger, its edge fades"
    );
    // a freeform along itself: every side of a triangle as far out, its slanted ones too
    let made = shape(&format!("{blur}<path d='M0 0L80 0L40 90Z' filter='url(#f)'/>"));
    let Form::Path(path) = made.form else {
        panic!("{:?}", made.form)
    };
    let (_, top, _, bottom) = path.extent();
    let more = 12.0 * 0.94;
    let slant = 40.0_f64.hypot(90.0) / 40.0;
    assert!(
        (top + more).abs() < 1e-6 && (bottom - 90.0 - more * slant).abs() < 1e-6,
        "{top} {bottom}"
    );
    let line = format!("{blur}<line x2='90' stroke='red' filter='url(#f)'/>");
    assert_eq!(notes(&line)[0].1, "blur is made on filled shapes only");
}
