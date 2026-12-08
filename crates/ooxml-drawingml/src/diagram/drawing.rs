//! Owns: a SmartArt diagram's cached drawing (`dsp:drawing`), the shapes the application last
//! laid the diagram out as, read for every format's painter (ooxml-common's
//! `drawingml/diagram.py`): the drawing part found from the part the diagram's frame sits in
//! and the data model it names ([`drawing_part`]), its `dsp:spTree` read as a shape tree, and
//! the space its shapes were laid out in ([`CachedDrawing::child_transform`]).
//!
//! Must not: resolve a shape's colours, styles or text (each format resolves them by its own
//! rules: the slide resolver, Word's diagram reading), lay a diagram out from its data, or
//! paint.

use crate::drawable::Transform;
use crate::read::geometry::group_xfrms;
use crate::read::tree::{shape_tree, Compatibility};
use crate::tree::Node;
use ooxml_opc::Package;
use ooxml_schema::a;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Element;
use ooxml_xml::Tree;

/// The relationship from a data model to its cached drawing, in Microsoft's and the
/// transitional spelling.
const DRAWING_TYPES: [&str; 2] = [
    "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing",
    "http://purl.oclc.org/ooxml/officeDocument/relationships/diagramDrawing",
];
/// The relationship from the part a frame sits in to a diagram's data model.
const DATA_TYPES: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData",
    "http://purl.oclc.org/ooxml/officeDocument/relationships/diagramData",
];
/// The relationship types' namespace and what ISO/IEC 29500 Strict names it.
const REL_TRANSITIONAL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const REL_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/";

/// Whether `written` is the relationship type `kind`, or the type a strict document writes
/// for it.
fn type_is(written: &str, kind: &str) -> bool {
    written == kind
        || kind
            .strip_prefix(REL_TRANSITIONAL)
            .is_some_and(|k| written.strip_prefix(REL_STRICT) == Some(k))
}

/// The target of `owner`'s relationship `id`.
fn related(package: &Package, owner: &str, id: &str) -> Option<String> {
    package.relationships(owner).ok()?.get(id)?.target_part.clone()
}

