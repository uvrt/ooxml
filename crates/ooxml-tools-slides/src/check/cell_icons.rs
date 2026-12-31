//! Owns: `check`'s fact of the icons that stand wrong in a slide's tables (`icons`, decision
//! cell-icons-2026-12-29), each with the `fix` that ends it:
//!
//! - one tied to a cell (`ooxml_slides::cell_bond`) is off where its cell puts it: its row moved and it
//!   did not (a person's edit in PowerPoint), it stands across the border of its row, or it is out of
//!   line while the others of its column stand level ([`Table::seated`]). One moved out of its cell by
//!   hand is tied no longer;
//! - pictures nobody tied are icons only where at least three alike stand one above the other in one
//!   column of a table, and are off where they are not in the middle of their rows ([`Table::untied`]).
//!   Which row is an icon's is known by the others that stand right, by the rows as the file states them
//!   (an icon placed by these stayed when a text made its row taller), or by there being one icon a row
//!   ([`rows`]). Where it would be a guess nothing is told: a logo, a stamp or a screenshot over a table
//!   is no icon;
//! - either covers the text of its cell;
//! - its row, column or table is gone.
//!
//! The `fix` of one off its place is `ppt_arrange` align to its cell where that puts it there: it ties the
//! picture too, which then moves with its row. One that is larger, or stands elsewhere than in the middle, is
//! put right by its box.
//!
//! Must not: tell what an edit did with an icon (`crate::followed`), or move one.

use crate::checks::Measuring;
use crate::read::sheet::{Frame, Sheet as Shapes};
use crate::shapes::bonded::{close, nudged, Placed, Side, Tied};
use crate::shapes::frames::whole;
use crate::tables::cell_places::{holds, margins, CellPlaces};
use crate::text::text_address;
use ooxml_base::pyfmt::{fixed6_trimmed, round2};
use ooxml_slides::table::{cell, cell_text, flags, row_heights};
use ooxml_slides::{Deck, SlideEntry, EMU_PER_POINT};
use ooxml_slides_layout::items::Rect;
use ooxml_xml::view::{attr, child};
use serde_json::{json, Map, Value};

/// Places this close are one; what is farther than the second from its own is off it. EMU.
const SAME: f64 = EMU_PER_POINT;
const OFF: f64 = 2.0 * EMU_PER_POINT;
/// How many pictures alike one above the other in a column of a table are its icons.
const ALIKE: usize = 3;
/// What is kept free between an icon and the text beside it, and the least a cell's text is left.
const GAP: f64 = 3.6 * EMU_PER_POINT;
const TEXT: f64 = 24.0 * EMU_PER_POINT;
/// The most entries of a slide; `icons_left_out` counts the rest.
const PER_SLIDE: usize = 12;

/// Said with the entries.
const NOTE: &str = "icons: pictures that stand wrong in a table's cells. off: pt below where the cell puts it \
(negative: above), off_x: right of it; larger: than its cell; over_text: pt of the cell's text it covers; gone: its \
row, column or table is deleted. fix ends the entry: call every one, as icons not tied to a cell are told only where \
three or more are alike";

/// A picture of the slide: its local id and its frame.
type Picture = (String, Frame);

/// An icon tied to a cell, the cell and its place, and where that puts the icon.
type Seat<'i> = (&'i Tied, (usize, usize), Rect, Frame);

/// An icon in a cell of a table.
struct Icon<'i> {
    local: &'i str,
    frame: Frame,
    tiled: bool,
    cell: (usize, usize),
    /// Where the cell is.
    place: Rect,
    /// Its frame where it stands right: its own, unless it is told off that.
    to: Frame,
}

/// A table with icons, laid out.
struct Table<'s, 't> {
    on: &'s Placed<'t>,
    places: CellPlaces,
}

/// `check`'s fact of the slides `ids`: `icons`, its note and `icons_left_out`, where an icon stands wrong.
pub(crate) fn icons_json(deck: &Deck, ids: &[u32], measuring: Measuring<'_>) -> Map<String, Value> {
    let (mut found, mut left_out) = (Vec::new(), 0);
    for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
        let mut told = of_slide(deck, entry, measuring).unwrap_or_default();
        left_out += told.len().saturating_sub(PER_SLIDE);
        told.truncate(PER_SLIDE);
        found.append(&mut told);
    }
    let mut out = Map::new();
    if !found.is_empty() {
        out.insert("icons".into(), Value::from(found));
        if left_out > 0 {
            out.insert("icons_left_out".into(), Value::from(left_out));
        }
        out.insert("icons_note".into(), Value::from(NOTE));
    }
    out
}

