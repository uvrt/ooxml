//! Owns: `ppt_set_shape` (pptx-agent 0.1's): shapes moved, sized, turned, flipped, given a
//! fill, a gradient, an outline, a preset geometry, adjustments or a name, item by item in
//! 0.1's order; a table's columns or rows rescaled with its frame (a warning where its rows
//! changed); and, as 0.1 follows each change, the groups around a moved or sized shape
//! fitted again and every connector glued to it routed again ([`super::glued`]). The reply
//! names each shape changed and its box on the slide.
//!
//! An SVG picture's fill and line colour (PowerPoint's Graphics Fill and Outline) wait for
//! the picture port (T3e): refused as not supported.
//!
//! Must not: check the deck after the edit (the format's checks) or commit (its editor does).

use super::frames::{parent_scale, slide_bounds, transform_of};
use super::glued::{refit_groups, reroute};
use super::{emu, fill_of, outline_of, says_nothing, shape_at};
use crate::args::{SetShape, SetShapeGradient, SetShapeItem};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::read::sheet::{box_pt, pt};
use crate::shapes::fit::inherited_frame;
use crate::text::spec::{colour_refusal, deck_colour};
use crate::text::{waiting_form, Found};
use ooxml_drawingml::shape_props::{
    is_preset, preset_names, set_adjustments, set_fill, set_outline, set_preset, Fill, Gradient, Transform,
};
use ooxml_drawingml::table_grid::{rescale, Axis};
use ooxml_drawingml::transform::{ensure_frame, rotation_of, set_extent, set_flip, set_offset, set_rotation};
use ooxml_slides::reshape::shape_at as element_at;
use ooxml_slides_layout::resolve::geometry::Placement;
use ooxml_slides_layout::SheetContext;
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, Name};
use serde_json::{json, Map, Value};

/// How many changed shapes the reply gives the box of.
const BOXES: usize = 20;

/// `ppt_set_shape`.
pub fn set_shape(args: &SetShape, call: &DeckCall<'_>) -> ToolResult<Value> {
    if args.items.is_empty() {
        return ToolResult::nothing_given("changed", "items");
    }
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let edited = match editor.run(&SetShapeEdit { items: &args.items }) {
        Ok(edited) => edited,
        Err(error) => return ToolResult::failed(error),
    };
    let strings = |key: &str| -> Vec<String> {
        edited
            .out
            .get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default()
    };
    let changed = strings("changed");
    let mut done = Done::new(format!("Changed {} shape(s)", changed.len()));
    done.changed = changed;
    done.warnings = strings("warnings");
    done.data = Some(json!({ "boxes": edited.out.get("boxes").cloned().unwrap_or(Value::Null) }));
    ToolResult::done(done)
}

/// The edit: each item's changes, in order.
struct SetShapeEdit<'a> {
    items: &'a [SetShapeItem],
}

impl DeckEdit for SetShapeEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let mut changed = Vec::new();
        let mut warnings = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            let field = format!("items[{index}]");
            let found = shape_at(working.deck(), &item.target, &format!("{field}.target"))?;
            Item {
                item,
                field: &field,
                address: format!("{}.{}", found.sheet, found.local),
                found: &found,
            }
            .apply(working, &mut warnings)?;
            changed.push(format!("{}.{}", found.sheet, found.local));
        }
        let deck = working.deck_now()?;
        let mut boxes = Map::new();
        for address in changed.iter().take(BOXES) {
            let found = shape_at(&deck, address, "items")?;
            let bounds = placement(&deck, &found).as_ref().and_then(slide_bounds);
            boxes.insert(address.clone(), box_pt(bounds));
        }
        Ok(json!({ "changed": changed, "warnings": warnings, "boxes": boxes }))
    }
}

/// One item being applied.
struct Item<'a> {
    item: &'a SetShapeItem,
    field: &'a str,
    address: String,
    found: &'a Found,
}

/// What a change did to the shape's geometry, which decides what follows it.
#[derive(Default)]
struct Followed {
    /// Its frame moved or was sized: its groups are fitted again.
    framed: bool,
    /// Its frame, turn, flips or geometry changed: its connectors are routed again.
    reroute: bool,
}

