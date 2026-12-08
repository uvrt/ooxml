//! Owns: a new slide's XML as pptx-agent 0.1 writes it from its layout ([`from_layout`],
//! `slides.slide_from_layout`, measured in PowerPoint 16 in 0.1's round 7): the layout's
//! placeholders, empty and inheriting everything, but the date, footer, slide number and
//! header, which PowerPoint leaves on the layout; and the footer placeholders a slide made with
//! New Slide gets once Header & Footer was applied to all ([`footers`], 0.1's
//! `templates.footers_for_new_slide`, measured: PowerPoint's New Slide).
//!
//! Must not: list the slide or relate it to its layout (`crate::slide_list`, the tool), or
//! draw its ids from the ledger (a new slide's part has none yet: they start at 2).

use super::{a, p, root, shape_tree};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::{Element, Node};

/// The placeholders PowerPoint leaves on the layout when it makes a slide: Header & Footer
/// switches them on per deck.
const NOT_COPIED: [&str; 4] = ["dt", "ftr", "sldNum", "hdr"];
/// The footer placeholders Header & Footer adds, in its order.
const FOOTER_TYPES: [&str; 3] = ["dt", "ftr", "sldNum"];
/// What a placeholder's `p:ph` copies.
const PH_ATTRIBUTES: [&str; 4] = ["type", "orient", "sz", "idx"];

/// A new slide on `layout` (a layout part's root): each of its `p:sp` placeholders but the
/// footers, in order, with ids from 2, its name (`Placeholder <n>` where it has none), its
/// `p:ph` (PowerPoint writes a content placeholder without `type="obj"`), an empty `spPr`
/// and -- but for a picture or table placeholder -- an empty text body in `language`; and
/// the master's colour mapping. `None` where the layout has no shape tree.
#[must_use]
pub fn from_layout(layout: &Element, language: &str) -> Option<Element> {
    let tree = child(layout, "cSld").and_then(|c| child(c, "spTree"))?;
    let mut shapes = shape_tree();
    let mut next_id: u32 = 2;
    for shape in elements(tree).filter(|s| local(s) == "sp") {
        let Some(ph) = placeholder_of(shape) else { continue };
        if attr(ph, "type").is_some_and(|t| NOT_COPIED.contains(&t)) {
            continue;
        }
        let name = source_name(shape).map_or_else(|| format!("Placeholder {}", next_id - 1), str::to_owned);
        let mut copied = p("ph");
        for name in PH_ATTRIBUTES {
            if let Some(value) = attr(ph, name).filter(|v| !(name == "type" && *v == "obj")) {
                copied = copied.with_attr(name, value);
            }
        }
        let mut sp = p("sp").with(non_visual(next_id, &name, copied)).with(p("spPr"));
        if !matches!(attr(ph, "type"), Some("pic" | "tbl")) {
            let paragraph = a("p").with(a("endParaRPr").with_attr("lang", language));
            sp = sp.with(p("txBody").with(a("bodyPr")).with(a("lstStyle")).with(paragraph));
        }
        shapes = shapes.with(sp);
        next_id += 1;
    }
    let slide = root("sld")
        .with(p("cSld").with(shapes))
        .with(p("clrMapOvr").with(a("masterClrMapping")));
    Some(slide.close())
}

