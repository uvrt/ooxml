//! Owns: the icons tied to the cells of a slide's tables (`ooxml_slides::cell_bond`) kept with them,
//! worked out in one place once an edit is done, whichever it was ([`follow`], called by
//! [`crate::edit::Working::finish`]), with what became of them ([`followed`]); and a slide's tables and
//! tied icons ([`Side`]), which `check` reads too.
//!
//! An icon stands where its cell puts it (`crate::tables::cell_places`), never where it stood plus a
//! difference: an edit that moves a table and its icons itself moves none of them twice. One moved since
//! it was put there, by hand or by a tool, keeps its distance from that place while its middle is in its
//! cell, and is tied no longer where it is not. One whose row, column or table the edit takes away goes
//! with it; a merged cell that lives on keeps it. One in a group with other shapes is not moved. Only a
//! table that changed is laid out, and only on a slide that has such an icon.
//!
//! A bond that named no cell before the edit (a person deleted the row in PowerPoint) stays as it is,
//! for `check` to name, until the edit gives a row that id again. A new icon the edit left to its cell
//! ([`Working::leaves_to_cell`]) is put there too, and not told: the edit's reply lists it as new.
//!
//! Must not: lay a table out, or know which tool made the edit.

use super::arrange::delete::delete;
use super::frames::{slide_bounds, transform_of, whole};
use super::glued::drawingml_like;
use super::moving;
use crate::checks::Measuring;
use crate::edit::Working;
use crate::read::sheet::{Frame, Shape, Sheet as Shapes};
use crate::tables::cell_places::{holds, CellPlaces};
use crate::text::{text_address, Found};
use ooxml_drawingml::shape_props::Transform;
use ooxml_drawingml::transform::set_offset;
use ooxml_slides::cell_bond::{any_bond, with_bond, Bonded, CellBond};
use ooxml_slides::stamp::properties_of;
use ooxml_slides::table::{grid_ids, region_at, table_of};
use ooxml_slides::{Deck, ShapeIndex, Sheet, SlideEntry};
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::SheetContext;
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::attr;
use ooxml_xml::Element;
use std::cell::LazyCell;
use std::collections::BTreeSet;
use std::sync::Arc;

pub mod followed;

use followed::Followed;

/// How far an icon may be from where it was put and not have been moved, EMU: a twentieth of a point,
/// which nobody sees.
const SAME: i64 = 635;

/// An icon tied to a cell, as a slide has it.
pub(crate) struct Tied {
    /// Its local id.
    pub local: String,
    pub bond: CellBond,
    /// Its frame on the slide.
    pub frame: Frame,
    /// Whether it has a tile: the bond is their group's.
    pub tiled: bool,
    /// Whether it is in a group with other shapes.
    grouped: bool,
}

impl Tied {
    /// Whether it is where it was put, or as far from there as its table, now at `table`, is from where
    /// that was: nobody has moved it since.
    pub(crate) fn as_put(&self, table: Frame) -> bool {
        let ((x, y), (left, top)) = (self.bond.at, self.bond.table_at);
        close(self.frame, (x, y)) || close(self.frame, (x + table.0 - left, y + table.1 - top))
    }
}

/// Whether the left and top of `frame` are `(x, y)`, as far as anybody sees.
pub(crate) fn close(frame: Frame, (x, y): (i64, i64)) -> bool {
    (frame.0 - x).abs() <= SAME && (frame.1 - y).abs() <= SAME
}

/// A table on a slide.
pub(crate) struct Placed<'t> {
    /// Its local id, and its `p:cNvPr@id`.
    pub local: String,
    id: Option<u64>,
    /// Its `a:tbl`, and its frame on the slide.
    pub table: &'t Element,
    pub frame: Frame,
    /// Its shape, or the slide's group that is in.
    member: &'t Element,
}

/// A slide's tables and the icons tied to them, as a deck has them.
pub(crate) struct Side<'t> {
    pub deck: &'t Deck,
    slide: &'t SlideEntry,
    root: &'t Element,
    index: Arc<ShapeIndex>,
    pub shapes: Vec<Shape<'t>>,
    pub tables: Vec<Placed<'t>>,
    pub icons: Vec<Tied>,
}

