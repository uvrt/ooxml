//! Owns: `ppt_add_shape`'s measure form (pptx-agent 0.1's `_measure` and `measure_text`):
//! each item's text built as it would be -- in a new shape of its preset on the slide, or in
//! a copy of the shape it is `like`, as wide as its box -- on a scratch edit of the deck that
//! is never committed, the shape grown to the least height its text fits at, and its lines,
//! the text's height, the height to give the box, the widest line, the insets, how close a
//! line comes to wrapping and the words cut in two stated in points.
//!
//! Must not: change the deck (the scratch edit is dropped), or lay text out
//! (ooxml-slides-layout's).

use super::path::{box_of, form_of, sized};
use super::{look_of, write_item_text};
use crate::args::{AddShape, AddShapeItem};
use crate::call::DeckCall;
use crate::checks::broken_json;
use crate::edit::Working;
use crate::looks::wear::{DeckLook, Wearer, Wears};
use crate::place::{host_at, Host};
use crate::read::sheet::pt;
use crate::shapes::emu;
use crate::shapes::fit::{converged_height, inherited_frame, laid, not_a_slide, set_width, stored_height, Fitted};
use crate::text::styles::Styles;
use crate::text::{one_text, resolve_at, Found};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::Cancel;
use ooxml_drawingml::shape_props::Transform;
use ooxml_slides::default_text::Made;
use ooxml_slides::new_parts::default_language;
use ooxml_slides::new_shapes::{copy_as, default_name, with_shape_added, with_shape_beside, NewShape};
use ooxml_slides::{LedgerKey, SeenIds, Sheet};
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use ooxml_xml::view::local;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// Where measuring's internal errors say they came from.
const WHERE: &str = "tools-slides:measure";

/// `ppt_add_shape` with `measure`: each item's text measured; nothing added.
///
/// # Errors
/// The slide, or an item, refused as 0.1 refuses it.
pub fn measure(args: &AddShape, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    // the slide first: an empty list still names a wrong one (0.1's order)
    let host = host_at(call.deck, &args.slide, "slide")?;
    if args.items.is_empty() {
        let mut done = Done::new("Nothing measured: items is empty");
        done.warnings.push("items is empty: nothing was measured".into());
        return Ok(done);
    }
    let language = default_language(call.deck.package(), call.deck.presentation(), Some(call.language));
    let mut warnings = Vec::new();
    let mut measured = Vec::new();
    for (index, item) in args.items.iter().enumerate() {
        let field = format!("items[{index}]");
        measured.push(measure_item(
            call,
            &host,
            (item, args.styles.as_ref()),
            &language,
            &field,
            &mut warnings,
        )?);
    }
    let heights: Vec<String> = measured.iter().take(10).map(|m| m["box_height"].to_string()).collect();
    let mut done = Done::new(format!(
        "Measured {} item(s), nothing added; box heights {} pt",
        args.items.len(),
        heights.join(", ")
    ));
    done.data = Some(json!({ "measured": measured }).into());
    done.warnings = warnings;
    Ok(done)
}

/// One item measured (0.1's `_measure`'s loop and `_measure_spec`).
fn measure_item(
    call: &DeckCall<'_>,
    host: &Host,
    (item, styles): (&AddShapeItem, Option<&Styles>),
    language: &str,
    field: &str,
    warnings: &mut Vec<String>,
) -> Result<Value, ToolError> {
    let (text, paragraphs) = one_text(
        item.text.as_deref(),
        call.office,
        (item.paragraphs.as_deref(), styles),
        field,
        warnings,
    )?;
    if text.is_none() && paragraphs.is_none() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "measuring needs text or paragraphs",
            WayOut::names(["text", "paragraphs"]).unwrap_or_else(|| WayOut::one(Value::from("text"))),
        )
        .at(format!("{field}.text")));
    }
    let (width, height) = measured_box(item, field, warnings)?;
    if width <= 0.0 {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "measuring needs a width over 0",
            WayOut::one(Value::from(100)),
        )
        .at(format!("{field}.box.w")));
    }
    let width = emu(width);
    let deck = call.deck;
    let mut working = Working::new(
        deck.clone(),
        SeenIds::opened(deck.package().clone()),
        Arc::clone(call.office),
    );
    let (found, inherited) = match item.like.as_deref() {
        Some(like) => like_copy(&mut working, like, width, field)?,
        None => preset_shape(&mut working, host, (item, field), width, language)?,
    };
    let Sheet::Slide(slide) = found.sheet else {
        return Err(not_a_slide(&found.sheet));
    };
    let address = format!("{slide}.{}", found.local);
    write_item_text(&mut working, &found, item, text, paragraphs.as_deref())?;
    let shape = Fitted {
        part: &found.part,
        local: &found.local,
        address: &address,
        inherited,
        measuring: call.measuring(),
    };
    let tall = stored_height(&mut working, &found)?.unwrap_or(shape.inherited.cy);
    let before = laid(&working, &shape)?;
    let size = converged_height(&mut working, &shape, tall)?;
    let after = if size == tall { before } else { laid(&working, &shape)? };
    let (fit, lines) = after.ok_or_else(|| ToolError::internal(format!("{address} has no text laid out"), WHERE))?;
    let mut out = Map::new();
    out.insert("lines".into(), json!(lines.lines));
    out.insert("paragraph_lines".into(), json!(fit.lines));
    out.insert("text_height".into(), pt(fit.needed));
    out.insert("box_height".into(), pt(size));
    out.insert("widest".into(), pt(lines.widest));
    out.insert(
        "insets".into(),
        json!(lines.insets.iter().map(|v| pt(*v)).collect::<Vec<_>>()),
    );
    if let Some(margin) = fit.margin_to_wrap {
        out.insert("margin_to_wrap".into(), pt(margin));
        if fit.near_wrap() {
            out.insert("near_wrap".into(), Value::Bool(true));
        }
    }
    if !fit.broken.is_empty() {
        out.insert("broken_word".into(), broken_json(&fit.broken));
    }
    if height > 0.0 {
        let fits = pt(size).as_f64().is_some_and(|h| h <= height);
        out.insert("fits".into(), Value::Bool(fits));
    }
    Ok(Value::Object(out))
}

