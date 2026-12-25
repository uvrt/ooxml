#![allow(clippy::unwrap_used)]

use super::*;
use ooxml_colour::spec::{parse, DECK_SCHEMES};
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

fn properties() -> Owned {
    Owned::named(Some("p"), "spPr", Some(P))
        .with(xfrm(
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
        ))
        .with(preset_geometry(&a(), "rect", &[]))
}

#[test]
fn a_transform_writes_what_it_says() {
    let plain = written(xfrm(
        &a(),
        &a(),
        "xfrm",
        &Transform {
            x: 508_000,
            y: 2_032_000,
            cx: 2_540_000,
            cy: 762_000,
            ..Transform::default()
        },
    ));
    assert!(
        plain.ends_with(r#"<a:off x="508000" y="2032000"/><a:ext cx="2540000" cy="762000"/></a:xfrm>"#),
        "{plain}"
    );
    assert!(!plain.contains("rot") && !plain.contains("flip"));
    let turned = written(xfrm(
        &a(),
        &a(),
        "xfrm",
        &Transform {
            rot: 5_400_000,
            flip_h: true,
            flip_v: true,
            ..Transform::default()
        },
    ));
    assert!(turned.contains(r#"rot="5400000" flipH="1" flipV="1""#), "{turned}");
}

#[test]
fn adjustments_are_all_written_once_one_is_given() {
    assert_eq!(adjustment_values("roundRect", &[]).unwrap(), []);
    assert_eq!(
        adjustment_values("star5", &[("adj".into(), 20_000)]).unwrap(),
        [
            ("adj".to_owned(), 20_000),
            ("hf".to_owned(), 105_146),
            ("vf".to_owned(), 110_557)
        ]
    );
    assert_eq!(
        adjustment_values("roundRect", &[("adj9".into(), 1)]).unwrap_err().0,
        "roundRect has no adjustment ['adj9']; it has ['adj']"
    );
    let geometry = written(preset_geometry(&a(), "roundRect", &[("adj".into(), 30_000)]));
    assert!(
        geometry.ends_with(r#"<a:avLst><a:gd name="adj" fmla="val 30000"/></a:avLst></a:prstGeom>"#),
        "{geometry}"
    );
    assert!(is_preset("cloud") && !is_preset("blob"));
    assert_eq!(preset_names().len(), 187);
}

#[test]
fn fill_and_outline_go_where_the_schema_wants_them() {
    let mut shape = properties();
    let outline = Outline {
        colour: Some(OutlineColour::Solid(parse("FF0000", DECK_SCHEMES).unwrap())),
        width: Some(31_750),
        dash: Some(Dash::Preset("dash".into())),
        cap: Some("rnd"),
        join: Some("miter"),
        head: Some("oval".into()),
        tail: Some("triangle".into()),
        sizes: [None, Some("lg")],
    };
    // the outline first: the fill still goes before it
    set_outline(&mut shape, &a(), &outline);
    set_fill(&mut shape, &a(), &Fill::Solid(parse("accent2", DECK_SCHEMES).unwrap()));
    let out = written(shape);
    assert!(
        out.contains(concat!(
            r#"</a:prstGeom><a:solidFill><a:schemeClr val="accent2"/></a:solidFill><a:ln w="31750" cap="rnd"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#,
            r#"<a:prstDash val="dash"/><a:miter lim="800000"/><a:headEnd type="oval"/><a:tailEnd type="triangle" w="lg" len="lg"/></a:ln></p:spPr>"#
        )),
        "{out}"
    );
    let mut hidden = properties();
    set_fill(&mut hidden, &a(), &Fill::None);
    set_outline(
        &mut hidden,
        &a(),
        &Outline {
            colour: Some(OutlineColour::Hidden),
            ..Outline::default()
        },
    );
    assert!(written(hidden).ends_with("</a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr>"));
    let mut inherited = properties();
    set_fill(&mut inherited, &a(), &Fill::None);
    set_fill(&mut inherited, &a(), &Fill::Inherit);
    assert!(written(inherited).ends_with("</a:prstGeom></p:spPr>"));
}

#[test]
fn a_gradient_is_written_as_0_1_writes_one() {
    let mut own = properties();
    let colour = |text: &str| parse(text, DECK_SCHEMES).unwrap();
    let gradient = Gradient {
        stops: vec![(0, colour("#112233")), (100_000, colour("accent2"))],
        angle: 2_730_000,
        rings: None,
    };
    set_fill(&mut own, &a(), &Fill::Gradient(gradient));
    let own = written(own);
    assert!(
        own.ends_with(concat!(
            r#"<a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:srgbClr val="112233"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:schemeClr val="accent2"/></a:gs></a:gsLst><a:lin ang="2730000" scaled="0"/>"#,
            r#"</a:gradFill></p:spPr>"#
        )),
        "{own}"
    );
}

#[test]
fn a_preset_replaces_the_geometry_and_adjustments_fill_in_the_preset_s() {
    let mut own = properties();
    assert!(!set_preset(&mut own, &a(), "rect"));
    assert!(set_preset(&mut own, &a(), "roundRect"));
    assert!(set_adjustments(&mut own, &a(), "roundRect", &[("adj".into(), 30_000)]).unwrap());
    assert!(!set_adjustments(&mut own, &a(), "roundRect", &[("adj".into(), 30_000)]).unwrap());
    let error = set_adjustments(&mut own, &a(), "roundRect", &[("adj9".into(), 1)]).unwrap_err();
    assert_eq!(error.0, "roundRect has no adjustment 'adj9'; it has ['adj']");
    let own = written(own);
    assert!(
        own.contains(
            r#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 30000"/></a:avLst></a:prstGeom>"#
        ),
        "{own}"
    );
}

#[test]
fn a_fill_another_shape_states_replaces_the_one_there() {
    let group = ooxml_xml::parse(
        br#"<p:grpSpPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:xfrm/><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></p:grpSpPr>"#,
        &ooxml_xml::Limits::default(),
    )
    .unwrap();
    let member = ooxml_xml::parse(
        br#"<p:spPr xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:xfrm/><a:prstGeom prst="rect"/><a:grpFill/><a:ln/></p:spPr>"#,
        &ooxml_xml::Limits::default(),
    )
    .unwrap();
    let fill = fill_of(group.root()).unwrap();
    assert_eq!(ooxml_xml::view::local(fill), "solidFill");
    let mut owned = Owned::open(member.root());
    put_fill(&mut owned, Owned::open(fill));
    let written = String::from_utf8(member.with_root(Arc::new(owned.close())).write()).unwrap();
    assert!(
        written.ends_with(
            r#"<a:prstGeom prst="rect"/><a:solidFill><a:schemeClr val="accent2"/></a:solidFill><a:ln/></p:spPr>"#
        ),
        "{written}"
    );
    assert!(fill_of(member.root()).is_some_and(|f| ooxml_xml::view::local(f) == "grpFill"));
}