impl Item<'_> {
    /// The item's changes in 0.1's order, then what follows them.
    fn apply(&self, working: &mut Working, warnings: &mut Vec<String>) -> Result<(), ToolError> {
        let kind = self.kind(working)?;
        let followed = self.geometry(working, kind, warnings)?;
        self.look(working, kind)?;
        let path = self.path(working)?;
        if followed.framed {
            refit_groups(working, &self.found.part, &path)?;
        }
        if followed.framed || followed.reroute {
            reroute(working, &self.found.part, &self.found.sheet, &path)?;
        }
        Ok(())
    }

    /// The item's frame, turn, flips, preset and adjustments, in 0.1's order: what follows.
    fn geometry(&self, working: &mut Working, kind: &str, warnings: &mut Vec<String>) -> Result<Followed, ToolError> {
        let item = self.item;
        let mut followed = Followed::default();
        let inherited = inherited_frame(working.deck(), &self.found.part, &self.found.local);
        if item.x.is_some() || item.y.is_some() {
            followed.framed |= self.moved(working, &inherited)?;
        }
        if let Some(w) = item.w {
            self.sized(working, Some(emu(w)), None, &inherited)?;
            self.table(working, Axis::Columns, emu(w))?;
            followed.framed = true;
        }
        if let Some(h) = item.h {
            self.sized(working, None, Some(emu(h)), &inherited)?;
            if let Some((before, after)) = self.table(working, Axis::Rows, emu(h))? {
                warnings.push(format!(
                    "{} is a table: h rescaled its rows in proportion, the header row {} -> {} pt; a row stays at \
                     least its text's height, and ppt_edit_table set_heights sets rows",
                    self.address,
                    pt(before),
                    pt(after)
                ));
            }
            followed.framed = true;
        }
        if let Some(degrees) = item.rotation {
            let rot = rotation_of(degrees);
            self.change(working, |shape, a| {
                let transform = transform_of(shape, a)?;
                set_rotation(transform, rot);
                // departure: a transform that exists says where the shape is (as a flip's)
                ensure_frame(transform, a, &inherited);
                Some(())
            })?;
            followed.reroute = true;
        }
        for (horizontal, wanted) in [(true, item.flip_h), (false, item.flip_v)] {
            let Some(on) = wanted else { continue };
            if self.flipped(working, horizontal)? != on {
                self.change(working, |shape, a| {
                    set_flip(transform_of(shape, a)?, a, horizontal, on, &inherited);
                    Some(())
                })?;
                followed.reroute = true;
            }
        }
        if let Some(preset) = &item.preset {
            followed.reroute |= self.preset(working, preset, kind)?;
        }
        if let Some(adjustments) = &item.adjustments {
            followed.reroute |= self.adjusted(working, adjustments)?;
        }
        Ok(followed)
    }

    /// The item's fill or gradient, outline and name, in 0.1's order.
    fn look(&self, working: &mut Working, kind: &str) -> Result<(), ToolError> {
        let item = self.item;
        if item.fill.is_some() && item.gradient.is_some() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "give fill or gradient, not both",
                WayOut::names(["fill", "gradient"]).unwrap_or_else(|| WayOut::one(Value::from("fill"))),
            )
            .at(format!("{}.gradient", self.field)));
        }
        self.graphic(working)?;
        if let Some(fill) = &item.fill {
            let fill = if fill == "inherit" {
                Fill::Inherit
            } else {
                fill_of(fill)?
            };
            self.filled(working, kind, &fill)?;
        }
        if let Some(gradient) = &item.gradient {
            let gradient = gradient_of(gradient)?;
            self.filled(working, kind, &Fill::Gradient(gradient))?;
        }
        if let Some(line) = item.line.as_ref().filter(|l| !says_nothing(l)) {
            if !matches!(kind, "sp" | "pic" | "cxnSp") {
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    format!("{} has no outline", self.address),
                    WayOut::one(Value::from("fill")),
                )
                .at(format!("{}.line", self.field)));
            }
            let outline = outline_of(line)?;
            self.change(working, |shape, a| {
                set_outline(shape.child("spPr")?, a, &outline);
                Some(())
            })?;
        }
        if let Some(name) = &item.name {
            self.change(working, |shape, _| {
                let nv = shape.child(nv_tag(shape.local()))?;
                nv.child("cNvPr")?.set_attr("name", name);
                Some(())
            })?;
        }
        Ok(())
    }

    /// Moved to the item's `x` and `y` on the slide (0.1's `move_by` in the slide's space):
    /// whether it moved.
    ///
    /// # Errors
    /// A shape with no frame known (`refused`, at `x`).
    fn moved(&self, working: &mut Working, inherited: &Transform) -> Result<bool, ToolError> {
        let deck = working.deck_now()?;
        let placement = placement(&deck, self.found);
        let Some(((left, top, _, _), placement)) = placement.as_ref().and_then(|p| Some((slide_bounds(p)?, p))) else {
            return Err(ToolError::refusal(
                Refusal::Refused,
                format!("{} has no position to move", self.address),
                WayOut::one(Value::from("w")),
            )
            .at(format!("{}.x", self.field)));
        };
        let dx = self.item.x.map_or(0, |x| emu(x) - left);
        let dy = self.item.y.map_or(0, |y| emu(y) - top);
        if dx == 0 && dy == 0 {
            return Ok(false);
        }
        let (sx, sy) = parent_scale(placement);
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let (dx, dy) = (
            super::frames::whole(dx as f64 / sx),
            super::frames::whole(dy as f64 / sy),
        );
        let frame = placement.frame.as_ref();
        let own = |pick: fn(&ooxml_drawingml::source::Xfrm) -> f64| frame.map_or(0, |f| super::frames::whole(pick(f)));
        let (x, y) = (own(|f| f.x) + dx, own(|f| f.y) + dy);
        self.change(working, |shape, a| {
            set_offset(transform_of(shape, a)?, a, Some(x), Some(y), inherited);
            Some(())
        })?;
        Ok(true)
    }

    /// Sized to `cx` or `cy` (0.1's `width` and `height` setters).
    fn sized(
        &self,
        working: &mut Working,
        cx: Option<i64>,
        cy: Option<i64>,
        inherited: &Transform,
    ) -> Result<(), ToolError> {
        self.change(working, |shape, a| {
            set_extent(transform_of(shape, a)?, a, cx, cy, inherited);
            Some(())
        })
        .map(|_| ())
    }

    /// A table's columns or rows rescaled to fill `total` (0.1's `_rescale_table`): its
    /// header row's height before and after where its rows changed.
    fn table(&self, working: &mut Working, axis: Axis, total: i64) -> Result<Option<(i64, i64)>, ToolError> {
        let mut rows = None;
        self.change(working, |shape, _| {
            let graphic = shape.child("graphic")?;
            let data = graphic.child("graphicData")?;
            let table = data.child("tbl")?;
            let (before, after) = rescale(table, axis, total)?;
            if before != after {
                rows = before.first().copied().zip(after.first().copied());
            }
            Some(())
        })?;
        Ok(rows.filter(|_| axis == Axis::Rows))
    }

    /// The preset geometry `name` given to the shape (0.1's `preset` setter): whether it
    /// changed.
    ///
    /// # Errors
    /// A name that is no preset (its options the presets), a shape with no geometry of its
    /// own.
    fn preset(&self, working: &mut Working, name: &str, kind: &str) -> Result<bool, ToolError> {
        let field = format!("{}.preset", self.field);
        if !is_preset(name) {
            let way_out = WayOut::names(preset_names()).unwrap_or_else(|| WayOut::one(Value::from("rect")));
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{} is not a preset geometry", ooxml_base::pyfmt::repr_str(name)),
                way_out,
            )
            .at(field));
        }
        if !matches!(kind, "sp" | "pic" | "cxnSp") {
            return Err(no_geometry(&self.address, kind, &field));
        }
        self.change(working, |shape, a| {
            set_preset(shape.child("spPr")?, a, name).then_some(())
        })
        .map(|changed| changed.is_some())
    }

    /// The item's adjustments set on the shape's preset (0.1's `Adjustments.set`): whether
    /// they changed.
    ///
    /// # Errors
    /// A shape without a preset geometry; a name its preset does not have (`not_found`).
    fn adjusted(&self, working: &mut Working, given: &[crate::args::Adjustment]) -> Result<bool, ToolError> {
        let field = format!("{}.adjustments", self.field);
        let tree = working.tree(&self.found.part)?;
        let preset = self
            .element(tree.root())
            .and_then(|shape| child(shape, "spPr"))
            .and_then(|p| child(p, "prstGeom"))
            .and_then(|g| attr(g, "prst"))
            .map(str::to_owned);
        let Some(preset) = preset else {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{} has no preset geometry to adjust", self.address),
                WayOut::one(Value::from("preset")),
            )
            .at(field));
        };
        #[allow(clippy::cast_possible_truncation, reason = "an adjustment is within ±1,000,000")]
        let values: Vec<(String, i64)> = given
            .iter()
            .map(|g| (g.name.clone(), g.value.round_ties_even() as i64))
            .collect();
        let mut refused = None;
        let changed = self.change(working, |shape, a| {
            match set_adjustments(shape.child("spPr")?, a, &preset, &values) {
                Ok(changed) => changed.then_some(()),
                Err(error) => {
                    refused = Some(error);
                    None
                }
            }
        })?;
        if let Some(error) = refused {
            let names = ooxml_drawingml::presets::preset(&preset)
                .map(|p| p.adjustments.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>())
                .unwrap_or_default();
            let way_out = WayOut::names(names).unwrap_or_else(|| WayOut::one(Value::from("preset")));
            return Err(ToolError::refusal(Refusal::NotFound, error.0, way_out).at(field));
        }
        Ok(changed.is_some())
    }

    /// `fill` put on the shape's properties (a group's too; 0.1's `_write_fill`). An inherited
    /// fill on a shape with no properties of its own changes nothing.
    ///
    /// # Errors
    /// A graphic frame, which has no fill of its own.
    fn filled(&self, working: &mut Working, kind: &str, fill: &Fill) -> Result<(), ToolError> {
        let holder = match kind {
            "grpSp" => "grpSpPr",
            "sp" | "pic" | "cxnSp" => "spPr",
            _ if *fill == Fill::Inherit => return Ok(()),
            _ => {
                let at = if matches!(fill, Fill::Gradient(_)) {
                    "gradient"
                } else {
                    "fill"
                };
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    format!("{}: a {} has no fill of its own", self.address, kind_name(kind)),
                    WayOut::one(Value::from("ppt_edit_table")),
                )
                .at(format!("{}.{at}", self.field)));
            }
        };
        self.change(working, |shape, a| {
            set_fill(shape.child(holder)?, a, fill);
            Some(())
        })
        .map(|_| ())
    }

    /// An SVG picture's fill or line colour (Graphics Fill and Outline, 0.1's `_graphic`):
    /// refused where it also gives a dash or arrowheads (0.1's words), else as not supported
    /// until the picture port.
    fn graphic(&self, working: &mut Working) -> Result<(), ToolError> {
        let tree = working.tree(&self.found.part)?;
        if !self.element(tree.root()).is_some_and(is_svg_picture) {
            return Ok(());
        }
        let item = self.item;
        let fill = item
            .fill
            .as_deref()
            .is_some_and(|f| !matches!(f.trim().to_ascii_lowercase().as_str(), "none" | "inherit"));
        let line = item.line.as_ref();
        let colour = line
            .and_then(|l| l.color.as_deref())
            .is_some_and(|c| !c.trim().eq_ignore_ascii_case("none"));
        let width = line.is_some_and(|l| l.width.is_some());
        if (colour || width) && line.is_some_and(|l| l.dash.is_some() || l.start.is_some() || l.end.is_some()) {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "an SVG picture's outline takes color and width only (its shapes' strokes); give dash or arrowheads \
                 in a separate change for the picture's border",
                WayOut::names(["color", "width"]).unwrap_or_else(|| WayOut::one(Value::from("color"))),
            )
            .at(format!("{}.line", self.field)));
        }
        if fill || colour || width {
            return Err(waiting_form(
                "ppt_set_shape",
                "recolouring an SVG picture (fill or line)",
            ));
        }
        Ok(())
    }

    /// The shape's element kind (`sp`, `pic`, `cxnSp`, `grpSp`, `graphicFrame`).
    fn kind(&self, working: &mut Working) -> Result<&'static str, ToolError> {
        let tree = working.tree(&self.found.part)?;
        Ok(match self.element(tree.root()).map(local) {
            Some("sp") => "sp",
            Some("pic") => "pic",
            Some("cxnSp") => "cxnSp",
            Some("grpSp") => "grpSp",
            _ => "graphicFrame",
        })
    }

    /// Whether the shape is flipped as the edit has left it.
    fn flipped(&self, working: &mut Working, horizontal: bool) -> Result<bool, ToolError> {
        let tree = working.tree(&self.found.part)?;
        let transform = self.element(tree.root()).and_then(|shape| match local(shape) {
            "graphicFrame" => child(shape, "xfrm"),
            "grpSp" => child(shape, "grpSpPr").and_then(|p| child(p, "xfrm")),
            _ => child(shape, "spPr").and_then(|p| child(p, "xfrm")),
        });
        Ok(transform.is_some_and(|t| {
            let name = if horizontal { "flipH" } else { "flipV" };
            matches!(attr(t, name), Some("1" | "true"))
        }))
    }

    /// The shape's element in `root`.
    fn element<'r>(&self, root: &'r Element) -> Option<&'r Element> {
        let index = ooxml_slides::ShapeIndex::of_part(root);
        element_at(root, &index.find(&self.found.local)?.path)
    }

    /// The shape's index path, as the edit has left its part.
    fn path(&self, working: &mut Working) -> Result<Vec<usize>, ToolError> {
        let tree = working.tree(&self.found.part)?;
        let index = ooxml_slides::ShapeIndex::of_part(tree.root());
        index
            .find(&self.found.local)
            .map(|e| e.path.clone())
            .ok_or_else(|| ToolError::internal(format!("{} went missing", self.address), "tools-slides:set_shape"))
    }

    /// The shape changed by `change`, stamped first where it changes (0.1's
    /// `_before_change`): what `change` returned, `None` where it changed nothing.
    fn change<R>(
        &self,
        working: &mut Working,
        change: impl FnMut(&mut Owned, &Name) -> Option<R>,
    ) -> Result<Option<R>, ToolError> {
        super::change_shape(working, &self.found.part, &self.found.local, change)
    }
}

