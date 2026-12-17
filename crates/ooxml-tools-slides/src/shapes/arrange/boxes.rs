//! Owns: the moves under aligning, distributing and laying out, as pptx-agent 0.1's
//! `edit/arrange.py` makes them, on what is drawn: the targets without those inside another
//! one listed ([`outermost`]), their one slide ([`one_slide`]), its content area
//! ([`content_area`]), a shape's drawn box ([`Mover::drawn`]), moved to a place
//! ([`Mover::move_to`]), sized to a box ([`Mover::resize`]) or both ([`Mover::place`]).
//!
//! Must not: decide where shapes go (the actions) or answer the call.

use super::address;
use crate::checks::Measuring;
use crate::edit::Working;
use crate::read::describe::{self, slide_content_area};
use crate::read::sheet::Frame;
use crate::shapes::fit::inherited_frame;
use crate::shapes::moving::{drawn_box, move_by, sized};
use crate::text::Found;
use ooxml_drawingml::table_grid::Axis;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::Value;

/// `targets` without any inside a group also listed (a member moves with its group), each
/// once, in the order given (0.1's `outermost`).
///
/// # Errors
/// As [`Working::tree`].
pub(super) fn outermost(working: &mut Working, targets: &[Found]) -> Result<Vec<Found>, ToolError> {
    let mut paths = Vec::new();
    for found in targets {
        paths.push(crate::shapes::moving::path_of(working, found)?);
    }
    let mut out: Vec<Found> = Vec::new();
    for (found, own) in targets.iter().zip(&paths) {
        if out.iter().any(|o| o == found) {
            continue;
        }
        let nested = targets
            .iter()
            .zip(&paths)
            .any(|(other, path)| other.part == found.part && path.len() < own.len() && own.starts_with(path));
        if !nested {
            out.push(found.clone());
        }
    }
    Ok(out)
}

/// The slide (or sheet) all `targets` are on (0.1's `_one_slide`).
///
/// # Errors
/// Targets on more than one (`invalid_arguments`, at `targets`).
pub(super) fn one_slide(targets: &[Found]) -> Result<&Found, ToolError> {
    let Some(host) = targets.first() else {
        return Err(library("no shapes to arrange", "targets"));
    };
    if targets.iter().any(|t| t.sheet != host.sheet) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "the targets must be on one slide",
            WayOut::names(targets.iter().filter(|t| t.sheet == host.sheet).map(address))
                .unwrap_or_else(|| WayOut::one(Value::from(address(host)))),
        )
        .at("targets"));
    }
    Ok(host)
}

/// The content area of `host`'s sheet, EMU (0.1's `Slide.content_area`): a slide's from its
/// layout; a layout's or a master's, which has no layout of its own, the default band.
///
/// # Errors
/// The package's, as an internal error.
pub(super) fn content_area(working: &Working, host: &Found) -> Result<Frame, ToolError> {
    let deck = working.deck();
    match deck.slides().iter().find(|e| e.part == host.part) {
        Some(entry) => {
            slide_content_area(deck, entry).map_err(|e| ToolError::internal(e.to_string(), "tools-slides:arrange"))
        }
        None => Ok(describe::content_area(deck.size(), &[], &[])),
    }
}

/// A refusal of 0.1's library (`ArgumentError`, `invalid_arguments` with no field): its words,
/// and the one option it names.
pub(super) fn library(message: impl Into<String>, option: &str) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from(option)))
}

/// What moves shapes: the call's clock (a table's rows drawn with their text).
pub(super) struct Mover<'a> {
    /// How the call measures.
    pub measuring: Measuring<'a>,
}

