//! Owns: a deck's slide list changed as pptx-agent 0.1's `edit/slides.py` and its `Document`
//! change it -- a slide part listed at a position ([`with_listed`]: the presentation's
//! relationship to it and its `p:sldId`, and its place in the sections, which stay a
//! partition of the list: the slide joins its predecessor's section, or opens the first); a
//! slide moved ([`with_moved`]); a slide removed with every trace of it ([`with_removed`]:
//! its entry, its section and custom-show entries, the hyperlinks elsewhere that jump to it,
//! then its part and whatever only it used, through `ooxml_opc::release`); and a slide
//! copied beside itself ([`with_copied`]: the parts that are per-slide state copied, the
//! shared kinds shared, the copy given a `p14:creationId` of its own and none of the
//! original's comments).
//!
//! Must not: draw a slide id (the caller hands one in, from the deck's ledger), decide where a
//! slide goes, or write a slide's content.

use crate::copies::shared_on_duplicate;
use crate::SlidesError;
use ooxml_opc::release::{relationship_sources, release};
use ooxml_opc::write::{with_copy_sharing, with_relationship, Copied};
use ooxml_opc::Package;
use ooxml_schema::orders::local::{COMMON_SLIDE_DATA, PRESENTATION};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, Tree};
use std::collections::BTreeSet;
use std::sync::Arc;

/// PresentationML's namespace.
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
/// The relationships namespace of attributes (`r:id`).
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// PowerPoint 2010's namespace (`p14:`).
const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
/// A slide's relationship type.
const REL_SLIDE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
/// A slide's modern comments' relationship type.
const REL_COMMENTS: &str = "http://schemas.microsoft.com/office/2018/10/relationships/comments";
/// The `p:ext` URI of PowerPoint 2010's sections.
pub(crate) const SECTIONS_URI: &str = "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}";
/// The `p:ext` URI of a slide's `p14:creationId`.
const CREATION_ID_URI: &str = "{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}";
/// The `p:ext` URI of a slide's modern comments.
const COMMENTS_URI: &str = "{6950BFC3-D8DA-4A85-94F7-54DA5524770B}";
/// The hyperlinks PowerPoint removes when the slide they jump to goes.
const HYPERLINKS: [&str; 3] = ["hlinkClick", "hlinkHover", "hlinkMouseOver"];

/// `package` with `slide_part` listed in `presentation` as slide `slide_id` at the 0-based
/// `index` (`None`: last), as 0.1's `insert_entry` lists one: the relationship first, then
/// the entry, then the sections.
///
/// # Errors
/// An index past the end; the package's.
pub fn with_listed(
    package: &Package,
    presentation: &str,
    slide_part: &str,
    slide_id: u32,
    index: Option<usize>,
) -> Result<Package, SlidesError> {
    let (package, rel_id) = with_relationship(package, presentation, REL_SLIDE, slide_part)?;
    let entry = Owned::named(Some("p"), "sldId", Some(P))
        .with_attr("id", &slide_id.to_string())
        .with_ns_attr(("r", R), "id", &rel_id);
    changed_presentation(&package, presentation, |root| place(root, entry, index))
}

/// `package` with slide `slide_id` moved to the 0-based `index` of the list (0.1's
/// `move_entry`): taken out of the list and its section, put back at `index`.
///
/// # Errors
/// A slide the list does not have, an index past the end; the package's.
pub fn with_moved(package: &Package, presentation: &str, slide_id: u32, index: usize) -> Result<Package, SlidesError> {
    changed_presentation(package, presentation, |root| {
        let entry = take_entry(root, slide_id)?;
        sections_remove(root, slide_id);
        place(root, entry, Some(index))
    })
}

