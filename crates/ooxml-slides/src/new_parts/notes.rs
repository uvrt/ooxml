//! Owns: a slide's notes page and the notes master it needs, as pptx-agent 0.1's
//! `edit/notes.py` writes them (measured there on PowerPoint for Mac 16): the notes page's
//! three placeholders (the slide image, the notes, the slide number) with no frame of their
//! own; a deck without a notes master given one, with a theme of its own (the slide master's
//! theme's bytes), PowerPoint's six placeholders on the 6,858,000 x 9,144,000 notes page and a
//! `notesStyle` of nine 12 pt levels; and the notes page's notes placeholder found
//! ([`body_place`]).
//!
//! Must not: write the notes' text (the tool does, as it writes a shape's), or stamp ids:
//! notes are not addressed by shape.

use super::{a, p, root, shape_tree, unwritable, CT, REL};
use crate::{tree_members, SlidesError};
use ooxml_drawingml::read::tree::Compatibility;
use ooxml_opc::write::{unused_name, with_override, with_relationship};
use ooxml_opc::Package;
use ooxml_schema::orders::local::PRESENTATION;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, Tree};
use std::sync::Arc;

/// A notes page's content type.
pub const CT_NOTES_SLIDE: &str = "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml";
/// The notes master's content type.
pub const CT_NOTES_MASTER: &str = "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml";
/// The size of the notes master's text, hundredths of a point.
const NOTES_SIZE: &str = "1200";
/// Each level's left margin, EMU (0.1's `blank.LEVEL_STEP`).
const LEVEL_STEP: i64 = 457_200;
/// The notes style's tab size, EMU (0.1's `blank.TAB_SIZE`).
const TAB_SIZE: &str = "914400";
/// The insets of the notes master's placeholders.
const INSETS: [(&str, &str); 4] = [
    ("lIns", "91440"),
    ("tIns", "45720"),
    ("rIns", "91440"),
    ("bIns", "45720"),
];
/// The notes placeholder's prompts, in English (0.1's `blank.TEXT_PROMPTS`).
const PROMPTS: [&str; 5] = [
    "Click to edit Master text styles",
    "Second level",
    "Third level",
    "Fourth level",
    "Fifth level",
];
/// The date field's id, shared with the slide master's (0.1's `blank.DATE_FIELD_ID`).
const DATE_FIELD_ID: &str = "{D31EEB9A-E2EE-59B6-A3FD-8DACA3E619D7}";
/// The slide-number field's id (0.1's `blank.NUMBER_FIELD_ID`).
const NUMBER_FIELD_ID: &str = "{814A55AD-D153-5AF5-9EBE-B7BAC6D9964A}";
/// The colour map where the slide master states none.
const COLOUR_MAP: [(&str, &str); 12] = [
    ("bg1", "lt1"),
    ("tx1", "dk1"),
    ("bg2", "lt2"),
    ("tx2", "dk2"),
    ("accent1", "accent1"),
    ("accent2", "accent2"),
    ("accent3", "accent3"),
    ("accent4", "accent4"),
    ("accent5", "accent5"),
    ("accent6", "accent6"),
    ("hlink", "hlink"),
    ("folHlink", "folHlink"),
];

/// One of the notes master's placeholders (measured): name, type, idx, sz, frame, alignment,
/// anchor.
struct Placeholder {
    name: &'static str,
    kind: &'static str,
    idx: Option<&'static str>,
    size: Option<&'static str>,
    frame: [i64; 4],
    align: Option<&'static str>,
    anchor: Option<&'static str>,
}

