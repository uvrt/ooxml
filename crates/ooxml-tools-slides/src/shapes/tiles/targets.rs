//! Owns: `ppt_tiles`' `targets`: each row's text put into a shape there already
//! ([`filled`]), on one slide or several, in a group or not. The shape keeps its place, size,
//! turn, look, name, alt text, link, animation and text frame (its autofit as it is, as
//! `ppt_set_text` leaves it) and each line its paragraph's format; its old text goes, with
//! that text's links and every value and label kept of it. A shape that reads as its row
//! already is not written. Refused: another number of targets than rows, a shape named twice,
//! one that is no text's (a table, picture, group, connector, a picture's or chart's
//! placeholder) or whose text PowerPoint writes (a date, footer or slide number).
//!
//! Must not: make a shape ([`super::grid`]), or move or size one.

use super::pattern::{filled as with_text, lines_of};
use super::{Shape, TilesEdit, WHERE};
use crate::edit::Working;
use crate::read::compact::kind_word;
use crate::read::sheet::pt;
use crate::shapes::fit::{converged_height, inherited_frame, not_a_slide, stored_height, Fitted};
use crate::text::cells::table_of;
use crate::text::{resolve_at, shape_options, Found, HEADER_FOOTER};
use ooxml_slides::Sheet;
use ooxml_slides_layout::checks::FitFacts;
use ooxml_tools::sources::first_rows;
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};

/// The placeholders that hold something else than text.
const OBJECTS: [&str; 6] = ["pic", "chart", "tbl", "dgm", "media", "clipArt"];

/// Row k's text put into the k-th of `addresses`: what the edit returns.
///
/// # Errors
/// A target refused (the module's words); no target's text fitting.
pub(super) fn filled(edit: &TilesEdit<'_>, working: &mut Working, addresses: &[String]) -> Result<Value, ToolError> {
    counted(edit, addresses)?;
    let mut targets: Vec<Found> = Vec::new();
    let mut fewest: Option<(usize, usize)> = None;
    for (at, address) in addresses.iter().enumerate() {
        let field = format!("targets[{at}]");
        let found = resolve_at(working.deck(), address, &field)?;
        if !matches!(found.sheet, Sheet::Slide(_)) {
            return Err(not_a_slide(&found.sheet).at(field));
        }
        let element = found.element(working.deck());
        let element = element.ok_or_else(|| ToolError::internal(format!("{address} went missing"), WHERE))?;
        let refused = if let Some(first) = targets.iter().position(|t| *t == found) {
            Some(format!("is named twice (targets[{first}] too): one row to a shape"))
        } else {
            unfillable(&element)
                .map(|what| format!("is {what}: targets takes text boxes, shapes and text placeholders"))
        };
        if let Some(why) = refused {
            return Err(others(working, &found, &targets, format!("{address} {why}")).at(field));
        }
        let held = lines_of(&element);
        if fewest.is_none_or(|(_, least)| held < least) {
            fewest = Some((at, held));
        }
        working.reads_design(&found.part);
        targets.push(found);
    }
    let mut texts_changed = Vec::new();
    for (found, text) in targets.iter().zip(&edit.texts) {
        let written = working.change_shape(&found.part, &found.local, |shape| {
            let new = with_text(shape, &text.text);
            let differs = new != *shape;
            Some((new, differs))
        })?;
        texts_changed.push(written == Some(true));
    }
    let shapes: Vec<Shape> = targets
        .iter()
        .map(|found| Shape {
            part: found.part.clone(),
            local: found.local.clone(),
            address: format!("{}.{}", found.sheet, found.local),
        })
        .collect();
    let (fits, mut warnings) = edit.fits(working, &shapes)?;
    refuse_unfit(edit, working, &targets, &shapes, &fits)?;
    let values_changed = edit.keep_values(working, &shapes)?;
    let changed: Vec<&str> = addresses
        .iter()
        .zip(texts_changed.iter().zip(&values_changed))
        .filter(|(_, (text, values))| **text || **values)
        .map(|(address, _)| address.as_str())
        .collect();
    if let Some((at, held)) = fewest {
        let like = addresses.get(at).map(String::as_str).unwrap_or_default();
        warnings.extend(edit.more_lines(like, held));
    }
    let mut data = Map::new();
    edit.said_of(&mut data, &shapes, &fits, true);
    if data.contains_key("autofit") {
        warnings.push(
            "autofit: PowerPoint shrinks this text, or grows the shape, when it is next edited there; until then it is \
             drawn past its shape"
                .to_owned(),
        );
    }
    // (a row to a shape)
    Ok(json!({
        "said": format!("{0} shape(s) with {0} row(s)", changed.len()),
        "kept": shapes.len() - changed.len(),
        "changed": changed,
        "data": data,
        "warnings": warnings,
    }))
}