/// `package` without slide `slide_id` (0.1's `delete_slide`): its entry, its section and
/// custom-show entries; every hyperlink elsewhere that jumped to it (the text or shape that
/// carried it stays, as PowerPoint leaves it); then the presentation's relationship to it,
/// its part and whatever only it used (its notes page, its charts, media no other slide
/// shows).
///
/// # Errors
/// A slide the list does not have; a part that refers to it otherwise than by a hyperlink
/// (refused rather than left dangling); the package's.
pub fn with_removed(package: &Package, presentation: &str, slide_id: u32) -> Result<Removed, SlidesError> {
    let mut rel_id = String::new();
    let package = changed_presentation(package, presentation, |root| {
        let entry = take_entry(root, slide_id)?.close();
        rel_id = ooxml_xml::view::attr_ns(&entry, R, "id").unwrap_or_default().to_owned();
        sections_remove(root, slide_id);
        drop_from_shows(root, &rel_id);
        Ok(())
    })?;
    let slide_part = package
        .relationships(presentation)?
        .get(&rel_id)
        .and_then(|r| r.target_part.clone())
        .ok_or_else(|| unwritable(format!("slide {slide_id} has no part")))?;
    let mut keep = reachable_from(&package, &slide_part);
    let mut removed = Removed {
        package: package.clone(),
        unreferenced: BTreeSet::from([slide_part.clone()]),
        // (what the slide leads to, found through their relationships)
        read: keep.iter().map(|part| ooxml_opc::name::rels_for(part)).collect(),
        extensions: BTreeSet::new(),
    };
    keep.insert(ooxml_opc::name::normalize(presentation));
    unlinked(&mut removed, &slide_part, &keep)?;
    let released = release(&removed.package, presentation, &[rel_id])?;
    removed.took(released);
    Ok(removed)
}

/// A slide taken out of the list ([`with_removed`]): the package without it, and what the
/// removal decided on -- as [`ooxml_opc::release::Released`] says, the parts it asked
/// whether anything still relates to (the slide among them: every part that linked to it
/// unlinked) and the relationships parts it read to tell -- which an edit that commits the
/// removal has read.
#[derive(Debug, Clone)]
pub struct Removed {
    /// The package without the slide.
    pub package: Package,
    /// The parts it asked whether anything still relates to.
    pub unreferenced: BTreeSet<String>,
    /// The parts it read to tell.
    pub read: BTreeSet<String>,
    /// The extensions whose `Default` it kept or dropped as some part, or none, is still
    /// named with one ([`ooxml_opc::release::Released::extensions`]).
    pub extensions: BTreeSet<String>,
}

impl Removed {
    /// `released` taken in: its package, and what it decided on.
    fn took(&mut self, released: ooxml_opc::release::Released) {
        self.package = released.package;
        self.unreferenced.extend(released.unreferenced);
        self.read.extend(released.read);
        self.extensions.extend(released.extensions);
    }
}

/// `package` with a copy of `slide_part` listed as slide `slide_id` at the 0-based `index`,
/// and the copy's part (0.1's `duplicate_slide`): the parts it relates to shared where
/// sharing is safe (its layout, media, linked slides) and copied where they are per-slide
/// state (its notes page, charts with their workbooks, diagrams, objects); a
/// `p14:creationId` of its own where the original has one; none of the original's comments.
/// What the copy was made from (the slide, its notes page, charts, workbooks, ... with
/// their relationships parts) is in [`Copied::read`].
///
/// # Errors
/// As [`with_listed`]; the package's.
pub fn with_copied(
    package: &Package,
    presentation: &str,
    slide_part: &str,
    slide_id: u32,
    index: Option<usize>,
) -> Result<Copied, SlidesError> {
    let copied = with_copied_keeping_id(package, presentation, slide_part, slide_id, index)?;
    let package = with_creation_id_renewed(&copied.package, &copied.part, slide_id)?;
    Ok(Copied { package, ..copied })
}

/// [`with_copied`] with the copy's `p14:creationId` the original's still: for a caller that
/// gives it one of its own next ([`with_creation_id_among`]).
pub(crate) fn with_copied_keeping_id(
    package: &Package,
    presentation: &str,
    slide_part: &str,
    slide_id: u32,
    index: Option<usize>,
) -> Result<Copied, SlidesError> {
    let Copied { package, part, read } = with_copy_sharing(package, slide_part, &shared_on_duplicate)?;
    let package = with_listed(&package, presentation, &part, slide_id, index)?;
    let package = without_comments(&package, &part)?;
    Ok(Copied { package, part, read })
}

