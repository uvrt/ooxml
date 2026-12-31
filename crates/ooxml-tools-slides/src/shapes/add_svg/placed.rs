//! Owns: the shapes the slide has already that a drawing places (`<use href="$gaps"/>`: [`Placed`]): each
//! found by its address and refused where it cannot be moved and sized, a table's height at a width by its
//! text; then each given the place the drawing has for it, in its own place in the drawing order, and told
//! ([`Put`]).
//!
//! Must not: read SVG, resolve a ref (the host has), or change more of a shape than its place and size (a
//! table's rows are its size).

use super::super::fit::inherited_frame;
use super::super::frames::slide_bounds;
use super::super::moving::{move_by, placement, sized};
use super::super::{emu, shape_at};
use super::listing::tenths;
use super::WHERE;
use crate::checks::{table_text_heights, Measuring};
use crate::edit::Working;
use crate::place::Host;
use crate::tables::fit_rows;
use crate::text::Found;
use ooxml_drawingml::svg_design::{outside, Moved, Object, Sizing};
use ooxml_drawingml::table_grid::Axis;
use ooxml_slides::EMU_PER_POINT;
use ooxml_tools::written::{InMarkup, Says};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, Tree};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;

/// A shape of the slide that a drawing names.
struct Shape {
    /// As the SVG names it: `$gaps`, `256.7`.
    code: String,
    found: Found,
    kind: &'static str,
    object: Object,
}

/// Those of one drawing.
pub(super) struct Placed<'a> {
    host: &'a Host,
    measuring: Measuring<'a>,
    shapes: Vec<Shape>,
    /// What is to be said of how a ref was read.
    pub(super) notes: Vec<String>,
    /// The height of each table laid out so far, by its address and width (EMU).
    heights: RefCell<HashMap<(String, i64), f64>>,
    failed: RefCell<Option<ToolError>>,
}

/// One in its new place.
pub(super) struct Put {
    /// Its address.
    pub(super) id: String,
    /// `name, address, kind, [x, y, w, h]`: a row as the shapes made have.
    pub(super) row: Value,
    /// A table's tallest row, from 1, and how tall it is, points.
    pub(super) tallest: Option<(usize, f64)>,
}

#[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
fn points(emu: i64) -> f64 {
    emu as f64 / EMU_PER_POINT
}

impl<'a> Placed<'a> {
    /// The shapes of the slide `host` that the `use` elements of the SVG `root`, the argument `field`, name.
    ///
    /// # Errors
    /// A ref or an address that names none; a shape of another slide, in a group, a connector, turned or
    /// without a size.
    pub(super) fn of(
        working: &mut Working,
        host: &'a Host,
        (root, field): (&Element, &str),
        markup: &[InMarkup],
        measuring: Measuring<'a>,
    ) -> Result<Placed<'a>, ToolError> {
        let mut shapes = Vec::new();
        let mut notes = Vec::new();
        for code in outside(root) {
            let given = markup.iter().find(|m| m.field == field && m.code == code);
            let address = match given.map(|m| &m.says) {
                Some(Says::Address { address, note }) => {
                    notes.extend(note.clone());
                    address
                }
                Some(Says::Refused(error)) => return Err(error.clone()),
                _ if field == "image" && code.starts_with(|c: char| c == '$' || c.is_ascii_digit()) => {
                    let message =
                        format!("{code}: an SVG given as a blob places no shape of the slide: give its text as svg");
                    let way_out = WayOut::one(Value::from("svg"));
                    return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(field));
                }
                _ => continue,
            };
            shapes.push(shape(working, host, (code, address), field)?);
        }
        Ok(Placed {
            host,
            measuring,
            shapes,
            notes,
            heights: RefCell::default(),
            failed: RefCell::default(),
        })
    }

    /// The shape the `href` `code` names.
    pub(super) fn known(&self, code: &str) -> Option<Object> {
        let shape = self.shapes.iter().find(|s| s.code == code)?;
        Some(shape.object.clone())
    }

    /// How tall the text of the table `id` makes it `width` points wide, on the slide as it was `before`.
    pub(super) fn tall(&self, working: &mut Working, before: &Tree, id: &str, width: f64) -> Option<f64> {
        let shape = self.shapes.iter().find(|s| s.object.id == id)?;
        let key = (id.to_owned(), emu(width).max(1));
        if let Some(tall) = self.heights.borrow().get(&key) {
            return Some(*tall);
        }
        let part = &self.host.part;
        working.put(part, before.clone());
        let mut laid = || -> Result<i64, ToolError> {
            let inherited = inherited_frame(working.deck(), working.office(), part, &shape.found.local);
            sized(working, &shape.found, Axis::Columns, key.1, &inherited)?;
            let rows = table_text_heights(&working.deck_now()?, id, self.measuring);
            rows.map(|rows| rows.iter().sum())
                .ok_or_else(|| ToolError::internal(format!("{id} cannot be laid out"), WHERE))
        };
        match laid() {
            Ok(tall) => {
                self.heights.borrow_mut().insert(key, points(tall));
                Some(points(tall))
            }
            Err(error) => {
                self.failed.borrow_mut().get_or_insert(error);
                None
            }
        }
    }

    /// # Errors
    /// The first table that could not be laid out.
    pub(super) fn failed(&self) -> Result<(), ToolError> {
        self.failed.take().map_or(Ok(()), Err)
    }

    /// Each of `moved` in its place, on the slide as it was `before`: a table's columns in their shares, its
    /// rows their text's height, what is left shared among the rows below its header.
    ///
    /// # Errors
    /// As [`sized`] and [`move_by`].
    pub(super) fn put(&self, working: &mut Working, before: &Tree, moved: &[Moved]) -> Result<Vec<Put>, ToolError> {
        let part = &self.host.part;
        working.put(part, before.clone());
        let mut out = Vec::new();
        for Moved { id, frame, .. } in moved {
            let Some(shape) = self.shapes.iter().find(|s| s.object.id == *id) else {
                continue;
            };
            let (found, [x, y, w, h]) = (&shape.found, frame.map(emu));
            let inherited = inherited_frame(working.deck(), working.office(), part, &found.local);
            sized(working, found, Axis::Columns, w, &inherited)?;
            let mut tallest = None;
            if shape.object.sizing == Sizing::Rows {
                let rows = fit_rows(working, (part, id), &found.local, Some(h), true, self.measuring)?;
                let rows = rows.into_iter().enumerate().rev();
                tallest = rows.max_by_key(|(_, h)| *h).map(|(n, h)| (n + 1, points(h)));
            } else {
                sized(working, found, Axis::Rows, h, &inherited)?;
            }
            let lost = || ToolError::internal(format!("{id} has no place"), WHERE);
            let at = placement(&working.deck_now()?, working.office(), found).ok_or_else(lost)?;
            let (left, top, width, height) = slide_bounds(&at).ok_or_else(lost)?;
            move_by(working, found, &at, (x - left, y - top), &inherited)?;
            let name = if shape.code.starts_with('$') {
                shape.code.as_str()
            } else {
                ""
            };
            let frame = [x, y, width, height].map(|v| tenths(points(v)));
            out.push(Put {
                id: id.clone(),
                row: json!([name, id, shape.kind, frame]),
                tallest,
            });
        }
        Ok(out)
    }
}

