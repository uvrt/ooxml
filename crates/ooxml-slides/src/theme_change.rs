//! Owns: a theme's colours and fonts changed as PowerPoint's Design > Variants changes them
//! (pptx-agent 0.1's `Theme.set_colors` and `Theme.set_fonts`): a colour slot's content
//! replaced by one `a:srgbClr`; a font's `typeface` set, the `panose`, `pitchFamily` and
//! `charset` that described the old face dropped. Every reference to the slot or font
//! follows.
//!
//! Must not: map a colour map's name to its slot, or parse a colour (the tool does).

use crate::new_parts::a;
use ooxml_xml::owned::Owned;
use ooxml_xml::Element;

/// `root` (a theme's `a:theme`) with each slot of `colours` (`accent1`, `RRGGBB`) set.
///
/// # Errors
/// 0.1's message where the theme has no colour scheme or no element for a slot.
pub fn with_colours(root: &Element, colours: &[(&str, String)]) -> Result<Element, String> {
    let mut owned = Owned::open(root);
    let scheme = owned
        .child("themeElements")
        .and_then(|e| e.child("clrScheme"))
        .ok_or_else(|| "the theme has no clrScheme to change".to_owned())?;
    for (slot, rgb) in colours {
        let node = scheme
            .child(slot)
            .ok_or_else(|| format!("the theme has no {slot} to set"))?;
        while !node.is_empty() {
            node.remove(0);
        }
        node.push(a("srgbClr").with_attr("val", rgb));
    }
    Ok(owned.close())
}

/// `root` with the Latin face of its major (headings) and minor (body) fonts set where given.
///
/// # Errors
/// 0.1's message where the theme has no font scheme.
pub fn with_fonts(root: &Element, major: Option<&str>, minor: Option<&str>) -> Result<Element, String> {
    let mut owned = Owned::open(root);
    let scheme = owned
        .child("themeElements")
        .and_then(|e| e.child("fontScheme"))
        .ok_or_else(|| "the theme has no fontScheme to change".to_owned())?;
    for (holder, face) in [("majorFont", major), ("minorFont", minor)] {
        let Some(face) = face else {
            continue;
        };
        let holder = scheme.child_or_insert(holder, None, || a(holder));
        if holder.child("latin").is_none() {
            holder.insert(0, a("latin"));
        }
        let Some(font) = holder.child("latin") else {
            continue;
        };
        for attribute in ["panose", "pitchFamily", "charset"] {
            font.remove_attr(attribute);
        }
        font.set_attr("typeface", face);
    }
    Ok(owned.close())
}
