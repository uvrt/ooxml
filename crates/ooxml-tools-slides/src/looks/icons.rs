//! Owns: the icons that have a look, and the tiles behind them: what of each the look gave, in the record
//! of each ([`given`], [`reckoned`]), those that are there given one ([`Icons::put`]), and both following it
//! ([`Icons::follow`]):
//!
//! - an icon's record (`Worn::ICON`) has the colour and the longer side it was given; `fill` among its own
//!   is the call's colour. A tile's (`Worn::TILE`) has beside its formatting, which [`super::follow`]
//!   looks after, the icon's size it was made for and its own side. So each follows by itself, also where
//!   the other is gone;
//! - a colour follows while all the SVG paints still has the one given (`svg_recolour::shows`), a size while
//!   the longer side is the one given; else it is the icon's own from then on. Each grows about its own
//!   middle, the group around them is fitted again, and one tied to a table's cell stands in it as before;
//! - what the look no longer says stays as it is; a tile whose side no word says grows with the icon;
//! - both stay where the tile was pasted with its source's formatting.
//!
//! An icon in another colour is another SVG with another PNG: each is stored once for a deck, and the ones
//! nothing shows any more go as the edit settles.
//!
//! Must not: draw or recolour an SVG itself (`crate::shapes::icon`), or choose what a new icon is given.

use super::follow::is_pasted;
use super::words::{colour_words, IconWords, LookWords};
use crate::edit::Working;
use crate::looks::follow::scale;
use crate::looks::wear::corner_again;
use crate::read::sheet::Frame;
use crate::shapes::add_picture::{Image, Placing, Related};
use crate::shapes::frames::{transform_of, whole};
use crate::shapes::glued::{own_box, refit_groups};
use crate::shapes::icon::{svg_of, Colour};
use crate::shapes::{change_shape, emu};
use ooxml_colour::spec::ColourSpec;
use ooxml_drawingml::shape_props::Transform;
use ooxml_drawingml::transform::{set_extent, set_offset};
use ooxml_slides::cell_bond::{with_bond, CellBond};
use ooxml_slides::looks::{with_worn, Worn};
use ooxml_slides::pictures::with_embed;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::EMU_PER_POINT;
use ooxml_tools::ToolError;
use ooxml_tools_pictures::PictureInputs;
use ooxml_xml::view::{attr, child};
use ooxml_xml::Element;
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::Arc;

/// What an icon's record names the call's own colour.
const FILL: &str = "fill";
/// How far a side may be from the one given and still be it, EMU: a twentieth of a point.
const SAME: i64 = 635;

/// The picture `local` of `part` given the look `name`: of its icon's words what `gave` says, the `fill`
/// the call's own where `filled`.
///
/// # Errors
/// The part.
pub(crate) fn given(
    working: &mut Working,
    (part, local): (&str, &str),
    (name, gave, filled): (&str, IconWords, bool),
) -> Result<(), ToolError> {
    let record = Worn {
        look: name.to_owned(),
        gave: words_of(gave),
        own: if filled { FILL } else { "" }.to_owned(),
        of: Worn::ICON.to_owned(),
        ..Worn::default()
    };
    working.change_shape(part, local, |shape| Some((with_worn(shape, Some(&record))?, ())))?;
    Ok(())
}

/// The tile `local` of `part`, which has its look, was made `tile` points for an icon of `size`.
///
/// # Errors
/// The part.
pub(crate) fn reckoned(
    working: &mut Working,
    (part, local): (&str, &str),
    (size, tile): (f64, f64),
) -> Result<(), ToolError> {
    working.change_shape(part, local, |shape| {
        let mut worn = Worn::of(shape)?;
        let mut gave = LookWords::kept(&worn.gave).unwrap_or_default();
        gave.icon = Some(IconWords {
            colour: None,
            size: Some(size),
            tile: Some(tile),
        });
        worn.gave = gave.to_string();
        Some((with_worn(shape, Some(&worn))?, ()))
    })?;
    Ok(())
}

fn words_of(icon: IconWords) -> String {
    let icon = Some(icon).filter(|icon| *icon != IconWords::default());
    LookWords {
        icon,
        ..LookWords::default()
    }
    .to_string()
}

/// What became of an icon or a tile.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Came {
    pub followed: bool,
    /// Whether it keeps something of its own where the look changed.
    pub kept: bool,
    /// Whether its record is not read here.
    pub unread: bool,
}

/// A look an icon follows: what it said, where that is known, and what it says.
pub(crate) type Turn<'t> = (Option<&'t LookWords>, &'t LookWords);

