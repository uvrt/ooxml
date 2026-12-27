//! Owns: what an item of `ppt_add_shape` is made as ([`Form`]: a text box, a preset or a path)
//! and its frame -- its `box`, or where its path is drawn, stretched into a `box` that has a
//! size -- with what a path sets aside said; whether it is styled as a line without a fill
//! ([`Form::line_like`]: a preset PowerPoint inserts so, a path no part of which is closed); and
//! the warning for one that then shows nothing.
//!
//! Must not: read path data or write a geometry (`ooxml_drawingml::freeform`).

use super::preset_of;
use crate::args::{AddShapeItem, AddShapePreset, Bounds};
use crate::edit::Working;
use crate::place::Host;
use crate::shapes::emu;
use ooxml_drawingml::freeform::Freeform;
use ooxml_drawingml::shape_props::{preset_geometry, Transform};
use ooxml_slides::default_text::{DefaultText, Made};
use ooxml_slides::new_shapes::{
    drawn_by, line_default, shape_name, text_box, Autofit, Look, NewShape, FREEFORM_NAME, LINE_LIKE, TEXT_BOX_NAME,
};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::{Element, Tree};
use serde_json::{json, Value};

/// How unevenly a path may be stretched into a box before that is said.
const UNEVEN: f64 = 0.01;
/// The path a refusal gives as one that works.
const EXAMPLE: &str = "M 60 200 C 200 200 260 240 400 240 L 400 280 Z";

/// What an item is made as.
pub(super) enum Form<'a> {
    TextBox,
    Preset(&'a str),
    Path(Freeform),
}

/// The path an item gives (an empty one is none).
fn path_of(item: &AddShapeItem) -> Option<&str> {
    item.path.as_deref().filter(|p| !p.trim().is_empty())
}

/// An item's `field` missing, in the words of a required one.
fn missing(field: &str, name: &str) -> ToolError {
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!("'{field}.{name}' is required: give preset and box, or path"),
        WayOut::names(["preset", "path"]).unwrap_or_else(|| WayOut::one(Value::from("path"))),
    )
    .at(format!("{field}.{name}"))
}

/// The box an item without a path needs.
///
/// # Errors
/// None given.
pub(super) fn box_of<'a>(item: &'a AddShapeItem, field: &str) -> Result<&'a Bounds, ToolError> {
    item.box_.as_ref().ok_or_else(|| missing(field, "box"))
}

/// What `item` is made as, and its frame.
///
/// # Errors
/// Neither a path nor a preset and a box; a preset that is not one; path data that cannot be
/// read, with its place; `fit_height` with a path.
pub(super) fn form_of<'a>(
    item: &'a AddShapeItem,
    field: &str,
    warnings: &mut Vec<String>,
) -> Result<(Form<'a>, Transform), ToolError> {
    if let Some(data) = path_of(item) {
        let path = from_path(item, data, field, warnings)?;
        let frame = path.frame();
        return Ok((Form::Path(path), frame));
    }
    let form = match item.preset {
        None => return Err(missing(field, "preset")),
        Some(AddShapePreset::Textbox) => Form::TextBox,
        Some(_) => Form::Preset(preset_of(item)?),
    };
    let given = box_of(item, field)?;
    let frame = Transform {
        x: emu(given.x),
        y: emu(given.y),
        cx: emu(given.w),
        cy: emu(given.h),
        ..Transform::default()
    };
    Ok((form, frame))
}

/// The width and height the path of `item` takes, in points; `None` where it gives none.
///
/// # Errors
/// As [`form_of`].
pub(super) fn sized(
    item: &AddShapeItem,
    field: &str,
    warnings: &mut Vec<String>,
) -> Result<Option<(f64, f64)>, ToolError> {
    let Some(data) = path_of(item) else {
        return Ok(None);
    };
    let (x0, y0, x1, y1) = from_path(item, data, field, warnings)?.extent();
    Ok(Some((x1 - x0, y1 - y0)))
}

