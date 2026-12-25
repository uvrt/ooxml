//! Owns: a preset's adjustments as `ppt_add_shape` and `ppt_set_shape` are given them, read as
//! the file holds them ([`values`]): an angle in degrees as 1/60000 of one, turned into the
//! preset's full circle; what is said of a value the preset draws as another (it pins it) and
//! of an angle left at its default; and the refusals (decision `shape-angles-2026-12-24`).
//!
//! Must not: know which presets have angles or what a range is ([`ooxml_drawingml::adjustments`]).

use crate::args::{Adjustment, AdjustmentUnit};
use ooxml_drawingml::adjustments::{is_angle, range};
use ooxml_drawingml::guides::DEGREE;
use ooxml_drawingml::presets::{preset, Preset};
use ooxml_drawingml::shape_props::UnknownAdjustment;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Value};

/// A full turn, 1/60000 degree: the most a raw value may be, either way.
const TURN: f64 = 360.0 * DEGREE;

/// The shape whose adjustments are given.
pub(super) struct Adjusted<'a> {
    /// Its preset's name.
    pub preset: &'a str,
    /// Its width and height, EMU.
    pub size: (i64, i64),
    /// The adjustments it states already.
    pub stated: &'a [(String, i64)],
    /// The argument they are given in.
    pub field: &'a str,
}

/// A name the preset does not have, with those it has.
pub(super) fn unknown(name: &str, error: UnknownAdjustment) -> ToolError {
    let names: Vec<String> = preset(name)
        .map(|p| p.adjustments.iter().map(|(n, _)| n.clone()).collect())
        .unwrap_or_default();
    let way_out = WayOut::names(names).unwrap_or_else(|| WayOut::one(Value::from("preset_name")));
    ToolError::refusal(Refusal::NotFound, error.0, way_out)
}

/// `given` as the file holds them, in their order; a name the preset does not have is left for
/// the writer to refuse.
///
/// # Errors
/// A raw value over a full turn; degrees for what is not an angle.
pub(super) fn values(
    given: &[Adjustment],
    shape: &Adjusted<'_>,
    warnings: &mut Vec<String>,
) -> Result<Vec<(String, i64)>, ToolError> {
    let Some(preset) = preset(shape.preset) else {
        return Ok(given.iter().map(|a| (a.name.clone(), whole(a.value))).collect());
    };
    let mut out = Vec::with_capacity(given.len());
    for (n, one) in given.iter().enumerate() {
        let field = format!("{}[{n}]", shape.field);
        out.push((one.name.clone(), value(one, preset, shape, &field)?));
    }
    let all = with_defaults(preset, shape.stated, &out);
    for (one, (name, written)) in given.iter().zip(&out) {
        if let Some((least, most)) = bounds(preset, name, &all, shape.size) {
            #[allow(clippy::cast_precision_loss, reason = "an adjustment is far below 2^52")]
            let drawn = (*written as f64).min(most).max(least);
            #[allow(clippy::cast_precision_loss, reason = "an adjustment is far below 2^52")]
            // (a full circle's end is a 60000th of a degree short of it)
            if (drawn - *written as f64).abs() > 1.0 {
                warnings.push(format!(
                    "{}: {} {name} takes {} to {} at this size; PowerPoint draws {} as {}",
                    shape.field,
                    shape.preset,
                    said(one, least),
                    said(one, most),
                    said(one, *written as f64),
                    said(one, drawn),
                ));
            }
        }
    }
    default_angles(given, preset, shape, warnings);
    Ok(out)
}

