//! Owns: a shape copied within its deck as pptx-agent 0.1 duplicates one (`Shape.duplicate`):
//! its subtree without the original's identity (`_strip_identity`: the tools' stamp and
//! PowerPoint's `a16:creationId` of every shape in it), each of its shapes under a fresh id
//! and each connector in it glued to a shape in it glued to that shape's copy
//! (`renumber_copy`) -- [`renumbered`], for as many ids as [`shape_count`] says, or as one of
//! several copied together ([`renumbered_beside`]); and the
//! relationships the copy uses carried to its part ([`with_relationships_carried`], 0.1's
//! `_carry_relationships` within one package): a picture, media, a hyperlink or a slide link
//! shared, a chart, a diagram or a tags part copied for the copy (with what it relates to,
//! the shared kinds shared), through `ooxml_opc::write`'s one part copier; or a piece of
//! another part or deck brought to a part ([`with_relationships_from`], 0.1's
//! `_carry_relationships` across parts and packages: another deck's parts imported through
//! `ooxml_opc::import`).
//!
//! Must not: place the copy, draw its ids (the ledger's) or decide that a shape is copied.

use crate::ids::{CREATION_ID_URI, STAMP_URI};
use crate::new_parts::{R, REL};
use crate::SlidesError;
use ooxml_opc::import::{Importer, Rules};
use ooxml_opc::name::rels_for;
use ooxml_opc::write::{with_copy_sharing, with_external_relationship, with_relationship};
use ooxml_opc::{Package, Relationship};
use ooxml_xml::view::{attr, local};
use ooxml_xml::{Attribute, Children, Element, Node};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// The elements that are shapes (0.1's `_SHAPE_TAGS`).
const SHAPE_TAGS: [&str; 6] = ["sp", "pic", "cxnSp", "grpSp", "graphicFrame", "contentPart"];

/// What a copy relates to the same part as its original does (0.1's `SHARED_ON_DUPLICATE`).
const SHARED: [&str; 13] = [
    "slideLayout",
    "slideMaster",
    "notesMaster",
    "slide",
    "hyperlink",
    "image",
    "theme",
    "font",
    "audio",
    "video",
    "http://schemas.microsoft.com/office/2007/relationships/media",
    "http://schemas.microsoft.com/office/2007/relationships/hdphoto",
    "http://schemas.microsoft.com/office/2017/06/relationships/svgImage",
];

/// What a shape cannot carry (0.1's `_STRUCTURAL`).
const STRUCTURAL: [&str; 5] = ["slideLayout", "slideMaster", "notesSlide", "notesMaster", "theme"];

/// Whether `rel_type` is one of `kinds` (a short name of the Office relationships' namespace,
/// or a whole type).
fn is_one_of(rel_type: &str, kinds: &[&str]) -> bool {
    kinds
        .iter()
        .any(|k| rel_type == *k || rel_type.strip_prefix(REL) == Some(*k))
}

/// Whether a copy shares the part `relationship` leads to (0.1's `SHARED_ON_DUPLICATE`): a
/// shape's copy and a slide's duplicate alike.
#[must_use]
pub fn shared_on_duplicate(relationship: &Relationship) -> bool {
    is_one_of(&relationship.rel_type, &SHARED)
}

/// The `p:cNvPr@id` of each shape `shape` holds, itself first, in document order; `None` for one
/// without.
fn own_ids(shape: &Element) -> Vec<Option<&str>> {
    fn collect<'e>(
        element: &'e Element,
        (grandparent, parent): (Option<&str>, Option<&str>),
        out: &mut Vec<Option<&'e str>>,
    ) {
        if local(element) == "cNvPr" && grandparent.is_some_and(|g| SHAPE_TAGS.contains(&g)) {
            out.push(attr(element, "id"));
        }
        for child in element.child_elements() {
            collect(child, (parent, Some(local(element))), out);
        }
    }
    let mut out = Vec::new();
    collect(shape, (None, None), &mut out);
    out
}

/// How many shapes `shape` holds, itself included: the ids [`renumbered`] takes.
#[must_use]
pub fn shape_count(shape: &Element) -> usize {
    own_ids(shape).len()
}

