//! Owns: a shape's tags part, where pptx-agent 0.1 keeps its records (`edit/provenance.py`):
//! `p:nvPr/p:custDataLst/p:tags r:id` relates the shape, through its part, to a
//! `ppt/tags/tagN.xml` part holding `p:tagLst` of `p:tag name val`. A tag read ([`value`],
//! [`held`]: every shape's), and written or dropped ([`stored`], [`stored_each`]): a new tags part made where the shape has none, one
//! another shape shares copied first (a record never lands on two shapes), and once no tag
//! is left, the shape's `p:tags` (and a `p:custDataLst` left empty) taken away. The
//! relationship that leaves unused is the edit's to release (its settle), as 0.1's slide
//! settles after a change.
//!
//! A slide keeps tags of its own the same way, under `p:cSld/p:custDataLst/p:tags`
//! ([`slide_value`], [`slide_stored`]): the redline copies' marker.
//!
//! Must not: decide what a record says (`super`), or stamp the shape (the edit does first).

use crate::ids::ShapeIndex;
use crate::new_parts::{p, root, R};
use crate::reshape::{element_at, node_path, replaced_at, shape_at};
use crate::SlidesError;
use ooxml_opc::name::{normalize, rels_for};
use ooxml_opc::release::relationship_sources;
use ooxml_opc::write::{unused_name, with_copy_sharing, with_override, with_relationship, Copied};
use ooxml_opc::{Package, Relationships};
use ooxml_schema::orders::local::{COMMON_SLIDE_DATA, NON_VISUAL_PROPERTIES};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, Tree};
use std::collections::{BTreeSet, HashMap};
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

/// What holds a `p:custDataLst` with its `p:tags`.
#[derive(Debug, Clone, Copy)]
enum Holder<'a> {
    /// The `p:nvPr` of a shape.
    Shape {
        /// Its local id.
        local: &'a str,
        /// Where it is ([`places`]); no tag moves a shape.
        nodes: &'a [usize],
    },
    /// The slide's own `p:cSld`.
    Slide,
}

impl Holder<'_> {
    /// The holding element in `root`, the part's root.
    fn in_root(self, root: &Element) -> Option<&Element> {
        match self {
            Self::Shape { nodes, .. } => non_visual(element_at(root, nodes)?),
            Self::Slide => child(root, "cSld"),
        }
    }

    /// Where a new `p:custDataLst` goes among the holder's children.
    fn order(self) -> ooxml_schema::orders::Steps {
        match self {
            Self::Shape { .. } => NON_VISUAL_PROPERTIES,
            Self::Slide => COMMON_SLIDE_DATA,
        }
    }

    /// The refusal where the holder is missing.
    fn missing(self) -> String {
        match self {
            Self::Shape { local, .. } => format!("{local}: the shape has no p:nvPr"),
            Self::Slide => "the slide has no p:cSld".to_owned(),
        }
    }
}

/// The place of the shape `local` of the sheet `root` ([`node_path`]), `index` its shapes;
/// empty where it has none.
fn places(root: &Element, index: &ShapeIndex, local: &str) -> Vec<usize> {
    let found = index.find(local).and_then(|s| node_path(root, &s.path));
    found.unwrap_or_default()
}