/// The path `data` of `item`, in its `box` where that has a size.
///
/// # Errors
/// Path data that cannot be read; `fit_height`; a box that stretches the path past the limit
/// for coordinates.
fn from_path(item: &AddShapeItem, data: &str, field: &str, warnings: &mut Vec<String>) -> Result<Freeform, ToolError> {
    let path = Freeform::parse(data).map_err(|error| {
        ToolError::refusal(
            Refusal::InvalidArguments,
            error.message,
            WayOut::one(Value::from(EXAMPLE)),
        )
        .at(format!("{field}.path"))
    })?;
    if item.fit_height == Some(true) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "fit_height would stretch the path: draw it as tall as its text needs (measure: true says box_height)",
            WayOut::one(Value::from(false)),
        )
        .at(format!("{field}.fit_height")));
    }
    let aside: Vec<&str> = [
        // (other without a name says nothing)
        (
            "preset",
            item.preset
                .is_some_and(|p| p != AddShapePreset::Other || item.preset_name.is_some()),
        ),
        ("preset_name", item.preset_name.as_ref().is_some_and(|n| !n.is_empty())),
        ("adjustments", item.adjustments.as_ref().is_some_and(|a| !a.is_empty())),
    ]
    .into_iter()
    .filter_map(|(name, given)| given.then_some(name))
    .collect();
    if !aside.is_empty() {
        warnings.push(format!("{field}: {} not used: path is the shape", aside.join(", ")));
    }
    let Some(given) = &item.box_ else {
        return Ok(path);
    };
    if given.w <= 0.0 && given.h <= 0.0 {
        if given.x != 0.0 || given.y != 0.0 {
            warnings.push(format!(
                "{field}: box has no size and is not used: the path is where its points say"
            ));
        }
        return Ok(path);
    }
    let (fitted, (across, down)) = path.fitted((given.x, given.y, given.w, given.h)).map_err(|error| {
        // the box it is drawn in: the path as it is
        let (x0, y0, x1, y1) = path.extent();
        let own = json!({"x": x0, "y": y0, "w": x1 - x0, "h": y1 - y0});
        ToolError::refusal(Refusal::InvalidArguments, error.message, WayOut::one(own)).at(format!("{field}.box"))
    })?;
    if (across / down - 1.0).abs() > UNEVEN {
        warnings.push(format!(
            "{field}: the path is stretched unevenly into box, {across:.2} times across and {down:.2} down; w or h 0 \
             keeps its proportions, no box keeps its own points"
        ));
    }
    Ok(fitted)
}

impl Form<'_> {
    /// The name PowerPoint gives one, before its number.
    pub(super) fn name(&self) -> &'static str {
        match self {
            Form::TextBox => TEXT_BOX_NAME,
            Form::Preset(preset) => shape_name(preset),
            Form::Path(_) => FREEFORM_NAME,
        }
    }

    /// Whether the item is a line without a fill: a preset PowerPoint inserts so, or a path
    /// that stays open, where it states no fill (a preset with one is made as before).
    fn line_like(&self, item: &AddShapeItem) -> bool {
        match self {
            Form::TextBox => false,
            Form::Preset(preset) => item.fill.is_none() && item.gradient.is_none() && LINE_LIKE.contains(preset),
            Form::Path(path) => !path.closed() && unfilled(item),
        }
    }

    /// Whose default text of the theme it takes: none where PowerPoint inserts it as a line
    /// (measured: an arc leaves the default for shapes).
    fn takes(&self) -> Option<Made> {
        match self {
            Form::TextBox => Some(Made::TextBox),
            Form::Preset(preset) => (!LINE_LIKE.contains(preset)).then_some(Made::Shape),
            Form::Path(path) => path.closed().then_some(Made::Shape),
        }
    }

    /// The new shape's element.
    ///
    /// # Errors
    /// The theme's part.
    pub(super) fn element(
        &self,
        working: &mut Working,
        host: &Host,
        (item, adjustments): (&AddShapeItem, &[(String, i64)]),
        shape: &NewShape<'_>,
    ) -> Result<Element, ToolError> {
        let theme = theme_of(working, &host.part)?;
        let look = if self.line_like(item) {
            Look::Line(theme.as_ref().and_then(|t| line_default(t.root())))
        } else {
            Look::Area
        };
        let element = match self {
            Form::TextBox => text_box(shape, Autofit::None),
            Form::Preset(preset) => drawn_by(shape, |a| preset_geometry(a, preset, adjustments), &look),
            Form::Path(path) => drawn_by(shape, |a| path.geometry(a), &look),
        };
        Ok(match (&theme, self.takes()) {
            (Some(theme), Some(made)) => DefaultText::of(theme.root(), made).given_to(&element),
            _ => element,
        })
    }

    /// Says so where the item, a line without a fill, has its line hidden too.
    pub(super) fn warn_unseen(&self, item: &AddShapeItem, address: &str, warnings: &mut Vec<String>) {
        let hidden = item
            .line
            .as_ref()
            .and_then(|line| line.color.as_deref())
            .is_some_and(none);
        let line = matches!(self, Form::Preset(preset) if LINE_LIKE.contains(preset))
            || matches!(self, Form::Path(path) if !path.closed());
        if hidden && line && unfilled(item) {
            warnings.push(format!(
                "{address} has neither a line nor a fill: nothing of it shows but its text; give line a color, or fill"
            ));
        }
    }
}

fn none(colour: &str) -> bool {
    colour.trim().eq_ignore_ascii_case("none")
}

fn unfilled(item: &AddShapeItem) -> bool {
    item.gradient.is_none() && item.fill.as_deref().is_none_or(none)
}

/// The theme the slide, layout or master `part` is drawn with; the edit depends on it, not on
/// the layout and master between them (a shape added beside a layout's change is not made again).
///
/// # Errors
/// The package's error for a part it cannot read.
pub(in crate::shapes) fn theme_of(working: &mut Working, part: &str) -> Result<Option<Tree>, ToolError> {
    let deck = working.deck();
    let master = match deck.slides().iter().find(|s| s.part == part) {
        Some(slide) => slide.master.clone(),
        None => deck.master_of(part).map(str::to_owned),
    };
    let theme = deck.theme_of(master.as_deref().unwrap_or(part)).map(str::to_owned);
    theme.map(|theme| working.tree(&theme)).transpose()
}