/// Every part `part` leads to, itself included, through relationships to parts the package
/// has (0.1's `reachable_from`).
#[must_use]
pub fn reachable_from(package: &Package, part: &str) -> BTreeSet<String> {
    let first = ooxml_opc::name::normalize(part);
    let mut seen = BTreeSet::from([first.clone()]);
    let mut pending = vec![first];
    while let Some(next) = pending.pop() {
        let Ok(related) = package.relationships(&next) else {
            continue;
        };
        for target in related.iter().filter_map(|r| r.target_part.as_ref()) {
            if package.has_part(target) && seen.insert(target.clone()) {
                pending.push(target.clone());
            }
        }
    }
    seen
}

/// `package` with `presentation`'s root changed by `change`.
fn changed_presentation(
    package: &Package,
    presentation: &str,
    change: impl FnOnce(&mut Owned) -> Result<(), SlidesError>,
) -> Result<Package, SlidesError> {
    let tree = xml(package, presentation)?;
    let mut root = Owned::open(tree.root());
    change(&mut root)?;
    Ok(package.with_tree(presentation, tree.with_root(Arc::new(root.close())))?)
}

/// `part`'s tree.
fn xml(package: &Package, part: &str) -> Result<Tree, SlidesError> {
    package
        .tree(part)?
        .ok_or_else(|| unwritable(format!("{part} is not XML")))
}

/// The error of a slide list that cannot be changed so.
fn unwritable(message: String) -> SlidesError {
    SlidesError::Unwritable(message)
}

/// The places of the list's entries (`p:sldIdLst/p:sldId`), and the list's place.
fn entries(root: &Owned) -> Option<(usize, Vec<usize>)> {
    let list = root.place("sldIdLst")?;
    let read = root.read(list)?;
    let places = Owned::open(&read).places("sldId");
    Some((list, places))
}

/// Entry `slide_id`, taken out of the list (the text around it stays, as 0.1's `remove`
/// keeps a tail).
fn take_entry(root: &mut Owned, slide_id: u32) -> Result<Owned, SlidesError> {
    let wanted = slide_id.to_string();
    let missing = || unwritable(format!("no slide with id {slide_id}"));
    let list = root.child("sldIdLst").ok_or_else(missing)?;
    let at = list
        .places("sldId")
        .into_iter()
        .find(|&k| list.read(k).is_some_and(|e| attr(&e, "id") == Some(wanted.as_str())))
        .ok_or_else(missing)?;
    list.remove(at).ok_or_else(missing)
}

/// `entry` put at the 0-based `index` of the list (`None`: last), and into the sections
/// (0.1's `_place`).
fn place(root: &mut Owned, entry: Owned, index: Option<usize>) -> Result<(), SlidesError> {
    let id: u32 = entry.attr("id").and_then(|i| i.parse().ok()).unwrap_or_default();
    let (ids, count) = match entries(root) {
        Some((list, places)) => {
            let read = root.read(list);
            let ids: Vec<Option<u32>> = places
                .iter()
                .map(|&k| {
                    read.as_ref()
                        .and_then(|l| l.children().get(k).and_then(|n| n.as_element().cloned()))
                        .and_then(|e| attr(&e, "id").and_then(|i| i.parse().ok()))
                })
                .collect();
            let count = places.len();
            (ids, count)
        }
        None => (Vec::new(), 0),
    };
    let position = index.unwrap_or(count);
    if position > count {
        return Err(unwritable(format!("slide index {position} out of range 0..{count}")));
    }
    let list = root.child_or_insert("sldIdLst", Some(PRESENTATION), || {
        Owned::named(Some("p"), "sldIdLst", Some(P))
    });
    let places = list.places("sldId");
    match (places.get(position), places.last()) {
        (Some(&at), _) => list.insert(at, entry),
        (None, Some(&last)) => {
            let at = list.after(last);
            list.insert(at, entry);
        }
        (None, None) => list.insert(0, entry),
    }
    let predecessor = position.checked_sub(1).and_then(|k| ids.get(k).copied().flatten());
    sections_insert(root, id, predecessor);
    Ok(())
}