impl Mover<'_> {
    /// What `shape` draws, whole slide EMU (0.1's `drawn_box`).
    ///
    /// # Errors
    /// A shape with no position (`invalid_arguments`, as 0.1's library refuses it).
    pub fn drawn(&self, working: &Working, shape: &Found) -> Result<Frame, ToolError> {
        drawn_box(working, shape, self.measuring)?
            .map(|(frame, _)| frame)
            .ok_or_else(|| library(format!("{} has no position to arrange", address(shape)), "targets"))
    }

    /// `shape` moved so what it draws starts at `left` and `top` (slide EMU; `None` keeps
    /// that coordinate): whether it moved (0.1's `move_to`).
    ///
    /// # Errors
    /// As [`Mover::drawn`].
    pub fn move_to(
        &self,
        working: &mut Working,
        shape: &Found,
        left: Option<f64>,
        top: Option<f64>,
    ) -> Result<bool, ToolError> {
        let Some(((x, y, _, _), placement)) = drawn_box(working, shape, self.measuring)? else {
            return Err(library(
                format!("{} has no position to arrange", address(shape)),
                "targets",
            ));
        };
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let delta = |to: Option<f64>, from: i64| to.map_or(0, |to| crate::shapes::frames::whole(to - from as f64));
        let (dx, dy) = (delta(left, x), delta(top, y));
        if dx == 0 && dy == 0 {
            return Ok(false);
        }
        let inherited = inherited_frame(working.deck(), working.office(), &shape.part, &shape.local);
        move_by(working, shape, &placement, (dx, dy), &inherited)?;
        Ok(true)
    }

    /// `shape` given a drawn `width` and `height` (slide EMU): its frame's, or for a shape
    /// turned a quarter, the other side's (0.1's `resize`).
    ///
    /// # Errors
    /// A connector (its ends set its size), a shape turned other than by quarters
    /// (`invalid_arguments`); as [`Mover::drawn`].
    pub fn resize(&self, working: &mut Working, shape: &Found, width: f64, height: f64) -> Result<(), ToolError> {
        let Some((_, placement)) = drawn_box(working, shape, self.measuring)? else {
            return Err(library(
                format!("{} has no position to arrange", address(shape)),
                "targets",
            ));
        };
        let tree = working.tree(&shape.part)?;
        let element = ooxml_slides::ShapeIndex::of_part(tree.root())
            .find(&shape.local)
            .and_then(|e| ooxml_slides::reshape::shape_at(tree.root(), &e.path));
        if element.is_some_and(|e| ooxml_xml::view::local(e) == "cxnSp") {
            return Err(library(
                format!("{} is a connector: its ends set its size", address(shape)),
                "targets",
            ));
        }
        let rotation = element.map_or(0.0, own_rotation);
        let turn = rotation.round_ties_even().rem_euclid(180.0);
        if !(turn == 0.0 || turn == 90.0) || (rotation - rotation.round_ties_even()).abs() > 1e-6 {
            return Err(library(
                format!(
                    "{} is turned {} degrees: only an unturned shape, or one turned a quarter, can be resized to a box",
                    address(shape),
                    ooxml_base::pyfmt::general(rotation, 6)
                ),
                "targets",
            ));
        }
        let (width, height) = if turn == 90.0 { (height, width) } else { (width, height) };
        let (sx, sy) = crate::shapes::frames::parent_scale(&placement);
        let inherited = inherited_frame(working.deck(), working.office(), &shape.part, &shape.local);
        sized(
            working,
            shape,
            Axis::Columns,
            crate::shapes::frames::whole(width / sx).max(1),
            &inherited,
        )?;
        sized(
            working,
            shape,
            Axis::Rows,
            crate::shapes::frames::whole(height / sy).max(1),
            &inherited,
        )?;
        Ok(())
    }

    /// `shape` sized to `width` by `height` and what it draws put at `left`, `top` (0.1's
    /// `place`).
    ///
    /// # Errors
    /// As [`Mover::resize`] and [`Mover::move_to`].
    pub fn place(
        &self,
        working: &mut Working,
        shape: &Found,
        (left, top): (f64, f64),
        (width, height): (f64, f64),
    ) -> Result<(), ToolError> {
        self.resize(working, shape, width, height)?;
        self.move_to(working, shape, Some(left), Some(top))?;
        Ok(())
    }
}

/// A shape's own turn, degrees (`a:xfrm@rot`; 0 where it states none).
fn own_rotation(shape: &ooxml_xml::Element) -> f64 {
    use ooxml_base::pystr::py_int;
    use ooxml_xml::view::{attr, child, local};
    let transform = match local(shape) {
        "graphicFrame" => child(shape, "xfrm"),
        "grpSp" => child(shape, "grpSpPr").and_then(|p| child(p, "xfrm")),
        _ => child(shape, "spPr").and_then(|p| child(p, "xfrm")),
    };
    #[allow(clippy::cast_precision_loss, reason = "a rotation is far below 2^52")]
    transform
        .and_then(|t| attr(t, "rot"))
        .and_then(py_int)
        .map_or(0.0, |r| r as f64 / 60_000.0)
}