/// The id each shape in `shape` has, and the one of `ids` its copy gets ([`renumbered`]).
#[must_use]
pub fn new_ids(shape: &Element, ids: &[u64]) -> HashMap<String, String> {
    let mut new = HashMap::new();
    for (own, id) in own_ids(shape).into_iter().zip(ids) {
        if let Some(own) = own {
            new.entry(own.to_owned()).or_insert_with(|| id.to_string());
        }
    }
    new
}

/// `shape` as its copy is: every `p:cNvPr` in it without the original's identity, each shape's
/// id the next of `ids` in document order, and each connector glue (`a:stCxn`, `a:endCxn`)
/// naming a shape in it naming that shape's copy (0.1's `_strip_identity`, `renumber_copy`), as
/// an icon's bond to a cell does; one to a table outside it goes ([`crate::cell_bond`]).
#[must_use]
pub fn renumbered(shape: &Element, ids: &[u64]) -> Element {
    renumbered_beside(shape, ids, &HashMap::new())
}

/// [`renumbered`], where other shapes of its sheet are copied with it: `beside` has the ids of all of
/// them and of their copies ([`new_ids`]), and a bond to the cell of a table among them names the
/// table's copy. A connector's glue follows within `shape` alone, as 0.1's.
#[must_use]
pub fn renumbered_beside(shape: &Element, ids: &[u64], beside: &HashMap<String, String>) -> Element {
    let mut fresh = ids.iter();
    let mapping = new_ids(shape, ids);
    let mut bonded = beside.clone();
    bonded.extend(mapping.iter().map(|(own, new)| (own.clone(), new.clone())));
    let mut ancestors: Vec<String> = Vec::new();
    let copy = rebuilt(shape, &mut ancestors, &mut |element, ancestors| {
        if local(element) != "cNvPr" {
            return None;
        }
        let mut new = without_extensions(element, &[STAMP_URI, CREATION_ID_URI]);
        let is_shape = ancestors
            .len()
            .checked_sub(2)
            .and_then(|at| ancestors.get(at))
            .is_some_and(|g| SHAPE_TAGS.contains(&g.as_str()));
        if is_shape {
            if let Some(number) = fresh.next() {
                new = with_attribute(&new, "id", &number.to_string());
            }
        }
        Some(new)
    });
    let mut ancestors = Vec::new();
    rebuilt(&copy, &mut ancestors, &mut |element, _| {
        if !matches!(local(element), "stCxn" | "endCxn") {
            return crate::cell_bond::copied(element, &bonded);
        }
        let new = mapping.get(attr(element, "id")?)?;
        Some(with_attribute(element, "id", new))
    })
}

/// `properties` (a `p:cNvPr`) without its extensions of the URIs `uris` (the tools' stamp,
/// PowerPoint's creation id), and without its `a:extLst` where nothing else is left in it.
pub(crate) fn without_extensions(properties: &Element, uris: &[&str]) -> Element {
    let nodes: Vec<Node> = properties
        .children()
        .iter()
        .filter_map(|node| {
            let Some(list) = node.as_element().filter(|e| local(e) == "extLst") else {
                return Some(node.clone());
            };
            let kept: Vec<Node> = list
                .children()
                .iter()
                .filter(|n| {
                    !n.as_element()
                        .is_some_and(|e| local(e) == "ext" && attr(e, "uri").is_some_and(|uri| uris.contains(&uri)))
                })
                .cloned()
                .collect();
            if kept.len() == list.children().len() {
                return Some(node.clone());
            }
            kept.iter()
                .any(|n| n.as_element().is_some())
                .then(|| Node::Element(Arc::new(list.with_children(Children::from_vec(kept)))))
        })
        .collect();
    properties.with_children(Children::from_vec(nodes))
}

/// `element` with its attribute `name` (no namespace) set to `value`.
pub(crate) fn with_attribute(element: &Element, name: &str, value: &str) -> Element {
    let mut attributes = element.attributes().to_vec();
    match attributes
        .iter_mut()
        .find(|a| a.name.namespace().is_none() && a.name.local() == name)
    {
        Some(held) => held.value = value.into(),
        None => attributes.push(Attribute {
            name: Arc::new(ooxml_xml::QName::new(None, name, None)),
            value: value.into(),
        }),
    }
    Element::new(
        Arc::clone(element.name()),
        element.namespaces().to_vec(),
        attributes,
        element.children().to_vec(),
    )
}