/// One value as the file holds it.
fn value(one: &Adjustment, preset: &Preset, shape: &Adjusted<'_>, field: &str) -> Result<i64, ToolError> {
    let has = preset.adjustments.iter().any(|(n, _)| *n == one.name);
    let angle = is_angle(preset, &one.name);
    let refused = |message: String, way_out: Value| {
        Err(ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(way_out)).at(field))
    };
    if one.unit != Some(AdjustmentUnit::Degrees) {
        if one.value.abs() <= TURN {
            return Ok(whole(one.value));
        }
        let example = if angle {
            json!({"name": one.name, "value": 90, "unit": "degrees"})
        } else {
            json!(50000)
        };
        let message = format!(
            "{} {}: raw is at most {TURN} either way, a full turn in 60000ths of a degree; give an angle with unit \
             degrees",
            shape.preset, one.name
        );
        return refused(message, example);
    }
    if has && !angle {
        let all = with_defaults(preset, shape.stated, &[]);
        let takes = bounds(preset, &one.name, &all, shape.size).map_or_else(String::new, |(least, most)| {
            format!(", {} to {} at this size", least.round(), most.round())
        });
        let message = format!(
            "{} {} is not an angle: unit raw, 1/100000 of a side{takes}",
            shape.preset, one.name
        );
        return refused(message, json!("raw"));
    }
    let all = with_defaults(preset, shape.stated, &[]);
    let circle =
        bounds(preset, &one.name, &all, shape.size).is_some_and(|(least, most)| least <= 1.0 && most >= TURN - 1.0);
    let degrees = if circle && !(0.0..=360.0).contains(&one.value) {
        one.value.rem_euclid(360.0)
    } else {
        one.value
    };
    if degrees.abs() > 360.0 {
        return refused(
            format!("{} {}: {degrees} degrees is over a full turn", shape.preset, one.name),
            json!(360),
        );
    }
    Ok(whole(degrees * DEGREE))
}

/// Says which angles of `preset` are at their default where some are given and others not: an
/// arc from 270 to the 90 given is a half circle, not a quarter.
fn default_angles(given: &[Adjustment], preset: &Preset, shape: &Adjusted<'_>, warnings: &mut Vec<String>) {
    let angles = || preset.adjustments.iter().filter(|(n, _)| is_angle(preset, n));
    let Some(like) = given.iter().find(|g| angles().any(|(n, _)| *n == g.name)) else {
        return;
    };
    let left: Vec<String> = angles()
        .filter(|(n, _)| !given.iter().any(|g| g.name == *n) && !shape.stated.iter().any(|(s, _)| s == n))
        .map(|(n, default)| format!("{n} {}", said(like, *default)))
        .collect();
    if !left.is_empty() {
        warnings.push(format!(
            "{}: left out, so {}'s default: {}",
            shape.field,
            shape.preset,
            left.join(", ")
        ));
    }
}

/// Every adjustment of `preset`: as given, else as stated, else its default.
fn with_defaults(preset: &Preset, stated: &[(String, i64)], given: &[(String, i64)]) -> Vec<(String, i64)> {
    let last = |list: &[(String, i64)], name: &str| list.iter().rev().find(|(n, _)| n == name).map(|(_, v)| *v);
    preset
        .adjustments
        .iter()
        .map(|(n, default)| {
            (
                n.clone(),
                last(given, n).or_else(|| last(stated, n)).unwrap_or(whole(*default)),
            )
        })
        .collect()
}

#[allow(clippy::cast_precision_loss, reason = "a frame's EMU are far below 2^52")]
fn bounds(preset: &Preset, name: &str, all: &[(String, i64)], (cx, cy): (i64, i64)) -> Option<(f64, f64)> {
    range(preset, name, all, (cx as f64, cy as f64))
}

/// `raw` in the unit `one` was given in.
fn said(one: &Adjustment, raw: f64) -> String {
    if one.unit == Some(AdjustmentUnit::Degrees) {
        format!("{} degrees", (raw / DEGREE * 100.0).round() / 100.0)
    } else {
        raw.round().to_string()
    }
}

#[allow(clippy::cast_possible_truncation, reason = "a value is within a full turn")]
fn whole(value: f64) -> i64 {
    value.round_ties_even() as i64
}

#[cfg(test)]
mod tests;
