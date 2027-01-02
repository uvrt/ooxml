//! Owns: an icon on its tile, as `ppt_add_picture` makes one of a look: an `image` with a look of its own, or alone
//! in a `g` with a look for icons. How large each is ([`Tile`]), where they stand, and the two as one group, which
//! says whether they are as their look has them ([`Backing`]). A side the drawing states is the tile's, one on an
//! image in such a `g` the icon's; an icon gets smaller only on a tile no larger than it.
//!
//! Must not: paint a tile (`flow`'s panel does) or a picture (`picture`).

use super::affine::Affine;
use super::looks::{paint, Backing, Dress};
use super::picture::{Known, SIZELESS};
use super::unread::Said;
use super::{Alt, Around, Form, Item, Made, Picture, Place, Reader};
use std::sync::Arc;

/// A tile's side for one of its icon's, where no look says it (`ppt_add_picture`'s).
const FOR_ICON: f64 = 1.5;
/// A tile's corner where nothing says it, of its shorter side: PowerPoint's rounded rectangle.
pub(super) const ROUND: f64 = 0.166_67;
/// Its colour where its look says none.
const FILL: &str = "accent1";
/// How far a side may be from a look's and be it, points.
const SAME: f64 = 0.05;
/// What an `image` that is its tile may say of it.
pub(super) const BOX: &str = "padding background background-color border border-width border-style border-color";
/// What is said of an icon made smaller.
const SMALLER: &str = "its tile is no larger than its look's icon: the icon is made smaller";

/// What says the look of an icon on a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Of {
    /// The `image`.
    Image,
    /// A `g` that places nothing.
    Plain,
    /// This `g`, which places it.
    Group(usize),
}

/// The tile an icon stands on.
#[derive(Debug, Clone)]
pub(super) struct Tile {
    dress: Arc<Dress>,
    pub of: Of,
}

impl Dress {
    /// Whether an icon in it stands on a tile.
    pub(super) fn has_tile(&self) -> bool {
        let paints = |paint: &Option<String>| paint.as_ref().is_some_and(|paint| paint != "none");
        paints(&self.fill) || paints(&self.line) || self.icon.as_ref().is_some_and(|icon| icon.tile.is_some())
    }
}

impl Tile {
    pub(super) fn new(dress: &Arc<Dress>, of: Of) -> Tile {
        Tile {
            dress: Arc::clone(dress),
            of,
        }
    }

    /// The side its look says.
    fn side(&self) -> Option<f64> {
        self.dress.icon.as_ref()?.tile
    }

    /// The longer side its look gives an icon: what it says, else what goes on its tile.
    pub(super) fn icon(&self) -> Option<f64> {
        let size = self.dress.icon.as_ref().and_then(|icon| icon.size);
        size.or(self.side().map(|side| side / FOR_ICON))
    }

    /// The side it has for an icon `longer`: its look's for that look's icon.
    pub(super) fn for_icon(&self, longer: f64) -> f64 {
        let same = self.icon().is_none_or(|icon| (icon - longer).abs() < SAME);
        self.side().filter(|_| same).unwrap_or(longer * FOR_ICON)
    }

    /// What it is filled with where nothing says it.
    pub(super) fn fill(&self) -> Option<String> {
        self.dress.fill.is_none().then(|| paint(FILL))
    }

    /// The longer side of an icon that would be `longer` on it, `room` the shorter side it has.
    pub(super) fn within(longer: f64, room: f64) -> f64 {
        if longer < room {
            longer
        } else {
            room / FOR_ICON
        }
    }
}

impl Reader<'_, '_> {
    /// The longer side of the icon the `image` `at` is, by its look or else by itself, and its tile's, points,
    /// where nothing states one; a unit is `scale` points.
    fn sides(&self, at: usize, tile: &Tile, size: Option<(f64, f64)>, own: &Around) -> Option<(f64, f64)> {
        let longer = tile.icon().or(size.map(|(w, h)| w.max(h) * own.matrix.scale()))?;
        let around = self
            .said(at, "padding")
            .and_then(|p| own.length(p.split(' ').next()?, 0.0));
        let side = around.map_or_else(
            || tile.for_icon(longer),
            |p| longer + 2.0 * p.max(0.0) * own.matrix.scale(),
        );
        Some((longer, side))
    }

    /// How large the `image` `at`, which is its `tile`, is by itself, in units of `scale` points.
    pub(super) fn tile_size(&self, at: usize, tile: &Tile, own: &Around) -> Option<(f64, f64)> {
        let (_, known) = self.found(at).ok()?;
        let side = self.sides(at, tile, known.size, own).map_or(0.0, |(_, side)| side);
        let side = side / own.matrix.scale().max(1e-9);
        (side > 0.0 || self.says_side(at, "width") || self.says_side(at, "height")).then_some((side, side))
    }

    /// The `image` `at` on its `tile`, as one group.
    pub(super) fn on_tile(&mut self, at: usize, own: &Around, label: &str, tile: &Tile) -> Vec<Item> {
        match self.tiled(at, own, label, tile) {
            Ok(items) => items,
            Err(why) => {
                self.note(label, why, true);
                Vec::new()
            }
        }
    }

