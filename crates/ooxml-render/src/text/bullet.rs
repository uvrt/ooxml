//! Owns: a laid-out bullet drawn (ooxml-common's `textbody` bullet functions): its spans, in
//! its face or the first run's, a symbol face the drawing has no copy of drawn as the
//! Unicode it stands for, a symbol another face draws on its own advance ([`super::symbols`]),
//! and a picture bullet's image.
//!
//! Must not: place or number a bullet (the layout, `ooxml_drawingml::layout`, does).

use super::ligatures::unkerned;
use super::line::{by_face, leading, letter_spacing, weight_attr};
use super::symbols::{cells, mapped_symbol_face, tspans};
use crate::context::Painter;
use ooxml_drawingml::drawable::{Bullet, ParagraphProperties, RunProperties};
use ooxml_drawingml::layout::bullet::bullet_size_pt;
use ooxml_drawingml::layout::{Dy, PictureBullet};
use ooxml_drawingml::units::PX_PER_PT;
use ooxml_fonts::font_family_value;
use ooxml_fonts::symbols::{self, FALLBACK_FAMILIES};
use ooxml_scene::markup::{Attr, Element, Tag, Value};
use ooxml_text::{Faces, Setting, Style};

/// A picture bullet's image, the column's first baseline at `y_start`; `None` where the
/// paragraph's bullet is not a picture.
pub(super) fn picture_element(picture: &PictureBullet, props: &ParagraphProperties, y_start: f64) -> Option<Element> {
    let Some(Bullet::Picture { data, mime }) = &props.bullet else {
        return None;
    };
    let y = y_start + picture.baseline - picture.size;
    Some(
        Element::empty(Tag::Image)
            .num("x", picture.x)
            .num("y", y)
            .num("width", picture.size)
            .num("height", picture.size)
            .word("preserveAspectRatio", "xMidYMid meet")
            .with(
                "xlink:href",
                Value::Data {
                    mime: mime.clone(),
                    bytes: std::sync::Arc::clone(data),
                },
            ),
    )
}

pub(super) fn bullet_spans(
    props: &ParagraphProperties,
    text_size: f64,
    first: &RunProperties,
    text: &str,
    x: f64,
    dy: Dy,
    painter: &Painter<'_>,
) -> Vec<Element> {
    let mut styles: Vec<Attr> = Vec::new();
    let size = bullet_size_pt(props, text_size);
    if size != 0.0 {
        styles.push(Attr {
            name: "font-size",
            value: Value::Num(size * PX_PER_PT),
        });
    }
    // A bullet with no `buFont` is drawn in the first run's face.
    let own = props.bullet_font.as_deref().or(first.font_family.as_deref());
    let face = mapped_symbol_face(own, painter);
    let faces = Faces {
        latin: own,
        east_asian: first.font_family_ea.as_deref(),
        complex: first.font_family_cs.as_deref(),
        symbol: None,
    };
    // a symbol another face draws than the one it is measured in, which its own face lacks
    let (measured_in, stand_in) = match by_face(text, faces, painter).as_slice() {
        [((fallback, true), _)] => (*fallback, true),
        _ => (None, face.is_some()),
    };
    let chain: Vec<&str> = match face {
        Some(_) => FALLBACK_FAMILIES.to_vec(),
        None => [
            measured_in,
            props.bullet_font.as_deref(),
            first.font_family.as_deref(),
            first.font_family_ea.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect(),
    };
    let family = match face {
        Some(_) => font_family_value(&chain, &painter.font_mapping),
        None => painter.font_family(&chain),
    };
    if let Some(family) = family {
        styles.push(Attr {
            name: "font-family",
            value: Value::Text(family),
        });
    }
    if let Some(cut) = painter.cut(chain.first().copied().filter(|_| face.is_none()), false, false) {
        styles.extend(weight_attr(cut.weight));
    }
    if let Some(c) = &props.bullet_colour {
        styles.push(Attr {
            name: "fill",
            value: Value::Word(c.hex.clone()),
        });
        if c.alpha < 1.0 {
            styles.push(Attr {
                name: "fill-opacity",
                value: Value::Num(c.alpha),
            });
        }
    } else if let Some(c) = &first.colour {
        styles.push(Attr {
            name: "fill",
            value: Value::Word(c.hex.clone()),
        });
    }
    // a number of more than one character takes the first run's spacing (text-spacing.json,
    // bullet-short@600)
    let several = text.chars().nth(1).is_some();
    let spacing = if several { first.letter_spacing() } else { 0.0 };
    let set = Setting {
        size,
        style: Style::REGULAR,
        faces,
        spacing,
        advances: first.kern.advances(text_size),
    };
    if stand_in {
        let drawn = |mark: &str| face.map_or_else(|| mark.to_owned(), |face| symbols::translate(face, mark).0);
        return tspans(&cells(text, &set, None, painter.measurer, drawn), x, Some(dy), &styles);
    }
    styles.extend(letter_spacing(spacing));
    if several && !set.kerned() {
        unkerned(&mut styles);
    }
    let mut span = Element::open(Tag::Tspan);
    span.attrs = leading(x, Some(dy), "start");
    span.attrs.extend(styles);
    span.push_text(text);
    vec![span]
}
