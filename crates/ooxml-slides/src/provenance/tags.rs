//! Owns: a shape's tags part, where pptx-agent 0.1 keeps its records (`edit/provenance.py`):
//! `p:nvPr/p:custDataLst/p:tags r:id` relates the shape, through its part, to a
//! `ppt/tags/tagN.xml` part holding `p:tagLst` of `p:tag name val`. A tag read ([`value`]),
//! and written or dropped ([`stored`]): a new tags part made where the shape has none, one
//! another shape shares copied first (a record never lands on two shapes), and once no tag
//! is left, the shape's `p:tags` (and a `p:custDataLst` left empty) taken away. The
//! relationship that leaves unused is the edit's to release (its settle), as 0.1's slide
//! settles after a change.
//!
//! Must not: decide what a record says (`super`), or stamp the shape (the edit does first).

use crate::ids::ShapeIndex;
use crate::new_parts::{p, root, R};
use crate::reshape::{shape_at, with_shape};
use crate::SlidesError;
use ooxml_opc::name::{normalize, rels_for};
use ooxml_opc::release::relationship_sources;
use ooxml_opc::write::{unused_name, with_copy_sharing, with_override, with_relationship, Copied};
use ooxml_opc::Package;
use ooxml_schema::orders::local::NON_VISUAL_PROPERTIES;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, Tree};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The tag that holds a table's or a chart's source record. Upper case: PowerPoint
/// upper-cases tag names.
pub const PROVENANCE_TAG: &str = "UVRT_PROVENANCE";
/// The tag that holds a shape's or a table's text facts: `{"v":1,"facts":[...]}`.
pub const FACTS_TAG: &str = "UVRT_TEXT_FACTS";
/// The relationship from a slide to a tags part.
pub const REL_TAGS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/tags";
/// A tags part's content type.
pub const CT_TAGS: &str = "application/vnd.openxmlformats-officedocument.presentationml.tags+xml";

/// The shape `local` of `root`.
fn shape<'a>(root: &'a Element, local: &str) -> Option<&'a Element> {
    shape_at(root, &ShapeIndex::of_part(root).find(local)?.path)
}

/// The shape's `p:nvPr` (in `p:nvSpPr`, `p:nvGraphicFramePr`, ...).
fn non_visual(shape: &Element) -> Option<&Element> {
    shape.child_elements().find_map(|c| child(c, "nvPr"))
}

/// The shape's `p:custDataLst/p:tags`.
fn tags_element(shape: &Element) -> Option<&Element> {
    child(child(non_visual(shape)?, "custDataLst")?, "tags")
}

/// An element's `r:id`.
fn r_id(element: &Element) -> Option<&str> {
    element
        .attributes()
        .iter()
        .find(|a| a.name.namespace() == Some(R) && a.name.local() == "id")
        .map(|a| &*a.value)
}

/// The part's tree.
fn tree_of(package: &Package, part: &str) -> Result<Tree, SlidesError> {
    package
        .tree(part)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{part} is not XML")))
}

/// The tags part the shape `local` of `part` relates to; `None` where it has none, or its
/// id dangles.
///
/// # Errors
/// Where a part is not XML.
pub fn tags_part(package: &Package, part: &str, local: &str) -> Result<Option<String>, SlidesError> {
    let tree = tree_of(package, part)?;
    let Some(id) = shape(tree.root(), local).and_then(tags_element).and_then(r_id) else {
        return Ok(None);
    };
    let related = package.relationships(part)?;
    Ok(related
        .get(id)
        .filter(|r| !r.external)
        .and_then(|r| r.target_part.clone())
        .filter(|t| package.has_part(t)))
}

/// The place in `list` (a `p:tagLst`) of its tag `name` (named in any case).
fn tag_place(list: &Owned, name: &str) -> Option<usize> {
    list.places("tag").into_iter().find(|at| {
        list.read(*at)
            .is_some_and(|tag| attr(&tag, "name").is_some_and(|n| n.to_uppercase() == name))
    })
}

