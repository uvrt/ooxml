#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_xml::QName;
use std::sync::Arc;

fn steps(data: &str) -> Vec<Step> {
    Freeform::parse(data).unwrap().steps
}

/// The steps with every place to a thousandth.
fn rounded(data: &str) -> Vec<Step> {
    let r = |p: Point| ((p.0 * 1e3).round() / 1e3 + 0.0, (p.1 * 1e3).round() / 1e3 + 0.0);
    steps(data)
        .into_iter()
        .map(|step| match step {
            Step::Move(p) => Step::Move(r(p)),
            Step::Line(p) => Step::Line(r(p)),
            Step::Quad(c, p) => Step::Quad(r(c), r(p)),
            Step::Cubic(c, d, p) => Step::Cubic(r(c), r(d), r(p)),
            Step::Close => Step::Close,
        })
        .collect()
}

fn refused(data: &str) -> PathError {
    Freeform::parse(data).unwrap_err()
}

/// The point at `t` of each curve of the path.
fn curve_points(path: &Freeform) -> Vec<Point> {
    let mut at = (0.0, 0.0);
    let mut out = Vec::new();
    for step in path.steps() {
        match *step {
            Step::Move(p) | Step::Line(p) | Step::Quad(_, p) => at = p,
            Step::Cubic(c, d, p) => {
                for n in 0..=20 {
                    let t = f64::from(n) / 20.0;
                    out.push((along([at.0, c.0, d.0, p.0], t), along([at.1, c.1, d.1, p.1], t)));
                }
                at = p;
            }
            Step::Close => {}
        }
    }
    out
}

#[test]
fn relative_repeated_and_short_commands_are_the_same_lines() {
    let square = [
        Step::Move((10.0, 10.0)),
        Step::Line((30.0, 10.0)),
        Step::Line((30.0, 30.0)),
        Step::Line((10.0, 30.0)),
        Step::Close,
    ];
    for data in [
        "M 10 10 L 30 10 L 30 30 L 10 30 Z",
        "M10,10 30,10 30,30 10,30z",
        "m10 10h20v20h-20z",
        "M10 10H30V30H10Z",
        "M1e1 10 l20 0 0 20-20 0Z",
    ] {
        assert_eq!(steps(data), square, "{data}");
    }
}

#[test]
fn after_a_close_a_path_goes_on_from_where_the_subpath_began() {
    assert_eq!(
        steps("M 10 10 h 5 v 5 z m 20 0 h 5"),
        [
            Step::Move((10.0, 10.0)),
            Step::Line((15.0, 10.0)),
            Step::Line((15.0, 15.0)),
            Step::Close,
            Step::Move((30.0, 10.0)),
            Step::Line((35.0, 10.0)),
        ]
    );
    // a line straight after a close begins a subpath of its own; closed twice is closed
    assert_eq!(
        steps("M 1 1 h 5 z z l 0 4")[3..],
        [Step::Move((1.0, 1.0)), Step::Line((1.0, 5.0))]
    );
    // a move nothing is drawn from is no subpath
    assert_eq!(
        steps("M 900 900 M 1 1 h 5 M 7 7")[..],
        [Step::Move((1.0, 1.0)), Step::Line((6.0, 1.0))]
    );
}

#[test]
fn smooth_commands_mirror_only_a_curve_of_their_own_kind() {
    let s = steps("M 0 0 C 0 10 10 10 10 0 S 20 -10 20 0 L 30 0 S 40 10 40 0");
    assert_eq!(s[2], Step::Cubic((10.0, -10.0), (20.0, -10.0), (20.0, 0.0)));
    assert_eq!(s[4], Step::Cubic((30.0, 0.0), (40.0, 10.0), (40.0, 0.0)));
    let q = steps("M 0 0 Q 5 10 10 0 T 20 0 t 10 0 C 30 5 35 5 35 0 T 40 0");
    assert_eq!(q[2], Step::Quad((15.0, -10.0), (20.0, 0.0)));
    assert_eq!(q[3], Step::Quad((25.0, 10.0), (30.0, 0.0)));
    assert_eq!(q[5], Step::Quad((35.0, 0.0), (40.0, 0.0)));
}

