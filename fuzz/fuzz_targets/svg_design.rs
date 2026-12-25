//! Any text as a drawing (`ppt_add_svg`): an error that says why, or no more shapes than the
//! limit, each with a place, an outline, a shadow and a width to wrap at a slide can have, each
//! note once for its element; never a panic.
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
            assert!(block.width.is_none_or(|w| w > 0.0 && w <= MAX_COORDINATE));
            assert!(block.pitch.is_none_or(f64::is_finite));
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
        Ok(design) => {
            assert!(held(&design.items) <= MAX_ELEMENTS);
            let mut notes: Vec<_> = design.notes.iter().map(|n| (&n.label, &n.what)).collect();
            notes.sort_unstable();
            notes.dedup();
            assert_eq!(notes.len(), design.notes.len());
            assert!(design.notes.iter().all(|n| n.size.is_finite()));
        }
        Err(error) => assert!(!error.0.is_empty()),
    }
});
