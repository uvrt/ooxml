//! Owns: `ppt_add_shape` (pptx-agent 0.1's): autoshapes and text boxes added to a slide, a
//! layout or a master, back to front, each made as 0.1 makes one (`ooxml_slides::new_shapes`:
//! its id the lowest free one the ledger gives, its name PowerPoint's, its stamp in place),
//! then its text written as `ppt_set_text` writes it (plain text, or a text spec and a frame;
//! the values written by reference kept on it), its fill and its outline; each named by its
//! `ref`; one given a `look` in that look of the deck's ([`crate::looks::wear`]), else in the one new shapes get, over the template's default and under
//! what the item states; one given a `path` a freeform, in its own place ([`path`]); with `fit_height`, grown
//! or shrunk to the least height its text fits at ([`super::fit`]). The measuring form
//! ([`measure`]) builds the same shapes on a scratch edit and says what their text needs.
//!
//! Must not: check the deck after the edit (the format's checks) or commit (its editor does).

use super::look::{effects_of, effects_said, fill_and_gradient, gradient_of, looked, Look};
use super::{adjust, change_properties, describe_shape, fill_of, outline_of, outlined, says_nothing};
use crate::args::{AddShape, AddShapeItem, AddShapePreset};
use crate::call::DeckCall;
use crate::checks::Measuring;
use crate::edit::{DeckEdit, Working};
use crate::looks::defined::default_for;
use crate::looks::readable::Asked;
use crate::looks::wear::{DeckLook, Wearer, Wears};
use crate::looks::words::Piece;
use crate::place::{host_at, Host};
use crate::read::sheet::{box_pt, pt};
use crate::shapes::fit::{converged_height, not_a_slide, Fitted};
use crate::shapes::new_look::{theme_part, undrawn_said};
use crate::text::facts::{placed, Spot};
use crate::text::holder::Place;
use crate::text::spec::{write_spec, Spec};
use crate::text::styles::{unused, Paragraph, Styles};
use crate::text::{one_text, Found};
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::shape_props::{adjustment_values, is_preset, preset_names, Fill, Transform};
use ooxml_slides::default_text::Made;
use ooxml_slides::new_parts::default_language;
use ooxml_slides::new_shapes::{default_name, NewShape};
use ooxml_slides::Sheet;
use ooxml_tools::news::News;
use ooxml_tools::written::Written;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, ToolResult, WayOut};
use path::{form_of, unfilled, Form};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// `ppt_add_shape`.
pub fn add_shape(args: &AddShape, call: &DeckCall<'_>) -> ToolResult {
    // the slide first: an empty list still names a wrong one (0.1's order)
    let host = match host_at(call.deck, &args.slide, "slide") {
        Ok(host) => host,
        Err(error) => return ToolResult::failed(error),
    };
    if args.items.is_empty() {
        return ToolResult::nothing_given("added", "items");
    }
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let language = default_language(call.deck.package(), call.deck.presentation(), Some(call.language));
    let edit = AddShapeEdit {
        slide: &args.slide,
        items: &args.items,
        styles: args.styles.as_ref(),
        written: call.written,
        language: &language,
        measuring: call.measuring(),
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
    // (not said while measuring: the call that adds says it)
    let paragraphs = args.items.iter().filter_map(|i| i.paragraphs.as_ref()).flatten();
    done.warnings.extend(unused(args.styles.as_ref(), paragraphs));
    let said: Map<String, Value> = ["heights", "boxes"]
        .into_iter()
        .filter_map(|key| {
            let value = edited.out.get(key)?;
            value
                .as_object()
                .is_some_and(|v| !v.is_empty())
                .then(|| (key.to_owned(), value.clone()))
        })
        .collect();
    // (a height its text set, the box of a path: each computed)
    done.news = Some(
        News {
            data: said.clone(),
            ..News::made(&done.created)
        }
        .into(),
    );
    done.data = (!said.is_empty()).then(|| Value::Object(said).into());
    ToolResult::done(done)
}

/// The edit: each item made, in order.
struct AddShapeEdit<'a> {
    /// The slide, layout or master, found again by each prepare on the version it runs on
    /// (another writer may have taken it out since the call read the deck): a host gone is
    /// refused before any id is drawn.
    slide: &'a str,
    items: &'a [AddShapeItem],
    /// The formats the call names.
    styles: Option<&'a Styles>,
    written: &'a [Written],
    /// The language new text takes.
    language: &'a str,
    /// How fitting a height measures: the moment a date field shows, the font folders.
    measuring: Measuring<'a>,
    /// How a look's text on a fill an item gives is weighed; `None`: not.
    readable: Option<Asked<'a>>,
}

