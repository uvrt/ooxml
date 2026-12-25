//! A line's corners, caps and dashes, and its width in a scaled group, as PowerPoint draws them
//! (observation `line-join-2026-12-25`, powerpoint/observations/line-join.json); Word's groups
//! as before.

use ooxml_drawingml::drawable::{Colour, Element, Geometry, Group, Outline, Shape, ThreeD, Transform};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::measure::TableMeasurer;
use ooxml_render::{render_element, DrawingRules, Painter, POWERPOINT, WORD};

/// EMU a pixel at 96 dpi.
const PX: f64 = 9525.0;

fn svg(element: &Element, rules: DrawingRules) -> String {
    let measure = TableMeasurer::for_rules(&rules, repo_office_tables());
    render_element(element, &mut Painter::new(rules, &measure, repo_office_tables())).to_svg()
}

/// A black line `width` px thick.
fn line(width: f64) -> Outline {
    Outline::solid(width * PX, Colour::opaque("#000000"))
}

/// A `preset` in a box of 60 by 40 px over `by`, at 30, 20 over `by`.
fn shape(preset: &str, outline: Outline, by: (f64, f64)) -> Element {
    Element::Shape(Box::new(Shape {
        transform: Transform::of(30.0 * PX / by.0, 20.0 * PX / by.1, 60.0 * PX / by.0, 40.0 * PX / by.1),
        geometry: Geometry::preset(preset),
        outline: Some(outline),
        ..Shape::default()
    }))
}

/// A group of `child` as large on the page as its children's space times `by`.
fn group(child: Element, by: (f64, f64)) -> Element {
    Element::Group(Box::new(Group {
        transform: Transform::of(0.0, 0.0, 120.0 * PX, 80.0 * PX),
        child_transform: Transform::of(0.0, 0.0, 120.0 * PX / by.0, 80.0 * PX / by.1),
        children: vec![child],
        ..Group::default()
    }))
}

fn says(svg: &str, name: &str) -> Option<String> {
    let (_, rest) = svg.split_once(&format!(" {name}=\""))?;
    Some(rest.split_once('"')?.0.to_owned())
}

fn joined(preset: &str, join: Option<&str>, limit: Option<f64>, rules: DrawingRules) -> (String, Option<String>) {
    let outline = Outline {
        line_join: join.map(str::to_owned),
        miter_limit: limit,
        ..line(4.0)
    };
    let svg = svg(&shape(preset, outline, (1.0, 1.0)), rules);
    (says(&svg, "stroke-linejoin").unwrap(), says(&svg, "stroke-miterlimit"))
}

#[test]
fn a_line_that_states_no_join_has_round_corners_and_a_mitred_one_its_limit() {
    let of = |join, limit| joined("rect", join, limit, POWERPOINT);
    assert_eq!(of(None, None), ("round".into(), None));
    assert_eq!(of(Some("bevel"), None), ("bevel".into(), None));
    assert_eq!(of(Some("miter"), None), ("miter".into(), Some("8".into())));
    assert_eq!(of(Some("miter"), Some(4.0)), ("miter".into(), Some("4".into())));
    // SVG refuses a limit under 1
    assert_eq!(of(Some("miter"), Some(0.0)), ("miter".into(), Some("1".into())));
    assert_eq!(joined("rect", Some("miter"), Some(4.0), WORD), ("miter".into(), None));
}

#[test]
fn some_presets_are_mitred_but_for_a_bevel() {
    let of = |preset, join| joined(preset, join, None, POWERPOINT).0;
    assert_eq!(of("rightArrow", None), "miter");
    assert_eq!(of("rightArrow", Some("round")), "miter");
    assert_eq!(of("rightArrow", Some("bevel")), "bevel");
    assert_eq!(of("leftArrow", None), "round");
    assert_eq!(joined("rightArrow", None, None, WORD).0, "round");
}

#[test]
fn a_bevelled_shape_is_mitred_whatever_it_states() {
    let of = |rules| {
        let Element::Shape(mut shape) = shape("rect", line(4.0), (1.0, 1.0)) else {
            unreachable!()
        };
        shape.outline.as_mut().unwrap().line_join = Some("bevel".into());
        shape.three_d = Some(ThreeD {
            camera: "orthographicFront".into(),
            rig: "threePt".into(),
            revolution: 0.0,
            material: "warmMatte".into(),
            bevel: Some((5.0 * PX, 5.0 * PX, "circle".into())),
            contour: None,
        });
        says(&svg(&Element::Shape(shape), rules), "stroke-linejoin").unwrap()
    };
    assert_eq!(of(POWERPOINT), "miter");
    assert_eq!(of(WORD), "bevel");
}

#[test]
fn a_cap_is_part_of_its_dash() {
    let of = |cap: Option<&str>| {
        let outline = Outline {
            dash_style: "dash".into(),
            line_cap: cap.map(str::to_owned),
            ..line(2.0)
        };
        let svg = svg(&shape("line", outline, (1.0, 1.0)), POWERPOINT);
        (says(&svg, "stroke-dasharray").unwrap(), says(&svg, "stroke-linecap"))
    };
    assert_eq!(of(None), ("8 6".into(), None));
    assert_eq!(of(Some("round")), ("6 8".into(), Some("round".into())));
    assert_eq!(of(Some("square")), ("8 6".into(), None));
}

/// However large a group's own space is, and in groups in groups, what lies at one place on the
/// page is drawn alike; Word's group grows its lines.
#[test]
fn a_line_keeps_its_width_in_a_scaled_group() {
    let whole = |svg: String| svg.replace(char::is_whitespace, "");
    for by in [(3.0, 3.0), (0.5, 0.5), (3.0, 1.0)] {
        let drawn = svg(&group(shape("rect", line(4.0), by), by), POWERPOINT);
        assert_eq!(says(&drawn, "stroke-width").as_deref(), Some("4"), "{by:?}");
        assert!(!drawn.contains("scale("), "{by:?}: {drawn}");
        assert!(whole(drawn.clone()).contains("translate(30,20)"), "{by:?}: {drawn}");
    }
    let nested = svg(
        &group(group(shape("rect", line(4.0), (6.0, 6.0)), (2.0, 2.0)), (3.0, 3.0)),
        POWERPOINT,
    );
    assert!(!nested.contains("scale("), "{nested}");
    let word = svg(&group(shape("rect", line(4.0), (3.0, 3.0)), (3.0, 3.0)), WORD);
    assert!(whole(word.clone()).contains("scale(3,3)"), "{word}");
}