#[test]
fn arcs_are_curves_on_the_ellipse_at_any_size() {
    // a circle drawn in 0-24, stretched to 480 points
    let icon = Freeform::parse("M 0 12 A 12 12 0 0 1 24 12 A 12 12 0 0 1 0 12 Z").unwrap();
    let (circle, scale) = icon.fitted((0.0, 0.0, 480.0, 480.0)).unwrap();
    assert!((scale.0 - 20.0).abs() < 1e-3 && (scale.1 - 20.0).abs() < 1e-3);
    let points = curve_points(&circle);
    assert!(points.len() > 100);
    for (x, y) in points {
        assert!(((x - 240.0).hypot(y - 240.0) - 240.0).abs() < 0.05, "{x} {y}");
    }
    // a turned ellipse, its flags run together with the numbers after them
    let turned = Freeform::parse("M 0 0 a 50 20 30 1 0 .5.5").unwrap();
    assert_eq!(turned, Freeform::parse("M0 0a50 20 30 10.5.5").unwrap());
    // half a circle one way and the other
    assert_eq!(
        Freeform::parse("M 0 0 A 5 5 0 0 1 10 0").unwrap().extent().1.round(),
        -5.0
    );
    assert_eq!(
        Freeform::parse("M 0 0 A 5 5 0 0 0 10 0").unwrap().extent().3.round(),
        5.0
    );
    // the large part of a circle is larger than the small one
    let tall = |large: u8| {
        let (_, y0, _, y1) = Freeform::parse(&format!("M 0 0 A 10 10 0 {large} 1 10 0"))
            .unwrap()
            .extent();
        y1 - y0
    };
    assert!(tall(1) > 18.0 && tall(0) < 2.0);
}

#[test]
fn an_arcs_edges_are_svgs() {
    // radii too small grow to reach; a radius of 0 is a line; no way to go is nothing
    assert_eq!(rounded("M 0 0 A 1 1 0 0 1 10 0"), rounded("M 0 0 A 5 5 0 0 1 10 0"));
    assert_eq!(rounded("M 0 0 A -5 5 0 0 1 10 0"), rounded("M 0 0 A 5 5 0 0 1 10 0"));
    assert_eq!(steps("M 0 0 A 0 5 0 0 1 10 0")[1], Step::Line((10.0, 0.0)));
    assert_eq!(steps("M 0 0 H 10 A 5 5 0 1 1 10 0").len(), 2);
}

#[test]
fn a_box_is_the_curves_and_not_its_control_points() {
    let near = |data: &str, wanted: (f64, f64, f64, f64)| {
        let e = Freeform::parse(data).unwrap().extent();
        let off = [e.0 - wanted.0, e.1 - wanted.1, e.2 - wanted.2, e.3 - wanted.3];
        assert!(off.iter().all(|v| v.abs() < 1e-9), "{data}: {e:?}");
    };
    near("M 0 0 C 0 100 100 100 100 0", (0.0, 0.0, 100.0, 75.0));
    near("M 0 50 Q 50 -50 100 50", (0.0, 0.0, 100.0, 50.0));
    // both turns of an S; a curve that never turns
    let s = 100.0 * 3f64.sqrt() / 6.0;
    near("M 0 0 C 50 100 50 -100 100 0", (0.0, -s, 100.0, s));
    near("M 0 0 C 10 10 20 20 90 90", (0.0, 0.0, 90.0, 90.0));
}

#[test]
fn a_wrong_path_is_refused_whole_with_its_place() {
    for (data, position, says) in [
        ("L 10 10", 1, "begins with M"),
        ("  60 200", 3, "begins with M"),
        ("M 10 10 L 20 é", 14, "not \"é\""),
        ("M 10 10 L 20", 13, "ends at character 13"),
        ("M 10 10 X 5", 9, "not \"X 5\""),
        ("M 10 10 L 20 20 Z 5", 19, "not \"5\""),
        ("M 10 10 L 1e999 0", 11, "not \"1e999 0\""),
        ("M 10 10 L NaN 0", 11, "not \"NaN 0\""),
        ("M 10 10 A 5 5 0 2 1 20 20", 17, "not \"2 1 20 20\""),
    ] {
        let error = refused(data);
        assert_eq!(error.position, Some(position), "{data}: {error}");
        assert!(error.message.contains(says), "{data}: {error}");
    }
    for (data, says) in [
        ("", "draws nothing"),
        ("M 10 10", "draws nothing"),
        ("M 10 10 Z", "draws nothing"),
        ("M 10 10 L 10 10", "draws nothing"),
        ("M 0 0 L 20000 0", "segment 2 of the path reaches 20000"),
        ("M 0 0 C 0 -20000 10 0 10 0", "reaches -20000"),
        ("M 9000 0 l 2000 0", "reaches 11000"),
    ] {
        assert!(refused(data).message.contains(says), "{data}: {}", refused(data));
    }
    assert!(refused(&format!("M 0 0 {}", "h1".repeat(1_001)))
        .message
        .contains("1000"));
    assert!(refused(&format!("M 0 0 {}", " ".repeat(10_000)))
        .message
        .contains("10000"));
}

