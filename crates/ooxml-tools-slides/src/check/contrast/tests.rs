#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;

fn white() -> Option<Vec<Candidate>> {
    Some(vec![("#FFFFFF".into(), 1.0)])
}

fn shape(address: &str, colours: &[(&str, f64)]) -> Layered {
    Layered {
        address: address.into(),
        bounds: Some((0.0, 0.0, 100.0, 100.0)),
        what: Beneath::Shape(Some(colours.iter().map(|(h, a)| ((*h).to_owned(), *a)).collect())),
    }
}

#[test]
fn text_with_no_fill_reads_the_topmost_shape_beneath_its_centre_else_the_background() {
    let beneath = [shape("M1.4", &[("#000000", 1.0)]), shape("L2.5", &[("#336699", 1.0)])];
    assert_eq!(
        behind(Some(Vec::new()), Some((50.0, 50.0)), &beneath, &white()),
        (Some(vec!["#336699".to_owned()]), "L2.5".to_owned())
    );
    // its centre off the shapes: the background
    assert_eq!(
        behind(Some(Vec::new()), Some((150.0, 50.0)), &beneath, &white()),
        (Some(vec!["#FFFFFF".to_owned()]), "background".to_owned())
    );
}

#[test]
fn a_translucent_fill_is_blended_and_a_gradient_counts_each_stop() {
    let own = Some(vec![("#000000".to_owned(), 0.5)]);
    assert_eq!(
        behind(own, Some((50.0, 50.0)), &[], &white()),
        (Some(vec!["#808080".to_owned()]), "fill".to_owned())
    );
    let gradient = Some(vec![("#FFFFFF".to_owned(), 1.0), ("#202020".to_owned(), 1.0)]);
    let (colours, over) = behind(gradient, None, &[], &white());
    assert_eq!(colours.unwrap(), ["#202020", "#FFFFFF"]);
    assert_eq!(over, "fill");
}

#[test]
fn a_picture_beneath_or_a_picture_fill_is_unknown() {
    let picture = Layered {
        address: "256.3".into(),
        bounds: Some((0.0, 0.0, 100.0, 100.0)),
        what: Beneath::Opaque,
    };
    assert_eq!(
        behind(Some(Vec::new()), Some((50.0, 50.0)), &[picture], &white()),
        (None, "256.3".to_owned())
    );
    assert_eq!(
        behind(None, Some((50.0, 50.0)), &[], &white()),
        (None, "fill".to_owned())
    );
    assert_eq!(
        behind(Some(Vec::new()), None, &[], &None),
        (None, "background".to_owned())
    );
}

#[test]
fn a_translucent_background_is_blended_over_the_white_slide_base() {
    // slide-base-powerpoint.json's solid-alpha-50: 336699 at 50 % shows over white
    let background = Some(vec![("#336699".to_owned(), 0.5)]);
    assert_eq!(
        behind(Some(Vec::new()), None, &[], &background),
        (Some(vec!["#99B2CC".to_owned()]), "background".to_owned())
    );
    // a translucent fill over it is blended over both
    let own = Some(vec![("#000000".to_owned(), 0.5)]);
    assert_eq!(
        behind(own, None, &[], &background),
        (Some(vec!["#4C5966".to_owned()]), "fill".to_owned())
    );
    // fully see-through: the white base alone
    let clear = Some(vec![("#336699".to_owned(), 0.0)]);
    assert_eq!(
        behind(Some(Vec::new()), None, &[], &clear),
        (Some(vec!["#FFFFFF".to_owned()]), "background".to_owned())
    );
}