impl DeckEdit for AddShapeEdit<'_> {
    /// Each item reads the host's members (the ids in use, from which its id is drawn with
    /// the ledger's; its place, at the end) and its own new shape (its text, paragraphs,
    /// frame, fill and outline written as `ppt_set_text` writes them); its name comes from its
    /// id, so no other shape's is read. Its links read the host's relationships; a character
    /// bullet's hanging and a fitted height the layout, master and theme its text inherits
    /// from (phase 4 CF-D2).
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let (mut created, mut filled) = (Vec::new(), Vec::new());
        let mut warnings = Vec::new();
        let (mut heights, mut boxes) = (Map::new(), Map::new());
        let host = host_at(working.deck(), self.slide, "slide")?;
        for (index, item) in self.items.iter().enumerate() {
            let field = format!("items[{index}]");
            let (address, sized) = self.add(working, &host, item, &field, &mut warnings)?;
            match sized {
                Some(Sized::Height(height)) => {
                    heights.insert(address.clone(), json!({ "h": pt(height) }));
                }
                Some(Sized::Path(f)) => {
                    boxes.insert(address.clone(), box_pt(Some((f.x, f.y, f.cx, f.cy))));
                }
                None => {}
            }
            if item.fill.is_some() || item.gradient.is_some() {
                filled.push(address.clone());
            }
            created.push(address);
        }
        if let Some(readable) = &self.readable {
            warnings.extend(readable.unread(working, &filled)?);
        }
        Ok(json!({"created": created, "warnings": warnings, "heights": heights, "boxes": boxes}))
    }
}

/// What the reply says of a new shape's size.
enum Sized {
    /// The height its text fits at (`fit_height`).
    Height(i64),
    /// The box its path takes.
    Path(Transform),
}

/// The fill, outline and effects `item` states, given to its new shape.
fn painted(
    working: &mut Working,
    found: &Found,
    item: &AddShapeItem,
    (field, address): (&str, &str),
    warnings: &mut Vec<String>,
) -> Result<(), ToolError> {
    let look = new_look(item, field, warnings)?;
    looked(working, found, "spPr", &look)?;
    if let Some(line) = item.line.as_ref().filter(|l| !says_nothing(l)) {
        let outline = outline_of(line)?;
        change_properties(working, &found.part, &found.local, |properties, a| {
            outlined(properties, a, &outline);
        })?;
    }
    effects_said(working, found, address, &look.effects, warnings)?;
    Ok(())
}

impl AddShapeEdit<'_> {
    /// One item made: its address, and its size where the item did not state it.
    fn add(
        &self,
        working: &mut Working,
        host: &Host,
        item: &AddShapeItem,
        field: &str,
        warnings: &mut Vec<String>,
    ) -> Result<(String, Option<Sized>), ToolError> {
        let (text, paragraphs) = one_text(
            item.text.as_deref(),
            working.office(),
            (item.paragraphs.as_deref(), self.styles),
            field,
            warnings,
        )?;
        let (form, frame) = form_of(item, field, warnings)?;
        let adjustments = adjusted(&form, (item, field), &frame, warnings)?;
        let worn = look_of(working, host, (item, field), form.made())?;
        // (an argument refused after this keeps the id drawn, as in pptx-agent 0.1)
        let id = working
            .new_shape_ids(&host.key, &host.part, 1)?
            .first()
            .copied()
            .ok_or_else(|| ToolError::internal("the ledger drew no id", "tools-slides:add_shape"))?;
        let name = item
            .name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| default_name(form.name(), id));
        let shape = NewShape {
            id,
            name: &name,
            frame,
            language: self.language,
        };
        let of_runs = worn.as_ref().map(DeckLook::of_runs).unwrap_or_default();
        let element = form.element(working, host, (&adjustments, &of_runs), &shape)?;
        if form.made() == Made::Line && unfilled(item) && worn.is_none() {
            warnings.extend(undrawn_said(
                &element,
                item.line.as_ref(),
                &host.address(&id.to_string()),
            ));
        }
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
        if let Some(look) = &worn {
            let wearer = Wearer {
                found: &found,
                size: (frame.cx, frame.cy),
                line: form.made() == Made::Line,
                own: &stated(item),
                of: Wears::Shape,
            };
            look.worn(working, &wearer, (&host.address(&local), warnings))?;
        }
        if text.is_some() || paragraphs.is_some() || item.frame.is_some() {
            self.write_new_text(working, &found, item, text, paragraphs.as_deref(), field)?;
        }
        describe_shape(working, &host.part, &local, item.alt_text.as_deref())?;
        let address = host.address(&local);
        painted(working, &found, item, (field, &address), warnings)?;
        form.warn_unseen(item, &address, warnings);
        if item.fit_height != Some(true) {
            return Ok((address, matches!(form, Form::Path(_)).then_some(Sized::Path(frame))));
        }
        if !matches!(host.sheet, Sheet::Slide(_)) {
            return Err(not_a_slide(&host.sheet));
        }
        let shape = Fitted {
            part: &host.part,
            local: &local,
            address: &address,
            inherited: frame,
            measuring: self.measuring,
        };
        let height = converged_height(working, &shape, frame.cy)?;
        Ok((address, Some(Sized::Height(height))))
    }

    /// A new shape's text written as `ppt_set_text` writes it ([`write_item_text`]), the
    /// values written by reference kept on it.
    fn write_new_text(
        &self,
        working: &mut Working,
        found: &Found,
        item: &AddShapeItem,
        text: Option<String>,
        paragraphs: Option<&[Paragraph]>,
        field: &str,
    ) -> Result<(), ToolError> {
        write_item_text(working, found, item, text, paragraphs)?;
        let placed = placed(self.written, field, paragraphs);
        Spot::of(found, None).written(working, Some(""), &placed).map(drop)
    }
}

