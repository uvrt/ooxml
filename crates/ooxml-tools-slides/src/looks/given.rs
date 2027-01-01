//! Owns: a look given to a shape that is there ([`Giving`], `ppt_set_shape`'s `look`), or taken off it
//! ([`freed`]):
//!
//! - what the look says takes the place of the shape's own, but for what the call states; what it says
//!   nothing of stays, and is the shape's own later where it is not what its kind has without a look
//!   ([`super::follow`]); what another look gave it goes back to the template's default first;
//! - what its runs state for the whole text gives way to the look's text ([`super::runs`]);
//! - a shape with a record stays what that says it is (a drawing's text, a tile, a photo); a placeholder has
//!   its layout's under the look, and its corner only where it is placed by itself;
//! - an SVG picture is an icon, alone or with the tile behind it ([`Is::of`]), which [`super::icons`] sees to.
//!
//! Must not: find a shape, or word a reply.

use super::follow::{bare, given_back, made_of, scale};
use super::icons::Icons;
use super::runs::give_way;
use super::wear::{shown_size, DeckLook, Wearer, Wears, SQUARE};
use super::words::Piece;
use crate::edit::Working;
use crate::shapes::change_shape;
use crate::shapes::fit::inherited_frame;
use crate::text::Found;
use ooxml_drawingml::shape_props::set_preset;
use ooxml_drawingml::source::Geometry;
use ooxml_slides::default_text::Made;
use ooxml_slides::looks::{with_worn, Worn};
use ooxml_slides::reshape::shape_at;
use ooxml_slides_layout::{Kind, SheetContext};
use ooxml_tools::ToolError;
use ooxml_tools_pictures::PictureInputs;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::Element;

/// What a shape that is asked to take a look is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Is {
    /// A shape, a text box, a line, a photo or a tile.
    One,
    /// An icon: the local ids of its picture and of the tile behind it.
    Icon(String, Option<String>),
    /// A group, by the local ids of the shapes in it.
    Group(Vec<String>),
    /// A table, a chart or a diagram.
    Frame,
}

impl Is {
    /// `shape`, whose local id is `id`; a group of a tile and an icon is the icon.
    pub(crate) fn of(shape: &Element, id: &str) -> Is {
        match local(shape) {
            "pic" if is_icon(shape) => Is::Icon(id.to_owned(), None),
            "sp" | "cxnSp" | "pic" => Is::One,
            "grpSp" => {
                let members: Vec<&Element> = shape
                    .child_elements()
                    .map(|one| &**one)
                    .filter(|one| id_of(one).is_some())
                    .collect();
                if let [tile, icon] = members.as_slice() {
                    let behind = local(tile) == "sp" && made_of(tile) == Made::Shape;
                    if let (true, true, Some(tile), Some(icon)) = (behind, is_icon(icon), id_of(tile), id_of(icon)) {
                        return Is::Icon(icon, Some(tile));
                    }
                }
                let mut inside = Vec::new();
                shapes_in(shape, &mut inside);
                Is::Group(inside)
            }
            _ => Is::Frame,
        }
    }
}

/// The local ids of the shapes, connectors and pictures in `group`, in its groups too.
fn shapes_in(group: &Element, out: &mut Vec<String>) {
    for member in group.child_elements() {
        match local(member) {
            "sp" | "cxnSp" | "pic" => out.extend(id_of(member)),
            "grpSp" => shapes_in(member, out),
            _ => {}
        }
    }
}

fn id_of(shape: &Element) -> Option<String> {
    let about = shape.child_elements().find_map(|about| child(about, "cNvPr"))?;
    attr(about, "id").map(str::to_owned)
}

/// Whether `picture` shows an SVG.
pub(crate) fn is_icon(picture: &Element) -> bool {
    fn has_svg(element: &Element) -> bool {
        local(element) == "svgBlip" || element.child_elements().any(|inner| has_svg(inner))
    }
    local(picture) == "pic" && child(picture, "blipFill").is_some_and(has_svg)
}

/// Whether `shape` is a placeholder.
fn is_placeholder(shape: &Element) -> bool {
    let about = shape.child_elements().next().and_then(|about| child(about, "nvPr"));
    about.is_some_and(|about| child(about, "ph").is_some())
}

/// A look, as a call gives it to shapes that are there.
pub(crate) struct Giving<'a> {
    pub look: &'a DeckLook,
    /// The pieces the call states itself.
    pub own: &'a [Piece],
    /// Whether the call states an icon's colour, and its size.
    pub filled: bool,
    pub sized: bool,
    /// What an icon's PNG is drawn with.
    pub pictures: PictureInputs<'a>,
}