/// The value of the tag `name` on the shape `local` of `part`; `None` where it has none.
///
/// # Errors
/// Where a part is not XML.
pub fn value(package: &Package, part: &str, local: &str, name: &str) -> Result<Option<String>, SlidesError> {
    let Some(tags) = tags_part(package, part, local)? else {
        return Ok(None);
    };
    let list = Owned::open(tree_of(package, &tags)?.root());
    Ok(tag_place(&list, name)
        .and_then(|at| list.read(at))
        .map(|tag| attr(&tag, "val").unwrap_or("").to_owned()))
}

/// A tag written or dropped ([`stored`]): the package as it left it (`None`: nothing
/// changed), and what it decided on -- which an edit that commits it, or that relies on
/// nothing having changed, has read.
#[derive(Debug, Clone)]
pub struct Stored {
    /// The package with the tag as asked; `None` where nothing changes.
    pub package: Option<Package>,
    /// The parts it read: the part's relationships (to find the shape's tags part), and
    /// the tags part it kept the other tags of, or copied (with its relationships, where
    /// it has them).
    pub read: BTreeSet<String>,
    /// The tags part it asked whether anything else relates to (to write it in place, or
    /// copy it first): the commit depends on every relationship to it.
    pub unreferenced: BTreeSet<String>,
}

/// `package` with the tag `name` on the shape `local` of `part` holding `value`, replacing
/// the one it had; `None` drops it -- and the shape's `p:tags`, once no tag is left. Other
/// tags stay. Its package `None` where nothing changes (0.1's `store`).
///
/// # Errors
/// Where a part is not XML, or the shape has no `p:nvPr` to keep a new tag in.
pub fn stored(
    package: &Package,
    part: &str,
    local: &str,
    name: &str,
    value: Option<&str>,
) -> Result<Stored, SlidesError> {
    let held = tags_part(package, part, local)?;
    let mut out = Stored {
        package: None,
        read: BTreeSet::from([rels_for(part)]),
        unreferenced: BTreeSet::new(),
    };
    out.read.extend(held.clone());
    let Some(value) = value else {
        let Some(tags) = held else { return Ok(out) };
        if tag_place(&Owned::open(tree_of(package, &tags)?.root()), name).is_none() {
            return Ok(out);
        }
        let (package, tags) = own_part(package, part, local, &tags, &mut out)?;
        let tree = tree_of(&package, &tags)?;
        let mut list = Owned::open(tree.root());
        if let Some(at) = tag_place(&list, name) {
            list.remove(at);
        }
        let empty = list.place("tag").is_none();
        let mut package = package.with_tree(&tags, tree.with_root(Arc::new(list.close())))?;
        if empty {
            package = with_non_visual(&package, part, local, |nv| {
                let Some(at) = nv.place("custDataLst") else {
                    return false;
                };
                let Some(custom) = nv.at(at) else { return false };
                let Some(holder) = custom.place("tags") else {
                    return false;
                };
                custom.remove(holder);
                if custom.elements().is_empty() {
                    nv.remove(at);
                }
                true
            })?;
        }
        out.package = Some(package);
        return Ok(out);
    };
    if let Some(tags) = &held {
        let list = Owned::open(tree_of(package, tags)?.root());
        let same = tag_place(&list, name)
            .and_then(|at| list.read(at))
            .is_some_and(|tag| attr(&tag, "val") == Some(value));
        if same && own_part(package, part, local, tags, &mut out)?.1 == *tags {
            return Ok(out);
        }
    }
    let (package, tags) = match &held {
        Some(tags) => own_part(package, part, local, tags, &mut out)?,
        None => new_part(package, part, local)?,
    };
    let tree = tree_of(&package, &tags)?;
    let mut list = Owned::open(tree.root());
    match tag_place(&list, name).and_then(|at| list.at(at)) {
        Some(tag) => {
            tag.set_attr("name", name);
            tag.set_attr("val", value);
        }
        None => list.push(p("tag").with_attr("name", name).with_attr("val", value)),
    }
    out.package = Some(package.with_tree(&tags, tree.with_root(Arc::new(list.close())))?);
    Ok(out)
}