/// A gradient argument as `shape_props` writes it (0.1's `set_gradient_fill`): each stop's
/// position in thousandths of a percent, its angle (90 where not given) within one turn.
///
/// # Errors
/// Fewer than two stops; a colour that is not one.
fn gradient_of(given: &SetShapeGradient) -> Result<Gradient, ToolError> {
    if given.stops.len() < 2 {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "a gradient needs at least two stops",
            WayOut::one(json!({"stops": [{"position": 0, "color": "accent1"}, {"position": 100, "color": "accent2"}]})),
        ));
    }
    let mut stops = Vec::new();
    for stop in &given.stops {
        let colour = deck_colour(&stop.color).map_err(colour_refusal)?;
        stops.push((super::frames::whole(stop.position / 100.0 * 100_000.0), colour));
    }
    Ok(Gradient {
        stops,
        angle: rotation_of(given.angle.unwrap_or(90.0)),
    })
}

/// Where the shape `found` of `deck` is placed; `None` where the deck has it not.
fn placement(deck: &ooxml_slides::Deck, found: &Found) -> Option<Placement> {
    let path = deck.shape_index(&found.part).ok()?.find(&found.local)?.path.clone();
    SheetContext::new(deck, &found.part).ok()??.placement(&path)
}

/// Whether `shape` is a picture of an SVG image (a blip with Office's SVG extension).
fn is_svg_picture(shape: &Element) -> bool {
    fn has_svg(element: &Element) -> bool {
        local(element) == "svgBlip" || element.child_elements().any(|c| has_svg(c))
    }
    local(shape) == "pic" && child(shape, "blipFill").is_some_and(has_svg)
}

/// The non-visual properties' tag of a shape element.
fn nv_tag(kind: &str) -> &'static str {
    match kind {
        "sp" => "nvSpPr",
        "pic" => "nvPicPr",
        "cxnSp" => "nvCxnSpPr",
        "grpSp" => "nvGrpSpPr",
        _ => "nvGraphicFramePr",
    }
}

/// The kind 0.1 names a shape element.
fn kind_name(kind: &str) -> &'static str {
    match kind {
        "sp" => "shape",
        "pic" => "picture",
        "cxnSp" => "connector",
        "grpSp" => "group",
        _ => "graphic_frame",
    }
}

/// 0.1's refusal of a geometry on a shape that has none of its own.
fn no_geometry(address: &str, kind: &str, field: &str) -> ToolError {
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!("{address}: a {} has no geometry of its own", kind_name(kind)),
        WayOut::one(Value::from("ppt_arrange ungroup")),
    )
    .at(field)
}

#[cfg(test)]
mod tests;