/// Takes out of the collisions of `data`, of the slides `ids`, those its `icons` tell with their `fix`: an
/// icon, or a member of its group, over the text of its cell and of no other.
pub(crate) fn tell_once(deck: &Deck, ids: &[u32], data: &mut Map<String, Value>) {
    let icons = data.get("icons").and_then(Value::as_array).into_iter().flatten();
    let over = icons.filter(|icon| icon.get("over_text").is_some());
    let told: Vec<(Value, Value)> = over
        .filter_map(|icon| Some((icon.get("icon")?.clone(), icon.get("cell")?.clone())))
        .collect();
    if told.is_empty() {
        return;
    }
    let slides = ids.iter().filter_map(|id| deck.slide(*id));
    let shapes = slides.filter_map(|entry| Some(Shapes::of(deck, &entry.part).ok()?.addresses(entry.id)));
    let shapes: Vec<_> = shapes.collect();
    let within = |shape: &str, icon: &str| {
        shapes.iter().any(|of_slide| {
            let path = |address: &str| of_slide.iter().find(|(_, own)| *own == address).map(|(path, _)| path);
            path(shape)
                .zip(path(icon))
                .is_some_and(|(shape, icon)| shape.starts_with(icon))
        })
    };
    if let Some(Value::Array(collisions)) = data.get_mut("collisions") {
        collisions.retain(|c| {
            let shape = c.get("shape").and_then(Value::as_str).unwrap_or_default();
            let one = c.get("cells").is_none();
            !(one
                && told.iter().any(|(icon, cell)| {
                    c.get("other") == Some(cell) && icon.as_str().is_some_and(|icon| within(shape, icon))
                }))
        });
    }
}

/// What is told of one slide; `None` where it has no icon, or cannot be read.
fn of_slide(deck: &Deck, entry: &SlideEntry, measuring: Measuring<'_>) -> Option<Vec<Value>> {
    let sheet = Shapes::of(deck, &entry.part).ok()?;
    let side = Side::of((deck, entry), &sheet, measuring)?;
    let pictures = side
        .shapes
        .iter()
        .filter(|shape| shape.top && matches!(shape.kind(), "pic" | "grpSp"));
    let pictures = pictures.filter_map(|shape| Some((shape.local.clone()?, shape.own_frame()?)));
    let mut pictures: Vec<Picture> = pictures.collect();
    if side.icons.is_empty() && pictures.len() < ALIKE {
        return None;
    }
    let laid = side.tables.iter().filter_map(|on| {
        let places = CellPlaces::on(deck, &side.found(&on.local), measuring)?;
        Some(Table { on, places })
    });
    let tables: Vec<Table<'_, '_>> = laid.collect();
    let mut told = Vec::new();
    // each icon tied to a table with that; one moved out of its cell, or whose table is gone and that
    // stands over another, is a picture like any other
    let mut seats: Vec<Vec<(&Tied, (usize, usize))>> = tables.iter().map(|_| Vec::new()).collect();
    for icon in &side.icons {
        let Some(cell) = side.cell(&icon.bond) else {
            let over = tables.iter().any(|table| holds(table.places.whole(), icon.frame));
            if side.table(&icon.bond).is_some() || !over {
                pictures.retain(|(local, _)| *local != icon.local);
                let icon = text_address(&side.found(&icon.local), None);
                told.push(json!({"icon": icon, "gone": true, "fix": format!("ppt_arrange delete {icon}")}));
            }
            continue;
        };
        let own = |(table, _): &(&Table<'_, '_>, &mut Vec<_>)| table.on.local == cell.table;
        let Some((table, seats)) = tables.iter().zip(&mut seats).find(own) else {
            continue;
        };
        let at = (cell.row, cell.column);
        if icon.as_put(table.on.frame) || holds(table.places.rect(&table.places.region(at)), icon.frame) {
            pictures.retain(|(local, _)| *local != icon.local);
            seats.push((icon, at));
        }
    }
    for (table, seats) in tables.iter().zip(&seats) {
        let found = side.found(&table.on.local);
        let mut icons = table.seated(seats);
        icons.append(&mut table.untied(&pictures));
        let (right, off): (Vec<Icon<'_>>, Vec<_>) = icons.into_iter().partition(|icon| icon.to == icon.frame);
        let names = |icon: &Icon<'_>| {
            (
                text_address(&side.found(icon.local), None),
                text_address(&found, Some(icon.cell)),
            )
        };
        told.extend(off.iter().map(|icon| icon.off_place(names(icon))));
        let written = |icon: &&Icon<'_>| !cell_text(table.on.table, icon.cell.0, icon.cell.1).trim().is_empty();
        let right: Vec<&Icon<'_>> = right.iter().filter(written).collect();
        if !right.is_empty() {
            let cells: Vec<(usize, usize)> = right.iter().map(|icon| icon.cell).collect();
            let inks = table.places.inks((deck, &found), &cells, measuring);
            let covering = right.iter().zip(inks);
            told.extend(covering.filter_map(|(icon, ink)| icon.over(ink?, table.on, names(icon))));
        }
    }
    Some(told)
}

