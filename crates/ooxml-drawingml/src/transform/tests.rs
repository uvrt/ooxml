#![allow(clippy::unwrap_used)]

use super::*;
use crate::shape_props::xfrm;
use ooxml_xml::QName;
use std::sync::Arc;

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";

fn a() -> Name {
    Arc::new(QName::new(Some("a"), "x", Some(A)))
}

fn written(owned: Owned) -> String {
    String::from_utf8(owned.close().write()).unwrap()
}

fn inherited() -> Transform {
    Transform {
        x: 10,
        y: 20,
        cx: 30,
        cy: 40,
        ..Transform::default()
    }
}

fn own() -> Owned {
    xfrm(
        &a(),
        &a(),
        "xfrm",
        &Transform {
            x: 1,
            y: 2,
            cx: 3,
            cy: 4,
            ..Transform::default()
        },
    )
}

#[test]
fn an_extent_changes_what_is_given_and_makes_what_is_inherited() {
    let mut transform = own();
    set_extent(&mut transform, &a(), None, Some(99), &inherited());
    assert_eq!(
        written(transform),
        r#"<a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="99"/></a:xfrm>"#
    );
    let mut properties = Owned::named(Some("p"), "spPr", Some(P));
    set_extent(of_properties(&mut properties, &a()), &a(), Some(77), None, &inherited());
    assert_eq!(
        written(properties),
        r#"<p:spPr><a:xfrm><a:off x="10" y="20"/><a:ext cx="77" cy="40"/></a:xfrm></p:spPr>"#
    );
}

#[test]
fn an_offset_on_a_frame_or_a_bare_transform_makes_the_rest_whole() {
    // a graphic frame's own transform, named p:xfrm
    let mut frame = Owned::named(Some("p"), "xfrm", Some(P));
    set_offset(&mut frame, &a(), Some(5), None, &inherited());
    assert_eq!(
        written(frame),
        r#"<p:xfrm><a:off x="5" y="20"/><a:ext cx="30" cy="40"/></p:xfrm>"#
    );
}

#[test]
fn a_rotation_is_within_one_turn_and_a_flip_makes_the_frame_whole() {
    assert_eq!(rotation_of(-90.0), 16_200_000);
    assert_eq!(rotation_of(360.0), 0);
    assert_eq!(rotation_of(0.5), 30_000);
    let mut bare = Owned::named(Some("a"), "xfrm", Some(A));
    assert!(set_flip(&mut bare, &a(), true, true, &inherited()));
    assert!(!set_flip(&mut bare, &a(), true, true, &inherited()));
    assert_eq!(
        written(bare),
        r#"<a:xfrm flipH="1"><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm>"#
    );
}

#[test]
fn a_group_fits_its_members_and_keeps_them_where_they_are_drawn() {
    let mut group = Owned::named(Some("a"), "xfrm", Some(A))
        .with(Owned::like(&a(), "off").with_attr("x", "100").with_attr("y", "100"))
        .with(Owned::like(&a(), "ext").with_attr("cx", "200").with_attr("cy", "100"))
        .with(Owned::like(&a(), "chOff").with_attr("x", "0").with_attr("y", "0"))
        .with(Owned::like(&a(), "chExt").with_attr("cx", "100").with_attr("cy", "100"));
    assert!(!refit_group(&mut group.clone(), &a(), &[(0, 0, 100, 100)]));
    assert!(refit_group(&mut group, &a(), &[(10, 0, 60, 50), (20, 10, 110, 100)]));
    assert_eq!(
        written(group),
        concat!(
            r#"<a:xfrm><a:off x="120" y="100"/><a:ext cx="200" cy="100"/>"#,
            r#"<a:chOff x="10" y="0"/><a:chExt cx="100" cy="100"/></a:xfrm>"#
        )
    );
}
