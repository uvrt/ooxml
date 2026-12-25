//! Slanted gradients, arrowheads and open freeforms as PowerPoint draws them (observation
//! `line-gradient-2026-12-25`, powerpoint/observations/line-gradient.json); a Word chart's as
//! before.
#![allow(clippy::unwrap_used)]

use ooxml_drawingml::drawable::{
    ArrowEnd, Colour, Connector, CustomPath, Element, Fill, Geometry, GradientFill, GradientStop, Group, Outline,
    Shape, Transform,
};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::measure::TableMeasurer;
use ooxml_render::{render_element, DrawingRules, Painter, POWERPOINT, WORD};
use ooxml_scene::markup::{Child, Element as Markup, Tag, Value};

/// EMU a pixel at 96 dpi.
const PX: f64 = 9525.0;

fn gradient(angle: f64, scaled: bool, rotate_with_shape: bool) -> Fill {
    let stop = |position: f64, hex: &str| GradientStop {
        position,
        colour: Colour::opaque(hex),
    };
    Fill::Gradient(GradientFill {
        stops: vec![stop(0.0, "#000000"), stop(0.5, "#ff0000"), stop(1.0, "#ffffff")],
        angle,
        gradient_type: "linear".to_owned(),
        center_x: None,
        center_y: None,
        path: None,
        focus: None,
        reach: None,
        scaled: Some(scaled),
        rotate_with_shape: Some(rotate_with_shape),
    })
}

/// A 200 x 100 px shape.
fn shape(geometry: Geometry, fill: Option<Fill>, outline: Option<Outline>) -> Shape {
    Shape {
        transform: Transform::of(0.0, 0.0, 200.0 * PX, 100.0 * PX),
        geometry,
        fill,
        outline,
        ..Shape::default()
    }
}

fn plain(width: f64, fill: Fill) -> Outline {
    Outline {
        fill: Some(fill),
        ..Outline::solid(width * PX, Colour::opaque("#000000"))
    }
}

/// A black line `width` px thick with an oval at its start and a head of `kind`, `size` at its end.
fn line(width: f64, kind: &str, size: &str) -> Outline {
    let end = |kind: &str, size: &str| ArrowEnd {
        kind: kind.to_owned(),
        width: size.to_owned(),
        length: size.to_owned(),
    };
    Outline {
        head_end: Some(end("oval", "med")),
        tail_end: Some(end(kind, size)),
        ..Outline::solid(width * PX, Colour::opaque("#000000"))
    }
}

/// Custom paths in a space of the shape's own pixels.
fn custom(paths: &[(&str, bool, bool)]) -> Geometry {
    let path = |(commands, no_fill, no_stroke): &(&str, bool, bool)| CustomPath {
        width: 200.0,
        height: 100.0,
        commands: (*commands).to_owned(),
        no_fill: *no_fill,
        no_stroke: *no_stroke,
    };
    Geometry::Custom(paths.iter().map(path).collect())
}

/// What `element` is drawn as, and its definitions.
fn drawn(element: &Element, rules: DrawingRules) -> (Markup, Vec<Markup>) {
    let measure = TableMeasurer::for_rules(&rules, repo_office_tables());
    let mut painter = Painter::new(rules, &measure, repo_office_tables());
    let out = render_element(element, &mut painter);
    (out, painter.defs.clone())
}

fn number(element: &Markup, name: &str) -> f64 {
    match element.attrs.iter().find(|a| a.name == name).map(|a| &a.value) {
        Some(Value::Num(n)) => *n,
        other => panic!("{name}: {other:?}"),
    }
}

/// The gradient line of the one definition `element` makes.
fn ramp(element: &Element) -> [f64; 4] {
    let (_, defs) = drawn(element, POWERPOINT);
    ["x1", "y1", "x2", "y2"].map(|name| number(defs.first().unwrap(), name))
}

fn near(a: &[f64], b: &[f64]) {
    assert!(
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01),
        "{a:?} is not {b:?}"
    );
}

fn walk<'a>(element: &'a Markup, out: &mut Vec<&'a Markup>) {
    out.push(element);
    for child in element.children.iter().flatten() {
        if let Child::Element(child) = child {
            walk(child, out);
        }
    }
}