impl Table<'_, '_> {
    /// The icons `seats` tied to its cells, each with its cell.
    fn seated<'i>(&self, seats: &[(&'i Tied, (usize, usize))]) -> Vec<Icon<'i>> {
        let put = |(icon, cell): &(&'i Tied, (usize, usize))| {
            let (place, put) = self.places.put(*cell, icon.bond.anchor, icon.frame, icon.tiled);
            (*icon, *cell, place, put)
        };
        let seats: Vec<Seat<'i>> = seats.iter().map(put).collect();
        let column = |cell: (usize, usize)| self.places.region(cell).left;
        let below = |icon: &Tied, place: Rect| emu(icon.frame.1) - place.1;
        let icon = |&(icon, cell, place, put): &Seat<'i>| {
            let (as_put, frame) = (icon.as_put(self.on.frame), icon.frame);
            // it is out of line where the others of its column are not, unless it begins as far below the
            // top of its row as they do
            let odd = !within(frame.1 - put.1, OFF) && {
                let others = seats
                    .iter()
                    .filter(|other| other.0.local != icon.local && column(other.1) == column(cell));
                let (level, not): (Vec<&Seat<'_>>, Vec<_>) =
                    others.partition(|(other, _, _, put)| within(other.frame.1 - put.1, SAME));
                let alike = |other: f64| (other - below(icon, place)).abs() <= SAME;
                most(level.len(), level.len() + not.len()) && !level.iter().all(|other| alike(below(other.0, other.2)))
            };
            let (x, y) = nudged(put, icon.bond.nudge, place);
            let stayed = |by: i64| as_put && !within(by, OFF);
            let off = crosses(frame, place) || stayed(frame.1 - y);
            let x = if stayed(frame.0 - x) { x } else { frame.0 };
            let y = match off {
                _ if odd => put.1,
                true if crosses((x, y, frame.2, frame.3), place) => put.1,
                true => y,
                false => frame.1,
            };
            let to = self.fitting(icon, (cell, place), (x, y, frame.2, frame.3));
            Icon {
                local: &icon.local,
                frame,
                tiled: icon.tiled,
                cell,
                place,
                to,
            }
        };
        seats.iter().map(icon).collect()
    }

    /// `to`, the place of `icon` in its cell; of one larger than that, where one that fits stands.
    fn fitting(&self, icon: &Tied, (cell, place): ((usize, usize), Rect), to: Frame) -> Frame {
        let (w, h) = (emu(to.2), emu(to.3));
        if w <= place.2 - place.0 + SAME && h <= place.3 - place.1 + SAME {
            return to;
        }
        let (across, down) = margins(place, icon.tiled);
        let room = |from: f64, to: f64, margin: f64| to - from - 2.0 * margin * EMU_PER_POINT;
        let scale = (room(place.0, place.2, across) / w).min(room(place.1, place.3, down) / h);
        let size = (0, 0, whole(w * scale), whole(h * scale));
        self.places.put(cell, icon.bond.anchor, size, icon.tiled).1
    }

    /// The pictures nobody tied that are icons of a column of it, those whose row is known.
    fn untied<'i>(&self, pictures: &'i [Picture]) -> Vec<Icon<'i>> {
        let mut columns: Vec<(usize, Vec<&'i Picture>)> = Vec::new();
        for picture in pictures {
            let (_, (x, _, w, h)) = *picture;
            let Some(region) = self.places.under(picture.1).map(|cell| self.places.region(cell)) else {
                continue;
            };
            let row = self.places.rect(&region);
            let alike = |(_, other): &Picture| {
                let size = |own: i64, other: i64| (own - other).abs() * 10 <= other;
                size(w, other.2) && size(h, other.3) && within(x + w / 2 - other.0 - other.2 / 2, SAME)
            };
            let set = columns
                .iter_mut()
                .find(|(column, set)| *column == region.left && set.first().is_some_and(|own| alike(own)));
            match set {
                _ if emu(h) > 2.0 * (row.3 - row.1) => {}
                Some((_, set)) => set.push(picture),
                None => columns.push((region.left, vec![picture])),
            }
        }
        columns.retain(|(_, set)| set.len() >= ALIKE);
        columns
            .into_iter()
            .flat_map(|(column, set)| self.in_rows(column, set))
            .collect()
    }

    /// The icons `set` of the grid column `column`, each in its row where that is known.
    fn in_rows<'i>(&self, column: usize, mut set: Vec<&'i Picture>) -> Vec<Icon<'i>> {
        set.sort_by_key(|(_, frame)| frame.1);
        let heights = row_heights(self.on.table);
        let own = (0..heights.len()).map(|row| (row, self.places.region((row, column))));
        let regions: Vec<_> = own
            .filter(|(row, region)| region.top == *row)
            .map(|(_, region)| region)
            .collect();
        let places: Vec<Rect> = regions.iter().map(|region| self.places.rect(region)).collect();
        // (as the file states them: a text can make a row taller)
        let above = |row: usize| emu(self.on.frame.1 + heights.iter().take(row).sum::<i64>());
        let stated: Vec<(f64, f64)> = regions.iter().map(|r| (above(r.top), above(r.bottom + 1))).collect();
        let drawn: Vec<(f64, f64)> = places.iter().map(|place| (place.1, place.3)).collect();
        let icons: Vec<(f64, f64)> = set.iter().map(|(_, f)| (emu(f.1), emu(f.1 + f.3))).collect();
        let known = rows(&icons, &drawn, &stated, flags(self.on.table).on("first_row"));
        let icon = |(picture, row): (&'i Picture, Option<usize>)| {
            let ((local, frame), region, place) = (picture, regions.get(row?)?, *places.get(row?)?);
            let y = whole((place.1 + place.3 - emu(frame.3)) / 2.0);
            let y = if within(frame.1 - y, OFF) { frame.1 } else { y };
            let (cell, to) = ((region.top, region.left), (frame.0, y, frame.2, frame.3));
            Some(Icon {
                local,
                frame: *frame,
                tiled: false,
                cell,
                place,
                to,
            })
        };
        set.into_iter().zip(known).filter_map(icon).collect()
    }
}

