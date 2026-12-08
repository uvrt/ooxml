//! Owns: a slide of another deck copied into a deck (pptx-agent 0.1's `edit/importing.py`,
//! `import_slide` onto a layout the deck has): the slide part with everything it relates to,
//! through `ooxml_opc::import` -- pictures and other media imported once by their bytes,
//! charts with their workbooks, diagrams, tags, external links -- and its notes page (on the
//! deck's notes master, added where the deck has none); its layout relationship pointed at
//! the deck's layout; not copied: comments, and links that jump to another slide of the
//! source deck (taken off their text or shape, the shapes reported); then the slide listed,
//! given a `p14:creationId` of its own and none of its comments' traces. Shape names and ids
//! stay as they are.
//!
//! Onto a layout the deck lacks, the source's layout comes in (`bring_layout`): onto the deck's
//! master of the same name, else with the source's master and its theme, listing only that
//! layout ([`Onto::Brought`]).
//!
//! Must not: choose the layout (the caller maps it by name), draw a slide id, change the
//! source package, or write a slide's text or its facts.

use crate::ids::TEMPLATE_ID_BASE;
use crate::new_parts::notes::{ensure_master, CT_NOTES_SLIDE};
use crate::new_parts::{p, CT, R, REL};
use crate::slide_list::{with_creation_id_renewed, with_listed, without_comments};
use crate::{ShapeIndex, SlidesError};
use ooxml_opc::import::{Importer, Route, Rules};
use ooxml_opc::write::{unused_name, with_override, with_relationship};
use ooxml_opc::{Package, Relationship};
use ooxml_schema::orders::local::PRESENTATION;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, attr_ns, child, elements, local};
use ooxml_xml::Element;
use std::sync::Arc;

/// A slide part's content type.
const CT_SLIDE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";
/// The comments relationships (legacy and modern): the original's review, never copied.
const COMMENTS: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments",
    "http://schemas.microsoft.com/office/2018/10/relationships/comments",
];
/// The kinds a part copied as it is may not carry (0.1's `_STRUCTURAL` and a slide).
const STRUCTURAL: [&str; 6] = [
    "slideLayout",
    "slideMaster",
    "notesSlide",
    "notesMaster",
    "theme",
    "slide",
];
/// The shape elements of a shape tree: a group's members are their own owners.
const SHAPES: [&str; 6] = ["sp", "pic", "cxnSp", "grpSp", "graphicFrame", "contentPart"];

/// What the source slide is copied as, and where.
pub struct SlideImport<'a> {
    /// The deck's presentation part.
    pub presentation: &'a str,
    /// The source deck's package (only read).
    pub source: &'a Package,
    /// The source slide's part.
    pub slide: &'a str,
    /// The layout the copy goes on.
    pub onto: Onto<'a>,
    /// The copy's slide id (from the deck's ledger).
    pub slide_id: u32,
    /// Its 0-based place in the list (`None`: last).
    pub index: Option<usize>,
    /// The language a new notes master's text is in.
    pub language: &'a str,
    /// The slide size, EMU (a new notes master's slide image).
    pub size: (i64, i64),
}

/// The layout an imported slide goes on.
#[derive(Debug, Clone, Copy)]
pub enum Onto<'a> {
    /// The deck's layout (its part).
    Layout(&'a str),
    /// The source's layout (its part) copied in (0.1's `bring_layout`): onto the deck's
    /// master `master` (its part), the master of the same name; `None`: the source's master
    /// (`source_master`, its part) copied in too, its theme with it.
    Brought {
        /// The source's layout.
        layout: &'a str,
        /// The deck's master of the source layout's master's name.
        master: Option<&'a str>,
        /// The source layout's master.
        source_master: &'a str,
    },
}

/// What an import made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    /// The new slide part.
    pub part: String,
    /// The layout it is on.
    pub layout: String,
    /// What came in with it besides the slide: `master` (the source's, its theme with it)
    /// and `layout`, in that order; empty onto a layout the deck had.
    pub brought: Vec<&'static str>,
    /// The local ids of the shapes whose link to another slide of the source deck was taken
    /// off, in document order.
    pub dropped_links: Vec<String>,
}