/// The shape's tags part, copied first where anything else relates to it too -- another
/// part, or another shape of this one -- so a write reaches this shape alone (0.1's
/// `_own_part`); what that decided on added to `out` (every relationship to the tags part;
/// what a copy was made from).
fn own_part(
    package: &Package,
    part: &str,
    local: &str,
    tags: &str,
    out: &mut Stored,
) -> Result<(Package, String), SlidesError> {
    let tree = tree_of(package, part)?;
    let id = shape(tree.root(), local)
        .and_then(tags_element)
        .and_then(r_id)
        .unwrap_or_default()
        .to_owned();
    let users = child(tree.root(), "cSld")
        .and_then(|c| child(c, "spTree"))
        .map_or(0, |t| count_tags(t, &id));
    out.unreferenced.insert(normalize(tags));
    if relationship_sources(package, tags).len() <= 1 && users <= 1 {
        return Ok((package.clone(), tags.to_owned()));
    }
    let Copied {
        package,
        part: copied,
        read,
    } = with_copy_sharing(package, tags, &|_| true)?;
    out.read.extend(read);
    let (package, new_id) = with_relationship(&package, part, REL_TAGS, &copied)?;
    let package = with_non_visual(&package, part, local, |nv| {
        let Some(holder) = nv.child("custDataLst").and_then(|c| c.child("tags")) else {
            return false;
        };
        holder.set_ns_attr(("r", R), "id", &new_id);
        true
    })?;
    Ok((package, copied))
}

/// The `p:tags` below `element` that name `id`.
fn count_tags(element: &Element, id: &str) -> usize {
    let own = usize::from(local(element) == "tags" && r_id(element) == Some(id));
    own + element.child_elements().map(|c| count_tags(c, id)).sum::<usize>()
}

/// A new, empty tags part, related from `part` and named in the shape (0.1's `_new_part`).
fn new_part(package: &Package, part: &str, local: &str) -> Result<(Package, String), SlidesError> {
    let tags = unused_name(package, "ppt/tags/tag{n}.xml");
    let package = package.with_new_tree(&tags, Tree::from_root(Arc::new(root("tagLst").close())));
    let package = with_override(&package, &tags, CT_TAGS)?;
    let (package, id) = with_relationship(&package, part, REL_TAGS, &tags)?;
    let mut found = false;
    let package = with_non_visual(&package, part, local, |nv| {
        found = true;
        let custom = nv.child_or_insert("custDataLst", Some(NON_VISUAL_PROPERTIES), || p("custDataLst"));
        // CT_CustomerDataList: custData*, then tags
        match custom.child("tags") {
            Some(holder) => holder.set_ns_attr(("r", R), "id", &id),
            None => custom.push(p("tags").with_ns_attr(("r", R), "id", &id)),
        }
        true
    })?;
    if !found {
        return Err(SlidesError::Unwritable(format!("{local}: the shape has no p:nvPr")));
    }
    Ok((package, tags))
}

/// `package` with the `p:nvPr` of the shape `local` of `part` changed by `change` (which
/// says whether it changed it).
fn with_non_visual(
    package: &Package,
    part: &str,
    local: &str,
    change: impl FnOnce(&mut Owned) -> bool,
) -> Result<Package, SlidesError> {
    let tree = tree_of(package, part)?;
    let root = with_shape(tree.root(), local, |shape| {
        let at = shape.child_elements().position(|c| child(c, "nvPr").is_some())?;
        let mut owned = Owned::open(shape);
        let place = owned.elements().get(at)?.0;
        let nv = owned.at(place)?.child("nvPr")?;
        change(nv).then(|| owned.close())
    });
    match root {
        Some(root) => Ok(package.with_tree(part, tree.with_root(Arc::new(root)))?),
        None => Ok(package.clone()),
    }
}