/// Each section's `p14:sldIdLst`, in order, opened by `visit` (0.1's `_section_lists`: one
/// is made in a section without).
fn each_section_list(root: &mut Owned, mut visit: impl FnMut(&mut Owned) -> bool) {
    let Some(extensions) = root.child("extLst") else {
        return;
    };
    for at in extensions.places("ext") {
        let Some(ext) = extensions.at(at) else { continue };
        if ext.attr("uri") != Some(SECTIONS_URI) {
            continue;
        }
        for list_at in ext.places("sectionLst") {
            let Some(sections) = ext.at(list_at) else { continue };
            for section_at in sections.places("section") {
                let Some(section) = sections.at(section_at) else {
                    continue;
                };
                if section.place("sldIdLst").is_none() {
                    let at = section.place("extLst").unwrap_or(usize::MAX);
                    section.insert(at, Owned::named(Some("p14"), "sldIdLst", Some(P14)));
                }
                if let Some(ids) = section.child("sldIdLst") {
                    if visit(ids) {
                        return;
                    }
                }
            }
        }
    }
}

/// Slide `slide_id` out of every section.
fn sections_remove(root: &mut Owned, slide_id: u32) {
    let wanted = slide_id.to_string();
    each_section_list(root, |ids| {
        for at in ids.places("sldId").into_iter().rev() {
            if ids.read(at).is_some_and(|e| attr(&e, "id") == Some(wanted.as_str())) {
                ids.remove(at);
            }
        }
        false
    });
}

/// Slide `slide_id` into its predecessor's section right after it, or first in the first
/// section where it is first (0.1's `_sections_insert`).
fn sections_insert(root: &mut Owned, slide_id: u32, predecessor: Option<u32>) {
    let entry = || Owned::named(Some("p14"), "sldId", Some(P14)).with_attr("id", &slide_id.to_string());
    let mut placed = false;
    if let Some(predecessor) = predecessor.map(|p| p.to_string()) {
        each_section_list(root, |ids| {
            let found = ids.places("sldId").into_iter().find(|&at| {
                ids.read(at)
                    .is_some_and(|e| attr(&e, "id") == Some(predecessor.as_str()))
            });
            if let Some(at) = found {
                let after = ids.after(at);
                ids.insert(after, entry());
                placed = true;
            }
            placed
        });
    }
    if !placed {
        each_section_list(root, |ids| {
            let at = ids.first_after_text();
            ids.insert(at, entry());
            true
        });
    }
}

/// Every custom show's `p:sld` naming `rel_id`, removed.
fn drop_from_shows(root: &mut Owned, rel_id: &str) {
    fn walk(element: &mut Owned, rel_id: &str) {
        for (at, name) in element.elements().into_iter().rev() {
            let named = name == "sld"
                && element
                    .read(at)
                    .is_some_and(|e| ooxml_xml::view::attr_ns(&e, R, "id") == Some(rel_id));
            if named {
                element.remove(at);
            } else if let Some(child) = element.at(at) {
                walk(child, rel_id);
            }
        }
    }
    if let Some(shows) = root.child("custShowLst") {
        walk(shows, rel_id);
    }
}

/// `removed`'s package without the hyperlinks that jump to `slide_part` from the parts not
/// in `keep` (0.1's `unlink_references`), and without their relationships; each part that
/// related to it read.
fn unlinked(removed: &mut Removed, slide_part: &str, keep: &BTreeSet<String>) -> Result<(), SlidesError> {
    let sources = relationship_sources(&removed.package, slide_part);
    for (source, id) in sources {
        removed.read.insert(ooxml_opc::name::rels_for(&source));
        if keep.contains(&source) || source.is_empty() {
            continue;
        }
        let mut out = removed.package.clone();
        if let Some(tree) = out.tree(&source)? {
            let mut refused = None;
            let root = without_holders(tree.root(), &id, &mut refused);
            if let Some(name) = refused {
                return Err(unwritable(format!(
                    "{source} refers to {slide_part} through <{name}>, which cannot be unlinked safely"
                )));
            }
            if let Some(root) = root {
                out = out.with_tree(&source, tree.with_root(Arc::new(root)))?;
            }
        }
        removed.took(release(&out, &source, std::slice::from_ref(&id))?);
    }
    Ok(())
}