/// The row of each of `icons` (their tops and bottoms, from the top), among the rows of their column as
/// `drawn` and as the file has them (`stated`), a `header` first; `None` where it is not known.
fn rows(icons: &[(f64, f64)], drawn: &[(f64, f64)], stated: &[(f64, f64)], header: bool) -> Vec<Option<usize>> {
    let middle = |(top, bottom): (f64, f64)| f64::midpoint(top, bottom);
    let under =
        |icon: (f64, f64), rows: &[(f64, f64)]| rows.iter().position(|row| (row.0..row.1).contains(&middle(icon)));
    let level = |rows: &[(f64, f64)]| -> Vec<Option<usize>> {
        let in_middle = |icon: &(f64, f64)| {
            let row = under(*icon, rows)?;
            ((middle(*rows.get(row)?) - middle(*icon)).abs() <= SAME).then_some(row)
        };
        icons.iter().map(in_middle).collect()
    };
    let known = |rows: &[Option<usize>]| most(rows.iter().flatten().count(), rows.len());
    let (by_drawn, by_stated) = (level(drawn), level(stated));
    if known(&by_drawn) {
        // (one that is not is in the row it stands in, where no other icon is; none that begins as far
        // below the top of that as the others do: at the top of a row taller than theirs)
        let below = |icon: &(f64, f64), row: usize| drawn.get(row).map(|row| icon.0 - row.0);
        let level = icons.iter().zip(&by_drawn);
        let level: Vec<f64> = level.filter_map(|(icon, row)| below(icon, (*row)?)).collect();
        let odd = |icon: &(f64, f64)| {
            let row = under(*icon, drawn)?;
            let own = below(icon, row)?;
            level.iter().any(|other| (other - own).abs() > SAME).then_some(row)
        };
        let own = icons.iter().zip(&by_drawn).map(|(icon, row)| row.or_else(|| odd(icon)));
        let own: Vec<Option<usize>> = own.collect();
        let alone = |row: &usize| own.iter().flatten().filter(|own| *own == row).count() == 1;
        return own.iter().map(|row| row.filter(alone)).collect();
    }
    if known(&by_stated) {
        return by_stated;
    }
    let across = icons.iter().any(|icon| {
        let row = under(*icon, drawn).and_then(|row| drawn.get(row));
        row.is_some_and(|row| row.0 - icon.0 > SAME || icon.1 - row.1 > SAME)
    });
    let first = usize::from(header && icons.len() + 1 == drawn.len());
    if across && icons.len() + first == drawn.len() {
        return (first..drawn.len()).map(Some).collect();
    }
    vec![None; icons.len()]
}

