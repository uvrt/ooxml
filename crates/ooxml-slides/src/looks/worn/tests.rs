#![allow(clippy::unwrap_used)]

use super::*;
use crate::copies::renumbered;
use crate::new_shapes::{autoshape, NewShape};
use ooxml_drawingml::shape_props::Transform;

fn text(element: &Element) -> String {
    String::from_utf8(element.write()).unwrap()
}

#[test]
fn a_shape_has_one_look_which_its_copy_keeps() {
    let shape = NewShape {
        id: 2,
        name: "New",
        frame: Transform::default(),
        language: "en-US",
    };
    let plain = autoshape(&shape, "rect", &[]);
    assert_eq!(Worn::of(&plain), None);
    let mut worn = Worn {
        look: "card".to_owned(),
        gave: "fill bg1; corner 6".to_owned(),
        own: "line".to_owned(),
        corner: Some(8467),
        round: true,
        of: Worn::TEXT.to_owned(),
    };
    let with = with_worn(&plain, Some(&worn)).unwrap();
    assert_eq!(Worn::of(&with), Some(worn.clone()));
    assert_eq!(Worn::of(&renumbered(&with, &[9])), Some(worn.clone()));
    worn.corner = None;
    worn.own.clear();
    worn.of.clear();
    let again = with_worn(&with, Some(&worn)).unwrap();
    assert_eq!(Worn::of(&again), Some(worn));
    assert_eq!(text(&with_worn(&again, None).unwrap()), text(&plain));
}