/// `element` with each element in it, itself first and then its children (document order),
/// replaced by what `change` makes of it (handed the locals of its ancestors), kept where
/// `change` makes nothing.
pub(crate) fn rebuilt(
    element: &Element,
    ancestors: &mut Vec<String>,
    change: &mut dyn FnMut(&Element, &[String]) -> Option<Element>,
) -> Element {
    let own = change(element, ancestors).unwrap_or_else(|| element.clone());
    ancestors.push(local(&own).to_owned());
    let nodes: Vec<Node> = own
        .children()
        .iter()
        .map(|node| match node.as_element() {
            Some(child) => Node::Element(Arc::new(rebuilt(child, ancestors, change))),
            None => node.clone(),
        })
        .collect();
    ancestors.pop();
    own.with_children(Children::from_vec(nodes))
}

/// Where a shape copied to a part comes from: a part of the same package (the part itself,
/// for a shape copied within its slide), or a part of another package.
#[derive(Clone, Copy)]
pub enum Origin<'a> {
    /// A part of the package the copy goes to.
    Here(&'a str),
    /// A part of another package.
    Other(&'a Package, &'a str),
}

/// `package` with the relationships `shape` (a copy for the part `part`) uses carried to
/// `part`, and the copy re-pointed at them (0.1's `_carry_relationships` within one deck):
/// each relationship id named by an `r:` attribute or a diagram's `dsp:dataModelExt@relId`,
/// once, made again -- an external one as one to the same address (one reused), a shared
/// kind as one to the same part (one reused: the same id), any other as one to a copy of its
/// part ([`with_copy_sharing`], the shared kinds shared).
///
/// # Errors
/// As [`with_relationships_from`].
pub fn with_relationships_carried(package: &Package, part: &str, shape: &Element) -> Result<Carried, SlidesError> {
    with_relationships_from(package, part, shape, Origin::Here(part))
}

/// `package` with the relationships `shape` (a piece of the part `origin` names, copied for
/// the part `part`) uses carried to `part`, and the copy re-pointed at them (0.1's
/// `_carry_relationships`): from a part of the same package as [`with_relationships_carried`]
/// carries them; from another package, an external one as one to the same address, any other
/// as one to the part imported (`ooxml_opc::import`: media shared by their bytes, a part
/// imported once per call). What it read of `package` is in [`Carried::read`].
///
/// # Errors
/// [`SlidesError::Unwritable`] for a relationship the origin's part does not define, one a
/// shape cannot carry (a layout's, a master's, a notes page's or a theme's), or a link to
/// another slide carried into another deck; the package's.
pub fn with_relationships_from(
    package: &Package,
    part: &str,
    shape: &Element,
    origin: Origin<'_>,
) -> Result<Carried, SlidesError> {
    let (from, from_part) = match origin {
        Origin::Here(from_part) => (package, from_part),
        Origin::Other(from, from_part) => (from, from_part),
    };
    let held = from.relationships(from_part)?;
    let refused = |r: &Relationship| is_one_of(&r.rel_type, &STRUCTURAL) || is_one_of(&r.rel_type, &["slide"]);
    let media = |path: &str| path.starts_with("ppt/media/");
    let mut importer = match origin {
        Origin::Here(_) => None,
        Origin::Other(from, _) => Some(Importer::new(
            from,
            Rules {
                refused: &refused,
                shared_by_bytes: &media,
            },
        )?),
    };
    let mut out = package.clone();
    let mut read = BTreeSet::new();
    let mut carried: HashMap<String, String> = HashMap::new();
    let mut failed: Option<SlidesError> = None;
    let mut ancestors = Vec::new();
    let copy = rebuilt(shape, &mut ancestors, &mut |element, _| {
        let names: Vec<(Option<&str>, String, String)> = element
            .attributes()
            .iter()
            .filter(|a| {
                (a.name.namespace() == Some(R) && !a.value.is_empty())
                    || (local(element) == "dataModelExt" && a.name.namespace().is_none() && a.name.local() == "relId")
            })
            .map(|a| (a.name.namespace(), a.name.local().to_owned(), a.value.to_string()))
            .collect();
        if names.is_empty() || failed.is_some() {
            return None;
        }
        let mut attributes = element.attributes().to_vec();
        for (namespace, name, id) in names {
            let new = match carried.get(&id) {
                Some(new) => new.clone(),
                None => match carry(&out, part, (from_part, &held), &id, (importer.as_mut(), &mut read)) {
                    Ok((with, new)) => {
                        out = with;
                        carried.insert(id.clone(), new.clone());
                        new
                    }
                    Err(error) => {
                        failed = Some(error);
                        return None;
                    }
                },
            };
            if let Some(held) = attributes
                .iter_mut()
                .find(|a| a.name.namespace() == namespace && a.name.local() == name)
            {
                held.value = new.as_str().into();
            }
        }
        Some(Element::new(
            Arc::clone(element.name()),
            element.namespaces().to_vec(),
            attributes,
            element.children().to_vec(),
        ))
    });
    match failed {
        Some(error) => Err(error),
        None => {
            // a piece of a part of this package: its relationships were read
            let rels = rels_for(from_part);
            if matches!(origin, Origin::Here(_)) && !carried.is_empty() && package.has_part(&rels) {
                read.insert(rels);
            }
            Ok(Carried {
                package: out,
                shape: copy,
                read,
            })
        }
    }
}