/// The notes master's placeholders on the notes page.
const MASTER_PLACEHOLDERS: [Placeholder; 6] = [
    Placeholder {
        name: "Header Placeholder",
        kind: "hdr",
        idx: None,
        size: Some("quarter"),
        frame: [0, 0, 2_971_800, 458_788],
        align: Some("l"),
        anchor: None,
    },
    Placeholder {
        name: "Date Placeholder",
        kind: "dt",
        idx: Some("1"),
        size: None,
        frame: [3_884_613, 0, 2_971_800, 458_788],
        align: Some("r"),
        anchor: None,
    },
    Placeholder {
        name: "Slide Image Placeholder",
        kind: "sldImg",
        idx: Some("2"),
        size: None,
        frame: [685_800, 1_143_000, 5_486_400, 3_086_100],
        align: None,
        anchor: Some("ctr"),
    },
    Placeholder {
        name: "Notes Placeholder",
        kind: "body",
        idx: Some("3"),
        size: Some("quarter"),
        frame: [685_800, 4_400_550, 5_486_400, 3_600_450],
        align: None,
        anchor: None,
    },
    Placeholder {
        name: "Footer Placeholder",
        kind: "ftr",
        idx: Some("4"),
        size: Some("quarter"),
        frame: [0, 8_685_213, 2_971_800, 458_787],
        align: Some("l"),
        anchor: Some("b"),
    },
    Placeholder {
        name: "Slide Number Placeholder",
        kind: "sldNum",
        idx: Some("5"),
        size: Some("quarter"),
        frame: [3_884_613, 8_685_213, 2_971_800, 458_787],
        align: Some("r"),
        anchor: Some("b"),
    },
];

/// The slide's notes page, where it has one (its first `notesSlide` relationship to a part
/// the package has).
#[must_use]
pub fn notes_part(package: &Package, slide_part: &str) -> Option<String> {
    let related = package.relationships(slide_part).ok()?;
    let part = related
        .iter()
        .find(|r| r.rel_type == format!("{REL}notesSlide") && !r.external)?
        .target_part
        .clone()?;
    package.has_part(&part).then_some(part)
}

/// The place, among its shape tree's children, of a notes page's notes placeholder (the
/// `p:sp` whose `p:ph` is `type="body"`).
#[must_use]
pub fn body_place(notes: &Element) -> Option<usize> {
    let tree = child(child(notes, "cSld")?, "spTree")?;
    tree.children().iter().position(|n| {
        n.as_element().is_some_and(|shape| {
            local(shape) == "sp"
                && child(shape, "nvSpPr")
                    .and_then(|nv| child(nv, "nvPr"))
                    .and_then(|nv| child(nv, "ph"))
                    .is_some_and(|ph| attr(ph, "type") == Some("body"))
        })
    })
}

/// The index path of a notes page's notes placeholder among its shapes (what
/// `ooxml_slides::reshape::shape_at` and the resolver take).
#[must_use]
pub fn body_path(notes: &Element) -> Option<Vec<usize>> {
    let place = body_place(notes)?;
    let common = child(notes, "cSld")?;
    let tree = child(common, "spTree")?;
    let body = tree.children().get(place)?.as_element()?;
    let reading = Compatibility::powerpoint().along([notes, common]);
    let member = tree_members(tree, &reading)
        .into_iter()
        .find(|m| std::ptr::eq(m.element, &**body))?;
    Some(vec![member.index])
}

/// `notes` (a notes page's root) with its notes placeholder as `change` makes it; `None`
/// where it has none or `change` changes nothing.
#[must_use]
pub fn with_body(notes: &Element, change: impl FnOnce(&Element) -> Option<Element>) -> Option<Element> {
    let place = body_place(notes)?;
    let mut root = Owned::open(notes);
    let tree = root.child("cSld")?.child("spTree")?;
    let shape = tree.read(place)?;
    let changed = change(&shape)?;
    tree.remove(place);
    tree.insert(place, Owned::open(&changed));
    Some(root.close())
}

/// `package` with a notes page for `slide_part` (the `slide_number`th slide), and the deck
/// given a notes master (and its theme) where it has none (0.1's `add_notes`), and the notes
/// page's part; the slide's own notes page, unchanged, where it has one. `language` is what
/// new text is in; `size` the slide size, EMU.
///
/// # Errors
/// Where the deck has no slide master to take a theme from, its notes page has no notes
/// placeholder, or a part is not XML.
pub fn add_notes(
    package: &Package,
    presentation: &str,
    slide_part: &str,
    slide_number: usize,
    language: &str,
    size: (i64, i64),
) -> Result<(Package, String), SlidesError> {
    if let Some(part) = notes_part(package, slide_part) {
        let tree = package
            .tree(&part)?
            .ok_or_else(|| unwritable(format!("{part} is not XML")))?;
        if body_place(tree.root()).is_none() {
            return Err(unwritable(format!("{part} has no notes placeholder")));
        }
        return Ok((package.clone(), part));
    }
    let (package, master) = ensure_master(package, presentation, language, size)?;
    let number_idx =
        master_placeholder(&package, &master, "sldNum")?.map(|ph| attr(&ph, "idx").unwrap_or("0").to_owned());
    let root = notes_xml(language, number_idx.as_deref(), slide_number);
    let part = unused_name(&package, "ppt/notesSlides/notesSlide{n}.xml");
    let package = package.with_new_tree(&part, Tree::from_root(Arc::new(root.close())));
    let package = with_override(&package, &part, CT_NOTES_SLIDE)?;
    let (package, _) = with_relationship(&package, &part, &format!("{REL}notesMaster"), &master)?;
    let (package, _) = with_relationship(&package, &part, &format!("{REL}slide"), slide_part)?;
    let (package, _) = with_relationship(&package, slide_part, &format!("{REL}notesSlide"), &part)?;
    Ok((package, part))
}

