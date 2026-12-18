//! Owns: what the parts a slide draws from show changed: its design (layout, master, theme),
//! its notes page's body, a chart's title and data, a SmartArt's texts, a picture's image.
//!
//! Must not: pair shapes (`shapes`), or mark a slide's own shapes.

use super::shapes::Side;
use super::tree_of;
use crate::redline::Slide;
use crate::touched::canonical;
use crate::reshape::{child_path, element_at, replaced_at};
use crate::SlidesError;
use ooxml_base::difflib::{opcodes, Tag};
use ooxml_drawingml::redline::{inserted_body, marked_body, same_text};
use ooxml_opc::{Package, Relationships};
use ooxml_xml::view::{child, children, elements, local};
use ooxml_xml::Element;
use std::sync::Arc;

/// The officeDocument relationships namespace.
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The first internal target of `owner`'s relationships of a type ending `/kind`.
fn target_of(package: &Package, owner: &str, kind: &str) -> Result<Option<String>, SlidesError> {
    Ok(package
        .relationships(owner)?
        .iter()
        .find(|r| r.rel_type.rsplit('/').next() == Some(kind))
        .and_then(|r| r.target_part.clone()))
}

/// Whether two parts differ as drawn (bytes first, then [`canonical`]).
fn part_differs(a: &Package, a_part: &str, b: &Package, b_part: &str) -> Result<bool, SlidesError> {
    if a.read(a_part)? == b.read(b_part)? {
        return Ok(false);
    }
    let (x, y) = (a.tree(a_part)?, b.tree(b_part)?);
    Ok(match (x, y) {
        (Some(x), Some(y)) => canonical(x.root()) != canonical(y.root()),
        _ => true,
    })
}

/// Whether the slide's design changed: another layout (by name), or its layout, master or
/// theme changed.
pub(super) fn design_changed(base: Slide<'_>, now: Slide<'_>) -> Result<bool, SlidesError> {
    let (mut was, mut is) = (base.part.to_owned(), now.part.to_owned());
    for (step, kind) in ["slideLayout", "slideMaster", "theme"].into_iter().enumerate() {
        let (Some(a), Some(b)) = (target_of(base.package, &was, kind)?, target_of(now.package, &is, kind)?) else {
            return Ok(false);
        };
        if step == 0 && layout_name(base.package, &a)? != layout_name(now.package, &b)? {
            return Ok(true);
        }
        if part_differs(base.package, &a, now.package, &b)? {
            return Ok(true);
        }
        (was, is) = (a, b);
    }
    Ok(false)
}

fn layout_name(package: &Package, part: &str) -> Result<Option<String>, SlidesError> {
    let tree = package.tree(part)?;
    Ok(tree
        .as_ref()
        .and_then(|t| child(t.root(), "cSld"))
        .and_then(|c| ooxml_xml::view::attr(c, "name"))
        .map(str::to_owned))
}

/// The body placeholder's text body of a notes page.
fn notes_body(root: &Element) -> Option<&Element> {
    element_at(root, &notes_body_path(root)?)
}

/// A notes page's root with its body placeholder's text body `body`.
pub(super) fn with_body_text(root: &Element, body: &Element) -> Option<Element> {
    replaced_at(root, &notes_body_path(root)?, body.clone())
}

/// The child-node places from a notes page's root down to its body placeholder's text body
/// (by place: the parser shares equal small subtrees, so an equal text body elsewhere may
/// be the same node).
fn notes_body_path(root: &Element) -> Option<Vec<usize>> {
    let mut nodes = child_path(root, &["cSld", "spTree"])?;
    let tree = element_at(root, &nodes)?;
    let (k, body) = tree.children().iter().enumerate().find_map(|(k, n)| {
        let sp = n.as_element().filter(|e| local(e) == "sp")?;
        let ph = child(sp, "nvSpPr")
            .and_then(|n| child(n, "nvPr"))
            .and_then(|n| child(n, "ph"))?;
        let body = child_path(sp, &["txBody"])?;
        (ooxml_xml::view::attr(ph, "type") == Some("body")).then_some((k, body))
    })?;
    nodes.push(k);
    nodes.extend(body);
    Some(nodes)
}