impl Giving<'_> {
    /// The shape `found`, or the icon it `is`, given the look; `warnings` told what of it that does not take.
    ///
    /// # Errors
    /// The sheet's part, the look's theme; an image that cannot be read or stored.
    pub(crate) fn to(
        &self,
        working: &mut Working,
        (found, is): (&Found, &Is),
        warnings: &mut Vec<String>,
    ) -> Result<(), ToolError> {
        let Is::Icon(icon, tile) = is else {
            return self.one(working, found, None, warnings);
        };
        if let Some(tile) = tile {
            let behind = Found {
                local: tile.clone(),
                ..found.clone()
            };
            self.one(working, &behind, Some(Wears::Tile), warnings)?;
        } else if self.look.has_tile() {
            warnings.push("an icon that is there gets no tile behind it: ppt_add_picture makes one with it".to_owned());
        }
        let places = (found.part.as_str(), icon.as_str(), tile.as_deref());
        let taken = Icons::new(self.pictures, false).put(
            working,
            places,
            (self.look.name(), self.look.words()),
            (self.filled, self.sized),
        )?;
        if !taken {
            warnings.push("its SVG has styles that cannot be recoloured: it keeps its colours".to_owned());
        }
        Ok(())
    }

    /// The shape `found` given the look, as what it is, or as `known`.
    fn one(
        &self,
        working: &mut Working,
        found: &Found,
        known: Option<Wears>,
        warnings: &mut Vec<String>,
    ) -> Result<(), ToolError> {
        let part = (found.part.as_str(), found.local.as_str());
        given_back(working, part, self.look)?;
        let tree = working.tree(part.0)?;
        let index = working.index(&tree);
        let Some((path, shape)) = index
            .find(part.1)
            .and_then(|one| Some((&one.path, shape_at(tree.root(), &one.path)?)))
        else {
            return Ok(());
        };
        let (made, before) = (made_of(shape), Worn::of(shape).map(|worn| worn.of));
        let placed = child(shape, "spPr").and_then(|properties| shown_size(properties, scale(tree.root(), path)));
        let of = known.unwrap_or_else(|| wears(shape, before.as_deref(), placed.is_some()));
        let size = placed.unwrap_or_else(|| {
            let frame = inherited_frame(working.deck(), working.office(), part.0, part.1);
            (frame.cx, frame.cy)
        });
        if matches!(of, Wears::Placeholder { .. }) && self.look.says(Piece::Corner) {
            match placed {
                None => warnings.push(
                    "a placeholder where its layout puts it takes no corner; with x, y, w and h of its own it does"
                        .to_owned(),
                ),
                Some(_) => squared(working, found, path)?,
            }
        }
        let of_runs = self.look.of_runs();
        if made != Made::Line
            && matches!(of, Wears::Shape | Wears::Text | Wears::Placeholder { .. })
            && !of_runs.is_empty()
        {
            change_shape(working, part.0, part.1, |shape, _| {
                give_way(with_body(shape, made)?, &of_runs);
                Some(())
            })?;
        }
        let own: Vec<Piece> = match of {
            Wears::Tile | Wears::Picture => self
                .own
                .iter()
                .copied()
                .filter(|p| *p != Piece::Fill || of == Wears::Tile)
                .collect(),
            _ => self.own.to_vec(),
        };
        let wearer = Wearer {
            found,
            size,
            line: made == Made::Line,
            own: &own,
            of,
        };
        self.look.worn(working, &wearer, ("", warnings))?;
        if before.as_deref() == Some(Worn::DRAWN) {
            working.change_shape(part.0, part.1, |shape| {
                let worn = Worn {
                    of: Worn::DRAWN.to_owned(),
                    ..Worn::of(shape)?
                };
                Some((with_worn(shape, Some(&worn))?, ()))
            })?;
        }
        Ok(())
    }
}

/// What `shape`, whose record says it is `of` such a kind, is given a look as.
fn wears(shape: &Element, of: Option<&str>, placed: bool) -> Wears {
    match of {
        Some(Worn::TEXT) => Wears::Text,
        Some(Worn::TILE) => Wears::Tile,
        _ if local(shape) == "pic" => Wears::Picture,
        _ if is_placeholder(shape) => Wears::Placeholder { placed },
        _ => Wears::Shape,
    }
}

/// The body of `shape`'s text, the one a new shape `made` so has where there is none.
fn with_body(shape: &mut Owned, made: Made) -> Option<&mut Owned> {
    let new = bare(made);
    let body = child(&new, "txBody")?;
    let after = |shape: &Owned| {
        let before = shape.place("style").or_else(|| shape.place("spPr"));
        before.map_or(0, |at| at + 1)
    };
    Some(shape.child_or_put("txBody", || Owned::open(body), after))
}

/// The placeholder `found` stating that it is a rectangle, where its layout's is one and it says nothing.
fn squared(working: &mut Working, found: &Found, path: &[usize]) -> Result<(), ToolError> {
    let deck = working.deck_now()?;
    let context = SheetContext::new(&deck, working.office(), &found.part);
    let shown = context.ok().flatten().and_then(|context| context.shape(path));
    let rectangle = shown.is_some_and(|shown| match &shown.kind {
        Kind::Shape(look) => matches!(&look.geometry, Geometry::Preset { name, .. } if name == SQUARE),
        _ => false,
    });
    if rectangle {
        change_shape(working, &found.part, &found.local, |shape, a| {
            let properties = shape.child("spPr")?;
            let stated = properties.place("prstGeom").is_some() || properties.place("custGeom").is_some();
            (!stated && set_preset(properties, a, SQUARE)).then_some(())
        })?;
    }
    Ok(())
}

/// The shape `found`, and where it `is` an icon its picture and tile, without the record of their looks; each
/// keeps its formatting.
///
/// # Errors
/// The sheet's part.
pub(crate) fn freed(working: &mut Working, (found, is): (&Found, &Is)) -> Result<(), ToolError> {
    let locals: Vec<&str> = match is {
        Is::Icon(icon, tile) => tile.iter().map(String::as_str).chain([icon.as_str()]).collect(),
        _ => vec![&found.local],
    };
    for local in locals {
        working.change_shape(&found.part, local, |shape| {
            Worn::of(shape)?;
            Some((with_worn(shape, None)?, ()))
        })?;
    }
    Ok(())
}
