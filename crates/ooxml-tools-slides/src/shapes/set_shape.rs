//! Owns: `ppt_set_shape` (pptx-agent 0.1's): shapes moved, sized, turned, flipped, given one of the deck's
//! looks ([`dressed`]), a fill, a gradient, an outline, a shadow, a soft edge, a preset geometry, adjustments or a name, item by item in
//! 0.1's order, then its alt text, alt text title and click hyperlink (round 61); a table's columns or rows rescaled with its frame (a warning where its rows
//! changed); and, as 0.1 follows each change, the groups around a moved or sized shape
//! fitted again and every connector glued to it routed again ([`super::glued`]). The reply
//! names each shape changed and its box on the slide.
//!
//! An SVG picture's fill and line colour are PowerPoint's Graphics Fill and Outline: the
//! picture recoloured ([`recolour`]). A `fill` that names an image blob is a picture fill
//! (round 63, [`super::picture_fill`]). A target that is a slide, layout or master sets its
//! background ([`background`]).
//!
//! Must not: check the deck after the edit (the format's checks) or commit (its editor does).

use super::frames::{slide_bounds, transform_of};
use super::look::{effects_of, effects_said, fill_and_gradient, gradient_of, holder_of, looked, Look};
use super::moving;
use super::picture_fill::picture_filled;
use super::{adjust, emu, fill_of, nothing_changed, outline_of, outlined, says_nothing, shape_at, with_kept};
use crate::args::{SetShape, SetShapeItem};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::looks::given::is_icon;
use crate::looks::readable::Asked;
use crate::read::sheet::{box_pt, pt};
use crate::shapes::fit::inherited_frame;
use crate::targets::{named, ItemOf, Named};
use crate::text::spec::deck_colour;
use crate::text::{links, Found};
use ooxml_base::pystr::py_int;
use ooxml_drawingml::adjustments;
use ooxml_drawingml::shape_effects::EffectsChange;
use ooxml_drawingml::shape_props::{is_preset, preset_names, set_adjustments, set_fill, set_preset, Fill, Transform};
use ooxml_drawingml::table_grid::Axis;
use ooxml_drawingml::transform::{ensure_frame, rotation_of, set_rotation};
use ooxml_slides::reshape::shape_at as element_at;
use ooxml_tools::news::News;
use ooxml_tools::unchanged::Judged;
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_tools_pictures::{image_blob, PictureInputs};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Element, Name};
use serde_json::{json, Map, Value};
use std::sync::{Arc, Mutex, PoisonError};

mod background;
mod dressed;
mod flips;
pub(super) mod recolour;
mod unlike;

/// The relationships namespace (`r:id`).
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// How many changed shapes the reply gives the box of.
const BOXES: usize = 20;