/// What `of` makes of the shape `local` of `part`, as a holder.
fn of_shape<R>(
    package: &Package,
    part: &str,
    local: &str,
    of: impl FnOnce(Holder<'_>) -> Result<R, SlidesError>,
) -> Result<R, SlidesError> {
    let tree = tree_of(package, part)?;
    let nodes = places(tree.root(), &ShapeIndex::of_part(tree.root()), local);
    of(Holder::Shape { local, nodes: &nodes })
}

/// The shape's `p:nvPr` (in `p:nvSpPr`, `p:nvGraphicFramePr`, ...).
fn non_visual(shape: &Element) -> Option<&Element> {
    shape.child_elements().find_map(|c| child(c, "nvPr"))
}

/// The holder's `p:custDataLst/p:tags`.
fn tags_element(holder: &Element) -> Option<&Element> {
    child(child(holder, "custDataLst")?, "tags")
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
    of_shape(package, part, local, |holder| held_part(package, part, holder))
}

/// The tags part `holder` of `part` relates to; `None` where it has none, or its id dangles.
fn held_part(package: &Package, part: &str, holder: Holder<'_>) -> Result<Option<String>, SlidesError> {
    let tree = tree_of(package, part)?;
    let Some(id) = holder.in_root(tree.root()).and_then(tags_element).and_then(r_id) else {
        return Ok(None);
    };
    Ok(target_of(package, &package.relationships(part)?, id))
}

/// The part of the package the relationship `id` leads to.
fn target_of(package: &Package, related: &Relationships, id: &str) -> Option<String> {
    related
        .get(id)
        .filter(|r| !r.external)
        .and_then(|r| r.target_part.clone())
        .filter(|t| package.has_part(t))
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
    of_shape(package, part, local, |holder| held_value(package, part, holder, name))
}

/// Each shape of `part` that has a tags part, by its local id -> that part, and its tag
/// `name`'s value where it has one: what [`tags_part`] and [`value`] say of one shape, the
/// sheet read once. A tags part that is not XML has no value.
///
/// # Errors
/// Where `part` or its relationships part is not XML.
pub fn held(
    package: &Package,
    part: &str,
    name: &str,
) -> Result<HashMap<String, (String, Option<String>)>, SlidesError> {
    let tree = tree_of(package, part)?;
    let root = tree.root();
    let related = package.relationships(part)?;
    let mut out = HashMap::new();
    for shape in ShapeIndex::of_part(root).shapes() {
        let id = shape_at(root, &shape.path)
            .and_then(non_visual)
            .and_then(tags_element)
            .and_then(r_id);
        if let Some(tags) = id.and_then(|id| target_of(package, &related, id)) {
            let value = tag_value(package, &tags, name).unwrap_or_default();
            out.insert(shape.local.clone(), (tags, value));
        }
    }
    Ok(out)
}

/// The value of the slide `part`'s own tag `name` (`p:cSld/p:custDataLst/p:tags`); `None`
/// where it has none.
///
/// # Errors
/// Where a part is not XML.
pub fn slide_value(package: &Package, part: &str, name: &str) -> Result<Option<String>, SlidesError> {
    held_value(package, part, Holder::Slide, name)
}

/// The value of `holder`'s tag `name`.
fn held_value(package: &Package, part: &str, holder: Holder<'_>, name: &str) -> Result<Option<String>, SlidesError> {
    match held_part(package, part, holder)? {
        Some(tags) => tag_value(package, &tags, name),
        None => Ok(None),
    }
}

/// The value of the tag `name` in the tags part `tags`.
fn tag_value(package: &Package, tags: &str, name: &str) -> Result<Option<String>, SlidesError> {
    let list = Owned::open(tree_of(package, tags)?.root());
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
    stored_each(package, part, name, &[(local, value)])
}

/// [`stored`] for each shape (by its local id) of `values` in turn, in one package: what
/// each decided on together.
///
/// # Errors
/// As [`stored`].
pub fn stored_each(
    package: &Package,
    part: &str,
    name: &str,
    values: &[(&str, Option<&str>)],
) -> Result<Stored, SlidesError> {
    let tree = tree_of(package, part)?;
    let index = ShapeIndex::of_part(tree.root());
    let mut all = Stored {
        package: None,
        read: BTreeSet::new(),
        unreferenced: BTreeSet::new(),
    };
    for (local, value) in values {
        let nodes = places(tree.root(), &index, local);
        let holder = Holder::Shape { local, nodes: &nodes };
        let one = held_stored(all.package.as_ref().unwrap_or(package), part, holder, name, *value)?;
        all.read.extend(one.read);
        all.unreferenced.extend(one.unreferenced);
        all.package = one.package.or(all.package);
    }
    Ok(all)
}

/// `package` with the slide `part`'s own tag `name` holding `value`, as [`stored`] keeps a
/// shape's: under `p:cSld/p:custDataLst/p:tags`, in a tags part of the slide's own.
///
/// # Errors
/// Where a part is not XML, or the slide has no `p:cSld`.
pub fn slide_stored(package: &Package, part: &str, name: &str, value: Option<&str>) -> Result<Stored, SlidesError> {
    held_stored(package, part, Holder::Slide, name, value)
}

/// [`stored`] for `holder`.
fn held_stored(
    package: &Package,
    part: &str,
    holder: Holder<'_>,
    name: &str,
    value: Option<&str>,
) -> Result<Stored, SlidesError> {
    let held = held_part(package, part, holder)?;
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
        let (package, tags) = own_part(package, part, holder, &tags, &mut out)?;
        let tree = tree_of(&package, &tags)?;
        let mut list = Owned::open(tree.root());
        if let Some(at) = tag_place(&list, name) {
            list.remove(at);
        }
        let empty = list.place("tag").is_none();
        let mut package = package.with_tree(&tags, tree.with_root(Arc::new(list.close())))?;
        if empty {
            package = with_holder(&package, part, holder, |nv| {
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
        if same && own_part(package, part, holder, tags, &mut out)?.1 == *tags {
            return Ok(out);
        }
    }
    let (package, tags) = match &held {
        Some(tags) => own_part(package, part, holder, tags, &mut out)?,
        None => new_part(package, part, holder)?,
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

/// `package` without the tags named with `prefix` (upper case) on the slide `part` itself and
/// on each of its shapes (other tags stay), and without the tags relationships that leaves
/// unused (their parts released where nothing else relates to them).
///
/// # Errors
/// Where a part is not XML; the package's.
pub fn without_prefixed(package: &Package, part: &str, prefix: &str) -> Result<Package, SlidesError> {
    let tree = tree_of(package, part)?;
    let index = ShapeIndex::of_part(tree.root());
    let shapes: Vec<(&str, Vec<usize>)> = index
        .shapes()
        .iter()
        .map(|s| (s.local.as_str(), places(tree.root(), &index, &s.local)))
        .collect();
    let holders = shapes
        .iter()
        .map(|(local, nodes)| Holder::Shape { local, nodes })
        .chain(std::iter::once(Holder::Slide));
    let mut out = package.clone();
    for holder in holders {
        let Some(tags) = held_part(&out, part, holder)? else {
            continue;
        };
        let list = Owned::open(tree_of(&out, &tags)?.root());
        let names: Vec<String> = list
            .places("tag")
            .into_iter()
            .filter_map(|at| list.read(at))
            .filter_map(|tag| attr(&tag, "name").map(str::to_uppercase))
            .filter(|name| name.starts_with(prefix))
            .collect();
        for name in names {
            if let Some(changed) = held_stored(&out, part, holder, &name, None)?.package {
                out = changed;
            }
        }
    }
    let root = tree_of(&out, part)?;
    let mut named = BTreeSet::new();
    relationship_ids(root.root(), &mut named);
    let unused: Vec<String> = out
        .relationships(part)?
        .iter()
        .filter(|r| r.rel_type == REL_TAGS && !named.contains(&r.id))
        .map(|r| r.id.clone())
        .collect();
    if unused.is_empty() {
        return Ok(out);
    }
    Ok(ooxml_opc::release::release(&out, part, &unused)?.package)
}

/// Every `r:` attribute's value below `element`.
fn relationship_ids(element: &Element, out: &mut BTreeSet<String>) {
    for attribute in element.attributes() {
        if attribute.name.namespace() == Some(R) {
            out.insert(attribute.value.to_string());
        }
    }
    for inner in element.child_elements() {
        relationship_ids(inner, out);
    }
}

/// The shape's tags part, copied first where anything else relates to it too -- another
/// part, or another shape of this one -- so a write reaches this shape alone (0.1's
/// `_own_part`); what that decided on added to `out` (every relationship to the tags part;
/// what a copy was made from).
fn own_part(
    package: &Package,
    part: &str,
    holder: Holder<'_>,
    tags: &str,
    out: &mut Stored,
) -> Result<(Package, String), SlidesError> {
    let tree = tree_of(package, part)?;
    let id = holder
        .in_root(tree.root())
        .and_then(tags_element)
        .and_then(r_id)
        .unwrap_or_default()
        .to_owned();
    let users = child(tree.root(), "cSld").map_or(0, |c| count_tags(c, &id));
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
    let package = with_holder(&package, part, holder, |nv| {
        let Some(tags) = nv.child("custDataLst").and_then(|c| c.child("tags")) else {
            return false;
        };
        tags.set_ns_attr(("r", R), "id", &new_id);
        true
    })?;
    Ok((package, copied))
}

/// The `p:tags` below `element` that name `id`.
fn count_tags(element: &Element, id: &str) -> usize {
    let own = usize::from(local(element) == "tags" && r_id(element) == Some(id));
    own + element.child_elements().map(|c| count_tags(c, id)).sum::<usize>()
}

/// A new, empty tags part, related from `part` and named in `holder` (0.1's `_new_part`).
fn new_part(package: &Package, part: &str, holder: Holder<'_>) -> Result<(Package, String), SlidesError> {
    let tags = unused_name(package, "ppt/tags/tag{n}.xml");
    let package = package.with_new_tree(&tags, Tree::from_root(Arc::new(root("tagLst").close())));
    let package = with_override(&package, &tags, CT_TAGS)?;
    let (package, id) = with_relationship(&package, part, REL_TAGS, &tags)?;
    let mut found = false;
    let package = with_holder(&package, part, holder, |nv| {
        found = true;
        let custom = nv.child_or_insert("custDataLst", Some(holder.order()), || p("custDataLst"));
        // CT_CustomerDataList: custData*, then tags
        match custom.child("tags") {
            Some(tags) => tags.set_ns_attr(("r", R), "id", &id),
            None => custom.push(p("tags").with_ns_attr(("r", R), "id", &id)),
        }
        true
    })?;
    if !found {
        return Err(SlidesError::Unwritable(holder.missing()));
    }
    Ok((package, tags))
}

/// `package` with `holder` in `part` (a shape's `p:nvPr`, the slide's `p:cSld`) changed by
/// `change` (which says whether it changed it).
fn with_holder(
    package: &Package,
    part: &str,
    holder: Holder<'_>,
    change: impl FnOnce(&mut Owned) -> bool,
) -> Result<Package, SlidesError> {
    let tree = tree_of(package, part)?;
    let nodes = match holder {
        Holder::Shape { nodes, .. } => nodes,
        Holder::Slide => {
            let mut root = Owned::open(tree.root());
            let changed = root.child("cSld").is_some_and(change);
            if !changed {
                return Ok(package.clone());
            }
            return Ok(package.with_tree(part, tree.with_root(Arc::new(root.close())))?);
        }
    };
    let changed = |shape: &Element| {
        let at = shape.child_elements().position(|c| child(c, "nvPr").is_some())?;
        let mut owned = Owned::open(shape);
        let place = owned.elements().get(at)?.0;
        let nv = owned.at(place)?.child("nvPr")?;
        change(nv).then(|| owned.close())
    };
    let root = element_at(tree.root(), nodes)
        .and_then(changed)
        .and_then(|shape| replaced_at(tree.root(), nodes, shape));
    match root {
        Some(root) => Ok(package.with_tree(part, tree.with_root(Arc::new(root)))?),
        None => Ok(package.clone()),
    }
}