/// `package` with the slide `import.slide` of `import.source` copied in and listed (0.1's
/// `import_slide` onto an existing layout), and what that made.
///
/// # Errors
/// A source part that is missing, over the deck's limits, not XML, or that relates to a part
/// that cannot be copied into another deck; the deck's.
pub fn with_imported(package: &Package, import: &SlideImport<'_>) -> Result<(Package, Imported), SlidesError> {
    let refused = |r: &Relationship| STRUCTURAL.iter().any(|kind| r.rel_type == format!("{REL}{kind}"));
    let media = |part: &str| part.starts_with("ppt/media/");
    let mut importer = Importer::new(
        import.source,
        Rules {
            refused: &refused,
            shared_by_bytes: &media,
        },
    )?;
    let mut brought = Vec::new();
    let (package, layout) = match import.onto {
        Onto::Layout(layout) => (package.clone(), layout.to_owned()),
        Onto::Brought {
            layout,
            master,
            source_master,
        } => {
            let (out, master) = match master {
                Some(master) => (package.clone(), master.to_owned()),
                None => {
                    brought.push("master");
                    brought_master(&mut importer, package, import.presentation, source_master)?
                }
            };
            brought.push("layout");
            brought_layout(&mut importer, &out, import.presentation, layout, &master)?
        }
    };
    let package = &package;
    let part = unused_name(package, "ppt/slides/slide{n}.xml");
    let bytes = importer.bytes(package, import.slide)?;
    let out = with_override(&package.with_bytes(&part, bytes), &part, CT_SLIDE)?;
    let mut jumps: Vec<String> = Vec::new();
    let mut notes_failed = None;
    let out = importer.relationships(out, import.slide, &part, &mut |importer, now, relationship| {
        let kind = relationship.rel_type.strip_prefix(REL).unwrap_or_default();
        match kind {
            "slideLayout" => Ok((now.clone(), Route::To(layout.clone()))),
            "slide" => {
                jumps.push(relationship.id.clone());
                Ok((now.clone(), Route::Drop))
            }
            "notesSlide" => match notes_imported(importer, now, relationship, &part, import) {
                Ok(done) => Ok(done),
                Err(SlidesError::Package(error)) => Err(error),
                Err(other) => {
                    notes_failed = Some(other);
                    Ok((now.clone(), Route::Drop))
                }
            },
            _ if COMMENTS.contains(&relationship.rel_type.as_str()) => Ok((now.clone(), Route::Drop)),
            _ => importer.followed(now, relationship),
        }
    })?;
    if let Some(error) = notes_failed {
        return Err(error);
    }
    let (out, dropped_links) = without_jumps(&out, &part, &jumps)?;
    let out = without_comments(&out, &part)?;
    let out = with_listed(&out, import.presentation, &part, import.slide_id, import.index)?;
    let out = with_creation_id_renewed(&out, &part, import.slide_id)?;
    Ok((
        out,
        Imported {
            part,
            layout,
            brought,
            dropped_links,
        },
    ))
}

/// `package` with the source's layout `layout` copied onto its master `master` and listed
/// last there (0.1's `_bring_layout` and `_list_layout`), and the copy's part.
fn brought_layout(
    importer: &mut Importer<'_>,
    package: &Package,
    presentation: &str,
    layout: &str,
    master: &str,
) -> Result<(Package, String), SlidesError> {
    let part = unused_name(package, "ppt/slideLayouts/slideLayout{n}.xml");
    let bytes = importer.bytes(package, layout)?;
    let out = with_override(
        &package.with_bytes(&part, bytes),
        &part,
        &format!("{CT}presentationml.slideLayout+xml"),
    )?;
    let out = importer.relationships(out, layout, &part, &mut |importer, now, relationship| {
        if relationship.rel_type == format!("{REL}slideMaster") {
            return Ok((now.clone(), Route::To(master.to_owned())));
        }
        importer.followed(now, relationship)
    })?;
    let (out, rel_id) = with_relationship(&out, master, &format!("{REL}slideLayout"), &part)?;
    let out = if out
        .relationships(&part)?
        .targets_of_type(&format!("{REL}slideMaster"))
        .next()
        .is_none()
    {
        with_relationship(&out, &part, &format!("{REL}slideMaster"), master)?.0
    } else {
        out
    };
    let entry = p("sldLayoutId")
        .with_attr("id", &next_template_id(&out, presentation)?.to_string())
        .with_ns_attr(("r", R), "id", &rel_id);
    let tree = out
        .tree(master)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{master} is not XML")))?;
    let mut root = Owned::open(tree.root());
    match root.place("sldLayoutIdLst") {
        Some(at) => {
            if let Some(list) = root.at(at) {
                list.push(entry);
            }
        }
        None => {
            let at = root.place("clrMap").or_else(|| root.place("cSld")).map_or(0, |k| k + 1);
            root.insert(at, p("sldLayoutIdLst").with(entry));
        }
    }
    let out = out.with_tree(master, tree.with_root(Arc::new(root.close())))?;
    Ok((out, part))
}