/// The shape at `address`, which the SVG names `code`.
fn shape(working: &mut Working, host: &Host, (code, address): (&str, &str), field: &str) -> Result<Shape, ToolError> {
    let found = shape_at(working.deck(), address, field)?;
    let id = format!("{}.{}", found.sheet, found.local);
    let refused = |what: String, way_out: &str| {
        let named = if code == id {
            id.clone()
        } else {
            format!("{code} ({id})")
        };
        let message = format!("{named} {what}");
        Err(ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from(way_out))).at(field))
    };
    if found.part != host.part {
        let what = format!(
            "is not on {}: a drawing places the shapes of its own slide",
            host.place()
        );
        return refused(what, &id);
    }
    working.reads_shape(&found.part, &found.local);
    let index = working
        .deck()
        .shape_index(&found.part)
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    let path = index.find(&found.local).map(|s| s.path.clone()).unwrap_or_default();
    if let Some(group) = path.get(..1).filter(|_| path.len() > 1).and_then(|p| index.local_at(p)) {
        let group = format!("{}.{group}", found.sheet);
        return refused(
            format!("is in the group {group}: place that, or ungroup it (ppt_arrange)"),
            &group,
        );
    }
    let element = found.element(working.deck());
    let (kind, sizing) = match element.as_deref().map(kind_of) {
        Some(Some(kind)) => kind,
        _ => {
            return refused(
                "is a connector: it follows the shapes it is glued to".to_owned(),
                "ppt_set_shape",
            )
        }
    };
    let at = placement(working.deck(), working.office(), &found);
    if at.as_ref().is_some_and(|at| at.turned()) {
        return refused(
            "is turned or mirrored: only an upright shape is placed".to_owned(),
            "ppt_set_shape",
        );
    }
    let Some((.., w, h)) = at.as_ref().and_then(slide_bounds) else {
        return refused("has no size: give it one".to_owned(), "ppt_set_shape");
    };
    Ok(Shape {
        code: code.to_owned(),
        found,
        kind,
        object: Object {
            id,
            size: (points(w), points(h)),
            sizing,
        },
    })
}

/// What `shape` is, and how it takes a size; `None` for a connector.
fn kind_of(shape: &Element) -> Option<(&'static str, Sizing)> {
    Some(match local(shape) {
        "cxnSp" => return None,
        "pic" => ("picture", Sizing::Kept),
        "grpSp" => ("group", Sizing::Kept),
        "graphicFrame" => {
            let data = child(shape, "graphic").and_then(|g| child(g, "graphicData"));
            match data.and_then(|d| attr(d, "uri")).and_then(|uri| uri.rsplit('/').next()) {
                Some("table") => ("table", Sizing::Rows),
                Some("chart" | "chartex") => ("chart", Sizing::Free),
                Some("diagram") => ("smartart", Sizing::Free),
                _ => ("object", Sizing::Kept),
            }
        }
        _ => ("shape", Sizing::Free),
    })
}
