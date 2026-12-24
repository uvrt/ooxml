#![allow(clippy::unwrap_used)]

use super::*;
use ooxml_colour::{Transform, TransformKind};
use ooxml_xml::{parse, Limits};

const SPACE: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

/// The effects `properties` states after `change`, over the theme style `style`.
fn changed(properties: &str, change: &EffectsChange, style: &str, colour: Option<&SourceColour>) -> String {
    let own = parse(
        format!("<a:spPr {SPACE}>{properties}</a:spPr>").as_bytes(),
        &Limits::default(),
    )
    .unwrap();
    let theme = parse(
        format!("<a:effectStyle {SPACE}><a:effectLst>{style}</a:effectLst></a:effectStyle>").as_bytes(),
        &Limits::default(),
    );
    let theme = theme.unwrap();
    let mut out = Owned::open(own.root());
    let a = own.root().name().clone();
    let styled = Styled {
        style: theme.root(),
        colour,
    };
    set_effects(&mut out, &a, change, Some(styled)).unwrap();
    let written = String::from_utf8(own.with_root(std::sync::Arc::new(out.close())).write()).unwrap();
    let from = written.find("<a:spPr").unwrap();
    written[from..]
        .split_once('>')
        .map_or(String::new(), |(_, rest)| rest.replace("</a:spPr>", ""))
}

fn soft(radius: i64) -> EffectsChange {
    EffectsChange {
        shadow: None,
        soft_edge: Some(radius),
    }
}

/// The reference's colour with its transforms, then the placeholder's own; a scheme and a
/// system colour stay what they are, and an effect in a colour the style does not give goes.
#[test]
fn the_placeholder_colour_is_the_references() {
    let glow = r#"<a:glow rad="1"><a:schemeClr val="phClr"><a:alpha val="40000"/></a:schemeClr></a:glow>"#;
    let shade = Transform {
        kind: TransformKind::Shade,
        value: 50_000.0,
    };
    let scheme = SourceColour::Scheme {
        slot: "accent2".into(),
        transforms: vec![shade],
    };
    assert_eq!(
        changed("", &soft(9), glow, Some(&scheme)),
        concat!(
            r#"<a:effectLst><a:glow rad="1"><a:schemeClr val="accent2"><a:shade val="50000"/><a:alpha val="40000"/>"#,
            r#"</a:schemeClr></a:glow><a:softEdge rad="9"/></a:effectLst>"#
        )
    );
    let system = SourceColour::System {
        value: "windowText".into(),
        last: Some("000000".into()),
        transforms: Vec::new(),
    };
    assert!(
        changed("", &soft(9), glow, Some(&system)).contains(r#"<a:sysClr val="windowText" lastClr="000000"><a:alpha"#)
    );
    assert_eq!(
        changed("", &soft(9), glow, None),
        r#"<a:effectLst><a:softEdge rad="9"/></a:effectLst>"#
    );
}

/// A preset shadow is a shadow too; what stays keeps the schema's order.
#[test]
fn every_other_effect_stays_in_order() {
    let own = r#"<a:effectLst><a:blur rad="1"/><a:prstShdw prst="shdw1"/><a:reflection/></a:effectLst>"#;
    let none = EffectsChange {
        shadow: Some(ShadowChange::None),
        soft_edge: Some(7),
    };
    assert_eq!(
        changed(own, &none, "", None),
        r#"<a:effectLst><a:blur rad="1"/><a:reflection/><a:softEdge rad="7"/></a:effectLst>"#
    );
}