/// `element` without its descendants holding relationship `id` in an `r:` attribute (each a
/// hyperlink, else `refused` names it); `None` where it holds none.
fn without_holders(element: &Element, id: &str, refused: &mut Option<String>) -> Option<Element> {
    let holds = |e: &Element| {
        e.attributes()
            .iter()
            .any(|a| a.name.namespace() == Some(R) && &*a.value == id)
    };
    let mut owned = Owned::open(element);
    let mut changed = false;
    for (at, name) in owned.elements().into_iter().rev() {
        let Some(read) = owned.read(at) else { continue };
        if holds(&read) {
            if !HYPERLINKS.contains(&name.as_str()) && refused.is_none() {
                *refused = Some(name.clone());
            }
            owned.remove(at);
            changed = true;
        } else if let Some(inner) = without_holders(&read, id, refused) {
            owned.remove(at);
            owned.insert(at, Owned::open(&inner));
            changed = true;
        }
    }
    changed.then(|| owned.close())
}

/// `package` with the slide `part`'s `p14:creationId` made its own where it carries one (0.1's
/// `renew_creation_id`): the CRC-32 of `<part>:<salt>`, stepped past the values other
/// slides use.
pub(crate) fn with_creation_id_renewed(package: &Package, part: &str, salt: u32) -> Result<Package, SlidesError> {
    with_creation_id_from(package, part, format!("{part}:{salt}").as_bytes(), false)
}

/// `package` with the slide `part`'s `p14:creationId` the CRC-32 of `seed`, stepped past the
/// values the deck's slides use; where it carries none, one added when `add` (last in
/// `p:cSld`'s `p:extLst`), else the package as it is.
pub(crate) fn with_creation_id_from(
    package: &Package,
    part: &str,
    seed: &[u8],
    add: bool,
) -> Result<Package, SlidesError> {
    if !add && creation_id_of(xml(package, part)?.root()).is_none() {
        return Ok(package.clone());
    }
    with_creation_id_among(package, part, seed, add, &mut creation_ids(package)?)
}

/// The `p14:creationId` values the deck's slides use: what [`with_creation_id_among`] steps
/// past, read once for a run of slides given ids.
pub(crate) fn creation_ids(package: &Package) -> Result<BTreeSet<String>, SlidesError> {
    let mut used = BTreeSet::new();
    for other in slide_parts(package)? {
        if let Some(other) = package.tree(&other)? {
            collect_creation_ids(other.root(), &mut used);
        }
    }
    Ok(used)
}

/// [`with_creation_id_from`] stepping past `used` (the deck's values, [`creation_ids`], with
/// those given since) and the slide `part`'s own, the value given added to `used`.
pub(crate) fn with_creation_id_among(
    package: &Package,
    part: &str,
    seed: &[u8],
    add: bool,
    used: &mut BTreeSet<String>,
) -> Result<Package, SlidesError> {
    let tree = xml(package, part)?;
    if !add && creation_id_of(tree.root()).is_none() {
        return Ok(package.clone());
    }
    collect_creation_ids(tree.root(), used);
    let mut value = u64::from(ooxml_zip::crc32(seed));
    if value == 0 {
        value = 1;
    }
    while used.contains(&value.to_string()) {
        value = (value * 2_654_435_761 + 1) % 4_294_967_296;
        if value == 0 {
            value = 1;
        }
    }
    // (one where PowerPoint has it, and none left where it has not: never two that differ)
    let mut root = Owned::open(tree.root());
    if let Some(slide) = root.child("cSld") {
        without_creation_id(slide);
        let id = Owned::named(Some("p14"), "creationId", Some(P14))
            .declaring("p14", P14)
            .with_attr("val", &value.to_string());
        let ext = Owned::named(Some("p"), "ext", Some(P))
            .with_attr("uri", CREATION_ID_URI)
            .with(id);
        let list = slide.child_or_insert("extLst", Some(COMMON_SLIDE_DATA), || {
            Owned::named(Some("p"), "extLst", Some(P))
        });
        list.push(ext);
        without_creation_id(&mut root);
    }
    used.insert(value.to_string());
    Ok(package.with_tree(part, tree.with_root(Arc::new(root.close())))?)
}