/// The deck's notes master, added (with a theme of its own) where it has none (0.1's
/// `_ensure_master`).
pub(crate) fn ensure_master(
    package: &Package,
    presentation: &str,
    language: &str,
    size: (i64, i64),
) -> Result<(Package, String), SlidesError> {
    let related = package.relationships(presentation)?;
    let first = |kind: &str| {
        related
            .iter()
            .filter(|r| r.rel_type == format!("{REL}{kind}") && !r.external)
            .find_map(|r| r.target_part.clone())
    };
    if let Some(master) = first("notesMaster").filter(|m| package.has_part(m)) {
        return Ok((package.clone(), master));
    }
    let master =
        first("slideMaster").ok_or_else(|| unwritable("the presentation has no slide master to take a theme from"))?;
    let theme_of_master = package
        .relationships(&master)?
        .iter()
        .find(|r| r.rel_type == format!("{REL}theme") && !r.external)
        .and_then(|r| r.target_part.clone());
    let theme_bytes = theme_of_master
        .as_deref()
        .map(|t| package.read(t))
        .transpose()?
        .flatten()
        .ok_or_else(|| unwritable(format!("{master} has no theme to copy")))?;
    let theme = unused_name(package, "ppt/theme/theme{n}.xml");
    let package = package.with_bytes(&theme, theme_bytes);
    let package = with_override(&package, &theme, &format!("{CT}theme+xml"))?;
    let colour_map = package
        .tree(&master)?
        .and_then(|t| child(t.root(), "clrMap").map(|m| Arc::new(m.clone())));
    let part = unused_name(&package, "ppt/notesMasters/notesMaster{n}.xml");
    let xml = master_xml(language, size, colour_map.as_deref());
    let package = package.with_new_tree(&part, Tree::from_root(Arc::new(xml.close())));
    let package = with_override(&package, &part, CT_NOTES_MASTER)?;
    let (package, _) = with_relationship(&package, &part, &format!("{REL}theme"), &theme)?;
    let (package, id) = with_relationship(&package, presentation, &format!("{REL}notesMaster"), &part)?;
    let tree = package
        .tree(presentation)?
        .ok_or_else(|| unwritable(format!("{presentation} is not XML")))?;
    let mut owned = Owned::open(tree.root());
    let entry = p("notesMasterId").with_ns_attr(("r", super::R), "id", &id);
    match owned.place("notesMasterIdLst") {
        Some(at) => {
            if let Some(list) = owned.at(at) {
                list.push(entry);
            }
        }
        None => {
            owned.insert_ordered(Some(PRESENTATION), p("notesMasterIdLst").with(entry));
        }
    }
    let package = package.with_tree(presentation, tree.with_root(Arc::new(owned.close())))?;
    Ok((package, part))
}

/// The `p:ph` of the notes master's placeholder of `kind` (its type, `obj` where it states
/// none), where it has one.
fn master_placeholder(package: &Package, master: &str, kind: &str) -> Result<Option<Element>, SlidesError> {
    let Some(tree) = package.tree(master)? else {
        return Ok(None);
    };
    let Some(shapes) = child(tree.root(), "cSld").and_then(|c| child(c, "spTree")) else {
        return Ok(None);
    };
    let found = shapes
        .child_elements()
        .find_map(|shape| first_ph(shape).filter(|ph| attr(ph, "type").unwrap_or("obj") == kind))
        .cloned();
    Ok(found)
}