/// The deck's look `item`, made as `made` on `host`, asks for; the one new shapes get where it names none.
///
/// # Errors
/// As [`DeckLook::named`] and [`default_for`].
fn look_of(
    working: &mut Working,
    host: &Host,
    (item, field): (&AddShapeItem, &str),
    made: Made,
) -> Result<Option<DeckLook>, ToolError> {
    match item.look.as_deref().filter(|name| !name.trim().is_empty()) {
        Some(name) => DeckLook::named(working, name, &format!("{field}.look")),
        None => {
            let theme = theme_part(working, &host.part);
            default_for(working, theme.as_deref(), made)
        }
    }
}

/// The pieces of a look `item` states itself.
fn stated(item: &AddShapeItem) -> Vec<Piece> {
    let said = [
        (Piece::Fill, item.fill.is_some() || item.gradient.is_some()),
        (Piece::Line, item.line.as_ref().is_some_and(|line| !says_nothing(line))),
        (Piece::Corner, item.adjustments.as_ref().is_some_and(|a| !a.is_empty())),
        (Piece::Shadow, item.shadow.is_some()),
    ];
    said.into_iter().filter_map(|(piece, on)| on.then_some(piece)).collect()
}

/// How a new item's shape looks: its fill or gradient, its shadow and soft edge.
///
/// # Errors
/// A fill and a gradient together; as [`fill_of`], [`gradient_of`] and [`effects_of`].
fn new_look(item: &AddShapeItem, field: &str, warnings: &mut Vec<String>) -> Result<Look, ToolError> {
    let fill = match (&item.fill, &item.gradient) {
        (Some(_), Some(_)) => return Err(fill_and_gradient(field)),
        (Some(fill), None) => Some(fill_of(fill)?),
        (None, Some(gradient)) => Some(Fill::Gradient(gradient_of(gradient, warnings)?)),
        (None, None) => None,
    };
    Ok(Look {
        fill,
        effects: effects_of(item.shadow.as_ref(), item.soft_edge)?,
    })
}

/// An item's text written into its shape as `ppt_set_text` writes it: plain text, or a text
/// spec; and its frame.
///
/// # Errors
/// As [`write_spec`].
fn write_item_text(
    working: &mut Working,
    found: &Found,
    item: &AddShapeItem,
    text: Option<String>,
    paragraphs: Option<&[Paragraph]>,
) -> Result<(), ToolError> {
    let spec = Spec::of(paragraphs, item.frame.as_ref())?;
    let place = Place::Shape { found, cells: &[] };
    write_spec(working, place, &text.unwrap_or_default(), &spec).map(drop)
}

/// The adjustments an item's preset is made with in a `frame` this size ([`adjust::values`]);
/// a path's, set aside, are none.
///
/// # Errors
/// Adjustments on a text box, or one the preset does not have or cannot take.
fn adjusted(
    form: &Form<'_>,
    (item, field): (&AddShapeItem, &str),
    frame: &Transform,
    warnings: &mut Vec<String>,
) -> Result<Vec<(String, i64)>, ToolError> {
    let preset = match form {
        Form::Preset(preset) => *preset,
        Form::TextBox if item.adjustments.is_some() => {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "a text box has no adjustments",
                WayOut::one(Value::from("preset")),
            )
            .at(format!("{field}.adjustments")));
        }
        Form::TextBox | Form::Path(_) => return Ok(Vec::new()),
    };
    let given = item.adjustments.as_deref().unwrap_or_default();
    let shape = adjust::Adjusted {
        preset,
        size: (frame.cx, frame.cy),
        stated: &[],
        field: &format!("{field}.adjustments"),
    };
    let values = adjust::values(given, &shape, warnings)?;
    adjustment_values(preset, &values).map_err(|e| adjust::unknown(preset, e))
}

/// The preset an item names (0.1's `preset_of`): one of the common ones, or with `other` its
/// `preset_name`.
///
/// # Errors
/// `other` without a preset geometry's name: `invalid_arguments` listing the presets.
fn preset_of(item: &AddShapeItem) -> Result<&str, ToolError> {
    if let Some(preset) = item.preset.filter(|p| *p != AddShapePreset::Other) {
        return Ok(preset.as_str());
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

mod measure;
mod path;

pub use measure::measure;

#[cfg(test)]
mod tests;
