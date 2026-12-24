//! Shadows, soft edges and gradients from the middle as PowerPoint draws them (observation
//! `shape-effects-2026-12-24`, powerpoint/observations/shape-effects.json); Word's as before.
#![allow(clippy::unwrap_used)]

use ooxml_drawingml::drawable::{
    Colour, Connector, Effects, Element, Fill, Geometry, GradientFill, GradientStop, Group, Image, OuterShadow,
    Outline, Shape, Transform,
};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::fill::{fill_attrs, ShapeFrame};
use ooxml_render::measure::TableMeasurer;
use ooxml_render::{render_element, DrawingRules, Painter, POWERPOINT, WORD};
use ooxml_scene::markup::{Child, Tag, Value};

/// EMU a pixel at 96 dpi.
const PX: f64 = 9525.0;

fn preset(name: &str) -> Geometry {
    Geometry::Preset {
        name: name.to_owned(),
        adjust: std::collections::BTreeMap::default().into_iter().collect(),
    }
}

/// A shadow of 30 px of blur, 10 px to the right.
fn shadow(rotate_with_shape: bool) -> Effects {
    Effects {
        outer_shadow: Some(OuterShadow {
            blur_radius: 30.0 * PX,
            distance: 10.0 * PX,
            direction: 0.0,
            colour: Colour::opaque("#000000"),
            alignment: "ctr".to_owned(),
            rotate_with_shape,
        }),
        ..Effects::default()
    }
}

/// `element` drawn by `rules`: its markup and its definitions, as written for looking at.
fn drawn(element: &Element, rules: DrawingRules) -> (ooxml_scene::markup::Element, String) {
    let measure = TableMeasurer::for_rules(&rules, repo_office_tables());
    let mut painter = Painter::new(rules, &measure, repo_office_tables());
    let out = render_element(element, &mut painter);
    let defs = painter.defs.iter().map(|d| format!("{d:?}")).collect();
    (out, defs)
}

fn boxed(transform: Transform, effects: Effects) -> Element {
    Element::Shape(Box::new(Shape {
        transform,
        geometry: preset("rect"),
        fill: Some(Fill::Solid(Colour::opaque("#4472C4"))),
        effects: Some(effects),
        ..Shape::default()
    }))
}

fn at(width: f64, height: f64) -> Transform {
    Transform::of(20.0 * PX, 20.0 * PX, width * PX, height * PX)
}

/// The `dx`, `dy` of the shadow in `defs`.
fn offset(defs: &str) -> (f64, f64) {
    let of = |name: &str| {
        let from = defs.split(&format!("name: \"{name}\", value: Word(\"")).nth(1).unwrap();
        from.split('"').next().unwrap().parse().unwrap()
    };
    (of("dx"), of("dy"))
}

fn has_filter(element: &ooxml_scene::markup::Element) -> bool {
    element.attrs.iter().any(|a| a.name == "filter")
}

#[test]
fn a_shadows_blur_is_a_third_of_its_radius_and_word_keeps_a_half() {
    let shape = boxed(at(100.0, 50.0), shadow(false));
    assert!(drawn(&shape, POWERPOINT)
        .1
        .contains("\"stdDeviation\", value: Word(\"10\")"));
    assert!(drawn(&shape, WORD).1.contains("\"stdDeviation\", value: Word(\"15\")"));
}

/// Measured on a shape turned 30 degrees and one flipped both ways, with `rotWithShape` on and
/// off: the shadow is cast outside the placement, so its offset is the page's.
#[test]
fn a_turned_shapes_shadow_keeps_to_the_page_unless_it_turns_with_it() {
    let turned = Transform {
        rotation: 90.0,
        ..at(100.0, 50.0)
    };
    let flipped = Transform {
        flip_h: true,
        flip_v: true,
        ..at(100.0, 50.0)
    };
    for (transform, with) in [(turned, (0.0, 10.0)), (flipped, (-10.0, 0.0))] {
        for (rotates, want) in [(false, (10.0, 0.0)), (true, with)] {
            let (out, defs) = drawn(&boxed(transform, shadow(rotates)), POWERPOINT);
            let (dx, dy) = offset(&defs);
            assert!(
                (dx - want.0).abs() < 0.01 && (dy - want.1).abs() < 0.01,
                "{dx} {dy} {want:?}"
            );
            assert!(has_filter(&out));
            assert!(
                !out.attrs.iter().any(|a| a.name == "transform"),
                "the filter is outside"
            );
        }
    }
}

/// A line straight across has no height: a filter region that is a share of its box is empty and
/// the line is not drawn at all. So by Word's rules, for a connector and a shape, turned or not.
#[test]
fn a_level_lines_shadow_has_a_region_of_its_own() {
    let outline = Some(Outline::solid(2.0 * PX, Colour::opaque("#4472C4")));
    for rotation in [0.0, 30.0] {
        let transform = Transform {
            rotation,
            ..at(100.0, 0.0)
        };
        let connector = Element::Connector(Box::new(Connector {
            transform,
            geometry: preset("line"),
            outline: outline.clone(),
            effects: Some(shadow(false)),
            ..Connector::default()
        }));
        let shape = Element::Shape(Box::new(Shape {
            transform,
            geometry: preset("line"),
            outline: outline.clone(),
            effects: Some(shadow(false)),
            ..Shape::default()
        }));
        for (element, rules) in [
            (&connector, POWERPOINT),
            (&connector, WORD),
            (&shape, POWERPOINT),
            (&shape, WORD),
        ] {
            assert!(drawn(element, rules).1.contains("userSpaceOnUse"), "{element:?}");
        }
    }
}

