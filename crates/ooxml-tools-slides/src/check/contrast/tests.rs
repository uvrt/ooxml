#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;

fn colours(colours: &[(&str, f64)]) -> Beneath {
    Beneath::Colours(colours.iter().map(|(h, a)| ((*h).to_owned(), *a)).collect())
}

fn white() -> Beneath {
    colours(&[("#FFFFFF", 1.0)])
}

fn layered(address: &str, what: Beneath) -> Layered {
    Layered {
        address: address.into(),
        bounds: Some((0.0, 0.0, 100.0, 100.0)),
        what,
    }
}

/// What is behind a text, no picture among it.
fn under(own: &Beneath, centre: Option<(f64, f64)>, beneath: &[Layered], background: &Beneath) -> (Under, String) {
    let weighed = Weighed {
        own: std::slice::from_ref(own),
        named: "fill",
        centre,
        beneath,
        background,
    };
    behind(&weighed, &|_| panic!("no picture"))
}

fn plain(found: &[&str]) -> Under {
    Under::Colours(found.iter().map(|c| (*c).to_owned()).collect())
}

const CENTRE: Option<(f64, f64)> = Some((50.0, 50.0));

#[test]
fn text_with_no_fill_reads_the_topmost_shape_beneath_its_centre_else_the_background() {
    let beneath = [
        layered("M1.4", colours(&[("#000000", 1.0)])),
        layered("L2.5", colours(&[("#336699", 1.0)])),
    ];
    let none = colours(&[]);
    assert_eq!(
        under(&none, CENTRE, &beneath, &white()),
        (plain(&["#336699"]), "L2.5".to_owned())
    );
    // its centre off the shapes: the background
    assert_eq!(
        under(&none, Some((150.0, 50.0)), &beneath, &white()),
        (plain(&["#FFFFFF"]), "background".to_owned())
    );
}

#[test]
fn a_translucent_fill_is_blended_and_a_gradient_counts_each_stop() {
    assert_eq!(
        under(&colours(&[("#000000", 0.5)]), CENTRE, &[], &white()),
        (plain(&["#808080"]), "fill".to_owned())
    );
    let gradient = colours(&[("#FFFFFF", 1.0), ("#202020", 1.0)]);
    assert_eq!(
        under(&gradient, None, &[], &white()),
        (plain(&["#202020", "#FFFFFF"]), "fill".to_owned())
    );
}

#[test]
fn a_chart_beneath_the_centre_is_unknown() {
    let chart = [layered("256.3", Beneath::Opaque)];
    let none = colours(&[]);
    assert_eq!(
        under(&none, CENTRE, &chart, &white()),
        (Under::Unknown, "256.3".to_owned())
    );
    // beside the centre it is passed over
    assert_eq!(
        under(&none, Some((150.0, 50.0)), &chart, &white()),
        (plain(&["#FFFFFF"]), "background".to_owned())
    );
    assert_eq!(
        under(&none, None, &[], &Beneath::Opaque),
        (Under::Unknown, "background".to_owned())
    );
}

#[test]
fn a_translucent_background_is_blended_over_the_white_slide_base() {
    // slide-base-powerpoint.json's solid-alpha-50: 336699 at 50 % shows over white
    let background = colours(&[("#336699", 0.5)]);
    let none = colours(&[]);
    assert_eq!(
        under(&none, None, &[], &background),
        (plain(&["#99B2CC"]), "background".to_owned())
    );
    // a translucent fill over it is blended over both
    assert_eq!(
        under(&colours(&[("#000000", 0.5)]), None, &[], &background),
        (plain(&["#4C5966"]), "fill".to_owned())
    );
    // fully see-through: the white base alone
    assert_eq!(
        under(&none, None, &[], &colours(&[("#336699", 0.0)])),
        (plain(&["#FFFFFF"]), "background".to_owned())
    );
}

/// Text on a gradient from the middle outwards is weighed against each stop, as on a linear one.
#[test]
fn a_radial_gradient_counts_each_stop() {
    use ooxml_drawingml::resolve::{Gradient, Stop};
    use ooxml_drawingml::source::GradientKind;
    let stop = |position: f64, rgb: [u8; 3]| Stop {
        position,
        colour: ooxml_colour::ResolvedColour { rgb, alpha: 1.0 },
    };
    let paint = Paint {
        fill: Resolved::Gradient(Gradient {
            stops: vec![stop(0.0, [255, 255, 255]), stop(1.0, [32, 32, 32])],
            kind: GradientKind::Radial,
            angle: 0.0,
            centre: Some((0.5, 0.5)),
            path: Some("circle".into()),
            focus: Some([0.5; 4]),
            reach: None,
            scaled: None,
            rotate_with_shape: Some(true),
        }),
        part: "ppt/slides/slide1.xml".into(),
        name: None,
    };
    assert_eq!(
        under(&fill_of(Some(&paint), || None), None, &[], &white()),
        (plain(&["#202020", "#FFFFFF"]), "fill".to_owned())
    );
}