/// The slide's notes body.
fn notes_of(slide: Slide<'_>) -> Result<Option<Arc<Element>>, SlidesError> {
    let Some(part) = target_of(slide.package, slide.part, "notesSlide")? else {
        return Ok(None);
    };
    let tree = tree_of(slide.package, &part)?;
    Ok(notes_body(tree.root()).map(|b| Arc::new(b.clone())))
}

/// Whether the notes changed: `Some` with the new notes' body marked (`None` where the new
/// version has none to mark); `None` where they are alike.
pub(super) fn notes(base: Slide<'_>, now: Slide<'_>) -> Result<Option<Option<Element>>, SlidesError> {
    match (notes_of(base)?, notes_of(now)?) {
        (Some(a), Some(b)) if same_text(&a, &b) => Ok(None),
        (Some(a), Some(b)) => Ok(Some(Some(marked_body(&a, &b)))),
        (None, Some(b)) if b.text_content().trim().is_empty() => Ok(None),
        (None, Some(b)) => Ok(Some(Some(inserted_body(&b)))),
        (Some(a), None) if a.text_content().trim().is_empty() => Ok(None),
        (Some(_), None) => Ok(Some(None)),
        (None, None) => Ok(None),
    }
}

/// `package` with the notes page of the slide `copy` given `body` for its body's text.
pub(super) fn with_notes_body(package: &Package, copy: &str, body: &Element) -> Result<Package, SlidesError> {
    let part = target_of(package, copy, "notesSlide")?
        .ok_or_else(|| SlidesError::Unwritable(format!("{copy} has no notes page to mark")))?;
    let tree = tree_of(package, &part)?;
    let root = with_body_text(tree.root(), body)
        .ok_or_else(|| SlidesError::Unwritable(format!("{part} has no notes body to mark")))?;
    Ok(package.with_tree(&part, tree.with_root(Arc::new(root)))?)
}

/// The first relationship id an element under `element` names with `attribute` (in the
/// relationships namespace), and its part.
fn linked(side: &Side<'_>, element: &Element, holder: &str, attribute: &str) -> Option<(String, String)> {
    let found = find(element, holder)?;
    let rid = found.attribute(Some(R_NS), attribute)?.to_owned();
    let part = side.rels.get(&rid).and_then(|r| r.target_part.clone())?;
    Some((rid, part))
}

/// The first element named `name` at or under `element`, in document order.
fn find<'a>(element: &'a Element, name: &str) -> Option<&'a Element> {
    if local(element) == name {
        return Some(element);
    }
    elements(element).find_map(|e| find(e, name))
}

/// Whether the image a picture shows changed.
pub(super) fn image_changed(base: &Side<'_>, b: &Element, now: &Side<'_>, n: &Element) -> Result<bool, SlidesError> {
    match (linked(base, b, "blip", "embed"), linked(now, n, "blip", "embed")) {
        (Some((_, x)), Some((_, y))) => Ok(base.package.read(&x)? != now.package.read(&y)?),
        (x, y) => Ok(x.is_some() != y.is_some()),
    }
}

/// What a chart's diff found.
pub(super) struct Chart {
    /// The new chart part with its title marked, by the slide's relationship id to it.
    pub title: Option<(String, Element)>,
    /// Its series' data changed (or its workbook's).
    pub data: bool,
    /// Its part changed otherwise.
    pub formatted: bool,
}