#[test]
fn a_box_stretches_a_path_and_a_side_of_0_follows() {
    let path = Freeform::parse("M 0 0 L 24 0 L 24 12 Z").unwrap();
    let fit = |given| {
        let (path, scale) = path.fitted(given).unwrap();
        (path.extent(), scale)
    };
    assert_eq!(fit((100.0, 50.0, 48.0, 48.0)), ((100.0, 50.0, 148.0, 98.0), (2.0, 4.0)));
    assert_eq!(fit((100.0, 50.0, 48.0, 0.0)), ((100.0, 50.0, 148.0, 74.0), (2.0, 2.0)));
    assert_eq!(fit((100.0, 50.0, 0.0, 0.0)), ((0.0, 0.0, 24.0, 12.0), (1.0, 1.0)));
    // a level line has no height to stretch: the middle of the box
    let line = Freeform::parse("M 0 5 H 10").unwrap();
    assert_eq!(
        line.fitted((0.0, 0.0, 100.0, 40.0)).unwrap().0.extent(),
        (0.0, 20.0, 100.0, 20.0)
    );
    assert_eq!(
        line.fitted((0.0, 30.0, 100.0, 0.0)).unwrap().0.extent(),
        (0.0, 30.0, 100.0, 30.0)
    );
}

fn written(data: &str) -> String {
    let a: Name = Arc::new(QName::new(Some("a"), "x", Some("urn:a")));
    let geometry = Freeform::parse(data).unwrap().geometry(&a);
    String::from_utf8(geometry.close().write()).unwrap()
}

#[test]
fn a_geometry_is_as_large_as_its_shape_and_its_sites_scale() {
    let xml = written("M 10 20 L 30 20 L 30 60 Z");
    assert!(xml.contains(r#"<a:path w="254000" h="508000"><a:moveTo><a:pt x="0" y="0"/></a:moveTo>"#));
    assert!(xml.contains(r#"<a:rect l="l" t="t" r="r" b="b"/>"#));
    // the middle of the right side, left to the right
    assert!(xml
        .contains(r#"<a:gd name="site4x" fmla="*/ 254000 w 254000"/><a:gd name="site4y" fmla="*/ 254000 h 508000"/>"#));
    assert!(xml.contains(r#"<a:cxn ang="0"><a:pos x="site4x" y="site4y"/></a:cxn>"#));
    // more corners than sites: the four extremes
    let many: String = (0..100).map(|n| format!("L {n} {} ", (n * 37) % 50)).collect();
    assert_eq!(written(&format!("M 0 0 {many}")).matches("<a:cxn ").count(), 4);
    assert!(written("M 0 5 H 10").contains(r#"<a:path w="127000" h="0">"#));
}

fn spec(path: &str, attributes: &str) -> GeometrySpec {
    let xml = format!(
        r#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:custGeom><a:gdLst><a:gd name="half" fmla="*/ w 1 2"/></a:gdLst><a:pathLst><a:path {attributes}>{path}</a:path></a:pathLst></a:custGeom></p:spPr>"#
    );
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    crate::read::geometry::geometry_spec(ooxml_schema::a::ShapeProperties::of(tree.root())).unwrap()
}

#[test]
fn a_geometry_reads_back_as_path_data_where_that_is_exact() {
    let start = r#"<a:moveTo><a:pt x="0" y="50"/></a:moveTo>"#;
    let given = spec(
        &format!(r#"{start}<a:arcTo wR="50" hR="50" stAng="10800000" swAng="10800000"/><a:close/>"#),
        r#"w="100" h="50""#,
    );
    let box_ = (10.0, 20.0, 200.0, 50.0);
    assert_eq!(
        path_data(&given, box_).unwrap(),
        ["M 10 70", "A 100 50 0 0 1 210 70", "Z"]
    );
    let guide = spec(
        &format!(r#"{start}<a:lnTo><a:pt x="half" y="0"/></a:lnTo>"#),
        r#"w="100" h="50""#,
    );
    assert!(path_data(&guide, box_).unwrap_err().contains("formulas"));
    let shaded = spec(start, r#"w="100" h="50" fill="darken""#);
    assert!(path_data(&shaded, box_).unwrap_err().contains("painted"));
}