/// The first `p:ph` in `element`, in document order (lxml's `.//p:ph`).
fn first_ph(element: &Element) -> Option<&Element> {
    element
        .child_elements()
        .find_map(|e| if local(e) == "ph" { Some(&**e) } else { first_ph(e) })
}

/// The slide image's frame: the slide's shape fitted into PowerPoint's 16:9 box.
fn slide_image((width, height): (i64, i64)) -> [i64; 4] {
    let [x, y, w, h] = MASTER_PLACEHOLDERS[2].frame;
    #[allow(clippy::cast_precision_loss)]
    let ratio = width as f64 / height as f64;
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    if ratio >= w as f64 / h as f64 {
        let fitted = (w as f64 / ratio).round_ties_even() as i64;
        [x, y + (h - fitted).div_euclid(2), w, fitted]
    } else {
        let fitted = (h as f64 * ratio).round_ties_even() as i64;
        [x + (w - fitted).div_euclid(2), y, fitted, h]
    }
}

/// A placeholder shape's non-visual part: id, name, locks and `p:ph`.
fn non_visual(identifier: usize, name: &str, kind: &str, size: Option<&str>, idx: Option<&str>) -> Owned {
    let mut locks = a("spLocks").with_attr("noGrp", "1");
    if kind == "sldImg" {
        locks = locks.with_attr("noRot", "1").with_attr("noChangeAspect", "1");
    }
    let mut ph = p("ph").with_attr("type", kind);
    if let Some(size) = size {
        ph = ph.with_attr("sz", size);
    }
    if let Some(idx) = idx {
        ph = ph.with_attr("idx", idx);
    }
    p("nvSpPr")
        .with(
            p("cNvPr")
                .with_attr("id", &identifier.to_string())
                .with_attr("name", &format!("{name} {}", identifier - 1)),
        )
        .with(p("cNvSpPr").with(locks))
        .with(p("nvPr").with(ph))
}

/// A field: `a:fld` with its run properties and text.
fn field(id: &str, kind: &str, language: &str, text: &str) -> Owned {
    let mut t = a("t");
    t.insert_text(0, text);
    a("fld")
        .with_attr("id", id)
        .with_attr("type", kind)
        .with(a("rPr").with_attr("lang", language))
        .with(t)
}

/// The notes master (0.1's `_master_xml`).
fn master_xml(language: &str, size: (i64, i64), colour_map: Option<&Element>) -> Owned {
    let mut tree = shape_tree();
    for (number, ph) in MASTER_PLACEHOLDERS.iter().enumerate() {
        tree = tree.with(master_shape(number + 2, ph, language, size));
    }
    let background = p("bg").with(
        p("bgRef")
            .with_attr("idx", "1001")
            .with(a("schemeClr").with_attr("val", "bg1")),
    );
    let mut mapping = p("clrMap");
    for (name, value) in COLOUR_MAP {
        mapping = mapping.with_attr(name, colour_map.and_then(|m| attr(m, name)).unwrap_or(value));
    }
    root("notesMaster")
        .with(p("cSld").with(background).with(tree))
        .with(mapping)
        .with(notes_style())
}