impl<'t> Side<'t> {
    /// `slide` of `deck`, whose shapes are `sheet`'s; `None` where it cannot be read.
    pub(crate) fn of(
        (deck, slide): (&'t Deck, &'t SlideEntry),
        sheet: &'t Shapes,
        measuring: Measuring<'_>,
    ) -> Option<Side<'t>> {
        let frame = |shape: &Shape<'_>| {
            if shape.top {
                return shape.own_frame();
            }
            let context = SheetContext::new(deck, measuring.office, &slide.part).ok()??;
            slide_bounds(&context.placement(&shape.path)?)
        };
        let shapes = sheet.shapes();
        let (mut tables, mut icons, mut member) = (Vec::new(), Vec::new(), None);
        for shape in &shapes {
            // (a group comes before its members)
            member = if shape.top { Some(shape.element) } else { member };
            let (table, bond) = (table_of(shape.element), CellBond::of(shape.element));
            if table.is_none() && bond.is_none() {
                continue;
            }
            let (Some(local), Some(frame), Some(member)) = (shape.local.clone(), frame(shape), member) else {
                continue;
            };
            if let Some(table) = table {
                let id = properties_of(shape.element).and_then(|own| attr(own, "id")?.parse().ok());
                let local = local.clone();
                tables.push(Placed {
                    local,
                    id,
                    table,
                    frame,
                    member,
                });
            }
            if let Some(bond) = bond {
                let (tiled, grouped) = (shape.kind() == "grpSp", !shape.top);
                icons.push(Tied {
                    local,
                    bond,
                    frame,
                    tiled,
                    grouped,
                });
            }
        }
        Some(Side {
            deck,
            slide,
            root: sheet.root()?,
            index: deck.shape_index(&slide.part).ok()?,
            shapes,
            tables,
            icons,
        })
    }

    /// The table a bond names.
    pub(crate) fn table(&self, bond: &CellBond) -> Option<&Placed<'t>> {
        self.tables.iter().find(|table| table.id == Some(bond.table))
    }

    /// The cell a bond names.
    pub(crate) fn cell(&self, bond: &CellBond) -> Option<Bonded> {
        bond.cell(self.root, &self.index)
    }

    /// The shape `local`, as the tools name it.
    pub(crate) fn found(&self, local: &str) -> Found {
        Found {
            part: self.slide.part.clone(),
            sheet: Sheet::Slide(self.slide.id),
            local: local.to_owned(),
        }
    }
}

/// The icons tied to the tables on the slides the edit touched, as those now have them.
///
/// # Errors
/// As [`Working::deck_now`] and [`Working::tree`].
pub(crate) fn follow(working: &mut Working, measuring: Measuring<'_>) -> Result<Vec<Followed>, ToolError> {
    let mut told = Vec::new();
    for touched in working.slides_touched()? {
        let (slide, part) = (&touched.slide, touched.slide.part.as_str());
        let at = (slide, measuring);
        let was = working.deck().package().tree(part).ok().flatten();
        // (a slide the edit made stands for itself before it)
        let new = was.is_none();
        let Some(tree) = was.map_or_else(|| working.peek(part), |was| Ok(Some(was)))? else {
            continue;
        };
        if touched.anew && !new {
            // (an icon tied beside the edit is one it did not see)
            working.reads_tied(part);
        }
        if any_bond(tree.root()) {
            let deck = working.deck_now()?;
            let before = if new { deck.clone() } else { working.deck().clone() };
            told.extend(kept(working, at, (&before, &deck), (new, touched.anew, None))?);
        }
        let left = working.left_to_cells(part);
        if !left.is_empty() {
            // (each stands for itself before the edit)
            let deck = working.deck_now()?;
            kept(working, at, (&deck, &deck), (true, false, Some(&left)))?;
        }
    }
    Ok(told)
}

/// How a slide is looked at: whether the edit made it, whether it may have laid its text out otherwise,
/// and which of its icons alone are kept with their cells.
type How<'h> = (bool, bool, Option<&'h BTreeSet<String>>);

