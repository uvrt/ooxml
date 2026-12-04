//! Owns: `ppt_add_shape` (pptx-agent 0.1's): autoshapes and text boxes added to a slide, a
//! layout or a master, back to front, each made as 0.1 makes one (`ooxml_slides::new_shapes`:
//! its id the lowest free one the ledger gives, its name PowerPoint's, its stamp in place),
//! then its text written as `ppt_set_text` writes it (plain text, or a text spec and a frame;
//! the values written by reference kept on it), its fill and its outline; each named by its
//! `ref`. The measuring form and `fit_height` wait for their port.
//!
//! Must not: check the deck after the edit (the format's checks) or commit (its editor does).

use super::{change_properties, emu, fill_of, outline_of, says_nothing};
use crate::args::{AddShape, AddShapeItem, AddShapePreset};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::place::{host_at, Host};
use crate::text::facts::{placed, Spot};
use crate::text::holder::Place;
use crate::text::spec::{write_spec, Spec};
use crate::text::{names_a_slide_number, one_text, waiting_form, write_text, Found};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::Cancel;
use ooxml_drawingml::shape_props::{adjustment_values, is_preset, preset_names, set_fill, set_outline, Transform};
use ooxml_slides::new_parts::default_language;
use ooxml_slides::new_shapes::{autoshape, default_name, shape_name, text_box, Autofit, NewShape, TEXT_BOX_NAME};
use ooxml_tools::written::Written;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, ToolResult, WayOut};
use serde_json::{json, Value};
use std::sync::Arc;

/// `ppt_add_shape`.
pub fn add_shape(args: &AddShape, call: &DeckCall<'_>) -> ToolResult<Value> {
    // the slide first: an empty list still names a wrong one (0.1's order)
    let host = match host_at(call.deck, &args.slide, "slide") {
        Ok(host) => host,
        Err(error) => return ToolResult::failed(error),
    };
    if args.items.is_empty() {
        return ToolResult::nothing_given("added", "items");
    }
    if args.items.iter().any(|i| i.fit_height == Some(true)) {
        return ToolResult::failed(waiting_form("ppt_add_shape", "fit_height"));
    }
    if args
        .items
        .iter()
        .any(|i| names_a_slide_number(i.text.as_deref(), i.paragraphs.as_deref()))
    {
        return ToolResult::failed(waiting_form(
            "ppt_add_shape",
            "with a slide number by reference ({{slide:...}})",
        ));
    }
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let language = default_language(call.deck.package(), call.deck.presentation(), Some(call.language));
    let edit = AddShapeEdit {
        host: &host,
        items: &args.items,
        written: call.written,
        language: &language,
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
    let created = strings("created");
    let mut done = Done::new(format!("Added {} shape(s) to {}", created.len(), host.place()));
    done.refs = args
        .items
        .iter()
        .zip(&created)
        .filter_map(|(item, address)| Some((item.ref_.clone().filter(|r| !r.is_empty())?, address.clone())))
        .collect();
    done.created = created;
    done.warnings = strings("warnings");
    ToolResult::done(done)
}

/// `ppt_add_shape` with `measure`: waiting for its port.
///
/// # Errors
/// The not-supported refusal.
pub fn measure(_: &AddShape, _: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done<Value>, ToolError> {
    Err(waiting_form("ppt_add_shape", "measure"))
}

/// The edit: each item made, in order.
struct AddShapeEdit<'a> {
    host: &'a Host,
    items: &'a [AddShapeItem],
    written: &'a [Written],
    /// The language new text takes.
    language: &'a str,
}

impl DeckEdit for AddShapeEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let mut created = Vec::new();
        let mut warnings = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            let field = format!("items[{index}]");
            created.push(self.add(working, item, &field, &mut warnings)?);
        }
        Ok(json!({"created": created, "warnings": warnings}))
    }
}