/// The icons of an edit that follow their looks: the colours it worked out, by sheet, and what it stored.
pub(crate) struct Icons<'p> {
    pictures: PictureInputs<'p>,
    /// Whether the theme may be another than the one they were coloured in: each is coloured again.
    anew: bool,
    colours: HashMap<(String, String), Colour>,
    stored: HashMap<Stored, Related>,
}

/// An image as a sheet shows it: the sheet's part, the SVG, and how large it is drawn.
type Stored = (String, Arc<[u8]>, (i64, i64));

/// What is tied to a table's cell: its local id, its left and its top.
type Tied = (String, (i64, i64));

/// An icon or a tile, as it is.
struct One<'o> {
    part: &'o str,
    local: &'o str,
    path: &'o [usize],
    shape: &'o Element,
    /// Its longer side as shown, EMU.
    longer: i64,
    frame: Frame,
}

impl<'p> Icons<'p> {
    pub(crate) fn new(pictures: PictureInputs<'p>, anew: bool) -> Icons<'p> {
        Icons {
            pictures,
            anew,
            colours: HashMap::new(),
            stored: HashMap::new(),
        }
    }

    /// The icons and tiles of `part` whose record `turn` has a look for following it; what became of each,
    /// by its local id.
    ///
    /// # Errors
    /// The part; an image that cannot be read or stored.
    pub(crate) fn follow<'t>(
        &mut self,
        working: &mut Working,
        part: &str,
        turn: impl Fn(&Worn) -> Option<Turn<'t>>,
    ) -> Result<Vec<(String, Came)>, ToolError> {
        let tree = working.tree(part)?;
        let index = working.index(&tree);
        let mut came = Vec::new();
        for one in index.shapes() {
            let worn = shape_at(tree.root(), &one.path).and_then(Worn::of);
            let Some(worn) = worn.filter(|worn| [Worn::ICON, Worn::TILE].contains(&worn.of.as_str())) else {
                continue;
            };
            let Some(turn) = turn(&worn) else { continue };
            came.push((one.local.clone(), self.one(working, (part, &one.local), &worn, turn)?));
        }
        Ok(came)
    }

    /// The icon `local` of `part`, which is there, in the colour and the size `is` says, and the tile behind it
    /// as large as that takes, with the record of each; but for what the call says: the colour where `filled`,
    /// the sizes where `sized`. Whether its SVG could take the colour.
    ///
    /// # Errors
    /// The part; an image that cannot be read or stored.
    pub(crate) fn put(
        &mut self,
        working: &mut Working,
        (part, local, tile): (&str, &str, Option<&str>),
        (name, is): (&str, &LookWords),
        (filled, sized): (bool, bool),
    ) -> Result<bool, ToolError> {
        // (its image is the sheet's: what else shows it is read)
        working.depends_on(part);
        let says = is.icon.clone().unwrap_or_default();
        let sides = [Some(local), tile].map(|one| one.map(|one| longer_side(working, part, one)));
        let [icon, behind] = sides.map(|side| side.transpose());
        let (longer, side) = (icon?.flatten(), behind?.flatten());
        let colour = says.colour.clone().filter(|_| !filled);
        let mut taken = true;
        if let (Some(colour), Some(svg)) = (&colour, svg_of(working, (part, local))?) {
            let image = Image::read(svg);
            let hue = self.colour(working, part, colour)?;
            if !hue.is_in(&image.data) {
                match hue.on(&image) {
                    Ok(Some(drawn)) => self.shown(working, (part, local), drawn)?,
                    _ => taken = false,
                }
            }
        }
        let words = IconWords {
            colour: colour.filter(|_| taken),
            size: longer.filter(|_| !sized && says.size.is_some()),
            tile: None,
        };
        given(working, (part, local), (name, words, filled || !taken))?;
        let turn = (None, is);
        if let (Some(tile), Some(side), Some(longer), false) = (tile, side, longer, sized) {
            if says.size.is_some() || says.tile.is_some() {
                reckoned(working, (part, tile), (longer, side))?;
                self.again(working, (part, tile), turn)?;
            }
        }
        self.again(working, (part, local), turn)?;
        Ok(taken)
    }

    /// The icon or tile `local` following `turn` from what its record says it has.
    fn again(&mut self, working: &mut Working, (part, local): (&str, &str), turn: Turn<'_>) -> Result<(), ToolError> {
        let tree = working.tree(part)?;
        let index = working.index(&tree);
        let one = index.find(local).and_then(|one| shape_at(tree.root(), &one.path));
        if let Some(worn) = one.and_then(Worn::of) {
            self.one(working, (part, local), &worn, turn)?;
        }
        Ok(())
    }

