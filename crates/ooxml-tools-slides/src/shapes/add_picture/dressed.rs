//! Owns: a picture of `items` in one of the deck's looks (`look`): what that says put where the item says
//! nothing ([`Dressed::of`]), and what was made given its records ([`Dressed::put`]).
//!
//! - An SVG is an icon: its colour and longer side are the look's, and it stands on a tile, which has the
//!   rest, where the look has a fill, a line or a side for one. A side the look gives a tile is for an icon
//!   of the look's size: one of another has the tool's.
//! - Any other picture has the look's line, corner and shadow; on a tile the item gives, the tile has the
//!   look and the picture none.
//!
//! Must not: find a place or a size, or write a look (`crate::looks`).

use super::Image;
use crate::args::{AddPictureItem, AddPictureTile};
use crate::edit::Working;
use crate::looks::icons;
use crate::looks::wear::{DeckLook, Wearer, Wears};
use crate::looks::words::{colour_words, IconWords, Piece};
use crate::read::sheet::Frame;
use crate::shapes::fit::resolved_frame;
use crate::text::Found;
use ooxml_slides::{Sheet, EMU_PER_POINT};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::Value;

/// The presets a look's corner rounds: another one a tile is given has its own.
const RECTANGLES: [&str; 2] = ["rect", "roundRect"];

/// An item as it is made, and its look.
pub(super) struct Dressed {
    /// The item, with what its look says where it says nothing.
    pub item: AddPictureItem,
    look: Option<DeckLook>,
    /// The colour the look gives the icon.
    colour: bool,
    /// Whether the item says the colour, the size, and the tile's fill and side itself.
    fill: bool,
    size: bool,
    tile_fill: bool,
    tile_size: bool,
    icon: bool,
}

/// What was made of an item: the local ids, and how large.
pub(super) struct MadeOf<'m> {
    /// The tile, and its side, EMU.
    pub tile: Option<(&'m str, i64)>,
    pub picture: &'m str,
    /// Its longer side, EMU.
    pub longer: i64,
    /// Whether the picture fills a box of its own, which sets the tile's side.
    pub boxed: bool,
}

impl<'m> MadeOf<'m> {
    /// The shapes `locals`: a picture in `frame`, or a group, its tile (`behind` the picture) and the picture.
    pub(super) fn of(locals: &'m [String], (behind, frame): (Option<Frame>, Frame), boxed: bool) -> MadeOf<'m> {
        let tile = locals.get(1).zip(behind);
        MadeOf {
            tile: tile.map(|(local, at)| (local.as_str(), at.2)),
            picture: locals.last().map_or("", String::as_str),
            longer: frame.2.max(frame.3),
            boxed,
        }
    }
}

impl Dressed {
    /// `item`, which shows `image`, in the look it asks for.
    ///
    /// # Errors
    /// A look there is none of; an icon's for a picture replaced, `in_cell` aside.
    pub(super) fn of(
        working: &mut Working,
        (item, image): (&AddPictureItem, &Image),
        in_cell: bool,
    ) -> Result<Dressed, ToolError> {
        let name = item.look.as_deref().filter(|name| !name.trim().is_empty());
        let look = name
            .map(|name| DeckLook::named(working, name, "look"))
            .transpose()?
            .flatten();
        let given = item.tile.as_ref();
        let mut out = Dressed {
            item: item.clone(),
            colour: false,
            fill: item.fill.is_some(),
            size: item.size.is_some(),
            tile_fill: given.is_some_and(|tile| tile.fill.is_some()),
            tile_size: given.is_some_and(|tile| tile.size.is_some()),
            icon: image.is_svg(),
            look,
        };
        let Some(look) = out.look.as_ref().filter(|_| out.icon) else {
            return Ok(out);
        };
        if item.target.is_some() && !in_cell {
            let message =
                "a look gives an icon in a cell or a box its size and its tile, and a replaced picture keeps \
                           its frame: give fill alone, or a new picture with box";
            let way_out = WayOut::one(Value::from("fill"));
            return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("look"));
        }
        let IconWords { colour, size, tile } = look.icon();
        let own = &mut out.item;
        if let Some(colour) = colour.filter(|_| own.fill.is_none()) {
            own.fill = Some(colour_words(&colour));
            out.colour = true;
        }
        // (on a tile as small as the look's icon or smaller, an icon as the tool has it)
        let side = given.and_then(|tile| tile.size);
        own.size = own.size.or(size.filter(|size| side.is_none_or(|side| side > *size)));
        if look.has_tile() && own.tile.is_none() {
            own.tile = Some(AddPictureTile {
                preset: None,
                fill: None,
                size: None,
            });
        }
        if let Some(own) = own.tile.as_mut().filter(|own| own.size.is_none() && !out.size) {
            own.size = tile;
        }
        Ok(out)
    }

    /// What was `made` of the item in `part`, on `sheet`, given its look, where it has one.
    ///
    /// # Errors
    /// The part.
    pub(super) fn put(
        &self,
        working: &mut Working,
        (part, sheet): (&str, &Sheet),
        made: &MadeOf<'_>,
        warnings: &mut Vec<String>,
    ) -> Result<(), ToolError> {
        let Some(look) = &self.look else { return Ok(()) };
        let found = |local: &str| Found {
            part: part.to_owned(),
            sheet: sheet.clone(),
            local: local.to_owned(),
        };
        #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
        let points = |side: i64| ((side as f64 / EMU_PER_POINT) * 100.0).round() / 100.0;
        if let Some((tile, side)) = made.tile {
            let preset = self.item.tile.as_ref().and_then(|tile| tile.preset.as_deref());
            let mut own = Vec::new();
            if self.tile_fill {
                own.push(Piece::Fill);
            }
            if preset.is_some_and(|preset| !RECTANGLES.contains(&preset)) {
                own.push(Piece::Corner);
            }
            let wearer = Wearer {
                found: &found(tile),
                size: (side, side),
                line: false,
                own: &own,
                of: Wears::Tile,
            };
            look.worn(working, &wearer, ("", warnings))?;
            let words = self.item.tile.as_ref().and_then(|tile| tile.size);
            if self.icon && !self.tile_size && (words.is_some() || !made.boxed) {
                icons::reckoned(working, (part, tile), (points(made.longer), points(side)))?;
            }
        } else if !self.icon {
            return self.picture(working, look, &found(made.picture), warnings);
        }
        if self.icon {
            // (a box, or a tile of the call's, sets another)
            let own = self.size || self.item.size.is_none() && (made.boxed || self.tile_size);
            let sized = !own;
            let gave = IconWords {
                colour: self.colour.then(|| look.icon().colour).flatten(),
                size: sized.then(|| points(made.longer)),
                tile: None,
            };
            let name = (look.name(), gave, self.fill);
            icons::given(working, (part, made.picture), name)?;
        }
        Ok(())
    }

    /// The picture `found`, no icon, given the line, corner and shadow of `look`.
    fn picture(
        &self,
        working: &mut Working,
        look: &DeckLook,
        found: &Found,
        warnings: &mut Vec<String>,
    ) -> Result<(), ToolError> {
        let deck = working.deck_now()?;
        let frame = resolved_frame(&deck, working.office(), &found.part, &found.local).unwrap_or_default();
        let wearer = Wearer {
            found,
            size: (frame.cx, frame.cy),
            line: false,
            own: &[],
            of: Wears::Picture,
        };
        let address = format!("{}.{}", found.sheet, found.local);
        look.worn(working, &wearer, (&address, warnings))
    }
}