/// `ppt_set_shape`.
pub fn set_shape(args: &SetShape, call: &DeckCall<'_>) -> ToolResult {
    if args.items.is_empty() {
        return ToolResult::nothing_given("changed", "items");
    }
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let images = match fill_images(&args.items, call) {
        Ok(images) => images,
        Err(error) => return ToolResult::failed(error),
    };
    let mut notes = Vec::new();
    let targets = match targets_of(&args.items, call.tool, call.arguments, &mut notes) {
        Ok(targets) => targets,
        Err(error) => return ToolResult::failed(error),
    };
    let edit = SetShapeEdit {
        items: &args.items,
        targets: &targets,
        judged: Mutex::default(),
        pictures: call.pictures,
        images: &images,
        tool: call.tool,
        arguments: call.arguments,
        readable: Some(Asked::of(call)),
    };
    let edited = match editor.run(&edit) {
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
    let judged = edit.judged.into_inner().unwrap_or_else(PoisonError::into_inner);
    let (changed, kept) = judged.split();
    let backgrounds = changed.iter().filter(|c| c.ends_with(" background")).count();
    // (a call of no items, as before, changed none of none)
    let unchanged = changed.is_empty() && !args.items.is_empty();
    let summary = if unchanged {
        nothing_changed(kept.len(), "shape", call.batch)
    } else if backgrounds == 0 {
        format!("Changed {} shape(s)", changed.len())
    } else {
        format!(
            "Changed {} shape(s) and {backgrounds} background(s)",
            changed.len() - backgrounds
        )
    };
    let mut done = Done::new(if unchanged {
        summary
    } else {
        with_kept(summary, kept.len())
    });
    done.changed = changed;
    done.checked = kept;
    done.unchanged = judged.unchanged();
    done.warnings = notes;
    done.warnings.extend(strings("warnings"));
    let mut data = Map::new();
    data.insert("boxes".into(), edited.out.get("boxes").cloned().unwrap_or(Value::Null));
    // (an old call's items, one a shape, are answered as before)
    let left_out = edited.out.get("left_out").and_then(Value::as_u64).unwrap_or(0);
    if left_out > 0 && args.items.iter().any(|item| item.targets.is_some()) {
        data.insert("boxes_left_out".into(), Value::from(left_out));
    }
    if let Some(looks) = edited.out.get(dressed::LOOKS) {
        data.insert(dressed::LOOKS.into(), looks.clone());
    }
    done.data = Some(Value::Object(data).into());
    let unlike = edited.out.get("unlike").unwrap_or(&Value::Null);
    done.news = Some(News::default().of(unlike, &["boxes", "boxes_left_out"]).into());
    let mut result = ToolResult::done(done);
    result.app.unchanged = unchanged;
    result
}

/// The shapes each item names ([`named`]), those that cannot take the same value refused.
///
/// # Errors
/// As [`named`]; a `name`, or `x` and `y` together, for several shapes.
fn targets_of(
    items: &[SetShapeItem],
    tool: &str,
    arguments: &Map<String, Value>,
    notes: &mut Vec<String>,
) -> Result<Vec<Vec<Named>>, ToolError> {
    let mut out = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let of = ItemOf { tool, arguments, index };
        let targets = named(of, item.target.as_deref(), item.targets.as_deref(), notes)?;
        if targets.len() > 1 {
            let (what, drop, field): (_, &[&str], _) = if item.x.is_some() && item.y.is_some() {
                (
                    "x and y would put these shapes in one place, one over another; ppt_arrange moves (move, by dx and \
                     dy) or lays out (grid) several, and x or y alone lines them up",
                    &["x", "y"],
                    "x",
                )
            } else if item.name.is_some() {
                ("a name is one shape's: give each its own item", &["name"], "name")
            } else {
                out.push(targets);
                continue;
            };
            let way_out = of.again(|item| {
                for name in drop {
                    item.remove(*name);
                }
            });
            return Err(
                ToolError::refusal(Refusal::InvalidArguments, what, way_out).at(format!("items[{index}].{field}"))
            );
        }
        out.push(targets);
    }
    Ok(out)
}

/// Each item's picture fill (round 63): the image of the blob its `fill` names where that is
/// no colour, `none` or `inherit` and a blob of the session's is so named.
///
/// # Errors
/// A blob that is no image (`image_blob`'s refusal, at the item's `fill`).
fn fill_images(items: &[SetShapeItem], call: &DeckCall<'_>) -> Result<Vec<Option<Arc<[u8]>>>, ToolError> {
    let retry = TryCall {
        tool: call.tool.to_owned(),
        arguments: call.arguments.clone(),
        fill: Vec::new(),
    };
    let mut out = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let handle = item.fill.as_deref().map(str::trim).filter(|f| {
            !f.eq_ignore_ascii_case("none") && !f.eq_ignore_ascii_case("inherit") && deck_colour(f).is_err()
        });
        let image = match (handle, call.blobs) {
            (Some(handle), Some(blobs)) if blobs.blob(handle).is_some() => {
                Some(image_blob(blobs, handle, &retry).map_err(|e| e.at(format!("items[{index}].fill")))?)
            }
            _ => None,
        };
        out.push(image);
    }
    Ok(out)
}

