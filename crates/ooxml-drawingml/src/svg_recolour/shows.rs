//! Owns: whether an SVG is still filled as a recolour left it ([`shows`]): with PowerPoint's theme class
//! where the colour has one, whatever it looks like in the theme of today, else with its hex.
//!
//! Must not: change an SVG.

use super::{number, ours, Paint, NOT_DRAWN, PAINTED};
use crate::svg_picture::{parse_svg, SVG_NS};
use ooxml_xml::Element;

/// Whether everything the SVG `data` paints is filled with `paint`, as [`super::recolour`] and PowerPoint's
/// Graphics Fill write it; `false` where it paints nothing or is not read.
#[must_use]
pub fn shows(data: &[u8], paint: &Paint) -> bool {
    let Ok(tree) = parse_svg(data) else { return false };
    let mut fills = Vec::new();
    painted(tree.root(), &mut fills);
    !fills.is_empty() && fills.into_iter().all(|element| is_filled(element, paint))
}

/// Whether anything the SVG `data` paints is filled with a theme colour, as only a recolour writes it.
#[must_use]
pub fn is_recoloured(data: &[u8]) -> bool {
    let Ok(tree) = parse_svg(data) else { return false };
    let mut fills = Vec::new();
    painted(tree.root(), &mut fills);
    fills.into_iter().any(|element| theme_fill(element).is_some())
}

/// Whether anything in `root` is painted (an SVG path, basic shape, text or `use` outside a clip path or mask).
pub(super) fn paints(root: &Element) -> bool {
    let mut fills = Vec::new();
    painted(root, &mut fills);
    !fills.is_empty()
}

fn painted<'e>(element: &'e Element, out: &mut Vec<&'e Element>) {
    for child in element.child_elements() {
        let svg = child.name().namespace() == Some(SVG_NS);
        let name = child.name().local();
        if svg && NOT_DRAWN.contains(&name) {
            continue;
        }
        if svg && PAINTED.contains(&name) {
            out.push(child);
        }
        painted(child, out);
    }
}

/// The class that fills `element` with a theme colour.
fn theme_fill(element: &Element) -> Option<&str> {
    let classes = element.attribute(None, "class").unwrap_or_default();
    let mut classes = classes.split_whitespace();
    classes.find(|class| ours(class) && class.ends_with("_Fill_v2"))
}

fn is_filled(element: &Element, paint: &Paint) -> bool {
    let opacity = element.attribute(None, "fill-opacity").unwrap_or("1").trim();
    let fill = element.attribute(None, "fill").unwrap_or_default().trim();
    let coloured = match (&paint.class, theme_fill(element)) {
        (Some(class), Some(own)) => class == own,
        (None, None) => fill.eq_ignore_ascii_case(&paint.colour),
        _ => false,
    };
    let share = opacity.parse::<f64>().map_or_else(|_| opacity.to_owned(), number);
    coloured && share == number(paint.opacity)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
    use super::super::{recolour, Recolour};
    use super::*;

    const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><clipPath id="c"><rect width="9" height="9"/></clipPath></defs><g fill="#102030"><path d="M0 0h9v9z"/><circle r="4" stroke="#445566"/></g></svg>"##;

    fn paint(colour: &str, class: Option<&str>, opacity: f64) -> Paint {
        Paint {
            colour: colour.to_owned(),
            class: class.map(str::to_owned),
            opacity,
        }
    }

    fn filled(data: &[u8], fill: &Paint) -> Vec<u8> {
        let given = Recolour {
            fill: Some(fill.clone()),
            stroke: None,
            stroke_width: None,
            default_stroke: (String::new(), None),
        };
        recolour(data, &given).unwrap()
    }

    #[test]
    fn a_recolour_is_known_again_and_another_is_not() {
        let accent = paint("#AA3300", Some("MsftOfcThm_Accent2_Fill_v2"), 1.0);
        let fixed = paint("#0A0B0C", None, 0.5);
        assert!(!shows(ICON.as_bytes(), &accent) && !is_recoloured(ICON.as_bytes()));
        let svg = filled(ICON.as_bytes(), &accent);
        assert!(shows(&svg, &accent) && is_recoloured(&svg));
        // (the theme has another accent since)
        assert!(shows(&svg, &paint("#0000FF", Some("MsftOfcThm_Accent2_Fill_v2"), 1.0)));
        assert!(!shows(&svg, &paint("#AA3300", Some("MsftOfcThm_Accent3_Fill_v2"), 1.0)));
        assert!(!shows(&svg, &paint("#AA3300", None, 1.0)));
        let again = filled(&svg, &fixed);
        assert!(shows(&again, &fixed) && !shows(&again, &accent) && !is_recoloured(&again));
        assert!(shows(&again, &paint("#0a0b0c", None, 0.5)) && !shows(&again, &paint("#0a0b0c", None, 1.0)));
    }

    #[test]
    fn one_shape_of_another_colour_is_another_recolour() {
        let accent = paint("#AA3300", None, 1.0);
        let svg = String::from_utf8(filled(ICON.as_bytes(), &accent)).unwrap();
        let one = svg.replacen("fill=\"#AA3300\"", "fill=\"#112233\"", 1);
        assert!(shows(svg.as_bytes(), &accent) && !shows(one.as_bytes(), &accent));
        assert!(!shows(b"<svg", &accent));
    }
}
