//! Owns: which look a shape has ([`Worn`]): an extension of our own in its `p:cNvPr`, beside its
//! stamp: the look's name, the words of what it gave the shape, and the pieces that are the shape's
//! own because the call said them. What a person changed since is told by comparing the shape with
//! those words: PowerPoint leaves the rest as it was (measured), and keeps the extension on what it
//! copies and pastes, in another presentation too.
//!
//! Must not: read the words, or give a shape a look.

use super::{held, ours, LOOKS_URI, PREFIX};
use crate::copies::without_extensions;
use crate::ids::extensions;
use crate::new_parts::a;
use crate::reshape::{element_at, replaced_at, shape_at};
use crate::stamp::{properties_of, properties_place};
use crate::{Deck, ShapeIndex};
use ooxml_opc::OpcError;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::attr;
use ooxml_xml::Element;

/// What the extension holds.
const WORN: &str = "worn";

/// The look of a shape.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Worn {
    /// Its name.
    pub look: String,
    /// The words of what it gave the shape.
    pub gave: String,
    /// The pieces the call said itself, apart by spaces.
    pub own: String,
    /// The corner's adjustment it was given, as the shape has it (`adj`), 100,000ths: the shape
    /// resized since has the same one, and another corner in points.
    pub corner: Option<i64>,
    /// Whether it was made with rounded corners, which it has again without the look's.
    pub round: bool,
    /// What of a drawing it is ([`Worn::TEXT`], [`Worn::DRAWN`]), or of a picture ([`Worn::TILE`],
    /// [`Worn::ICON`], [`Worn::PICTURE`]) or a [`Worn::PLACEHOLDER`]; empty for a shape made by itself.
    pub of: String,
}

impl Worn {
    /// A text of something that has the look, or beside it: it has the look's text alone.
    pub const TEXT: &str = "text";
    /// A shape drawn as SVG: what nothing says is not the template's default, but as SVG has it.
    pub const DRAWN: &str = "svg";
    /// The tile behind an icon: what nothing says is a tile's own default, not the template's for a shape.
    pub const TILE: &str = "tile";
    /// An icon: it has the colour and the size the look gives one.
    pub const ICON: &str = "icon";
    /// A picture that is no icon: it has the look's line, corner and shadow.
    pub const PICTURE: &str = "picture";
    /// A placeholder: what nothing says is its layout's.
    pub const PLACEHOLDER: &str = "placeholder";

    /// The look `shape` has; `None` where it has none.
    #[must_use]
    pub fn of(shape: &Element) -> Option<Worn> {
        let properties = properties_of(shape)?;
        let record = extensions(properties, LOOKS_URI).find_map(|extension| held(extension, WORN))?;
        let said = |name: &str| attr(record, name).unwrap_or_default().to_owned();
        let look = said("look");
        (!look.is_empty()).then(|| Worn {
            look,
            gave: said("gave"),
            own: said("own"),
            corner: attr(record, "adj").and_then(|adj| adj.parse().ok()),
            round: attr(record, "round") == Some("1"),
            of: said("of"),
        })
    }

    fn record(&self) -> Owned {
        let record = ours(WORN).declaring(PREFIX, LOOKS_URI);
        let mut record = record.with_attr("look", &self.look).with_attr("gave", &self.gave);
        if !self.own.is_empty() {
            record.set_attr("own", &self.own);
        }
        if let Some(corner) = self.corner {
            record.set_attr("adj", &corner.to_string());
        }
        if self.round {
            record.set_attr("round", "1");
        }
        if !self.of.is_empty() {
            record.set_attr("of", &self.of);
        }
        record
    }
}

/// `shape` with `worn` in place of the look it had (`None`: with none); `None` where it has no
/// `p:cNvPr`.
#[must_use]
pub fn with_worn(shape: &Element, worn: Option<&Worn>) -> Option<Element> {
    let place = properties_place(shape)?;
    let mut properties = without_extensions(element_at(shape, &place)?, &[LOOKS_URI]);
    if let Some(worn) = worn {
        let mut owned = Owned::open(&properties);
        let extension = a("ext").with_attr("uri", LOOKS_URI).with(worn.record());
        owned.child_or_insert("extLst", None, || a("extLst")).push(extension);
        properties = owned.close();
    }
    replaced_at(shape, &place, properties)
}

/// Whether a shape of `deck`'s slide, layout or master `part` may have a look: told from its bytes
/// where it is not parsed yet, so that a part without one is not parsed for this.
///
/// # Errors
/// The part cannot be read.
pub fn may_have_worn(deck: &Deck, part: &str) -> Result<bool, OpcError> {
    let package = deck.package();
    if let Some(tree) = package.part(part).and_then(|version| version.known_tree()) {
        let (root, index) = (tree.root(), ShapeIndex::of_part(tree.root()));
        let mut shapes = index.shapes().iter().filter_map(|shape| shape_at(root, &shape.path));
        return Ok(shapes.any(|shape| Worn::of(shape).is_some()));
    }
    let bytes = package.read(part)?.unwrap_or_default();
    let sought = LOOKS_URI.as_bytes();
    Ok(bytes.windows(sought.len()).any(|held| held == sought))
}

#[cfg(test)]
mod tests;