/// # Errors
/// Another number of targets than rows: both, and the rows or the targets that would do.
fn counted(edit: &TilesEdit<'_>, addresses: &[String]) -> Result<(), ToolError> {
    let (rows, targets) = (edit.texts.len(), addresses.len());
    if rows == targets {
        return Ok(());
    }
    let (way, option) = if rows > targets {
        let fewer = first_rows(&edit.args.from_, i64::try_from(targets).unwrap_or(i64::MAX));
        match fewer {
            Some(fewer) => (
                format!("give {fewer}, or {rows} targets"),
                Some(json!({ "from": fewer })),
            ),
            None => (format!("give {targets} row(s) or {rows} targets"), None),
        }
    } else {
        let fewer = addresses.get(..rows).unwrap_or_default();
        (
            format!("give the first {rows} targets, or {targets} rows"),
            Some(json!({ "targets": fewer })),
        )
    };
    let message = format!(
        "{} gives {rows} row(s) and targets {targets} shape(s), and row k fills target k: {way}",
        edit.rows.address
    );
    let way_out = option.map_or_else(|| WayOut::call(edit.retry.clone()), WayOut::one);
    Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("targets"))
}

/// What `shape` is where no row's text goes into it; `None` where one does.
fn unfillable(shape: &Element) -> Option<String> {
    let kind = kind_word(local(shape));
    if kind != "shape" {
        return Some(match kind {
            "graphic_frame" if table_of(shape).is_some() => "a table (ppt_edit_table writes its cells)".to_owned(),
            "graphic_frame" => "a chart, diagram or other object".to_owned(),
            _ => format!("a {kind}"),
        });
    }
    let non_visual = child(shape, "nvSpPr").and_then(|n| child(n, "nvPr"));
    let placeholder = attr(non_visual.and_then(|n| child(n, "ph"))?, "type")?;
    if HEADER_FOOTER.contains(&placeholder) {
        return Some(format!("a {placeholder} placeholder, whose text PowerPoint writes"));
    }
    OBJECTS
        .contains(&placeholder)
        .then(|| format!("a {placeholder} placeholder"))
}

/// The refusal `message` of the target `found`: its slide's shapes a row's text goes into
/// that `targets` do not name yet.
fn others(working: &Working, found: &Found, targets: &[Found], message: String) -> ToolError {
    let deck = working.deck();
    let label = found.sheet.to_string();
    let fillable = |option: &String| {
        let address = option.split(' ').next().unwrap_or_default();
        let other = resolve_at(deck, address, "targets")
            .ok()
            .filter(|o| !targets.contains(o));
        other
            .and_then(|o| o.element(deck))
            .is_some_and(|e| unfillable(&e).is_none())
    };
    let options = shape_options(deck, &found.part, &label).into_iter().filter(fillable);
    let way_out = WayOut::names(options).unwrap_or_else(|| WayOut::one(Value::from("ppt_add_shape")));
    ToolError::refusal(Refusal::InvalidArguments, message, way_out)
}

/// Where no target's text fits, the refusal: the one it is most too tall for, and the height
/// that shape needs.
///
/// # Errors
/// That refusal; as [`converged_height`].
fn refuse_unfit(
    edit: &TilesEdit<'_>,
    working: &mut Working,
    targets: &[Found],
    shapes: &[Shape],
    fits: &[Option<FitFacts>],
) -> Result<(), ToolError> {
    let Some(tallest) = super::none_fits(fits) else {
        return Ok(());
    };
    let (Some(shape), Some(found)) = (shapes.get(tallest), targets.get(tallest)) else {
        return Ok(());
    };
    let inherited = inherited_frame(working.deck(), working.office(), &shape.part, &shape.local);
    let height = stored_height(working, found)?.unwrap_or(inherited.cy);
    let fitted = Fitted {
        part: &shape.part,
        local: &shape.local,
        address: &shape.address,
        inherited,
        measuring: edit.measuring,
    };
    let needs = pt(converged_height(working, &fitted, height)?);
    let message = format!(
        "no target's text fits: row {}'s needs {} to be {needs} pt tall, and it is {} pt. Give shorter text, make the \
         shapes taller (ppt_set_shape) or their text smaller (ppt_format_text)",
        edit.row_number(tallest),
        shape.address,
        pt(height)
    );
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(edit.args.doc.as_str()));
    arguments.insert("items".into(), json!([{ "targets": [shape.address], "h": needs }]));
    let taller = TryCall {
        tool: "ppt_set_shape".to_owned(),
        arguments,
        fill: Vec::new(),
    };
    Err(ToolError::refusal(Refusal::Refused, message, WayOut::call(taller)).at("targets"))
}
