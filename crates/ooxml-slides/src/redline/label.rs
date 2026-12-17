//! Owns: the label on a redline copy ([`with_label`]): one text box across the top edge of
//! the slide, light-filled ([`FILL`]), in the theme's minor font at 12 pt; its first line the
//! banner (bold), which jumps to the slide the copy is of where the deck has it, then a line
//! for each object the copy marks.
//!
//! Must not: word the lines (`super` and the diff do), or mark the copy's own text.

use crate::new_parts::{a, R};
use crate::new_shapes::{default_name, text_box, with_shape_added, Autofit, NewShape, TEXT_BOX_NAME};
use crate::SlidesError;
use ooxml_drawingml::shape_props::Transform;
use ooxml_opc::write::with_relationship;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, local};
use ooxml_xml::Element;
use std::sync::Arc;

/// The label's fill (a solid `srgbClr`): light yellow, the text the theme's dark colour.
pub const FILL: &str = "FFF2CC";
/// The label's text size, hundredths of a point.
const SIZE: &str = "1200";
/// A slide's relationship type (a jump's target).
const REL_SLIDE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
/// One 12 pt line at PowerPoint's single spacing (1.2 lines), EMU.
const LINE: i64 = 182_880;
/// A text box's top and bottom insets together, EMU.
const INSETS: i64 = 91_440;

/// `package` with the label on the copy `part`: `lines` (the banner first) in a text box
/// `width` wide at the top of the slide, the banner jumping to `jump` (a slide part) where
/// given; its text in `language`.
///
/// # Errors
/// A copy that is not XML or has no shape tree; the package's.
pub fn with_label(
    package: &Package,
    part: &str,
    width: i64,
    lines: &[String],
    jump: Option<&str>,
    language: &str,
) -> Result<Package, SlidesError> {
    let (package, link) = match jump {
        Some(target) => {
            let (out, id) = with_relationship(package, part, REL_SLIDE, target)?;
            (out, Some(id))
        }
        None => (package.clone(), None),
    };
    let tree = package
        .tree(part)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{part} is not XML")))?;
    let id = highest_id(tree.root()) + 1;
    let name = default_name(TEXT_BOX_NAME, id);
    let count = i64::try_from(lines.len()).unwrap_or(i64::MAX);
    let frame = Transform {
        x: 0,
        y: 0,
        cx: width,
        cy: INSETS.saturating_add(LINE.saturating_mul(count.max(1))),
        rot: 0,
        flip_h: false,
        flip_v: false,
    };
    let shape = NewShape {
        id,
        name: &name,
        frame,
        language,
    };
    let label = filled(&text_box(&shape, Autofit::Shape), lines, link.as_deref(), language);
    let root = with_shape_added(tree.root(), label)
        .ok_or_else(|| SlidesError::Unwritable(format!("{part} has no shape tree")))?;
    Ok(package.with_tree(part, tree.with_root(Arc::new(root)))?)
}

/// The text box `shape` light-filled, its paragraphs `lines`.
fn filled(shape: &Element, lines: &[String], link: Option<&str>, language: &str) -> Element {
    let mut owned = Owned::open(shape);
    if let Some(properties) = owned.child("spPr") {
        if let Some(at) = properties.place("noFill") {
            properties.remove(at);
            let fill = a("solidFill").with(a("srgbClr").with_attr("val", FILL));
            properties.insert(at, fill);
        }
    }
    if let Some(body) = owned.child("txBody") {
        for at in body.places("p").into_iter().rev() {
            body.remove(at);
        }
        for (k, line) in lines.iter().enumerate() {
            let banner = k == 0;
            let mut run = a("rPr").with_attr("lang", language).with_attr("sz", SIZE);
            if banner {
                run.set_attr("b", "1");
            }
            run.set_attr("dirty", "0");
            run.push(a("latin").with_attr("typeface", "+mn-lt"));
            if let (true, Some(id)) = (banner, link) {
                run.push(
                    a("hlinkClick")
                        .with_ns_attr(("r", R), "id", id)
                        .with_attr("action", "ppaction://hlinksldjump"),
                );
            }
            let end = a("endParaRPr")
                .with_attr("lang", language)
                .with_attr("sz", SIZE)
                .with_attr("dirty", "0");
            body.push(a("p").with(a("r").with(run).with(a("t").with_text(line))).with(end));
        }
    }
    owned.close()
}

/// The highest `cNvPr@id` in `element` (0 where there is none).
fn highest_id(element: &Element) -> u64 {
    let own = if local(element) == "cNvPr" {
        attr(element, "id").and_then(|i| i.parse().ok()).unwrap_or(0)
    } else {
        0
    };
    element.child_elements().map(|e| highest_id(e)).fold(own, u64::max)
}
