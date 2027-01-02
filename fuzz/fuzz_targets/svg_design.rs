//! Any text as a drawing (`ppt_add_svg`): an error that says why, or no more shapes than the
//! limit, each with a place, an outline, a shadow and a width to wrap at a slide can have, each
//! note once for its element; never a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_drawingml::freeform::MAX_COORDINATE;
use ooxml_drawingml::shape_props::Dash;
use ooxml_drawingml::svg_design::{read, Dress, DressIcon, DressText, Fill, Filled, Form, Given, Item, Known, Made, Measured, Object, Objects, Sizing, Span, TextBlock, Way, MAX_ELEMENTS};
use ooxml_drawingml::svg_picture::{parse_svg, SvgError};
use std::sync::Arc;

/// A gradient's stops are in order within it, its angle or its rings' box a number.
fn painted(fill: &Fill) {
    let Fill::Gradient { stops, way } = fill else { return };
    let mut before = 0.0;
    for (at, _) in stops {
        assert!(*at >= before && *at <= 1.0, "{stops:?}");
        before = *at;
    }
    match way {
        Way::Along(degrees) => assert!(degrees.is_finite()),
        Way::Around { point, reach } => {
            assert!(point.0.is_finite() && point.1.is_finite() && reach.iter().all(|v| v.is_finite()));
        }
        Way::Circles | Way::Outlines => {}
    }
}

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
        Made::Picture(picture) => {
            picture.frame.iter().chain(&picture.extent()).for_each(|v| near(v / 3.0));
            assert!(picture.frame[2] > 0.0 && picture.frame[3] > 0.0 && picture.degrees.abs() <= 180.0);
            assert!((0.0..=1.0).contains(&picture.alpha) && picture.corner.is_none_or(|c| (1..=50_000).contains(&c)));
            let [left, top, right, bottom] = picture.cut;
            assert!(picture.cut.iter().all(|c| *c >= 0.0) && left + right < 1.0 && top + bottom < 1.0);
            1
        }
        Made::Shape(shape) => {
            match &shape.form {
                Form::Preset { frame, .. } => assert!(frame.iter().all(|v| v.is_finite())),
                Form::Line(p, q) => assert!([p.0, p.1, q.0, q.1].iter().all(|v| v.is_finite())),
                Form::Path(path) => near(path.extent().0),
            }
            assert!(shape.stroke.as_ref().is_none_or(|s| s.width > 0.0 && s.width <= 1_584.0));
            for fill in shape.fill.iter().chain(shape.stroke.as_ref().map(|s| &s.paint)) {
                painted(fill);
            }
            if let Some(Dash::Lengths(pairs)) = shape.stroke.as_ref().and_then(|s| s.dash.as_ref()) {
                assert!(!pairs.is_empty() && pairs.iter().all(|(d, g)| *d >= 0.0 && *g >= 0.0 && d + g < 50_000.0));
            }
            assert!(shape.soft_edge.is_none_or(|r| r > 0.0 && r <= 3.0 * 1_584.0));
            assert!(shape.shadow.as_ref().is_none_or(|s| s.deviation.is_finite()));
            1
        }
    };
    items.iter().map(one).sum()
}

/// The image at `address`: an SVG without a size, a bitmap, or none, by how long that is.
fn image(address: &str) -> Result<Known, std::borrow::Cow<'static, str>> {
    let size = (address.len() % 3 == 1).then_some((address.len() as f64, 30.0));
    (address.len() % 3 < 2).then_some(Known { size, vector: size.is_none() }).ok_or("no such image".into())
}

fuzz_target!(|text: &str| {
    let Ok(tree) = parse_svg(text.as_bytes()) else { return };
    // (a text is as wide as it has letters, and its lines are as many as fill its width)
    let mut measure = |blocks: &[TextBlock]| {
        let one = |block: &TextBlock| {
            let letters: usize = block.lines.iter().flatten().map(|r| r.text.len()).sum();
            let width = letters as f64 * 5.0;
            let own = block.width.unwrap_or(width);
            let height = 12.0 * (width / own.max(1.0)).ceil();
            Measured { frame: [block.at.0, block.at.1, own, height], width, first: 10.0 }
        };
        Some(blocks.iter().map(one).collect())
    };
    // every reference a value of white space, letters that change their number and a tag
    let filled = |text: &str| {
        let (before, rest) = text.split_once("{{")?;
        let (_, after) = rest.split_once("}}")?;
        let (start, value) = (before.chars().count(), " \u{df}\n <b> ");
        let at = start..start + value.chars().count();
        Some(Filled { text: format!("{before}{value}{after}"), values: vec![Span { at, id: 0 }] })
    };
    // a name that is no address of the SVG's a table, a chart, a picture or none, by how long it is
    let known = |href: &str| {
        let sizing = [Sizing::Rows, Sizing::Free, Sizing::Kept].get(href.len() % 4)?;
        Some(Object { id: href.to_owned(), size: (href.len() as f64 * 20.0, 30.0), sizing: *sizing })
    };
    let objects = Objects { known: &known, tall: &|_, width| Some(9_000.0 / width.max(1.0)) };
    // a look by how long its name is: none, no such look, a fill, a line, a text, an icon
    let looks = |name: &str, _: &str| {
        let on = |n: usize| name.len() & n != 0;
        let text = DressText { colour: Some("tx1 alpha=50%".into()), size: Some(name.len() as f64), bold: Some(on(1)), italic: None };
        let dress = Dress {
            name: name.to_owned(),
            fill: on(2).then(|| "accent1".to_owned()),
            line: on(4).then(|| "none".to_owned()),
            width: on(8).then_some(3.0),
            dash: on(8).then_some("dashDot"),
            corner: on(8).then_some(4.0),
            text: on(1).then_some(text),
            icon: on(16).then(|| DressIcon { colour: on(1).then(|| "bg1".to_owned()), size: on(2).then_some(name.len() as f64), tile: on(8).then_some(30.0) }),
        };
        if name.len() == 7 { Err(SvgError("no such look".to_owned())) } else { Ok((name != "none").then(|| Arc::new(dress))) }
    };
    let given = Given { theme: &|_| Some([1, 2, 3]), images: &image, values: &filled, objects, looks: &looks };
    match read(tree.root(), (0.0, 0.0, 960.0, 540.0), given, &mut measure) {
        Ok(design) => {
            for (n, moved) in design.moved.iter().enumerate() {
                assert!(moved.frame.iter().all(|v| v.abs() <= MAX_COORDINATE) && moved.frame[2] > 0.0 && moved.frame[3] > 0.0);
                assert!(design.moved.iter().skip(n + 1).all(|m| m.id != moved.id));
                assert!(moved.short.is_none_or(|n| n < design.overflow.len()));
            }
            assert!(held(&design.items) <= MAX_ELEMENTS);
            let mut notes: Vec<_> = design.notes.iter().map(|n| (&n.label, &n.what)).collect();
            notes.sort_unstable();
            notes.dedup();
            assert_eq!(notes.len(), design.notes.len());
            assert!(design.notes.iter().all(|n| n.size.is_finite()));
            let sized = |(w, h): (f64, f64)| w.is_finite() && h.is_finite();
            assert!(design.overflow.iter().all(|o| sized(o.needs) && sized(o.has)));
        }
        Err(error) => assert!(!error.0.is_empty()),
    }
});
