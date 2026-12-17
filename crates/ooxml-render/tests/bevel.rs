//! A shape's 3-D seen from the front (decision bevel-front-2026-12-08;
//! crates/ooxml-oracle/powerpoint/observations/bevel-front.json): PowerPoint lights a top bevel
//! through a filter whose slopes are per user unit; Word draws its shapes flat, as before; a
//! camera that turns the shape is not drawn.

use ooxml_drawingml::drawable::{Colour, ThreeD};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::bevel::render_bevel;
use ooxml_render::measure::TableMeasurer;
use ooxml_render::{Painter, POWERPOINT, WORD};
use ooxml_scene::markup::Value;

fn three_d(camera: &str, bevel: bool) -> ThreeD {
    ThreeD {
        camera: camera.to_owned(),
        rig: "threePt".to_owned(),
        revolution: 20.0,
        material: "plastic".to_owned(),
        bevel: bevel.then(|| (50800.0, 50800.0, "circle".to_owned())),
        contour: Some((7620.0, Colour::opaque("#333333"))),
    }
}

/// The filter `render_bevel` declares, written out.
fn filter(painter: &mut Painter<'_>, t: &ThreeD) -> Option<String> {
    let attr = render_bevel(Some(t), painter, (0.0, 0.0, 100.0, 50.0))?;
    assert!(matches!(attr.value, Value::Url(_)));
    let mut out = String::new();
    for def in &painter.defs {
        out.push_str(&format!("{def:?}"));
    }
    Some(out)
}

#[test]
fn powerpoint_lights_a_front_bevel_per_user_unit() {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let mut painter = Painter::new(POWERPOINT, &measure, repo_office_tables());
    let drawn = filter(&mut painter, &three_d("orthographicFront", true)).unwrap();
    for part in [
        "FeGaussianBlur",
        "FeDiffuseLighting",
        "FeSpecularLighting",
        "kernelUnitLength",
        "sRGB",
        "FeMorphology",
    ] {
        assert!(drawn.contains(part), "{part} in {drawn}");
    }
    // without a bevel the face is still lit, flat (bevel-front: a bevelB alone draws 138 for 128)
    let mut painter = Painter::new(POWERPOINT, &measure, repo_office_tables());
    let flat = filter(&mut painter, &three_d("orthographicFront", false)).unwrap();
    assert!(flat.contains("FeDiffuseLighting") && !flat.contains("FeGaussianBlur"));
    // a camera that turns the shape is not drawn here
    let mut painter = Painter::new(POWERPOINT, &measure, repo_office_tables());
    assert!(filter(&mut painter, &three_d("isometricOffAxis2Left", true)).is_none());
}

#[test]
fn word_draws_a_shape_s_3d_flat() {
    let measure = TableMeasurer::for_rules(&WORD, repo_office_tables());
    let mut painter = Painter::new(WORD, &measure, repo_office_tables());
    assert!(filter(&mut painter, &three_d("orthographicFront", true)).is_none());
    assert!(painter.defs.is_empty());
}