/// What a new slide gets of the footers once Header & Footer was applied to all: for each of
/// the date, footer and slide number the `master`'s `p:hf` does not switch off, and the
/// slide (its shape tree `slide_tree`) lacks, a copy of the `layout`'s placeholder of that
/// kind -- its name, its `p:ph`, an empty `spPr` (it inherits its place), and its first
/// paragraph's content, the slide number's text `number` -- with the next of `ids`. None
/// where the master has no `p:hf` (Header & Footer never applied), nor on a title slide when
/// the presentation's `showSpecialPlsOnTitleSld` is off.
#[must_use]
pub fn footers(
    master: &Element,
    layout: &Element,
    presentation: &Element,
    slide_tree: &Element,
    number: usize,
    ids: &mut dyn Iterator<Item = u64>,
) -> Vec<Element> {
    let Some(hf) = child(master, "hf") else {
        return Vec::new();
    };
    let off = |value: Option<&str>| matches!(value, Some("0" | "false"));
    if attr(layout, "type") == Some("title") && off(attr(presentation, "showSpecialPlsOnTitleSld")) {
        return Vec::new();
    }
    let Some(tree) = child(layout, "cSld").and_then(|c| child(c, "spTree")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for kind in FOOTER_TYPES {
        if off(attr(hf, kind)) || !placeholders(slide_tree, kind).is_empty() {
            continue;
        }
        let Some(source) = placeholders(tree, kind).into_iter().next() else {
            continue;
        };
        let Some(id) = ids.next() else { break };
        out.push(footer_copy(source, kind, id, number));
    }
    out
}

/// A slide's empty copy of the layout placeholder `source` (a `p:sp`) with the id `id`, as
/// PowerPoint writes one when it applies a layout (0.1's `templates.empty_placeholder`, measured
/// in 0.1's round 7, A6): the layout placeholder's name (`Placeholder <id - 1>` where it has
/// none), `noGrp`, its type, orient and idx (no `type="obj"`, no `sz`), an empty `spPr` and --
/// but for a picture or table placeholder -- a text body with one empty paragraph in
/// `language`.
#[must_use]
pub fn applied(source: &Element, id: u64, language: &str) -> Element {
    let name = source_name(source).map_or_else(|| format!("Placeholder {}", id.saturating_sub(1)), str::to_owned);
    let mut ph = p("ph");
    let found = placeholder_of(source);
    for name in ["type", "orient", "idx"] {
        if let Some(value) = found
            .and_then(|f| attr(f, name))
            .filter(|v| !(name == "type" && *v == "obj"))
        {
            ph = ph.with_attr(name, value);
        }
    }
    let id = u32::try_from(id).unwrap_or(u32::MAX);
    let mut sp = p("sp").with(non_visual(id, &name, ph)).with(p("spPr"));
    if !matches!(found.and_then(|f| attr(f, "type")), Some("pic" | "tbl")) {
        let paragraph = a("p").with(a("endParaRPr").with_attr("lang", language));
        sp = sp.with(p("txBody").with(a("bodyPr")).with(a("lstStyle")).with(paragraph));
    }
    sp.close()
}

/// The slide's copy of the layout's footer placeholder `source` of `kind`.
fn footer_copy(source: &Element, kind: &str, id: u64, number: usize) -> Element {
    let name = source_name(source).map_or_else(|| format!("{kind} placeholder"), str::to_owned);
    let mut ph = p("ph");
    if let Some(found) = placeholder_of(source) {
        for name in PH_ATTRIBUTES {
            if let Some(value) = attr(found, name) {
                ph = ph.with_attr(name, value);
            }
        }
    }
    let mut paragraph = a("p");
    let first = child(source, "txBody").and_then(|b| child(b, "p"));
    for node in first.map(|p| p.children().to_vec()).unwrap_or_default() {
        if let Node::Element(element) = node {
            let element = if kind == "sldNum" {
                numbered(&element, &number.to_string())
            } else {
                (*element).clone()
            };
            paragraph.push(Owned::open(&element));
        }
    }
    let id = u32::try_from(id).unwrap_or(u32::MAX);
    p("sp")
        .with(non_visual(id, &name, ph))
        .with(p("spPr"))
        .with(p("txBody").with(a("bodyPr")).with(a("lstStyle")).with(paragraph))
        .close()
}

/// `element` with the text of each `a:t` in it `number`.
fn numbered(element: &Element, number: &str) -> Element {
    let mut owned = Owned::open(element);
    if local(element) == "t" {
        owned.set_text(number);
        return owned.close();
    }
    for (at, _) in owned.elements() {
        if let Some(read) = owned.read(at) {
            let inner = numbered(&read, number);
            owned.remove(at);
            owned.insert(at, Owned::open(&inner));
        }
    }
    owned.close()
}

/// `p:nvSpPr` of a placeholder: id, name, `noGrp` lock, `ph`.
fn non_visual(id: u32, name: &str, ph: Owned) -> Owned {
    p("nvSpPr")
        .with(p("cNvPr").with_attr("id", &id.to_string()).with_attr("name", name))
        .with(p("cNvSpPr").with(a("spLocks").with_attr("noGrp", "1")))
        .with(p("nvPr").with(ph))
}

/// A shape's `p:nvSpPr/p:nvPr/p:ph`.
fn placeholder_of(shape: &Element) -> Option<&Element> {
    child(shape, "nvSpPr")
        .and_then(|nv| child(nv, "nvPr"))
        .and_then(|nv| child(nv, "ph"))
}

/// A shape's `cNvPr@name`, where it is not empty.
fn source_name(shape: &Element) -> Option<&str> {
    child(shape, "nvSpPr")
        .and_then(|nv| child(nv, "cNvPr"))
        .and_then(|c| attr(c, "name"))
        .filter(|n| !n.is_empty())
}

/// The `p:sp` placeholders of `kind` among `tree`'s shapes.
fn placeholders<'e>(tree: &'e Element, kind: &str) -> Vec<&'e Element> {
    elements(tree)
        .filter(|s| local(s) == "sp" && placeholder_of(s).is_some_and(|ph| attr(ph, "type") == Some(kind)))
        .collect()
}