/// The path data drawn, each path as its letters and its points; and how many ovals.
fn paths(element: &Element) -> (Vec<(String, Vec<f64>)>, usize) {
    let (out, _) = drawn(element, POWERPOINT);
    let mut all = Vec::new();
    walk(&out, &mut all);
    let data = all.iter().flat_map(|e| &e.attrs).filter_map(|a| match &a.value {
        Value::Path(d) => Some((
            d.iter().map(|c| c.letter).collect(),
            d.iter().flat_map(|c| c.groups.iter().flatten().copied()).collect(),
        )),
        _ => None,
    });
    (data.collect(), all.iter().filter(|e| e.tag == Tag::Ellipse).count())
}

fn boxed(shape: Shape) -> Element {
    Element::Shape(Box::new(shape))
}

#[test]
fn a_slanted_gradient_runs_corner_to_corner_in_its_own_direction() {
    let of = |fill: Fill| ramp(&boxed(shape(Geometry::preset("rect"), Some(fill), None)));
    // 45 degrees as stated: the box's extent along it is 300 / sqrt 2 either way of its middle
    near(&of(gradient(45.0, false, true)), &[25.0, -25.0, 175.0, 125.0]);
    // scaled with the box: along the other diagonal's normal
    near(&of(gradient(45.0, true, true)), &[60.0, -30.0, 140.0, 130.0]);
    // over what is painted: a path that is not filled is not in the box
    let half = custom(&[
        ("M 0 0 L 200 0 L 200 100 Z", true, false),
        ("M 0 0 L 100 0 L 100 100 L 0 100 Z", false, false),
    ]);
    near(
        &ramp(&boxed(shape(half, Some(gradient(0.0, false, true)), None))),
        &[0.0, 50.0, 100.0, 50.0],
    );
    // an outline's box is wider by the line
    let outline = plain(10.0, gradient(0.0, false, true));
    near(
        &ramp(&boxed(shape(Geometry::preset("rect"), None, Some(outline)))),
        &[-5.0, 50.0, 205.0, 50.0],
    );
}

#[test]
fn a_gradient_held_to_the_page_runs_over_the_turned_shapes_box() {
    let mut turned = shape(Geometry::preset("rect"), Some(gradient(0.0, false, false)), None);
    turned.transform.rotation = 90.0;
    // left to right on the page is bottom to top in the shape, over its 100 px
    near(&ramp(&boxed(turned.clone())), &[100.0, 100.0, 100.0, 0.0]);
    // a group's flip counts too
    let group = Group {
        transform: Transform {
            flip_h: true,
            ..Transform::of(0.0, 0.0, 200.0 * PX, 100.0 * PX)
        },
        child_transform: Transform::of(0.0, 0.0, 200.0 * PX, 100.0 * PX),
        children: vec![boxed(turned)],
        ..Group::default()
    };
    near(&ramp(&Element::Group(Box::new(group))), &[100.0, 0.0, 100.0, 100.0]);
}

#[test]
fn a_head_grows_with_its_line_and_the_line_stops_under_it() {
    let connector = |width: f64, kind: &str, size: &str| {
        Element::Connector(Box::new(Connector {
            transform: Transform::of(0.0, 0.0, 200.0 * PX, 0.0),
            geometry: Geometry::preset("line"),
            outline: Some(line(width, kind, size)),
            effects: None,
            meta: ooxml_drawingml::drawable::Meta::default(),
        }))
    };
    let (drawn_paths, ovals) = paths(&connector(8.0, "triangle", "lg"));
    assert_eq!(ovals, 1);
    near(&drawn_paths[0].1, &[0.0, 0.0, 164.0, 0.0]);
    near(&drawn_paths[1].1, &[200.0, 0.0, 160.0, 20.0, 160.0, -20.0]);
    // a thin line's is sized by 2 pt
    let (thin, _) = paths(&connector(1.0, "triangle", "sm"));
    near(
        &thin[1].1,
        &[
            200.0,
            0.0,
            200.0 - 16.0 / 3.0,
            8.0 / 3.0,
            200.0 - 16.0 / 3.0,
            -8.0 / 3.0,
        ],
    );
    // a stealth head's notch, two units from the tip, and a chevron's arms
    let (stealth, _) = paths(&connector(8.0, "stealth", "med"));
    near(&stealth[1].1, &[200.0, 0.0, 176.0, 12.0, 184.0, 0.0, 176.0, -12.0]);
    let (chevron, _) = paths(&connector(8.0, "arrow", "lg"));
    let arm = [chevron[1].1[2] - chevron[1].1[0], chevron[1].1[1]];
    near(&arm, &[36.0, 20.0]);
}

