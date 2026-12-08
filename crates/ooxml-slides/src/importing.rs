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
//! Must not: choose the layout (the caller maps it by name), draw a slide id, change the
//! source package, or write a slide's text or its facts.

use crate::new_parts::notes::{ensure_master, CT_NOTES_SLIDE};
use crate::new_parts::{R, REL};
use crate::slide_list::{with_creation_id_renewed, with_listed, without_comments};
use crate::{ShapeIndex, SlidesError};
use ooxml_opc::import::{Importer, Route, Rules};
use ooxml_opc::write::{unused_name, with_override};
use ooxml_opc::{Package, Relationship};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr_ns, local};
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
    /// The deck's layout the copy goes on.
    pub layout: &'a str,
    /// The copy's slide id (from the deck's ledger).
    pub slide_id: u32,
    /// Its 0-based place in the list (`None`: last).
    pub index: Option<usize>,
    /// The language a new notes master's text is in.
    pub language: &'a str,
    /// The slide size, EMU (a new notes master's slide image).
    pub size: (i64, i64),
}

/// What an import made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    /// The new slide part.
    pub part: String,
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
    let part = unused_name(package, "ppt/slides/slide{n}.xml");
    let bytes = importer.bytes(package, import.slide)?;
    let out = with_override(&package.with_bytes(&part, bytes), &part, CT_SLIDE)?;
    let mut jumps: Vec<String> = Vec::new();
    let mut notes_failed = None;
    let out = importer.relationships(out, import.slide, &part, &mut |importer, now, relationship| {
        let kind = relationship.rel_type.strip_prefix(REL).unwrap_or_default();
        match kind {
            "slideLayout" => Ok((now.clone(), Route::To(import.layout.to_owned()))),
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
    Ok((out, Imported { part, dropped_links }))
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