/// The edit: each item's changes, in order.
struct SetShapeEdit<'a> {
    items: &'a [SetShapeItem],
    /// The shapes each item names.
    targets: &'a [Vec<Named>],
    /// What each property did on the version the edit was last prepared on.
    judged: Mutex<Judged>,
    /// What an SVG picture's fallback is drawn with when it is recoloured.
    pictures: PictureInputs<'a>,
    /// Each item's picture fill, where its `fill` names an image blob.
    images: &'a [Option<Arc<[u8]>>],
    /// The call, for the way out of a background item's refusal.
    tool: &'a str,
    arguments: &'a Map<String, Value>,
    /// How a look's text on a fill an item gives is weighed; `None`: not.
    readable: Option<Asked<'a>>,
}

impl DeckEdit for SetShapeEdit<'_> {
    /// Each item reads its shape (and the groups around it, which its key covers) and the
    /// layout, master and theme its frame and look inherit from; a moved or sized shape the
    /// connectors of its sheet, to find those glued to it ([`super::glued::reroute`]: a
    /// connector routed again, or an SVG picture recoloured, reads the sheet whole).
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let mut judged = Judged::default();
        let mut warnings = Vec::new();
        let mut shapes: Vec<String> = Vec::new();
        // (those given a fill)
        let mut filled: Vec<String> = Vec::new();
        let mut sent = unlike::Sent::default();
        let mut looks = dressed::Looks::default();
        for (index, (item, targets)) in self.items.iter().zip(self.targets).enumerate() {
            let field = format!("items[{index}]");
            for target in targets {
                let told = (&mut judged, &mut warnings, &mut looks);
                let applied = self.apply(working, (index, item), &target.address, told);
                if let Some(shape) = applied.map_err(|error| target.at(error, &field))? {
                    sent.note(&shape, item);
                    if item.fill.is_some() || item.gradient.is_some() {
                        filled.push(shape.clone());
                    }
                    shapes.push(shape);
                }
            }
        }
        let looks = looks.told(&mut warnings);
        if let Some(readable) = &self.readable {
            warnings.extend(readable.unread(working, &filled)?);
        }
        let deck = working.deck_now()?;
        let mut boxes = Map::new();
        for address in shapes.iter().take(BOXES) {
            let found = shape_at(&deck, address, "items")?;
            let bounds = moving::placement(&deck, working.office(), &found)
                .as_ref()
                .and_then(slide_bounds);
            boxes.insert(address.clone(), box_pt(bounds));
        }
        // (worked out again where another commit came first: the last one's stands)
        let changed = judged.split().0;
        *self.judged.lock().unwrap_or_else(PoisonError::into_inner) = judged;
        let left_out = shapes.len().saturating_sub(BOXES);
        let unlike = sent.unlike((working.deck(), &deck), working.office());
        let mut out =
            json!({ "changed": changed, "warnings": warnings, "boxes": boxes, "left_out": left_out, "unlike": unlike });
        if let (Some(looks), Some(out)) = (looks, out.as_object_mut()) {
            out.insert(dressed::LOOKS.to_owned(), looks);
        }
        Ok(out)
    }
}

impl SetShapeEdit<'_> {
    /// The item `index` applied to the shape or the sheets `target` names: the shape's
    /// address, `None` where it is a sheet (its background).
    fn apply(
        &self,
        working: &mut Working,
        (index, item): (usize, &SetShapeItem),
        target: &str,
        (judged, warnings, looks): (&mut Judged, &mut Vec<String>, &mut dressed::Looks),
    ) -> Result<Option<String>, ToolError> {
        let field = format!("items[{index}]");
        if let Some(sheets) = background::sheet_targets(working.deck(), target, &format!("{field}.target"))? {
            let all = sheets.first().is_some_and(|sheet| sheet.scope.of_all());
            let mut any = false;
            for sheet in sheets {
                let label = format!("{} background", sheet.label);
                let picture = self.images.get(index).is_some_and(Option::is_some);
                let background = background::BackgroundItem {
                    item,
                    index,
                    sheet,
                    picture,
                    tool: self.tool,
                    arguments: self.arguments,
                };
                let changed = background.apply(working, warnings)?;
                any |= changed;
                // (a sheet of all that is so already is said once, below)
                if changed || !all {
                    let property = if item.gradient.is_some() { "gradient" } else { "fill" };
                    judged.note(&label, property, changed);
                }
            }
            if all && !any {
                warnings.push("every background is that already (all): nothing changed".to_owned());
            }
            return Ok(None);
        }
        let found = shape_at(working.deck(), target, &format!("{field}.target"))?;
        working.reads_shape(&found.part, &found.local);
        working.reads_design(&found.part);
        let address = format!("{}.{}", found.sheet, found.local);
        judged.target(&address);
        Item {
            item,
            field: &field,
            address: address.clone(),
            given: target,
            found: &found,
            pictures: &self.pictures,
            image: self.images.get(index).and_then(Option::as_ref),
            call: self,
            index,
        }
        .apply(working, (judged, warnings, looks))?;
        Ok(Some(address))
    }
}