    fn one(
        &mut self,
        working: &mut Working,
        (part, local): (&str, &str),
        worn: &Worn,
        (was, is): Turn<'_>,
    ) -> Result<Came, ToolError> {
        // (as the ones before it left it)
        let tree = working.tree(part)?;
        let index = working.index(&tree);
        let Some(path) = index.find(local).map(|one| one.path.clone()) else {
            return Ok(Came::default());
        };
        let Some(shape) = shape_at(tree.root(), &path) else {
            return Ok(Came::default());
        };
        let gave = match worn.gave.trim() {
            "" => Some(LookWords::default()),
            words => LookWords::kept(words),
        };
        let Some(mut gave) = gave.filter(|_| worn.own.split_whitespace().all(|own| known(worn, own))) else {
            return Ok(Came {
                unread: true,
                ..Came::default()
            });
        };
        let said = |look: Option<&LookWords>| look.and_then(|look| look.icon.clone()).unwrap_or_default();
        let (had, was, is) = (said(Some(&gave)), was.map(|was| said(Some(was))), said(Some(is)));
        if is_pasted(shape, worn)
            || tile_beside(tree.root(), &path, worn).is_some_and(|(tile, of)| is_pasted(tile, &of))
        {
            return Ok(Came {
                kept: worn.of == Worn::ICON && was.is_some_and(|was| was != is),
                ..Came::default()
            });
        }
        let Some((x, y, right, bottom)) = own_box(shape) else {
            return Ok(Came::default());
        };
        let (across, down) = scale(tree.root(), &path);
        #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
        let longer = whole(((right - x) as f64 * across).max((bottom - y) as f64 * down));
        let one = One {
            part,
            local,
            path: &path,
            shape,
            longer,
            frame: (x, y, right - x, bottom - y),
        };
        let turned = match worn.of == Worn::TILE {
            true => tile_turned(working, &one, (&had, &is))?,
            false => self.icon_turned(working, &one, (&had, &is), worn.own.contains(FILL))?,
        };
        let kept = was.is_some_and(|was| {
            let lacks = |has: bool, changed: bool| !has && changed;
            match worn.of == Worn::TILE {
                true => lacks(turned.next.tile.is_some(), was.tile != is.tile),
                false => {
                    lacks(turned.next.size.is_some(), was.size != is.size)
                        || lacks(!turned.filled, was.colour != is.colour)
                }
            }
        });
        gave.icon = Some(turned.next).filter(|icon| *icon != IconWords::default());
        let record = Worn {
            gave: gave.to_string(),
            own: match worn.of == Worn::ICON {
                true => if turned.filled { FILL } else { "" }.to_owned(),
                false => worn.own.clone(),
            },
            ..worn.clone()
        };
        if record != *worn {
            working.change_shape(part, local, |shape| {
                // (its corner was reckoned for its new size)
                let corner = Worn::of(shape)?.corner;
                let record = Worn { corner, ..record };
                Some((with_worn(shape, Some(&record))?, ()))
            })?;
        }
        Ok(Came {
            followed: turned.followed,
            kept,
            unread: false,
        })
    }

    /// The icon `one` in the size and the colour `is` says, where it has those of `had`; the colour its own
    /// where `filled`.
    fn icon_turned(
        &mut self,
        working: &mut Working,
        one: &One<'_>,
        (had, is): (&IconWords, &IconWords),
        filled: bool,
    ) -> Result<Turned, ToolError> {
        let mut next = had.clone();
        let grew = one.turned(working, &mut next.size, is.size)?;
        let colours = (had.colour.as_ref(), is.colour.as_ref());
        let (mut followed, mut filled) = (grew, filled);
        match self.coloured(working, one, colours, (filled, grew))? {
            Hue::Is(colour) => {
                followed |= Some(&colour) != had.colour.as_ref();
                next.colour = Some(colour);
            }
            Hue::Own => (next.colour, filled) = (None, true),
            Hue::Stays => {}
        }
        Ok(Turned { next, followed, filled })
    }

