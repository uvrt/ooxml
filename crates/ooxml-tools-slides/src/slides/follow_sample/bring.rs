//! Owns: the two sides of one copy's follow ([`Sides`]): the sample's slide and the copy's, the
//! copy's package as following has left it so far; a piece of the sample brought to the copy
//! with every relationship it uses carried along (0.1's `_Copy.bring`, `_carry_relationships`
//! across parts and decks: `ooxml_slides::copies::with_relationships_from`); XML compared
//! across the two (0.1's `_same`, each side's relationship ids read as their targets, the
//! copy's as they are now); what a picture shows on either side (0.1's `_image`).
//!
//! Must not: decide what follows, or write the copy's slide part (the engine does).

use super::canon::{refers, same, Targets, R};
use ooxml_opc::Package;
use ooxml_slides::copies::{with_relationships_from, Origin};
use ooxml_slides::sample_colours::Painted;
use ooxml_slides::sample_text::Texts;
use ooxml_slides::table_style_import::StyleImport;
use ooxml_xml::{Element, Node};
use std::cell::{Ref, RefCell};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Why a piece of the sample cannot be brought to the copy (0.1's `ArgumentError` from
/// `_carry_relationships`: a link to another slide carried into another deck, say).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Unbrought(pub String);

/// The copy's side as following leaves it: its package, its slide part, its slide's
/// relationships' targets, and the parts of its package the pieces brought were copied from.
struct Copy {
    package: Package,
    part: String,
    targets: Targets,
    read: BTreeSet<String>,
}

/// The two sides of one copy's follow.
pub(super) struct Sides<'s> {
    /// The sample's relationships' targets.
    pub sample: Targets,
    sample_package: &'s Package,
    sample_part: &'s str,
    /// Where the sample's pieces come from, as the copy's package sees it.
    origin: Origin<'s>,
    /// Which style a table from the sample's deck has in the copy's; `None`: they are one deck, or
    /// the sample has no table.
    pub styles: Option<&'s RefCell<StyleImport<'s>>>,
    copy: RefCell<Copy>,
}

impl<'s> Sides<'s> {
    /// The sample's slide `sample_part` of `sample_package` (`here`: the copy's own deck) and
    /// the copy's slide `part` of `package`.
    ///
    /// # Errors
    /// Where either slide's relationships cannot be read.
    pub(super) fn new(
        (sample_package, sample_part, here): (&'s Package, &'s str, bool),
        package: Package,
        part: &str,
        styles: Option<&'s RefCell<StyleImport<'s>>>,
    ) -> Result<Sides<'s>, ooxml_opc::OpcError> {
        let sample = Targets::of(&sample_package.relationships(sample_part)?);
        let targets = Targets::of(&package.relationships(part)?);
        let origin = if here {
            Origin::Here(sample_part)
        } else {
            Origin::Other(sample_package, sample_part)
        };
        Ok(Sides {
            sample,
            sample_package,
            sample_part,
            origin,
            styles,
            copy: RefCell::new(Copy {
                package,
                part: part.to_owned(),
                targets,
                read: BTreeSet::new(),
            }),
        })
    }

    /// The copy's relationships' targets, as they are now.
    pub(super) fn copy(&self) -> Ref<'_, Targets> {
        Ref::map(self.copy.borrow(), |c| &c.targets)
    }

    /// Whether the sample's `theirs` and the copy's `mine` are alike (two missing are).
    pub(super) fn same(&self, theirs: Option<&Element>, mine: Option<&Element>) -> bool {
        same(theirs, &self.sample, mine, &self.copy())
    }

    /// The sample's `element` brought to the copy: every relationship it uses carried to the
    /// copy's slide (0.1's `bring`).
    ///
    /// # Errors
    /// [`Unbrought`] where a relationship cannot be carried.
    pub(super) fn bring(&self, element: &Element) -> Result<Element, Unbrought> {
        if !refers(element) {
            return Ok(element.clone());
        }
        let mut copy = self.copy.borrow_mut();
        let carried = with_relationships_from(&copy.package, &copy.part, element, self.origin)
            .map_err(|e| Unbrought(e.to_string()))?;
        copy.targets = Targets::of(
            &carried
                .package
                .relationships(&copy.part)
                .map_err(|e| Unbrought(e.to_string()))?,
        );
        copy.package = carried.package;
        copy.read.extend(carried.read);
        Ok(carried.shape)
    }

    /// The colours the sample's `shape` states.
    pub(super) fn sample_painted(&self, shape: &Element) -> Painted {
        Painted::of(shape, self.sample_package, self.sample_part)
    }

    /// The colours the copy's `shape` states.
    pub(super) fn copy_painted(&self, shape: &Element) -> Painted {
        let copy = self.copy.borrow();
        Painted::of(shape, &copy.package, &copy.part)
    }

    /// How the text of the sample's `shape` is formatted.
    pub(super) fn sample_texts(&self, shape: &Element) -> Option<Texts> {
        Texts::of(shape, self.sample_package, self.sample_part)
    }

    /// How the text of the copy's `shape` is formatted.
    pub(super) fn copy_texts(&self, shape: &Element) -> Option<Texts> {
        let copy = self.copy.borrow();
        Texts::of(shape, &copy.package, &copy.part)
    }

    /// What the sample's picture `element` shows (0.1's `_image`).
    pub(super) fn sample_image(&self, element: &Element) -> Option<Image> {
        image(element, self.sample_package, self.sample_part)
    }

    /// What the copy's picture `element` shows.
    pub(super) fn copy_image(&self, element: &Element) -> Option<Image> {
        let copy = self.copy.borrow();
        image(element, &copy.package, &copy.part)
    }

    /// The copy's package as following has left it, and the parts of it the pieces brought
    /// were copied from (a chart and its workbook, ...), which the edit has read.
    pub(super) fn into_package(self) -> (Package, BTreeSet<String>) {
        let copy = self.copy.into_inner();
        (copy.package, copy.read)
    }
}

/// What a picture shows: a linked image's address, or an embedded one's bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Image {
    Link(String),
    Data(Arc<[u8]>),
}

/// What the first `a:blip` in `element` shows, read from `part` of `package`.
fn image(element: &Element, package: &Package, part: &str) -> Option<Image> {
    let blip = first(element, "blip")?;
    let id = blip
        .attributes()
        .iter()
        .find(|a| a.name.namespace() == Some(R) && a.name.local() == "embed")
        .or_else(|| {
            blip.attributes()
                .iter()
                .find(|a| a.name.namespace() == Some(R) && a.name.local() == "link")
        })?;
    let relationships = package.relationships(part).ok()?;
    let relationship = relationships.iter().find(|r| r.id == *id.value)?;
    if relationship.external {
        return Some(Image::Link(relationship.target.clone()));
    }
    let target = relationship.target_part.as_deref()?;
    package.read(target).ok().flatten().map(Image::Data)
}

/// The first element named `name` in `element`, itself included, in document order.
pub(super) fn first<'e>(element: &'e Element, name: &str) -> Option<&'e Element> {
    if element.name().local() == name {
        return Some(element);
    }
    element.children().iter().find_map(|node| match node {
        Node::Element(child) => first(child, name),
        _ => None,
    })
}