/// One of the notes master's placeholders, its shape id `identifier`.
fn master_shape(identifier: usize, ph: &Placeholder, language: &str, size: (i64, i64)) -> Owned {
    let frame = if ph.kind == "sldImg" {
        slide_image(size)
    } else {
        ph.frame
    };
    let mut properties = p("spPr")
        .with(
            a("xfrm")
                .with(
                    a("off")
                        .with_attr("x", &frame[0].to_string())
                        .with_attr("y", &frame[1].to_string()),
                )
                .with(
                    a("ext")
                        .with_attr("cx", &frame[2].to_string())
                        .with_attr("cy", &frame[3].to_string()),
                ),
        )
        .with(a("prstGeom").with_attr("prst", "rect").with(a("avLst")));
    if ph.kind == "sldImg" {
        properties = properties.with(a("noFill")).with(
            a("ln")
                .with_attr("w", "12700")
                .with(a("solidFill").with(a("prstClr").with_attr("val", "black"))),
        );
    }
    let mut body_properties = a("bodyPr").with_attr("vert", "horz");
    for (name, value) in INSETS {
        body_properties = body_properties.with_attr(name, value);
    }
    body_properties = body_properties.with_attr("rtlCol", "0");
    if let Some(anchor) = ph.anchor {
        body_properties = body_properties.with_attr("anchor", anchor);
    }
    let mut styles = a("lstStyle");
    if let Some(align) = ph.align {
        styles = styles.with(
            a("lvl1pPr")
                .with_attr("algn", align)
                .with(a("defRPr").with_attr("sz", NOTES_SIZE)),
        );
    }
    let mut body = p("txBody").with(body_properties).with(styles);
    if ph.kind == "body" {
        for (level, prompt) in PROMPTS.iter().enumerate() {
            let mut t = a("t");
            t.insert_text(0, prompt);
            let mut paragraph = a("p")
                .with(a("pPr").with_attr("lvl", &level.to_string()))
                .with(a("r").with(a("rPr").with_attr("lang", language)).with(t));
            if level + 1 == PROMPTS.len() {
                paragraph = paragraph.with(a("endParaRPr").with_attr("lang", language));
            }
            body = body.with(paragraph);
        }
    } else {
        let mut paragraph = a("p");
        match ph.kind {
            "dt" => paragraph = paragraph.with(field(DATE_FIELD_ID, "datetimeFigureOut", language, "")),
            "sldNum" => paragraph = paragraph.with(field(NUMBER_FIELD_ID, "slidenum", language, "\u{2039}#\u{203a}")),
            _ => {}
        }
        body = body.with(paragraph.with(a("endParaRPr").with_attr("lang", language)));
    }
    p("sp")
        .with(non_visual(identifier, ph.name, ph.kind, ph.size, ph.idx))
        .with(properties)
        .with(body)
}

/// The notes master's `p:notesStyle`: nine 12 pt levels, `marL` a level step each.
fn notes_style() -> Owned {
    let mut styles = p("notesStyle");
    for level in 1..=9_i64 {
        let run = a("defRPr")
            .with_attr("sz", NOTES_SIZE)
            .with_attr("kern", "1200")
            .with(a("solidFill").with(a("schemeClr").with_attr("val", "tx1")))
            .with(a("latin").with_attr("typeface", "+mn-lt"))
            .with(a("ea").with_attr("typeface", "+mn-ea"))
            .with(a("cs").with_attr("typeface", "+mn-cs"));
        styles = styles.with(
            a(&format!("lvl{level}pPr"))
                .with_attr("marL", &((level - 1) * LEVEL_STEP).to_string())
                .with_attr("algn", "l")
                .with_attr("defTabSz", TAB_SIZE)
                .with_attr("rtl", "0")
                .with_attr("eaLnBrk", "1")
                .with_attr("latinLnBrk", "0")
                .with_attr("hangingPunct", "1")
                .with(run),
        );
    }
    styles
}

/// A notes page (0.1's `_notes_xml`): the slide image, the notes (`idx="1"`) and, where the
/// notes master has one, the slide number (its `idx`, the slide's number as its text).
fn notes_xml(language: &str, number_idx: Option<&str>, slide_number: usize) -> Owned {
    let mut specs = vec![
        ("Slide Image Placeholder", "sldImg", None, None),
        ("Notes Placeholder", "body", Some("1"), None),
    ];
    if let Some(idx) = number_idx {
        specs.push(("Slide Number Placeholder", "sldNum", Some(idx), Some("quarter")));
    }
    let mut tree = shape_tree();
    for (number, (name, kind, idx, size)) in specs.into_iter().enumerate() {
        let mut shape = p("sp")
            .with(non_visual(number + 2, name, kind, size, idx))
            .with(p("spPr"));
        if kind != "sldImg" {
            let mut paragraph = a("p");
            if kind == "sldNum" {
                paragraph = paragraph.with(field(NUMBER_FIELD_ID, "slidenum", language, &slide_number.to_string()));
            }
            shape = shape.with(
                p("txBody")
                    .with(a("bodyPr"))
                    .with(a("lstStyle"))
                    .with(paragraph.with(a("endParaRPr").with_attr("lang", language))),
            );
        }
        tree = tree.with(shape);
    }
    root("notes")
        .with(p("cSld").with(tree))
        .with(p("clrMapOvr").with(a("masterClrMapping")))
}

#[cfg(test)]
mod tests;
