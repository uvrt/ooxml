//! Any text as a drawing (`ppt_add_svg`): an error that says why, or no more shapes than the
//! limit, each with a place, an outline and a shadow a slide can have; never a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_drawingml::freeform::MAX_COORDINATE;
use ooxml_drawingml::svg_design::{read, Form, Item, Made, MAX_ELEMENTS};
use ooxml_drawingml::svg_picture::parse_svg;

/// How many things `items` are, each looked at.
fn held(items: &[Item]) -> usize {
    let near = |v: f64| assert!(v.abs() <= MAX_COORDINATE + 1e-6, "{v}");
    let one = |item: &Item| match &item.made {
        Made::Group(members) => held(members),
        Made::Text(block) => {
            near(block.at.0);
            near(block.at.1);
            1
        }
        Made::Shape(shape) => {
            match &shape.form {
                Form::Preset { frame, .. } => assert!(frame.iter().all(|v| v.is_finite())),
                Form::Line(p, q) => assert!([p.0, p.1, q.0, q.1].iter().all(|v| v.is_finite())),
                Form::Path(path) => near(path.extent().0),
            }
            assert!(shape.stroke.as_ref().is_none_or(|s| s.width > 0.0 && s.width <= 1_584.0));
            assert!(shape.shadow.as_ref().is_none_or(|s| s.deviation.is_finite()));
            1
        }
    };
    items.iter().map(one).sum()
}

fuzz_target!(|text: &str| {
    let Ok(tree) = parse_svg(text.as_bytes()) else { return };
    match read(tree.root(), (0.0, 0.0, 960.0, 540.0), &|_| Some([1, 2, 3])) {
        Ok(design) => assert!(held(&design.items) <= MAX_ELEMENTS),
        Err(error) => assert!(!error.0.is_empty()),
    }
});