/// Whether `right` of `all` are most of them, two at least.
fn most(right: usize, all: usize) -> bool {
    right >= 2 && 2 * right > all
}

impl Icon<'_> {
    /// The entry of the one named `icon`, off its place in `cell`.
    fn off_place(&self, (icon, cell): (String, String)) -> Value {
        let (frame, to) = (self.frame, self.to);
        let larger = (to.2, to.3) != (frame.2, frame.3);
        let middle = |from: f64, to: f64, size: i64| whole((from + to - emu(size)) / 2.0);
        let (x, y) = (
            middle(self.place.0, self.place.2, to.2),
            middle(self.place.1, self.place.3, to.3),
        );
        // (the call that ties it to the cell too, where it puts it in the same place)
        let align = match larger {
            false if close(to, (x, y)) => Some(format!("ppt_arrange align {icon} to {cell}")),
            false if to.0 == frame.0 && close(to, (to.0, y)) => {
                Some(format!("ppt_arrange align {icon} to {cell} edge=middle"))
            }
            _ => None,
        };
        let mut fix = format!("ppt_set_shape {icon}");
        let mut entry = Map::from_iter([("icon".to_owned(), json!(icon)), ("cell".to_owned(), json!(cell))]);
        if larger {
            entry.insert("larger".into(), Value::Bool(true));
        }
        for (name, side, is, to) in [("off_x", "x", frame.0, to.0), ("off", "y", frame.1, to.1)] {
            if larger || is != to {
                fix.push_str(&format!(" {side}={}", said(emu(to))));
            }
            if !larger && is != to {
                entry.insert(name.into(), json!(points(emu(is - to))));
            }
        }
        if larger {
            fix.push_str(&format!(" w={} h={}", said(emu(to.2)), said(emu(to.3))));
        }
        entry.insert("fix".into(), Value::from(align.unwrap_or(fix)));
        Value::Object(entry)
    }

    /// The entry of the one named `icon` over the text of `cell`, whose lines are at `ink`; `None` where it
    /// covers none. It goes where the cell has room beside them, else the text is set in from it.
    fn over(&self, ink: Rect, on: &Placed<'_>, (icon, cell_name): (String, String)) -> Option<Value> {
        let (place, width) = (self.place, emu(self.frame.2));
        let (left, top) = (emu(self.frame.0), emu(self.frame.1));
        let right = left + width;
        let across = right.min(ink.2) - left.max(ink.0);
        let down = (top + emu(self.frame.3)).min(ink.3) - top.max(ink.1);
        if across <= SAME || down <= SAME {
            return None;
        }
        let margin = margins(place, self.tiled).0 * EMU_PER_POINT;
        let room = width + margin + GAP;
        let fix = if place.2 - ink.2 >= room {
            format!("ppt_set_shape {icon} x={}", said(place.2 - margin - width))
        } else if ink.0 - place.0 >= room {
            format!("ppt_set_shape {icon} x={}", said(place.0 + margin))
        } else {
            let properties = cell(on.table, self.cell.0, self.cell.1).and_then(|cell| child(cell, "tcPr"));
            let own = |name: &str, default: f64| {
                let stated = properties.and_then(|p| attr(p, name)?.parse::<f64>().ok());
                stated.unwrap_or(default)
            };
            let (mut l, mut r) = (own("marL", 91_440.0), own("marR", 91_440.0));
            if left + right <= place.0 + place.2 {
                l = GAP + right - place.0;
            } else {
                r = GAP + place.2 - left;
            }
            if place.2 - place.0 - l - r < TEXT {
                // (no room for both)
                format!("ppt_arrange delete {icon}")
            } else {
                let [l, t, r, b] = [l, own("marT", 45_720.0), r, own("marB", 45_720.0)].map(said);
                format!(
                    r#"ppt_format_text {cell_name} insets={{"left": {l}, "top": {t}, "right": {r}, "bottom": {b}}}"#
                )
            }
        };
        Some(json!({"icon": icon, "cell": cell_name, "over_text": points(across), "fix": fix}))
    }
}

/// Whether `frame` stands across the top or the bottom of `place`.
fn crosses(frame: Frame, place: Rect) -> bool {
    place.1 - emu(frame.1) > SAME || emu(frame.1 + frame.3) - place.3 > SAME
}

fn within(by: i64, most: f64) -> bool {
    emu(by).abs() <= most
}

#[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
fn emu(emu: i64) -> f64 {
    emu as f64
}

fn points(emu: f64) -> f64 {
    round2(emu / EMU_PER_POINT)
}

fn said(emu: f64) -> String {
    fixed6_trimmed(points(emu))
}

#[cfg(test)]
mod tests;
