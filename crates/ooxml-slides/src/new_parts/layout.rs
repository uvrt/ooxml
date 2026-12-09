//! Owns: a custom layout as PowerPoint's Insert Layout makes one (pptx-agent 0.1's
//! `_new_layout_xml`, measured there in PowerPoint 16): `preserve="1" userDrawn="1"` and no
//! `type`; a title and the master's date, footer and slide-number placeholders, each with the
//! master's first paragraph and an empty `spPr` (so it inherits its place); `sz` and `idx` as
//! the master's other layouts give them, else Office's own (`half` for the date, `quarter`
//! otherwise; 10, 11, 12); the master's colour mapping.
//!
//! Must not: list the layout on its master (`layout_list`).

use super::{a, p, root, shape_tree};
use crate::SlidesError;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, attr_ns, child, children, elements, local};
use ooxml_xml::{Element, Tree};
use std::sync::Arc;

/// The Header & Footer placeholders, in the order PowerPoint appends them.
const FOOTER_TYPES: [&str; 3] = ["dt", "ftr", "sldNum"];

/// A new layout's placeholders: each one's shape id and type.
pub type Placeholders = Vec<(u32, &'static str)>;

/// The new layout named `name` on `master`, and each placeholder it has as its shape id and
/// type.
///
/// # Errors
/// The package's, where a part is not XML.
pub fn custom_layout(package: &Package, master: &str, name: &str) -> Result<(Tree, Placeholders), SlidesError> {
    let master_tree = package.tree(master)?;
    let master_root: Option<&Element> = master_tree.as_ref().map(|t| &**t.root());
    let known = footers_known(package, master_root, master)?;
    let mut tree = shape_tree();
    let mut made = Vec::new();
    let mut next_id = 2u32;
    for kind in ["title", "dt", "ftr", "sldNum"] {
        let Some(source) = master_root.and_then(|r| master_placeholder(r, kind)) else {
            continue;
        };
        let template = known.iter().find(|(k, _)| *k == kind).map(|(_, ph)| ph);
        tree.push(placeholder(source, kind, template, next_id));
        made.push((next_id, kind));
        next_id += 1;
    }
    let layout = root("sldLayout")
        .with_attr("preserve", "1")
        .with_attr("userDrawn", "1")
        .with(p("cSld").with_attr("name", name).with(tree))
        .with(p("clrMapOvr").with(a("masterClrMapping")));
    Ok((Tree::from_root(Arc::new(layout.close())), made))
}

/// The placeholder `kind` of a new layout, shape id `id`, after the master's `source`.
fn placeholder(source: &Element, kind: &str, template: Option<&Element>, id: u32) -> Owned {
    let label = if kind == "title" {
        "Title".to_owned()
    } else {
        let named = non_visual(source)
            .and_then(|nv| child(nv, "cNvPr"))
            .and_then(|c| attr(c, "name"))
            .filter(|n| !n.is_empty())
            .unwrap_or("Placeholder");
        let words: Vec<&str> = named.split_whitespace().collect();
        match words.split_last() {
            Some((last, rest)) if last.chars().all(|c| c.is_ascii_digit()) => rest.join(" "),
            Some(_) => named.to_owned(),
            None => "Placeholder".to_owned(),
        }
    };
    let mut ph = p("ph").with_attr("type", kind);
    for attribute in ["sz", "idx"] {
        let value = template.and_then(|t| attr(t, attribute)).map(str::to_owned);
        let value = match (value, kind) {
            (Some(v), _) => Some(v),
            (None, "title") => None,
            (None, _) => Some(if attribute == "sz" {
                if kind == "dt" { "half" } else { "quarter" }.to_owned()
            } else {
                let at = FOOTER_TYPES.iter().position(|t| *t == kind).unwrap_or_default();
                (10 + at).to_string()
            }),
        };
        if let Some(value) = value {
            ph.set_attr(attribute, &value);
        }
    }
    let mut body = p("txBody").with(a("bodyPr")).with(a("lstStyle"));
    match child(source, "txBody").and_then(|b| children(b, "p").next()) {
        Some(paragraph) => body.push(Owned::open(paragraph)),
        None => body.push(a("p")),
    }
    p("sp")
        .with(
            p("nvSpPr")
                .with(
                    p("cNvPr")
                        .with_attr("id", &id.to_string())
                        .with_attr("name", &format!("{label} {}", id - 1)),
                )
                .with(p("cNvSpPr").with(a("spLocks").with_attr("noGrp", "1")))
                .with(p("nvPr").with(ph)),
        )
        .with(p("spPr"))
        .with(body)
}

/// The first `p:ph` of each footer type on the master's layouts, in their listed order.
fn footers_known(
    package: &Package,
    master_root: Option<&Element>,
    master: &str,
) -> Result<Vec<(&'static str, Element)>, SlidesError> {
    let mut known: Vec<(&'static str, Element)> = Vec::new();
    let Some(list) = master_root.and_then(|r| child(r, "sldLayoutIdLst")) else {
        return Ok(known);
    };
    let related = package.relationships(master)?;
    for entry in elements(list).filter(|e| local(e) == "sldLayoutId") {
        let part = attr_ns(entry, super::R, "id")
            .and_then(|id| related.get(id))
            .and_then(|r| r.target_part.clone());
        let Some(tree) = part.map(|p| package.tree(&p)).transpose()?.flatten() else {
            continue;
        };
        for ph in top_shapes(tree.root()).filter_map(placeholder_of) {
            let Some(kind) = attr(ph, "type").and_then(|t| FOOTER_TYPES.iter().find(|k| **k == t)) else {
                continue;
            };
            if !known.iter().any(|(k, _)| k == kind) {
                known.push((kind, ph.clone()));
            }
        }
    }
    Ok(known)
}

/// The master's shape a placeholder of master kind `kind` inherits from (0.1's
/// `inherit.master_placeholder`: `ctrTitle` is a title, every type but the footers' a body).
fn master_placeholder<'r>(root: &'r Element, kind: &str) -> Option<&'r Element> {
    top_shapes(root).find(|shape| {
        placeholder_of(shape).is_some_and(|ph| {
            let master_kind = match attr(ph, "type") {
                Some("ctrTitle") => "title",
                Some(t @ ("title" | "dt" | "ftr" | "sldNum" | "hdr")) => t,
                _ => "body",
            };
            master_kind == kind
        })
    })
}

/// The shapes at the top of a sheet's shape tree.
fn top_shapes(root: &Element) -> impl Iterator<Item = &Element> {
    child(root, "cSld")
        .and_then(|c| child(c, "spTree"))
        .into_iter()
        .flat_map(elements)
}

/// A shape's non-visual properties (`p:nvSpPr`, `p:nvPicPr`...).
fn non_visual(shape: &Element) -> Option<&Element> {
    elements(shape).find(|e| local(e).starts_with("nv"))
}

/// A shape's `p:ph`.
fn placeholder_of(shape: &Element) -> Option<&Element> {
    non_visual(shape)
        .and_then(|n| child(n, "nvPr"))
        .and_then(|n| child(n, "ph"))
}