/// A piece of a part with the relationships it uses carried ([`with_relationships_from`]):
/// the package with them, the piece re-pointed at them, and the parts of the package it was
/// made from -- the part's relationships and each part copied for the piece, with its
/// relationships part (none for a piece of another package) -- which an edit that commits it
/// has read.
pub struct Carried {
    /// The package with the relationships carried.
    pub package: Package,
    /// The piece, re-pointed at them.
    pub shape: Element,
    /// The parts of the package it was made from.
    pub read: BTreeSet<String>,
}

/// The relationship `id` of the part `from` (its relationships `held`) made again from `part`
/// for a copy (0.1's `_carry`), and the new id: within one package where there is no
/// `importer`, else imported from the importer's package; each part copied within the
/// package added to `read`.
fn carry(
    package: &Package,
    part: &str,
    (from, held): (&str, &ooxml_opc::Relationships),
    id: &str,
    (importer, read): (Option<&mut Importer<'_>>, &mut BTreeSet<String>),
) -> Result<(Package, String), SlidesError> {
    let Some(relationship) = held.iter().find(|r| r.id == id) else {
        return Err(SlidesError::Unwritable(format!(
            "the shapes use {id}, which {from} does not define"
        )));
    };
    if relationship.external {
        return Ok(with_external_relationship(
            package,
            part,
            &relationship.rel_type,
            &relationship.target,
        )?);
    }
    if is_one_of(&relationship.rel_type, &STRUCTURAL) {
        let kind = relationship.rel_type.rsplit('/').next().unwrap_or_default();
        return Err(SlidesError::Unwritable(format!(
            "a shape cannot carry a {kind} relationship"
        )));
    }
    let Some(target) = relationship.target_part.as_deref() else {
        return Err(SlidesError::Unwritable(format!(
            "the shapes use {id}, which leads to no part"
        )));
    };
    let (package, target) = match importer {
        Some(_) if is_one_of(&relationship.rel_type, &["slide"]) => {
            return Err(SlidesError::Unwritable(
                "a link to another slide cannot be copied into another deck; remove the link first".to_owned(),
            ))
        }
        Some(importer) => importer.part(package, target)?,
        None if shared_on_duplicate(relationship) => (package.clone(), target.to_owned()),
        None => {
            let copied = with_copy_sharing(package, target, &shared_on_duplicate)?;
            read.extend(copied.read);
            (copied.package, copied.part)
        }
    };
    Ok(with_relationship(&package, part, &relationship.rel_type, &target)?)
}

#[cfg(test)]
mod tests;