/// The targets of `owner`'s relationships of `kind`, in order.
fn related_of_type(package: &Package, owner: &str, kind: &str) -> Vec<String> {
    package
        .relationships(owner)
        .map(|rels| {
            rels.iter()
                .filter(|r| type_is(&r.rel_type, kind))
                .filter_map(|r| r.target_part.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// `dsp:dataModelExt@relId` in the data model part, where it states one.
fn data_model_drawing_id(package: &Package, data_part: &str) -> Option<String> {
    fn find(e: &Element) -> Option<String> {
        if local(e) == "dataModelExt" {
            if let Some(id) = attr(e, "relId").filter(|i| !i.is_empty()) {
                return Some(id.to_owned());
            }
        }
        elements(e).find_map(find)
    }
    let tree = package.tree(data_part).ok().flatten()?;
    find(tree.root())
}

/// The cached drawing that belongs to the diagram whose data model is `data_part`, from
/// the part the frame sits in (ooxml-common's `diagram_drawing_part`): the data model's
/// `dsp:dataModelExt@relId` resolved against the owner, else the data model's own
/// relationship, else the owner's one diagram drawing no other data model names.
#[must_use]
pub fn drawing_part(package: &Package, owner: &str, data_part: &str) -> Option<String> {
    if let Some(id) = data_model_drawing_id(package, data_part) {
        if let Some(target) = related(package, owner, &id).filter(|t| package.has_part(t)) {
            return Some(target);
        }
    }
    for kind in DRAWING_TYPES {
        if let Some(target) = related_of_type(package, data_part, kind).into_iter().next() {
            if package.has_part(&target) {
                return Some(target);
            }
        }
    }
    let candidates: Vec<String> = DRAWING_TYPES
        .iter()
        .flat_map(|kind| related_of_type(package, owner, kind))
        .filter(|t| package.has_part(t))
        .collect();
    let [only] = candidates.as_slice() else {
        return None;
    };
    let mut claimed = Vec::new();
    for kind in DATA_TYPES {
        for other in related_of_type(package, owner, kind) {
            if other == data_part || !package.has_part(&other) {
                continue;
            }
            if let Some(target) = data_model_drawing_id(package, &other).and_then(|id| related(package, owner, &id)) {
                claimed.push(target);
            }
            for drawing in DRAWING_TYPES {
                claimed.extend(related_of_type(package, &other, drawing));
            }
        }
    }
    (!claimed.contains(only)).then(|| only.clone())
}

/// Which link from a diagram's frame to its drawn shapes is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawingGap {
    /// The frame names no data model the package has.
    NoDataModel,
    /// The data model has no cached drawing.
    NoCachedDrawing,
    /// The cached drawing does not read, or holds no `dsp:spTree`.
    NoShapeTree,
}

/// A diagram's cached drawing, read.
#[derive(Debug, Clone)]
pub struct CachedDrawing {
    /// The drawing's part: a picture in it is related from here.
    pub part: String,
    /// Its shape tree's members, in z-order.
    pub shapes: Vec<Node>,
    tree: Tree,
}

impl CachedDrawing {
    /// The cached drawing of the diagram whose data model `owner`'s relationship `data_rel`
    /// names, its shapes read with `reading` (inside the drawing's own declarations).
    ///
    /// # Errors
    /// The first link missing on the way.
    pub fn read(
        package: &Package,
        owner: &str,
        data_rel: Option<&str>,
        reading: &Compatibility,
    ) -> Result<CachedDrawing, DrawingGap> {
        let data_part = Self::data_part(package, owner, data_rel).ok_or(DrawingGap::NoDataModel)?;
        let part = drawing_part(package, owner, &data_part).ok_or(DrawingGap::NoCachedDrawing)?;
        let tree = package.tree(&part).ok().flatten().ok_or(DrawingGap::NoShapeTree)?;
        let root = tree.root();
        let sp_tree = child(root, "spTree").ok_or(DrawingGap::NoShapeTree)?;
        let shapes = shape_tree(Some(sp_tree), &reading.along([&**root]));
        Ok(CachedDrawing { part, shapes, tree })
    }

    /// A drawing made for a diagram that has none (`layout::drawing`'s), its shapes read with
    /// `reading`; `part` is the data model's, where a picture its points hold is related from.
    #[must_use]
    pub fn made(part: String, tree: Tree, reading: &Compatibility) -> CachedDrawing {
        let root = tree.root();
        let shapes = shape_tree(child(root, "spTree"), &reading.along([&**root]));
        CachedDrawing { part, shapes, tree }
    }

    /// The part of the data model `owner`'s relationship `data_rel` names, where the package
    /// has it.
    #[must_use]
    pub fn data_part(package: &Package, owner: &str, data_rel: Option<&str>) -> Option<String> {
        data_rel
            .and_then(|r| related(package, owner, r))
            .filter(|p| package.has_part(p))
    }

    /// The drawing's `dsp:spTree`.
    #[must_use]
    pub fn sp_tree(&self) -> &Element {
        // read() found it
        child(self.tree.root(), "spTree").unwrap_or(self.tree.root())
    }

    /// The space the cached shapes were laid out in, for a frame of `frame`
    /// (`diagram_child_transform`): the tree's own `chOff`/`chExt`, else the frame's extent
    /// from the origin.
    #[must_use]
    pub fn child_transform(&self, frame: &Transform) -> Transform {
        let view = child(self.sp_tree(), "grpSpPr")
            .map(a::GroupProperties::new)
            .and_then(a::GroupProperties::xfrm);
        match group_xfrms(view).1 {
            Some(inner) if inner.width != 0.0 && inner.height != 0.0 => {
                Transform::of(inner.x, inner.y, inner.width, inner.height)
            }
            _ => Transform::of(0.0, 0.0, frame.extent_width, frame.extent_height),
        }
    }
}