    fn tiled(&mut self, at: usize, own: &Around, label: &str, tile: &Tile) -> Result<Vec<Item>, Said> {
        let found = self.found(at)?;
        let scale = own.matrix.scale().max(1e-9);
        let size = found.1.size.filter(|(w, h)| *w > 0.0 && *h > 0.0);
        let (w, h) = size.unwrap_or((1.0, 1.0));
        let shaped = |longer: f64| (w * longer / w.max(h) / scale, h * longer / w.max(h) / scale);
        let sides = self.sides(at, tile, size, own);
        let stated = self.says_side(at, "width") || self.says_side(at, "height");
        let (box_, icon) = if tile.of == Of::Image {
            let side = sides.map_or(0.0, |(_, side)| side / scale);
            // (one side stated is both; a box of other sides is not filled by a square)
            let both = own.spot.is_some() || self.says_side(at, "width") && self.says_side(at, "height");
            let box_ = self.framed(at, own, (!both).then_some((side, side))).0;
            let room = box_[2].min(box_[3]) * scale;
            if room <= 0.0 && sides.is_none() {
                return Err(SIZELESS.into());
            }
            // (one no look sizes is as large as its tile has room for)
            let longer = sides
                .filter(|_| tile.icon().is_some() || !stated)
                .map(|(longer, _)| longer);
            (box_, shaped(Tile::within(longer.unwrap_or(room), room)))
        } else {
            let (longer, _) = sides.unwrap_or_default();
            let [x, y, w, h] = self.framed(at, own, Some(shaped(longer))).0;
            let side = tile.for_icon(w.max(h) * scale) / scale;
            let begins = x.abs() < 1e-6 && y.abs() < 1e-6;
            let corner = |from: f64, long: f64| if begins { 0.0 } else { from + (long - side) / 2.0 };
            ([corner(x, w), corner(y, h), side, side], (w, h))
        };
        let [x, y, w, h] = box_;
        let inside = [x + (w - icon.0) / 2.0, y + (h - icon.1) / 2.0, icon.0, icon.1];
        let known = Known { size, ..found.1 };
        let picture = self.pictured(at, own, label, ((found.0, known), Some(inside)))?;
        let mut paper = own.clone();
        paper.matrix = own.matrix.after(&Affine::moved(x, y));
        let mut items = self.panel(at, &paper, (w * scale, h * scale), label);
        items.push(Item {
            ids: Vec::new(),
            label: label.to_owned(),
            alt: Alt::default(),
            made: Made::Picture(Box::new(picture)),
            place: Place::default(),
        });
        let own = stated || self.said(at, "padding").is_some();
        let size = (w * scale, h * scale);
        Ok(self.as_one((tile, stated && tile.of == Of::Plain, own), size, label, items))
    }

    /// `items`, what the `g` `at` made in a box `size` large: one group where that is a tile with its icon.
    pub(super) fn with_tile(&mut self, at: usize, size: (f64, f64), label: &str, items: Vec<Item>) -> Vec<Item> {
        let Some((image, tile)) = self.dressings.tile_of(at).map(|(image, tile)| (image, tile.clone())) else {
            return items;
        };
        let says = |at: usize| self.says_side(at, "width") || self.says_side(at, "height");
        let sized = says(image);
        let own = sized || says(at);
        self.as_one((&tile, sized, own), size, label, items)
    }

    /// A tile `size` large and the icon on it, `items`, as one group, each said to be as its look has it where
    /// it is: the icon not where its size is stated (`sized`), the tile not where any is (`own`).
    fn as_one(
        &mut self,
        (tile, sized, own): (&Tile, bool, bool),
        size: (f64, f64),
        label: &str,
        mut items: Vec<Item>,
    ) -> Vec<Item> {
        let [Item {
            made: Made::Shape(behind),
            ..
        }, Item {
            made: Made::Picture(picture),
            ..
        }] = items.as_mut_slice()
        else {
            return items;
        };
        let longer = |picture: &Picture| picture.frame[2].max(picture.frame[3]);
        let longer = longer(picture);
        let wanted = tile.icon().filter(|_| !sized);
        let same = |a: f64, b: f64| (a - b).abs() < SAME;
        if let Some(look) = &mut picture.look {
            look.size = wanted.is_some_and(|wanted| same(wanted, longer));
        }
        let side = tile.for_icon(longer);
        let as_made = !own && same(size.0, side) && same(size.1, side);
        // (a corner nothing says is left to the preset, whose own it is, so that a look may say one later)
        if let (Form::Preset { corner, .. }, Some(false)) =
            (&mut behind.form, behind.worn.as_ref().map(|worn| worn.own.corner))
        {
            *corner = None;
        }
        if let Some(worn) = &mut behind.worn {
            worn.tile = Some(Backing {
                sides: as_made.then_some((longer, side)),
            });
        }
        if wanted.is_some_and(|wanted| longer < wanted - SAME) {
            self.note(label, SMALLER, false);
        }
        vec![Item {
            ids: Vec::new(),
            label: label.to_owned(),
            alt: Alt::default(),
            made: Made::Group(items),
            place: Place::default(),
        }]
    }
}

#[cfg(test)]
mod tests;