#[test]
fn open_paths_have_heads_and_closed_ones_none() {
    let of = |paths_: &[(&str, bool, bool)], fill: Option<Fill>| {
        paths(&boxed(shape(custom(paths_), fill, Some(line(4.0, "triangle", "med")))))
    };
    let kinds = |drawn: &(Vec<(String, Vec<f64>)>, usize)| {
        let letters: Vec<String> = drawn.0.iter().map(|(l, _)| l.clone()).collect();
        (letters.join(" "), drawn.1)
    };
    let open = ("M 0 50 L 200 50", false, false);
    assert_eq!(kinds(&of(&[open], None)), ("ML MLLZ".to_owned(), 1));
    // filled whole, its line cut back
    let filled = of(&[open], Some(Fill::Solid(Colour::opaque("#ff0000"))));
    assert_eq!(kinds(&filled), ("ML ML MLLZ".to_owned(), 1));
    near(&filled.0[0].1, &[0.0, 50.0, 200.0, 50.0]);
    // a closed piece anywhere in a path, and none of it has heads
    let mixed = ("M 0 0 L 50 0 L 50 50 Z M 60 50 L 200 50", false, false);
    assert_eq!(kinds(&of(&[mixed], None)), ("MLLZML".to_owned(), 0));
    // the first open path has the start's head, the last the end's; one not stroked is passed by
    let between = of(
        &[
            ("M 0 0 L 200 0", false, true),
            open,
            mixed,
            ("M 0 90 L 200 90", false, false),
        ],
        None,
    );
    assert_eq!(kinds(&between), ("ML ML MLLZML ML MLLZ".to_owned(), 1));
    // a callout's line, not its box
    let callout = paths(&boxed(shape(
        Geometry::preset("borderCallout1"),
        None,
        Some(line(4.0, "triangle", "med")),
    )));
    assert_eq!(callout.1, 1);
}

#[test]
fn a_see_through_line_and_its_heads_are_one() {
    let mut outline = line(4.0, "triangle", "med");
    outline.fill = Some(Fill::Solid(Colour {
        alpha: 0.5,
        ..Colour::opaque("#000000")
    }));
    let open = custom(&[("M 0 50 L 200 50", false, false)]);
    let (out, _) = drawn(&boxed(shape(open, None, Some(outline))), POWERPOINT);
    let mut all = Vec::new();
    walk(&out, &mut all);
    let named = |name: &str| all.iter().flat_map(|e| &e.attrs).filter(|a| a.name == name).count();
    assert_eq!(
        (named("opacity"), named("stroke-opacity"), named("fill-opacity")),
        (1, 0, 0)
    );
}

/// Word's charts draw their connectors as before: markers of one size on the whole line.
#[test]
fn a_word_charts_line_keeps_its_markers() {
    let connector = Element::Connector(Box::new(Connector {
        transform: Transform::of(0.0, 0.0, 200.0 * PX, 0.0),
        geometry: Geometry::preset("line"),
        outline: Some(line(8.0, "triangle", "lg")),
        effects: None,
        meta: ooxml_drawingml::drawable::Meta::default(),
    }));
    let (out, defs) = drawn(&connector, WORD);
    assert!(format!("{out:?}").contains("marker-end"));
    assert_eq!(defs.iter().filter(|d| d.tag == Tag::Marker).count(), 2);
    let (out, defs) = drawn(&connector, POWERPOINT);
    assert!(!format!("{out:?}").contains("marker-end") && defs.is_empty());
}