/// The icons of `slide`, as `before` and `deck`, the deck now, have it, kept with their cells.
///
/// # Errors
/// As [`Working::tree`].
fn kept(
    working: &mut Working,
    (slide, measuring): (&SlideEntry, Measuring<'_>),
    (before, deck): (&Deck, &Deck),
    how: How<'_>,
) -> Result<Vec<Followed>, ToolError> {
    let sheets = (Shapes::of(before, &slide.part), Shapes::of(deck, &slide.part));
    let (Ok(was), Ok(now)) = (&sheets.0, &sheets.1) else {
        return Ok(Vec::new());
    };
    let was = Side::of((before, slide), was, measuring);
    let (Some(was), Some(now)) = (was, Side::of((deck, slide), now, measuring)) else {
        return Ok(Vec::new());
    };
    let edited = Edited { was, now, measuring };
    edited.follow(working, how)
}

/// A slide before and after an edit.
struct Edited<'t, 'm> {
    was: Side<'t>,
    now: Side<'t>,
    measuring: Measuring<'m>,
}

/// What becomes of an icon that does not stay as it is.
enum Outcome {
    /// It is put where this bond says, and tied by it.
    Put(CellBond),
    /// It goes with its cell.
    Gone,
    /// It is tied to nothing any more.
    Loose,
}

/// An icon before an edit and as that left it.
type Pair<'i> = (&'i Tied, &'i Tied);

impl Edited<'_, '_> {
    /// The icons (`only` these, where given) as their tables now have them; on a slide the edit made
    /// (`new`), and one whose text it may have laid out otherwise (`anew`), those of every table.
    fn follow(&self, working: &mut Working, (new, anew, only): How<'_>) -> Result<Vec<Followed>, ToolError> {
        let (mut told, part) = (Vec::new(), &self.was.slide.part);
        let meant = |icon: &&Tied| only.is_none_or(|only| only.contains(&icon.local));
        let icons = || self.was.icons.iter().filter(meant);
        let tables: BTreeSet<u64> = icons().map(|icon| icon.bond.table).collect();
        for id in tables {
            let icons = icons().filter(|icon| icon.bond.table == id);
            // (one the edit deleted, or tied itself, is its own)
            let own = |icon: &Tied| {
                self.now
                    .icons
                    .iter()
                    .find(|own| own.local == icon.local && own.bond == icon.bond)
            };
            let icons: Vec<Pair<'_>> = icons.filter_map(|icon| Some((icon, own(icon)?))).collect();
            let Some((first, _)) = icons.first() else { continue };
            let changed = match (self.was.table(&first.bond), self.now.table(&first.bond)) {
                (Some(was), Some(now)) => {
                    anew || new || !std::ptr::eq(was.member, now.member) && was.member != now.member
                }
                (was, now) => was.is_some() || now.is_some(),
            };
            // (one made under the id of another gone before has none of its icons)
            let table = self.was.table(&first.bond).or_else(|| self.now.table(&first.bond));
            let Some(table) = table.filter(|_| changed) else {
                continue;
            };
            if !new {
                let read = icons.iter().map(|(icon, _)| &icon.local).chain([&table.local]);
                read.for_each(|local| working.reads_alone(part, local));
            }
            working.reads_design(part);
            let outcomes = self.outcomes(&table.local, &icons);
            let mut followed = Followed {
                table: text_address(&self.now.found(&table.local), None),
                ..Followed::default()
            };
            for ((_, own), outcome) in icons.iter().zip(outcomes) {
                let Some(outcome) = outcome else { continue };
                self.settle(working, own, outcome, &mut followed)?;
            }
            told.extend(followed.any().then_some(followed));
        }
        Ok(told)
    }

    /// What becomes of each of `icons`, tied to the table `local`; `None` where it stays as it is.
    fn outcomes(&self, local: &str, icons: &[Pair<'_>]) -> Vec<Option<Outcome>> {
        let lay_out = |side: &Side<'_>| CellPlaces::on(side.deck, &side.found(local), self.measuring);
        let (before, after) = (
            LazyCell::new(|| lay_out(&self.was)),
            LazyCell::new(|| lay_out(&self.now)),
        );
        let outcome = |pair: &Pair<'_>| self.outcome(*pair, icons, || before.as_ref(), || after.as_ref());
        icons.iter().map(outcome).collect()
    }

    /// What becomes of one of `icons`, its table laid out as `before` and `after` say.
    fn outcome<'p>(
        &self,
        (icon, own): Pair<'_>,
        icons: &[Pair<'_>],
        before: impl Fn() -> Option<&'p CellPlaces>,
        after: impl Fn() -> Option<&'p CellPlaces>,
    ) -> Option<Outcome> {
        let Some(cell) = self.was.cell(&icon.bond) else {
            // (a row under the id of one a person took away)
            return self.now.cell(&icon.bond).map(|_| Outcome::Loose);
        };
        let was = self.was.table(&icon.bond)?;
        let mut nudge = icon.bond.nudge;
        if !icon.grouped && !icon.as_put(was.frame) {
            let (place, put) = before()?.put((cell.row, cell.column), icon.bond.anchor, icon.frame, icon.tiled);
            if !holds(place, icon.frame) {
                return Some(Outcome::Loose);
            }
            nudge = (icon.frame.0 - put.0, icon.frame.1 - put.1);
        }
        let Some((bond, at)) = self.lives_on(&icon.bond, &cell, was.table) else {
            return Some(Outcome::Gone);
        };
        if icon.grouped {
            return (bond != icon.bond).then_some(Outcome::Put(bond));
        }
        let (now, places) = (self.now.table(&bond)?, after()?);
        // (the same edit took it off the table)
        if (own.frame.0, own.frame.1) != (icon.frame.0, icon.frame.1) && !holds(places.whole(), own.frame) {
            return Some(Outcome::Loose);
        }
        let (place, put) = places.put((at.row, at.column), bond.anchor, own.frame, icon.tiled);
        let grid = |table: &Element| (grid_ids::of_rows(table), grid_ids::of_columns(table));
        let spans = |table: &Element, cell: &Bonded| region_at(table, cell.row, cell.column);
        let region = spans(now.table, &at);
        if spans(was.table, &cell) != region && grid(was.table) == grid(now.table) {
            // cells merged, or parted again: an icon that was not in the middle of its own stays where it
            // is, as do two that are in one now, which would lie on each other
            let with = |(_, other): &&Pair<'_>| {
                let theirs = self.now.cell(&other.bond).map(|cell| spans(now.table, &cell));
                other.bond.anchor == bond.anchor && theirs == Some(region)
            };
            let stays = nudge != (0, 0) || icons.iter().filter(with).count() > 1;
            nudge = match stays && holds(place, own.frame) {
                true => (own.frame.0 - put.0, own.frame.1 - put.1),
                false => (0, 0),
            };
        }
        let at = nudged(put, nudge, place);
        let as_it_is = close(own.frame, at) && (bond, nudge) == (icon.bond, icon.bond.nudge);
        let table_at = (now.frame.0, now.frame.1);
        (!as_it_is).then_some(Outcome::Put(CellBond {
            at,
            table_at,
            nudge,
            ..bond
        }))
    }

    /// The cell `bond` names after the edit, `cell` before it in `table`: where its row or column went and
    /// it is merged with others, the first left of these, with the bond that names it; `None` where nothing
    /// is left of it.
    fn lives_on(&self, bond: &CellBond, cell: &Bonded, table: &Element) -> Option<(CellBond, Bonded)> {
        if let Some(at) = self.now.cell(bond) {
            return Some((*bond, at));
        }
        let now = self.now.table(bond)?.table;
        let region = region_at(table, cell.row, cell.column);
        let left = |was: Vec<Option<u64>>, now: Vec<Option<u64>>, (from, to): (usize, usize)| {
            let own = was.get(from..=to).unwrap_or_default().iter().flatten();
            own.copied().find(|id| now.contains(&Some(*id)))
        };
        let rows = (region.top, region.bottom);
        let columns = (region.left, region.right);
        let bond = CellBond {
            row: left(grid_ids::of_rows(table), grid_ids::of_rows(now), rows)?,
            column: left(grid_ids::of_columns(table), grid_ids::of_columns(now), columns)?,
            ..*bond
        };
        self.now.cell(&bond).map(|at| (bond, at))
    }

    /// `outcome` made of the icon `own` in `working`, and told.
    ///
    /// # Errors
    /// As [`Working::tree`].
    fn settle(
        &self,
        working: &mut Working,
        own: &Tied,
        outcome: Outcome,
        told: &mut Followed,
    ) -> Result<(), ToolError> {
        let found = self.now.found(&own.local);
        let address = text_address(&found, None);
        match outcome {
            Outcome::Put(bond) => {
                let moves = !own.grouped && !close(own.frame, bond.at);
                working.change_shape(&found.part, &found.local, |shape| {
                    let a = drawingml_like(shape);
                    let mut owned = Owned::open(shape);
                    if moves {
                        let (x, y, cx, cy) = own.frame;
                        let frame = Transform {
                            x,
                            y,
                            cx,
                            cy,
                            ..Transform::default()
                        };
                        set_offset(
                            transform_of(&mut owned, &a)?,
                            &a,
                            Some(bond.at.0),
                            Some(bond.at.1),
                            &frame,
                        );
                    }
                    let shape = owned.close();
                    Some((with_bond(&shape, Some(&bond)).unwrap_or(shape), ()))
                })?;
                if moves {
                    told.moved.push(address);
                    moving::followed(working, &found, true)?;
                }
            }
            Outcome::Gone => {
                delete(working, &found, 0)?;
                told.gone.push(address);
            }
            Outcome::Loose => {
                working.change_shape(&found.part, &found.local, |shape| Some((with_bond(shape, None)?, ())))?;
                told.loose.push(address);
            }
        }
        Ok(())
    }
}

/// The left and top of `put` moved by `nudge`, its middle kept in `cell`.
pub(crate) fn nudged(put: Frame, nudge: (i64, i64), cell: Rect) -> (i64, i64) {
    let along = |at: i64, by: i64, size: i64, from: f64, to: f64| {
        let (from, to) = (whole(from) - size / 2, whole(to) - size / 2);
        (at + by).min(to).max(from)
    };
    let x = along(put.0, nudge.0, put.2, cell.0, cell.2);
    (x, along(put.1, nudge.1, put.3, cell.1, cell.3))
}

#[cfg(test)]
mod tests;