/// One item being applied.
struct Item<'a> {
    item: &'a SetShapeItem,
    field: &'a str,
    address: String,
    /// The address as the item gives it.
    given: &'a str,
    found: &'a Found,
    pictures: &'a PictureInputs<'a>,
    /// The image its `fill` names (a picture fill).
    image: Option<&'a Arc<[u8]>>,
    /// The call, for the way out of a look's refusal, and the item's place in it.
    call: &'a SetShapeEdit<'a>,
    index: usize,
}

/// What a change did to the shape's geometry, which decides what follows it (a move or a
/// size is followed as it is made: `super::moving`).
#[derive(Default)]
struct Followed {
    /// Its turn, flips or geometry changed: its connectors are routed again.
    reroute: bool,
}

impl Item<'_> {
    /// The item's changes in 0.1's order, then what follows them.
    fn apply(
        &self,
        working: &mut Working,
        (judged, warnings, looks): (&mut Judged, &mut Vec<String>, &mut dressed::Looks),
    ) -> Result<(), ToolError> {
        let kind = self.kind(working)?;
        let followed = self.geometry(working, kind, (judged, warnings))?;
        // (its corner is for the size the shape has now)
        self.dressed(working, judged, looks)?;
        self.look(working, kind, (judged, warnings))?;
        if followed.reroute {
            moving::followed(working, self.found, false)?;
        }
        Ok(())
    }

    /// The item's frame, turn, flips, preset and adjustments, in 0.1's order: what follows.
    fn geometry(
        &self,
        working: &mut Working,
        kind: &str,
        (judged, warnings): (&mut Judged, &mut Vec<String>),
    ) -> Result<Followed, ToolError> {
        let item = self.item;
        let mut followed = Followed::default();
        let inherited = inherited_frame(working.deck(), working.office(), &self.found.part, &self.found.local);
        if item.x.is_some() || item.y.is_some() {
            let (x, y) = self.moved(working, &inherited)?;
            for (name, given, moved) in [("x", item.x, x), ("y", item.y, y)] {
                if given.is_some() {
                    judged.note(&self.address, name, moved);
                }
            }
        }
        if let Some(w) = item.w {
            self.judged(working, judged, "w", |working| {
                moving::sized(working, self.found, Axis::Columns, emu(w), &inherited)
            })?;
        }
        if let Some(h) = item.h {
            let rows = self.judged(working, judged, "h", |working| {
                moving::sized(working, self.found, Axis::Rows, emu(h), &inherited)
            })?;
            if let Some((before, after)) = rows {
                warnings.push(format!(
                    "{} is a table: h rescaled its rows in proportion, the header row {} -> {} pt; a row stays at \
                     least its text's height, and ppt_edit_table set_heights sets rows",
                    self.address,
                    pt(before),
                    pt(after)
                ));
            }
        }
        if let Some(degrees) = item.rotation {
            let rot = rotation_of(degrees);
            self.judged(working, judged, "rotation", |working| {
                self.change(working, |shape, a| {
                    let transform = transform_of(shape, a)?;
                    set_rotation(transform, rot);
                    // departure: a transform that exists says where the shape is (as a flip's)
                    ensure_frame(transform, a, &inherited);
                    Some(())
                })
            })?;
            followed.reroute = true;
        }
        followed.reroute |= self.mirrored(working, judged, &inherited)?;
        if let Some(preset) = &item.preset {
            followed.reroute |= self.judged(working, judged, "preset", |working| self.preset(working, preset, kind))?;
        }
        if let Some(adjustments) = &item.adjustments {
            followed.reroute |= self.judged(working, judged, "adjustments", |working| {
                self.adjusted(working, adjustments, &inherited, warnings)
            })?;
        }
        Ok(followed)
    }

    /// The item's fill or gradient and outline, in 0.1's order, then [`Self::described`].
    fn look(
        &self,
        working: &mut Working,
        kind: &str,
        (judged, warnings): (&mut Judged, &mut Vec<String>),
    ) -> Result<(), ToolError> {
        let item = self.item;
        if item.fill.is_some() && item.gradient.is_some() {
            return Err(fill_and_gradient(self.field));
        }
        if let Some(image) = self.image {
            self.judged(working, judged, "fill", |working| {
                picture_filled(working, self.found, kind, image, &format!("{}.fill", self.field))
            })?;
        }
        let graphic = self.graphic(working)?;
        if let Some(fill) = item
            .fill
            .as_ref()
            .filter(|_| graphic.fill.is_none() && self.image.is_none())
        {
            let fill = if fill == "inherit" {
                Fill::Inherit
            } else {
                fill_of(fill)?
            };
            self.judged(working, judged, "fill", |working| self.filled(working, kind, &fill))?;
        }
        if let Some(gradient) = &item.gradient {
            let gradient = gradient_of(gradient, warnings)?;
            self.judged(working, judged, "gradient", |working| {
                self.filled(working, kind, &Fill::Gradient(gradient))
            })?;
        }
        if graphic.any() {
            // (drawn again whatever the colours were: told as a change)
            let property = if graphic.fill.is_some() { "fill" } else { "line" };
            judged.note(&self.address, property, true);
            recolour::recoloured(working, self.found, self.field, &graphic, self.pictures)?;
        }
        // (an SVG picture's border takes a line of only a dash or arrowheads, as before)
        let bordered = graphic.line.is_none() && graphic.line_width.is_none();
        if let Some(line) = item.line.as_ref().filter(|l| bordered && !says_nothing(l)) {
            if !matches!(kind, "sp" | "pic" | "cxnSp") {
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    format!("{} has no outline", self.address),
                    WayOut::one(Value::from("fill")),
                )
                .at(format!("{}.line", self.field)));
            }
            let outline = outline_of(line)?;
            self.judged(working, judged, "line", |working| {
                self.change(working, |shape, a| {
                    outlined(shape.child("spPr")?, a, &outline);
                    Some(())
                })
            })?;
        }
        self.effects(working, kind, judged, warnings)?;
        self.described(working, judged)
    }

    /// The item's shadow and soft edge.
    ///
    /// # Errors
    /// A graphic frame, which has none of its own; as [`looked`].
    fn effects(
        &self,
        working: &mut Working,
        kind: &str,
        judged: &mut Judged,
        warnings: &mut Vec<String>,
    ) -> Result<(), ToolError> {
        let shadow = effects_of(self.item.shadow.as_ref(), None).map_err(|e| e.at(format!("{}.shadow", self.field)))?;
        let soft_edge = effects_of(None, self.item.soft_edge)?;
        for (property, effects) in [("shadow", shadow), ("soft_edge", soft_edge)] {
            if effects == EffectsChange::default() {
                continue;
            }
            let at = format!("{}.{property}", self.field);
            let Some(holder) = holder_of(kind) else {
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    format!(
                        "{} is a table, chart or diagram, which takes no {property} here; shapes, pictures, connectors \
                         and groups do: a shape of its size behind it can carry one",
                        self.address
                    ),
                    WayOut::one(Value::from("ppt_add_shape")),
                )
                .at(at));
            };
            let look = Look { fill: None, effects };
            self.judged(working, judged, property, |working| {
                looked(working, self.found, holder, &look).map_err(|e| e.at(at))
            })?;
            effects_said(working, self.found, &self.address, &look.effects, warnings)?;
        }
        Ok(())
    }

    /// The item's name, alternative text and link, in 0.1's order.
    fn described(&self, working: &mut Working, judged: &mut Judged) -> Result<(), ToolError> {
        let item = self.item;
        if let Some(name) = &item.name {
            self.judged(working, judged, "name", |working| {
                self.change(working, |shape, _| {
                    let nv = shape.child(nv_tag(shape.local()))?;
                    nv.child("cNvPr")?.set_attr("name", name);
                    Some(())
                })
            })?;
        }
        for (name, field, value) in [
            ("alt_text", "descr", &item.alt_text),
            ("alt_title", "title", &item.alt_title),
        ] {
            if let Some(value) = value {
                self.judged(working, judged, name, |working| {
                    self.change(working, |shape, _| {
                        let info = shape.child(nv_tag(shape.local()))?.child("cNvPr")?;
                        if value.is_empty() {
                            info.remove_attr(field);
                        } else {
                            info.set_attr(field, value);
                        }
                        Some(())
                    })
                })?;
            }
        }
        if let Some(link) = &item.link {
            self.judged(working, judged, "link", |working| self.linked(working, link.trim()))?;
        }
        Ok(())
    }

    /// The shape's click hyperlink to `address` (an external relationship of the hyperlink
    /// type from its part, one to the same address reused), in place of the one it has; ""
    /// takes it off, its hover link too (round 61). A relationship no longer used goes as the
    /// edit settles.
    fn linked(&self, working: &mut Working, address: &str) -> Result<(), ToolError> {
        let related = if address.is_empty() {
            None
        } else {
            Some(links::related(working, &self.found.part, address)?)
        };
        let id = related.as_ref().map(|(id, _)| id.as_str());
        self.change(working, |shape, a| {
            let info = shape.child(nv_tag(shape.local()))?.child("cNvPr")?;
            let dropped = if id.is_some() { 1 } else { 2 };
            for tag in ["hlinkClick", "hlinkHover"].into_iter().take(dropped) {
                if let Some(at) = info.place(tag) {
                    info.remove_with_space(at);
                }
            }
            if let Some(id) = id {
                let at = info.first_after_text();
                info.insert(
                    at,
                    Owned::like(a, "hlinkClick").with_ns_attr(("r", RELATIONSHIPS), "id", id),
                );
            }
            Some(())
        })?;
        if let Some((id, true)) = &related {
            links::unused_dropped(working, &self.found.part, id)?;
        }
        Ok(())
    }

    /// `property` written by `write`, `judged` told whether it changed the shape
    /// ([`super::judge`]).
    fn judged<T>(
        &self,
        working: &mut Working,
        judged: &mut Judged,
        property: &'static str,
        write: impl FnOnce(&mut Working) -> Result<T, ToolError>,
    ) -> Result<T, ToolError> {
        super::judge(working, self.found, (judged, &self.address, property), write)
    }

    /// Moved to the item's `x` and `y` on the slide (0.1's `move_by` in the slide's space):
    /// whether it moved across, and down.
    ///
    /// # Errors
    /// A shape with no frame known (`refused`, at `x`).
    fn moved(&self, working: &mut Working, inherited: &Transform) -> Result<(bool, bool), ToolError> {
        let deck = working.deck_now()?;
        let placement = moving::placement(&deck, working.office(), self.found);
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
        if dx != 0 || dy != 0 {
            moving::move_by(working, self.found, placement, (dx, dy), inherited)?;
        }
        Ok((dx != 0, dy != 0))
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
    /// A shape without a preset geometry; a name its preset does not have (`not_found`), or a
    /// value it cannot take.
    fn adjusted(
        &self,
        working: &mut Working,
        given: &[crate::args::Adjustment],
        inherited: &Transform,
        warnings: &mut Vec<String>,
    ) -> Result<bool, ToolError> {
        let field = format!("{}.adjustments", self.field);
        let tree = working.tree(&self.found.part)?;
        let properties = self.element(tree.root()).and_then(|shape| child(shape, "spPr"));
        let geometry = properties.and_then(|p| child(p, "prstGeom"));
        let Some((geometry, preset)) = geometry.and_then(|g| Some((g, attr(g, "prst")?))) else {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{} has no preset geometry to adjust", self.address),
                WayOut::one(Value::from("preset")),
            )
            .at(field));
        };
        let extent = properties.and_then(|p| child(p, "xfrm")).and_then(|x| child(x, "ext"));
        let side = |name: &str| extent.and_then(|e| attr(e, name)).and_then(py_int);
        let shape = adjust::Adjusted {
            preset,
            size: (side("cx").unwrap_or(inherited.cx), side("cy").unwrap_or(inherited.cy)),
            stated: &adjustments::stated(geometry),
            field: &field,
        };
        let values = adjust::values(given, &shape, warnings)?;
        let mut refused = None;
        let changed = self.change(working, |shape, a| {
            match set_adjustments(shape.child("spPr")?, a, preset, &values) {
                Ok(changed) => changed.then_some(()),
                Err(error) => {
                    refused = Some(error);
                    None
                }
            }
        })?;
        match refused {
            Some(error) => Err(adjust::unknown(preset, error).at(field)),
            None => Ok(changed.is_some()),
        }
    }

    /// `fill` put on the shape's properties (a group's too; 0.1's `_write_fill`). An inherited
    /// fill on a shape with no properties of its own changes nothing.
    ///
    /// # Errors
    /// A graphic frame, which has no fill of its own.
    fn filled(&self, working: &mut Working, kind: &str, fill: &Fill) -> Result<(), ToolError> {
        let holder = match holder_of(kind) {
            Some(holder) => holder,
            None if *fill == Fill::Inherit => return Ok(()),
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

    /// What of the item's fill and line recolours an SVG picture (Graphics Fill and Outline,
    /// 0.1's `_graphic`): nothing for any other shape; refused where a colour or weight comes
    /// with a dash or arrowheads (0.1's words).
    fn graphic(&self, working: &mut Working) -> Result<recolour::Graphic, ToolError> {
        let tree = working.tree(&self.found.part)?;
        if !self.element(tree.root()).is_some_and(is_icon) {
            return Ok(recolour::Graphic::default());
        }
        let item = self.item;
        let line = item.line.as_ref();
        let graphic = recolour::Graphic::of(
            item.fill.as_deref(),
            line.and_then(|l| l.color.as_deref()),
            line.and_then(|l| l.width),
        );
        let outlined = graphic.line.is_some() || graphic.line_width.is_some();
        if outlined && line.is_some_and(|l| l.dash.is_some() || l.start.is_some() || l.end.is_some()) {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "an SVG picture's outline takes color and width only (its shapes' strokes); give dash or arrowheads \
                 in a separate change for the picture's border",
                WayOut::names(["color", "width"]).unwrap_or_else(|| WayOut::one(Value::from("color"))),
            )
            .at(format!("{}.line", self.field)));
        }
        Ok(graphic)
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

    /// The shape's element in `root`.
    fn element<'r>(&self, root: &'r Element) -> Option<&'r Element> {
        let index = ooxml_slides::ShapeIndex::of_part(root);
        element_at(root, &index.find(&self.found.local)?.path)
    }

    /// The shape changed by `change`, run once, stamped where it changes (0.1's
    /// `_before_change`): what `change` returned, `None` where it gave nothing.
    fn change<R>(
        &self,
        working: &mut Working,
        change: impl FnOnce(&mut Owned, &Name) -> Option<R>,
    ) -> Result<Option<R>, ToolError> {
        super::change_shape(working, &self.found.part, &self.found.local, change)
    }
}

/// The non-visual properties' tag of a shape element.
pub(super) fn nv_tag(kind: &str) -> &'static str {
    match kind {
        "sp" => "nvSpPr",
        "pic" => "nvPicPr",
        "cxnSp" => "nvCxnSpPr",
        "grpSp" => "nvGrpSpPr",
        _ => "nvGraphicFramePr",
    }
}

/// The kind 0.1 names a shape element.
pub(crate) fn kind_name(kind: &str) -> &'static str {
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
mod effects_tests;
#[cfg(test)]
mod tests;