/// The clip that cuts a picture to a shape is inside its filter, so its shadow is not cut.
#[test]
fn a_picture_cut_to_a_shape_keeps_its_shadow() {
    let picture = Element::Image(Box::new(Image {
        transform: at(100.0, 50.0),
        geometry: Some(preset("ellipse")),
        effects: Some(shadow(false)),
        ..Image::default()
    }));
    let (out, _) = drawn(&picture, POWERPOINT);
    assert!(has_filter(&out));
    assert!(!out.attrs.iter().any(|a| a.name == "clip-path"));
    assert!(format!("{out:?}").contains("clip-path"));
    assert!(drawn(&picture, WORD).0.attrs.iter().any(|a| a.name == "clip-path"));
}

#[test]
fn a_groups_effects_are_those_of_its_members_together() {
    let group = Element::Group(Box::new(Group {
        transform: at(100.0, 50.0),
        child_transform: at(100.0, 50.0),
        children: vec![boxed(at(40.0, 20.0), Effects::default())],
        effects: Some(shadow(false)),
        ..Group::default()
    }));
    assert!(has_filter(&drawn(&group, POWERPOINT).0));
}

/// Half the outline's alpha is nothing left, two radii in is whole.
#[test]
fn a_soft_edge_is_gone_at_the_outline() {
    let effects = Effects {
        soft_edge: Some(10.0 * PX),
        ..Effects::default()
    };
    let (_, defs) = drawn(&boxed(at(100.0, 50.0), effects), POWERPOINT);
    let table = defs
        .split("tableValues\", value: Word(\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let values: Vec<f64> = table.split(' ').map(|v| v.parse().unwrap()).collect();
    assert_eq!(values.len(), 65);
    assert!(values.windows(2).all(|w| w.first() <= w.last()));
    let at = |share: f64| *values.get((share * 64.0).round() as usize).unwrap();
    assert!(at(0.5) < 0.01);
    assert!((at(0.811) - 0.5).abs() < 0.05, "0.88 of the radius in: {}", at(0.811));
    assert!(at(1.0) > 0.99);
}

/// The rings and the mix: a true circle to the corner, rectangles, an ellipse's own; two stops
/// eased in linear light, their opacity straight.
#[test]
fn a_gradient_from_the_middle_has_its_own_rings() {
    let stop = |position: f64, hex: &str, alpha: f64| GradientStop {
        position,
        colour: Colour {
            alpha,
            ..Colour::opaque(hex)
        },
    };
    let of = |path: &str, rectangular: bool| {
        let fill = Fill::Gradient(GradientFill {
            stops: vec![stop(0.0, "#ff0000", 1.0), stop(1.0, "#0000ff", 0.0)],
            angle: 0.0,
            gradient_type: "radial".to_owned(),
            center_x: None,
            center_y: None,
            path: Some(path.to_owned()),
            focus: Some([0.5; 4]),
            scaled: None,
            rotate_with_shape: None,
        });
        let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
        let mut painter = Painter::new(POWERPOINT, &measure, repo_office_tables());
        let frame = ShapeFrame {
            rectangular,
            ..ShapeFrame::default()
        };
        fill_attrs(Some(&fill), &mut painter, Some((0.0, 0.0, 60.0, 80.0)), Some(&frame));
        painter.defs.clone()
    };
    let circle = of("circle", true);
    let first = circle.first().unwrap();
    let radius = first.attrs.iter().find(|a| a.name == "r").unwrap();
    assert!(matches!(radius.value, Value::Num(r) if (r - 50.0).abs() < 0.01));
    let text = format!("{first:?}");
    assert!(text.contains("#ba00ba") && text.contains("Num(0.5)"), "{text}");
    for path in ["rect", "shape"] {
        let boxed = of(path, true);
        assert!(format!("{boxed:?}").contains("Pattern"));
        // its see-through sides lie next to each other, not over each other
        let mut covered = 0.0;
        let sides = boxed
            .first()
            .unwrap()
            .children
            .iter()
            .flatten()
            .filter_map(|c| match c {
                Child::Element(e) if e.tag == Tag::Polygon => Some(e),
                _ => None,
            });
        for side in sides {
            let Value::Points(p) = &side.attrs.first().unwrap().value else {
                panic!("{side:?}")
            };
            let next = p.iter().cycle().skip(1);
            covered += p
                .iter()
                .zip(next)
                .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
                .sum::<f64>()
                .abs()
                / 2.0;
        }
        assert!((covered - 60.0 * 80.0).abs() < 0.01, "{covered}");
    }
    assert_eq!(of("shape", false).first().unwrap().tag, Tag::RadialGradient);
}

/// An inner shadow lies on the side its direction points to: what is outside comes in from there.
#[test]
fn an_inner_shadow_darkens_the_side_it_points_to() {
    let effects = Effects {
        inner_shadow: Some(ooxml_drawingml::drawable::InnerShadow {
            blur_radius: 6.0 * PX,
            distance: 4.0 * PX,
            direction: 0.0,
            colour: shadow(false).outer_shadow.unwrap().colour,
        }),
        ..Effects::default()
    };
    let (_, defs) = drawn(&boxed(at(100.0, 50.0), effects.clone()), POWERPOINT);
    assert!(defs.contains("\"dx\", value: Word(\"-4\")"), "{defs}");
    let (_, word) = drawn(&boxed(at(100.0, 50.0), effects), WORD);
    assert!(!word.contains("\"dx\", value: Word(\"-4\")"), "{word}");
}