/// `holder` without its `p:extLst/p:ext[creationId]`, nor the list where that was all.
fn without_creation_id(holder: &mut Owned) {
    let Some(at) = holder.place("extLst") else { return };
    let Some(list) = holder.at(at) else { return };
    for ext in list.places("ext").into_iter().rev() {
        if list.read(ext).is_some_and(|e| attr(&e, "uri") == Some(CREATION_ID_URI)) {
            list.remove(ext);
        }
    }
    if list.elements().is_empty() {
        holder.remove(at);
    }
}

/// A slide's `p14:creationId@val` (its root `p:sld`), where it has one: in `p:cSld`'s
/// `p:extLst`, where PowerPoint has it (measured, 16.106), else in the slide's own, where these
/// tools wrote it before 2026-12-25.
pub(crate) fn creation_id_of(root: &Element) -> Option<String> {
    let of = |holder: &Element| {
        let (_, list) = indexed(holder, "extLst").into_iter().next()?;
        let exts = indexed(&list, "ext").into_iter().map(|(_, ext)| ext);
        let mut exts = exts.filter(|e| attr(e, "uri") == Some(CREATION_ID_URI));
        exts.find_map(|e| child(&e, "creationId").and_then(|id| attr(id, "val").map(str::to_owned)))
    };
    child(root, "cSld").and_then(of).or_else(|| of(root))
}

/// `element`'s element children named `name`, with their places among its children.
fn indexed(element: &Element, name: &str) -> Vec<(usize, Element)> {
    element
        .children()
        .iter()
        .enumerate()
        .filter_map(|(k, n)| n.as_element().filter(|e| local(e) == name).map(|e| (k, (**e).clone())))
        .collect()
}

/// Every `p14:creationId@val` in `element`.
fn collect_creation_ids(element: &Element, out: &mut BTreeSet<String>) {
    if local(element) == "creationId" && element.name().namespace() == Some(P14) {
        if let Some(value) = attr(element, "val") {
            out.insert(value.to_owned());
        }
    }
    for inner in element.child_elements() {
        collect_creation_ids(inner, out);
    }
}

/// The deck's slide parts, in list order.
fn slide_parts(package: &Package) -> Result<Vec<String>, SlidesError> {
    let deck = crate::Deck::read(package.clone())?;
    Ok(deck.slides().iter().map(|s| s.part.clone()).collect())
}

/// `package` with the slide `part`'s comments dropped (0.1's `drop_comments`): its comments
/// `p:ext` (and an `p:extLst` left empty), and its comments relationship released.
pub(crate) fn without_comments(package: &Package, part: &str) -> Result<Package, SlidesError> {
    let tree = xml(package, part)?;
    let mut root = Owned::open(tree.root());
    let mut changed = false;
    if let Some(list_at) = root.place("extLst") {
        if let Some(list) = root.at(list_at) {
            for at in list.places("ext").into_iter().rev() {
                if list.read(at).is_some_and(|e| attr(&e, "uri") == Some(COMMENTS_URI)) {
                    list.remove(at);
                    changed = true;
                }
            }
        }
        if root.read(list_at).is_some_and(|l| l.child_elements().next().is_none()) {
            root.remove(list_at);
            changed = true;
        }
    }
    let mut package = package.clone();
    if changed {
        package = package.with_tree(part, tree.with_root(Arc::new(root.close())))?;
    }
    let ids: Vec<String> = package
        .relationships(part)?
        .iter()
        .filter(|r| r.rel_type == REL_COMMENTS)
        .map(|r| r.id.clone())
        .collect();
    if ids.is_empty() {
        return Ok(package);
    }
    Ok(release(&package, part, &ids)?.package)
}

#[cfg(test)]
mod tests;