/// The chart frames `b` and `n` compared.
pub(super) fn chart(base: &Side<'_>, b: &Element, now: &Side<'_>, n: &Element) -> Result<Chart, SlidesError> {
    let mut out = Chart {
        title: None,
        data: false,
        formatted: false,
    };
    let (Some((_, x)), Some((rid, y))) = (linked(base, b, "chart", "id"), linked(now, n, "chart", "id")) else {
        out.data = true;
        return Ok(out);
    };
    let (old, new) = (tree_of(base.package, &x)?, tree_of(now.package, &y)?);
    let rich = |root: &Element| -> Option<Element> {
        let title = child(root, "chart").and_then(|c| child(c, "title"))?;
        child(title, "tx").and_then(|t| child(t, "rich")).cloned()
    };
    let (was, is) = (rich(old.root()), rich(new.root()));
    let marked = match (&was, &is) {
        (Some(was), Some(is)) if !same_text(was, is) => Some(marked_body(was, is)),
        (None, Some(is)) => Some(inserted_body(is)),
        _ => None,
    };
    let found = child_path(new.root(), &["chart", "title", "tx", "rich"]);
    if let (Some(marked), Some(found)) = (marked, found) {
        out.title = replaced_at(new.root(), &found, marked).map(|root| (rid, root));
    }
    out.data = series(old.root()) != series(new.root()) || workbook_differs(base, &x, now, &y)?;
    out.formatted = out.title.is_none() && !out.data && part_differs(base.package, &x, now.package, &y)?;
    Ok(out)
}

/// A chart's series' names, categories and values, as compared.
fn series(root: &Element) -> Vec<String> {
    let mut out = Vec::new();
    collect_series(root, &mut out);
    out
}

fn collect_series(element: &Element, out: &mut Vec<String>) {
    if local(element) == "ser" {
        let data = ["tx", "cat", "val", "xVal", "yVal", "bubbleSize"];
        out.push(
            element
                .child_elements()
                .filter(|e| data.contains(&local(e)))
                .map(|e| canonical(e))
                .collect::<Vec<_>>()
                .join("|"),
        );
        return;
    }
    for e in element.child_elements() {
        collect_series(e, out);
    }
}

/// Whether the charts' embedded workbooks differ in bytes.
fn workbook_differs(base: &Side<'_>, x: &str, now: &Side<'_>, y: &str) -> Result<bool, SlidesError> {
    let book = |package: &Package, chart: &str| -> Result<Option<Arc<[u8]>>, SlidesError> {
        let rels: Relationships = package.relationships(chart)?;
        let part = rels
            .iter()
            .find(|r| r.rel_type.ends_with("/package"))
            .and_then(|r| r.target_part.clone());
        Ok(match part {
            Some(part) => package.read(&part)?,
            None => None,
        })
    };
    Ok(book(base.package, x)? != book(now.package, y)?)
}

/// A SmartArt's texts changed, as a line's tail (`removed "A"; added "B"`); `None` where its
/// texts are alike.
pub(super) fn smartart_texts(
    base: &Side<'_>,
    b: &Element,
    now: &Side<'_>,
    n: &Element,
) -> Result<Option<String>, SlidesError> {
    let texts = |side: &Side<'_>, frame: &Element| -> Result<Vec<String>, SlidesError> {
        let Some((_, part)) = linked(side, frame, "relIds", "dm") else {
            return Ok(Vec::new());
        };
        let tree = tree_of(side.package, &part)?;
        let points = child(tree.root(), "ptLst");
        Ok(points
            .into_iter()
            .flat_map(|list| children(list, "pt"))
            .filter_map(|pt| child(pt, "t"))
            .map(|t| {
                children(t, "p")
                    .map(Element::text_content)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .filter(|t| !t.trim().is_empty())
            .collect())
    };
    let (old, new) = (texts(base, b)?, texts(now, n)?);
    if old == new {
        return Ok(None);
    }
    let quoted = |list: &[String]| list.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", ");
    let mut parts = Vec::new();
    for op in opcodes(&old, &new) {
        if op.tag == Tag::Equal {
            continue;
        }
        let (gone, came) = (
            old.get(op.i1..op.i2).unwrap_or_default(),
            new.get(op.j1..op.j2).unwrap_or_default(),
        );
        if !gone.is_empty() {
            parts.push(format!("removed {}", quoted(gone)));
        }
        if !came.is_empty() {
            parts.push(format!("added {}", quoted(came)));
        }
    }
    Ok(Some(parts.join("; ")))
}