/// `package` with the source's master `master` copied in, its theme with it, listing none of
/// its layouts yet, and listed last in the presentation (0.1's `_bring_master`); its part.
fn brought_master(
    importer: &mut Importer<'_>,
    package: &Package,
    presentation: &str,
    master: &str,
) -> Result<(Package, String), SlidesError> {
    let part = unused_name(package, "ppt/slideMasters/slideMaster{n}.xml");
    let bytes = importer.bytes(package, master)?;
    let tree = ooxml_xml::parse(&bytes, &package.limits().xml).map_err(|error| ooxml_opc::OpcError::Xml {
        part: master.to_owned(),
        error,
    })?;
    let mut root = Owned::open(tree.root());
    if let Some(at) = root.place("sldLayoutIdLst") {
        if let Some(list) = root.at(at) {
            for entry in list.places("sldLayoutId").into_iter().rev() {
                list.remove(entry);
            }
        }
    }
    let out = package.with_new_tree(&part, tree.with_root(Arc::new(root.close())));
    let out = with_override(&out, &part, &format!("{CT}presentationml.slideMaster+xml"))?;
    let out = importer.relationships(out, master, &part, &mut |importer, now, relationship| {
        if relationship.rel_type == format!("{REL}slideLayout") {
            return Ok((now.clone(), Route::Drop));
        }
        importer.followed(now, relationship)
    })?;
    let (out, rel_id) = with_relationship(&out, presentation, &format!("{REL}slideMaster"), &part)?;
    let entry = p("sldMasterId")
        .with_attr("id", &next_template_id(&out, presentation)?.to_string())
        .with_ns_attr(("r", R), "id", &rel_id);
    let tree = out
        .tree(presentation)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{presentation} is not XML")))?;
    let mut root = Owned::open(tree.root());
    let list = root.child_or_insert("sldMasterIdLst", Some(PRESENTATION), || p("sldMasterIdLst"));
    list.push(entry);
    let out = out.with_tree(presentation, tree.with_root(Arc::new(root.close())))?;
    Ok((out, part))
}

/// One more than the largest `sldMasterId` or `sldLayoutId` of the deck: they share one id
/// space (0.1's `_next_template_id`).
fn next_template_id(package: &Package, presentation: &str) -> Result<u64, SlidesError> {
    let whole = |e: &Element| {
        attr(e, "id")
            .filter(|v| v.chars().all(|c| c.is_ascii_digit()))
            .and_then(|v| v.parse::<u64>().ok())
    };
    let mut used = vec![TEMPLATE_ID_BASE - 1];
    let Some(tree) = package.tree(presentation)? else {
        return Ok(TEMPLATE_ID_BASE);
    };
    let related = package.relationships(presentation)?;
    for entry in child(tree.root(), "sldMasterIdLst")
        .into_iter()
        .flat_map(|l| elements(l).filter(|e| local(e) == "sldMasterId"))
    {
        used.extend(whole(entry));
        let master = attr_ns(entry, R, "id")
            .and_then(|id| related.get(id))
            .and_then(|r| r.target_part.clone());
        let Some(root) = master.map(|m| package.tree(&m)).transpose()?.flatten() else {
            continue;
        };
        for layout in child(root.root(), "sldLayoutIdLst")
            .into_iter()
            .flat_map(|l| elements(l).filter(|e| local(e) == "sldLayoutId"))
        {
            used.extend(whole(layout));
        }
    }
    Ok(used.into_iter().max().unwrap_or(TEMPLATE_ID_BASE - 1) + 1)
}