/// The width and height an item's text is measured in, in points: its box's, or its path's.
///
/// # Errors
/// As [`form_of`].
fn measured_box(item: &AddShapeItem, field: &str, warnings: &mut Vec<String>) -> Result<(f64, f64), ToolError> {
    match sized(item, field, warnings)? {
        Some(size) => Ok(size),
        None => box_of(item, field).map(|given| (given.w, given.h)),
    }
}

/// A new shape of the item's preset, or its path, on the host's slide, as wide and as tall as `width`, as
/// `ppt_add_shape` makes it (no adjustments, no fill or outline: 0.1 measures in a plain
/// one).
///
/// # Errors
/// A preset that is not one; a host that is not a slide (0.1's words).
fn preset_shape(
    working: &mut Working,
    host: &Host,
    (item, field): (&AddShapeItem, &str),
    width: i64,
    language: &str,
) -> Result<(Found, Transform), ToolError> {
    let plain = AddShapeItem {
        adjustments: None,
        ..item.clone()
    };
    let (form, _) = form_of(&plain, "items", &mut Vec::new())?;
    if !matches!(host.sheet, Sheet::Slide(_)) {
        let way_out = WayOut::names(working.deck().slides().iter().take(50).map(|s| format!("s:{}", s.id)))
            .unwrap_or_else(|| WayOut::one(Value::from("describe")));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "a slide is a Slide, an sldId or 's:<sldId>', not {}",
                repr_str(&host.sheet.to_string())
            ),
            way_out,
        ));
    }
    let id = drawn_id(working, &host.key, &host.part)?;
    let name = default_name(form.name(), id);
    let frame = Transform {
        cx: width,
        cy: width,
        ..Transform::default()
    };
    let shape = NewShape {
        id,
        name: &name,
        frame,
        language,
    };
    let worn = look_of(working, host, (item, field), form.made())?;
    let of_runs = worn.as_ref().map(DeckLook::of_runs).unwrap_or_default();
    let element = form.element(working, host, (&[], &of_runs), &shape)?;
    let tree = working.tree(&host.part)?;
    let root = with_shape_added(tree.root(), element)
        .ok_or_else(|| ToolError::internal(format!("{} has no shape tree", host.part), WHERE))?;
    working.put(&host.part, tree.with_root(Arc::new(root)));
    let found = Found {
        part: host.part.clone(),
        sheet: host.sheet.clone(),
        local: id.to_string(),
    };
    if let Some(look) = worn {
        let wearer = Wearer {
            found: &found,
            size: (frame.cx, frame.cy),
            line: form.made() == Made::Line,
            own: &[],
            of: Wears::Shape,
        };
        look.worn(working, &wearer, ("", &mut Vec::new()))?;
    }
    Ok((found, frame))
}

/// A copy of the shape `like` names beside it, `width` wide (0.1's `duplicate`, then its
/// width set): its font, insets and placeholder measured with.
///
/// # Errors
/// A shape not found (`not_found` at the item's `like`); one that holds no text of its own
/// (not an autoshape or a text box).
fn like_copy(working: &mut Working, like: &str, width: i64, field: &str) -> Result<(Found, Transform), ToolError> {
    // a paragraph, a run or a cell of a shape (`256.2/p0`) names no shape to measure in
    let (head, part_of_one) = like.split_once('/').map_or((like, false), |(head, _)| (head, true));
    let source = resolve_at(working.deck(), head, &format!("{field}.like"))?;
    let shape = source
        .element(working.deck())
        .filter(|e| !part_of_one && local(e) == "sp");
    let element = shape.ok_or_else(|| {
        ToolError::refusal(
            Refusal::InvalidArguments,
            "like is an autoshape or text box (kind 'shape') to measure in",
            WayOut::one(Value::from("preset")),
        )
    })?;
    let inherited = inherited_frame(working.deck(), working.office(), &source.part, &source.local);
    let key = match source.sheet {
        Sheet::Slide(id) => LedgerKey::Slide(id),
        _ => LedgerKey::Part(source.part.clone()),
    };
    let id = drawn_id(working, &key, &source.part)?;
    let copy = copy_as(&element, id).ok_or_else(|| ToolError::internal(format!("{like} has no cNvPr"), WHERE))?;
    let tree = working.tree(&source.part)?;
    let root = with_shape_beside(tree.root(), &source.local, copy)
        .ok_or_else(|| ToolError::internal(format!("{like} is not in its part's shape tree"), WHERE))?;
    working.put(&source.part, tree.with_root(Arc::new(root)));
    let found = Found {
        part: source.part.clone(),
        sheet: source.sheet.clone(),
        local: id.to_string(),
    };
    set_width(working, &found.part, &found.local, width, &inherited)?;
    Ok((found, inherited))
}

/// A new shape id for the scratch edit.
fn drawn_id(working: &mut Working, key: &LedgerKey, part: &str) -> Result<u64, ToolError> {
    working
        .new_shape_ids(key, part, 1)?
        .first()
        .copied()
        .ok_or_else(|| ToolError::internal("the ledger drew no id", WHERE))
}