    /// The icon `one` in the colour its look says now, where it has still the one it was given; drawn anew
    /// where it `grew`.
    fn coloured(
        &mut self,
        working: &mut Working,
        one: &One<'_>,
        (had, is): (Option<&ColourSpec>, Option<&ColourSpec>),
        (filled, grew): (bool, bool),
    ) -> Result<Hue, ToolError> {
        let Some(svg) = svg_of(working, (one.part, one.local))? else {
            return Ok(if had.is_some() { Hue::Own } else { Hue::Stays });
        };
        let (wanted, hue) = match (had, is) {
            (Some(had), is) => match self.colour(working, one.part, had)?.is_in(&svg) {
                false => (None, Hue::Own),
                true => {
                    let is = is.unwrap_or(had);
                    ((is != had || self.anew).then_some(is), Hue::Is(is.clone()))
                }
            },
            (None, Some(is)) if !filled => match ooxml_drawingml::svg_recolour::is_recoloured(&svg) {
                true => (None, Hue::Own),
                false => (Some(is), Hue::Is(is.clone())),
            },
            _ => (None, Hue::Stays),
        };
        let image = Image::read(Arc::clone(&svg));
        let drawn = match wanted {
            Some(colour) => self.colour(working, one.part, colour)?.on(&image),
            None => Ok(None),
        };
        // (an SVG with styles that cannot be carried over keeps its colours)
        let Ok(drawn) = drawn else { return Ok(Hue::Own) };
        if drawn.is_some() || grew {
            self.shown(working, (one.part, one.local), drawn.unwrap_or(image))?;
        }
        Ok(hue)
    }

    fn colour(&mut self, working: &mut Working, part: &str, colour: &ColourSpec) -> Result<&Colour, ToolError> {
        let words = colour_words(colour);
        Ok(match self.colours.entry((part.to_owned(), words)) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(free) => {
                let colour = Colour::of(&free.key().1, true, working, part)?;
                free.insert(colour)
            }
        })
    }

    /// The icon `local` of `part` showing `image`, its PNG drawn for its size now.
    fn shown(&mut self, working: &mut Working, (part, local): (&str, &str), image: Image) -> Result<(), ToolError> {
        let tree = working.tree(part)?;
        let index = working.index(&tree);
        let shape = index.find(local).and_then(|found| shape_at(tree.root(), &found.path));
        let Some(size) = shape.and_then(uncut) else {
            return Ok(());
        };
        let key = (part.to_owned(), Arc::clone(&image.data), size);
        let (embed, svg) = match self.stored.entry(key) {
            Entry::Occupied(known) => known.get().clone(),
            Entry::Vacant(free) => {
                let placing = Placing {
                    image: &image,
                    pictures: self.pictures,
                };
                free.insert(placing.related(working, part, size)?).clone()
            }
        };
        working.mutating(part, local)?;
        let tree = working.tree(part)?;
        let root = with_embed(tree.root(), local, false, &embed);
        let root = root.and_then(|root| with_embed(&root, local, true, &svg?));
        if let Some(root) = root {
            working.put(part, tree.with_root(Arc::new(root)));
        }
        Ok(())
    }
}

/// What following made of an icon or a tile.
struct Turned {
    /// What of its look it has.
    next: IconWords,
    followed: bool,
    /// Whether the colour is the icon's own.
    filled: bool,
}

/// The tile `one` of the side `is` says, or as large to the icon's size as before, where it has that of `had`.
fn tile_turned(working: &mut Working, one: &One<'_>, (had, is): (&IconWords, &IconWords)) -> Result<Turned, ToolError> {
    let mut next = had.clone();
    let followed = one.turned(working, &mut next.tile, is.tile.or_else(|| grown(had, is)))?;
    next.size = next.tile.and(is.size.or(had.size));
    Ok(Turned {
        next,
        followed,
        filled: false,
    })
}

/// What the colour of an icon comes to.
enum Hue {
    Stays,
    Is(ColourSpec),
    Own,
}

/// Whether the record `worn` may name `own` among what is the shape's own.
fn known(worn: &Worn, own: &str) -> bool {
    match worn.of == Worn::ICON {
        true => own == FILL,
        false => super::words::Piece::named(own).is_some(),
    }
}

/// The side of a tile no word says, that `had` one for an icon's size, for the size `is` says.
fn grown(had: &IconWords, is: &IconWords) -> Option<f64> {
    let (tile, before, after) = (had.tile?, had.size?, is.size?);
    Some((tile * after / before * 100.0).round() / 100.0)
}

/// The tile beside the icon at `path` of `root`, a member of the same group with the same look.
fn tile_beside<'r>(root: &'r Element, path: &[usize], icon: &Worn) -> Option<(&'r Element, Worn)> {
    let (_, above) = path.split_last().filter(|(_, above)| !above.is_empty())?;
    let members = shape_at(root, above)?.child_elements();
    let mut tiles = members.filter_map(|member| Some((&**member, Worn::of(member)?)));
    tiles.find(|(_, worn)| worn.of == Worn::TILE && worn.look == icon.look)
}