/// The source's notes page copied for the new slide `slide_part`, on the deck's notes
/// master (0.1's `_import_notes`); left out where the source has none.
fn notes_imported(
    importer: &mut Importer<'_>,
    package: &Package,
    relationship: &Relationship,
    slide_part: &str,
    import: &SlideImport<'_>,
) -> Result<(Package, Route), SlidesError> {
    let Some(notes) = relationship
        .target_part
        .as_deref()
        .filter(|n| importer.source().has_part(n))
    else {
        return Ok((package.clone(), Route::Drop));
    };
    let (out, master) = ensure_master(package, import.presentation, import.language, import.size)?;
    let part = unused_name(&out, "ppt/notesSlides/notesSlide{n}.xml");
    let bytes = importer.bytes(&out, notes)?;
    let out = with_override(&out.with_bytes(&part, bytes), &part, CT_NOTES_SLIDE)?;
    let out = importer.relationships(out, notes, &part, &mut |importer, now, related| match related
        .rel_type
        .strip_prefix(REL)
        .unwrap_or_default()
    {
        "notesMaster" => Ok((now.clone(), Route::To(master.clone()))),
        "slide" => Ok((now.clone(), Route::To(slide_part.to_owned()))),
        _ => importer.followed(now, related),
    })?;
    Ok((out, Route::To(part)))
}

/// `package` with the links of the slide `part` that name `ids` (jumps to the source's
/// slides) taken off, and the local ids of the shapes that had one, in document order
/// (0.1's `_drop_jumps`: a link's shape is the nearest one whose parent is the tree or a
/// group).
fn without_jumps(package: &Package, part: &str, ids: &[String]) -> Result<(Package, Vec<String>), SlidesError> {
    if ids.is_empty() {
        return Ok((package.clone(), Vec::new()));
    }
    let tree = package
        .tree(part)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{part} is not XML")))?;
    let root = tree.root();
    let owners: Vec<String> = ShapeIndex::of_part(root)
        .shapes()
        .iter()
        .filter(|indexed| crate::reshape::shape_at(root, &indexed.path).is_some_and(|shape| carries(shape, ids, true)))
        .map(|indexed| indexed.local.clone())
        .collect();
    let mut owned = Owned::open(root);
    unlinked(&mut owned, ids);
    let package = package.with_tree(part, tree.with_root(Arc::new(owned.close())))?;
    Ok((package, owners))
}

/// Whether `element` (a shape: not its members) or what it holds names one of `ids`.
fn carries(element: &Element, ids: &[String], shape: bool) -> bool {
    if !shape && SHAPES.contains(&local(element)) {
        return false;
    }
    if attr_ns(element, R, "id").is_some_and(|id| ids.iter().any(|i| i == id)) {
        return true;
    }
    element.child_elements().any(|inner| carries(inner, ids, false))
}

/// `element` without the elements under it that name one of `ids` (their tails kept).
fn unlinked(element: &mut Owned, ids: &[String]) {
    for (at, _) in element.elements().into_iter().rev() {
        let Some(read) = element.read(at) else { continue };
        if attr_ns(&read, R, "id").is_some_and(|id| ids.iter().any(|i| i == id)) {
            element.remove(at);
        } else if names_any(&read, ids) {
            if let Some(inner) = element.at(at) {
                unlinked(inner, ids);
            }
        }
    }
}

/// Whether anything under `element` names one of `ids`.
fn names_any(element: &Element, ids: &[String]) -> bool {
    element
        .child_elements()
        .any(|inner| attr_ns(inner, R, "id").is_some_and(|id| ids.iter().any(|i| i == id)) || names_any(inner, ids))
}