impl AddShapeEdit<'_> {
    /// One item made; its address.
    fn add(
        &self,
        working: &mut Working,
        item: &AddShapeItem,
        field: &str,
        warnings: &mut Vec<String>,
    ) -> Result<String, ToolError> {
        let (text, paragraphs) = one_text(item.text.as_deref(), item.paragraphs.as_deref(), field, warnings)?;
        let preset = preset_of(item)?;
        let frame = Transform {
            x: emu(item.box_.x),
            y: emu(item.box_.y),
            cx: emu(item.box_.w),
            cy: emu(item.box_.h),
            ..Transform::default()
        };
        let host = self.host;
        let id = working
            .new_shape_ids(&host.key, &host.part, 1)?
            .first()
            .copied()
            .ok_or_else(|| ToolError::internal("the ledger drew no id", "tools-slides:add_shape"))?;
        let textbox = item.preset == AddShapePreset::Textbox;
        let name = item
            .name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| default_name(if textbox { TEXT_BOX_NAME } else { shape_name(preset) }, id));
        let shape = NewShape {
            id,
            name: &name,
            frame,
            language: self.language,
        };
        let element = new_element(item, &shape, preset, field)?;
        let tree = working.tree(&host.part)?;
        let root = ooxml_slides::new_shapes::with_shape_added(tree.root(), element)
            .ok_or_else(|| ToolError::internal(format!("{} has no shape tree", host.part), "tools-slides:add_shape"))?;
        working.put(&host.part, tree.with_root(Arc::new(root)));
        let local = id.to_string();
        let found = Found {
            part: host.part.clone(),
            sheet: host.sheet.clone(),
            local: local.clone(),
        };
        if text.is_some() || paragraphs.is_some() || item.frame.is_some() {
            self.write_new_text(working, &found, item, text, paragraphs.as_deref(), field)?;
        }
        if let Some(fill) = &item.fill {
            let fill = fill_of(fill)?;
            change_properties(working, &host.part, &local, |properties, a| {
                set_fill(properties, a, &fill)
            })?;
        }
        if let Some(line) = item.line.as_ref().filter(|l| !says_nothing(l)) {
            let outline = outline_of(line)?;
            change_properties(working, &host.part, &local, |properties, a| {
                set_outline(properties, a, &outline);
            })?;
        }
        Ok(host.address(&local))
    }

    /// A new shape's text written as `ppt_set_text` writes it: plain text, or a text spec and
    /// a frame; the values written by reference kept on it.
    fn write_new_text(
        &self,
        working: &mut Working,
        found: &Found,
        item: &AddShapeItem,
        text: Option<String>,
        paragraphs: Option<&[crate::args::Paragraph]>,
        field: &str,
    ) -> Result<(), ToolError> {
        let spec = Spec::of(paragraphs, item.frame.as_ref())?;
        let value = if paragraphs.is_some() {
            spec.text()
        } else {
            text.unwrap_or_default()
        };
        write_text(working, found, &value)?;
        write_spec(working, Place::Shape { found, cells: &[] }, &spec)?;
        let placed = placed(self.written, field, paragraphs);
        Spot::of(found, None).written(working, Some(""), &placed)
    }
}

/// A new item's shape: a text box (which takes no adjustments), or an autoshape of `preset`
/// with its adjustments.
///
/// # Errors
/// Adjustments on a text box, or one the preset does not have.
fn new_element(
    item: &AddShapeItem,
    shape: &NewShape<'_>,
    preset: &str,
    field: &str,
) -> Result<ooxml_xml::Element, ToolError> {
    if item.preset == AddShapePreset::Textbox {
        if item.adjustments.is_some() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "a text box has no adjustments",
                WayOut::one(Value::from("preset")),
            )
            .at(format!("{field}.adjustments")));
        }
        return Ok(text_box(shape, Autofit::None));
    }
    let given: Vec<(String, i64)> = item
        .adjustments
        .iter()
        .flatten()
        .map(|a| (a.name.clone(), round_half_even(a.value)))
        .collect();
    let values = adjustment_values(preset, &given).map_err(|e| {
        let names: Vec<String> = ooxml_drawingml::presets::preset(preset)
            .map(|p| p.adjustments.iter().map(|(n, _)| n.clone()).collect())
            .unwrap_or_default();
        let way_out = WayOut::names(names).unwrap_or_else(|| WayOut::one(Value::from("preset_name")));
        ToolError::refusal(Refusal::NotFound, e.0, way_out)
    })?;
    Ok(autoshape(shape, preset, &values))
}

/// The preset an item names (0.1's `preset_of`): one of the common ones, or with `other` its
/// `preset_name`.
///
/// # Errors
/// `other` without a preset geometry's name: `invalid_arguments` listing the presets.
fn preset_of(item: &AddShapeItem) -> Result<&str, ToolError> {
    if item.preset != AddShapePreset::Other {
        return Ok(match item.preset {
            AddShapePreset::Textbox => "rect",
            preset => preset.as_str(),
        });
    }
    match item.preset_name.as_deref() {
        Some(name) if is_preset(name) => Ok(name),
        given => {
            let named = given.map_or_else(|| "None".to_owned(), repr_str);
            let way_out = WayOut::names(preset_names()).unwrap_or_else(|| WayOut::one(Value::from("rect")));
            Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("preset_name {named} is not a preset geometry"),
                way_out,
            )
            .at("preset_name"))
        }
    }
}

/// Python's `int(round(value))`: half to even.
#[allow(clippy::cast_possible_truncation)]
fn round_half_even(value: f64) -> i64 {
    value.round_ties_even() as i64
}

#[cfg(test)]
mod tests;
