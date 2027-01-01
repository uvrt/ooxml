#![allow(clippy::unwrap_used)]
use super::*;

fn low(shape: &str, ratio: f64, large: bool) -> Contrast {
    Contrast {
        shape: shape.into(),
        ratio: Some(ratio),
        large,
        ..Contrast::default()
    }
}

#[test]
fn one_line_names_the_worst_and_never_says_the_limit_as_the_ratio() {
    let wcag = MinContrast::of(4.5);
    assert_eq!(said(&[], wcag), None);
    let one = said(&[low("256.7", 4.5, false)], wcag).unwrap();
    assert!(one.starts_with("256.7: the look's text on the fill you gave has contrast 4.4:1, under 4.5;"));
    let three = [
        low("256.5", 2.9, true),
        low("256.7", 1.66, true),
        low("257.4", 4.0, false),
    ];
    let three = said(&three, wcag).unwrap();
    assert!(three
        .starts_with("256.7 and 2 more: the look's text on the fill you gave has contrast 1.6:1 (256.7), under 3;"));
}