/// The longer side of the shape `local` of `part` as it is shown, points.
fn longer_side(working: &mut Working, part: &str, local: &str) -> Result<Option<f64>, ToolError> {
    let tree = working.tree(part)?;
    let index = working.index(&tree);
    let Some(path) = index.find(local).map(|one| &one.path) else {
        return Ok(None);
    };
    let Some((x, y, right, bottom)) = shape_at(tree.root(), path).and_then(own_box) else {
        return Ok(None);
    };
    let (across, down) = scale(tree.root(), path);
    #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
    let longer = ((right - x) as f64 * across).max((bottom - y) as f64 * down);
    Ok(Some((longer / EMU_PER_POINT * 100.0).round() / 100.0))
}

/// How large the whole image of `picture` is drawn, with what its frame leaves out, EMU.
fn uncut(picture: &Element) -> Option<(i64, i64)> {
    let (x, y, right, bottom) = own_box(picture)?;
    let cut = child(picture, "blipFill").and_then(|fill| child(fill, "srcRect"));
    let share = |side: &str| -> f64 {
        let cut = cut.and_then(|cut| attr(cut, side)?.parse::<f64>().ok());
        cut.unwrap_or(0.0) / 100_000.0
    };
    #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
    let size = |side: i64, cut: f64| whole(side as f64 / (1.0 - cut).max(0.01)).max(1);
    Some((
        size(right - x, share("l") + share("r")),
        size(bottom - y, share("t") + share("b")),
    ))
}

impl One<'_> {
    /// It with the longer side `is` where it still has the one it was given (`gave`, which says then what it
    /// has; none where it is its own); whether that changed it.
    fn turned(&self, working: &mut Working, gave: &mut Option<f64>, is: Option<f64>) -> Result<bool, ToolError> {
        let Some(was) = *gave else { return Ok(false) };
        if (self.longer - emu(was)).abs() > SAME {
            *gave = None;
            return Ok(false);
        }
        let Some(is) = is.filter(|is| emu(*is) != emu(was)) else {
            return Ok(false);
        };
        self.resized(working, is / was)?;
        *gave = Some(is);
        Ok(true)
    }

    /// It `times` as large about its middle, the groups around it fitted again; one tied to a cell of a
    /// table left to that.
    fn resized(&self, working: &mut Working, times: f64) -> Result<(), ToolError> {
        let (x, y, cx, cy) = self.frame;
        #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
        let sized = |side: i64| whole(side as f64 * times).max(1);
        let (wide, tall) = (sized(cx), sized(cy));
        let (left, top) = (x + (cx - wide) / 2, y + (cy - tall) / 2);
        let tied = self.tied(working)?;
        let own = Transform {
            x,
            y,
            cx,
            cy,
            ..Transform::default()
        };
        change_shape(working, self.part, self.local, |shape, a| {
            let frame = transform_of(shape, a)?;
            set_offset(frame, a, Some(left), Some(top), &own);
            set_extent(frame, a, Some(wide), Some(tall), &own);
            Some(())
        })?;
        refit_groups(working, self.part, self.path)?;
        corner_again(working, self.part, self.local)?;
        let Some((holder, before)) = tied else { return Ok(()) };
        working.change_shape(self.part, &holder, |shape| {
            let (bond, (x, y, ..)) = (CellBond::of(shape)?, own_box(shape)?);
            // (moved by nobody: it is still where it was put)
            let at = (bond.at.0 + x - before.0, bond.at.1 + y - before.1);
            Some((with_bond(shape, Some(&CellBond { at, ..bond }))?, ()))
        })?;
        working.leaves_to_cell(self.part, &holder);
        Ok(())
    }

    /// The local id of what is tied to a table's cell, itself or the group around it, with its left and top.
    fn tied(&self, working: &mut Working) -> Result<Option<Tied>, ToolError> {
        if CellBond::of(self.shape).is_none() && self.path.len() < 2 {
            return Ok(None);
        }
        let tree = working.tree(self.part)?;
        let index = working.index(&tree);
        let holders = (1..=self.path.len()).rev().filter_map(|depth| self.path.get(..depth));
        let mut tied = holders.filter_map(|path| {
            let shape = shape_at(tree.root(), path)?;
            CellBond::of(shape)?;
            let (x, y, ..) = own_box(shape)?;
            Some((index.local_at(path)?.to_owned(), (x, y)))
        });
        Ok(tied.next())
    }
}
