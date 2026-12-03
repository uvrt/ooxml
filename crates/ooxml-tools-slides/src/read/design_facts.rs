//! Owns: `ppt_design_facts`'s handler ([`design_facts`]), as pptx-agent 0.1.27's: the slide
//! asked for, each of its measured shapes (`ooxml_slides_layout::measured_items`) as a
//! design-facts leaf with what the reads state of it -- its colours as written and as they
//! resolve, its own outline, preset, placeholder, text and its runs' sizes -- the facts
//! (`ooxml_slides_layout::facts`) of the shapes centred in a region or of all of them, with
//! the slide's content area (or the region) for the empty regions, and the reply in points
//! with its lists capped.
//!
//! Must not: change the deck, or work a fact out (the facts module's).

use crate::args::{DesignFacts, DesignFactsInclude};
use crate::call::DeckCall;
use crate::read::compact::drawn_runs;
use crate::read::describe::slide_content_area;
use crate::read::geometry::{body_of, colour_text, hex, own_line, stated_text};
use crate::read::sheet::{Member, Shape, Sheet};
use ooxml_base::pyfmt::{repr_str, round2};
use ooxml_base::Cancel;
use ooxml_colour::{ColourContext, SourceColour};
use ooxml_drawingml::read::colour::colour_node;
use ooxml_drawingml::resolve::Resolved;
use ooxml_drawingml::source::{Fill, GradientFill};
use ooxml_slides::{Deck, SlideEntry, SlidesError, EMU_PER_POINT};
use ooxml_slides_layout::faces::deck_measure;
use ooxml_slides_layout::facts::{
    self, round_to, AlignLine, Colour, ColourUse, Empty, Facts, Family, Group, Kinds, Leaf, Legend, LineOverText,
    NearMiss, Outline, Panel, TextSize, Tolerances, Use, Vocabulary, ROUNDED,
};
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::{
    measured_items, resolve_slide, Element as Resolution, FillSource, Fitting, ItemKind, Kind, SheetContext,
};
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// `ppt_design_facts` on a deck.
///
/// # Errors
/// A refusal for a slide the deck does not have; an internal error where a part cannot be
/// read.
pub fn design_facts(args: &DesignFacts, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done<Value>, ToolError> {
    let deck = call.deck;
    let entry = slide_at(deck, &args.slide)?;
    let internal = |e: SlidesError| ToolError::internal(e.to_string(), "ppt_design_facts");
    let area = match &args.region {
        Some(r) => {
            let (x, y, w, h) = (emu(r.x), emu(r.y), emu(r.w), emu(r.h));
            (x, y, x + w, y + h)
        }
        None => {
            let (x, y, w, h) = slide_content_area(deck, entry).map_err(internal)?;
            #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
            let frame = (x as f64, y as f64, (x + w) as f64, (y + h) as f64);
            frame
        }
    };
    let mut leaves = leaves(deck, entry, call).map_err(internal)?;
    if args.region.is_some() {
        let (x0, y0, x1, y1) = area;
        leaves.retain(|l| {
            let b = l.item.bounds;
            let (cx, cy) = (((b.0 + b.2) / 2.0), ((b.1 + b.3) / 2.0));
            x0 <= cx && cx <= x1 && y0 <= cy && cy <= y1
        });
    }
    let kinds = kinds(args.include.as_deref());
    let within = emu(args.within.unwrap_or(2.0));
    let found = facts::design_facts(&leaves, area, kinds, Tolerances::new(within));
    let summary = match &found.groups {
        Some((groups, _)) => format!("Design facts of s:{}: {} set(s) of like shapes", entry.id, groups.len()),
        None => format!("Design facts of s:{}", entry.id),
    };
    let mut done = Done::new(summary);
    done.data = Some(reply(entry.id, area, within, found));
    Ok(done)
}

/// Points as EMU, a whole number (0.1's `emu`).
fn emu(points: f64) -> f64 {
    (points * EMU_PER_POINT).round_ties_even()
}

/// The slide `address` names (`s:256`, or the bare `256`), as 0.1's `slide`.
fn slide_at<'d>(deck: &'d Deck, address: &str) -> Result<&'d SlideEntry, ToolError> {
    let text = address.trim();
    let head = text.strip_prefix("s:").unwrap_or(text).trim();
    let wanted = (!head.is_empty() && head.bytes().all(|b| b.is_ascii_digit()))
        .then(|| head.parse::<u64>().ok())
        .flatten();
    if let Some(entry) = wanted.and_then(|w| deck.slides().iter().find(|s| u64::from(s.id) == w)) {
        return Ok(entry);
    }
    let ids: Vec<u32> = deck.slides().iter().map(|s| s.id).collect();
    let mut message = format!("no slide {}", repr_str(address));
    let position = (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse::<usize>().ok())
        .flatten();
    if let Some(id) = position.and_then(|n| n.checked_sub(1)).and_then(|k| ids.get(k)) {
        message = format!(
            "no slide id {text} (a bare number here is an id, s:{text}); slide {text} is s:{id}: write 's:{id}'"
        );
    }
    let options = ids.iter().take(50).map(|id| Value::from(format!("s:{id}"))).collect();
    let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    Err(ToolError::refusal(Refusal::NotFound, message, way_out).at("slide"))
}

fn kinds(include: Option<&[DesignFactsInclude]>) -> Kinds {
    let wanted = |kind: DesignFactsInclude| include.is_none_or(|i| i.is_empty() || i.contains(&kind));
    Kinds {
        palette: wanted(DesignFactsInclude::Palette),
        groups: wanted(DesignFactsInclude::Groups),
        empty: wanted(DesignFactsInclude::Empty),
        alignment: wanted(DesignFactsInclude::Alignment),
        vocabulary: wanted(DesignFactsInclude::Vocabulary),
        text_sizes: wanted(DesignFactsInclude::TextSizes),
        z_order: wanted(DesignFactsInclude::ZOrder),
    }
}

/// The slide's measured shapes, back to front, as leaves.
fn leaves(deck: &Deck, entry: &SlideEntry, call: &DeckCall<'_>) -> Result<Vec<Leaf>, SlidesError> {
    let (Some(slide), Some(context)) = (resolve_slide(deck, entry)?, SheetContext::new(deck, &entry.part)?) else {
        return Ok(Vec::new());
    };
    let measure = deck_measure(deck);
    let fitting = Fitting::new(deck, entry, call.clock(), &measure);
    let items = measured_items(&fitting, &slide, &context);
    let sheet = Sheet::of(deck, &entry.part)?;
    let mut shapes = HashMap::new();
    index(sheet.members(), &mut shapes);
    let prefix = entry.id.to_string();
    let mut out = Vec::new();
    for item in items {
        let Some(shape) = shapes.get(&item.path) else {
            continue;
        };
        let resolved = context.shape(&shape.path);
        out.push(leaf(shape, item, resolved.as_ref(), &context, &prefix));
    }
    Ok(out)
}

/// Every shape of `members` by its path in the shape tree.
fn index<'t>(members: Vec<Member<'t>>, out: &mut HashMap<Vec<usize>, Shape<'t>>) {
    for member in members {
        index(member.members, out);
        out.insert(member.shape.path.clone(), member.shape);
    }
}

fn leaf(
    shape: &Shape<'_>,
    item: ooxml_slides_layout::Item,
    resolved: Option<&Resolution>,
    context: &SheetContext<'_>,
    prefix: &str,
) -> Leaf {
    let colours = context.colours();
    let is_shape = item.kind == ItemKind::Shape;
    let fill = if is_shape {
        fill_colours(resolved, context)
    } else {
        Vec::new()
    };
    let solid = match fill.as_slice() {
        [(true, colour)] => Some(colour.clone()),
        _ => None,
    };
    let mut used: Vec<(Use, Colour)> = fill.into_iter().map(|(_, c)| (Use::Fill, c)).collect();
    let line = own_line(shape).filter(|l| l.visible);
    if matches!(item.kind, ItemKind::Shape | ItemKind::Connector | ItemKind::Picture) {
        if let Some(colour) = line.as_ref().and_then(|l| l.colour) {
            used.push((Use::Line, element_colour(colour, colours)));
        }
    }
    let mut sizes = Vec::new();
    if let Some((resolution, body)) = resolved.filter(|_| is_shape).and_then(|r| body_of(r).map(|b| (r, b))) {
        let scale = body.properties.font_scale;
        for run in drawn_runs(shape, resolution.layer, body)
            .iter()
            .filter(|r| r.weight > 0)
        {
            if let Some(colour) = run.written {
                used.push((Use::Text, element_colour(colour, colours)));
            }
            // 0.1's `effective_size`: two decimals
            sizes.push(round2(run.size.unwrap_or(18.0) * scale));
        }
    }
    let preset = shape.preset().map(str::to_owned);
    let kind = shape.placeholder_type();
    Leaf {
        id: shape
            .local
            .as_ref()
            .map_or_else(String::new, |l| format!("{prefix}.{l}")),
        text: if is_shape {
            shape.text().trim().to_owned()
        } else {
            String::new()
        },
        adjustment: preset
            .as_deref()
            .filter(|p| ROUNDED.contains(p))
            .and_then(|p| first_adjustment(shape, p)),
        preset,
        placeholder: shape.placeholder.is_some(),
        title: shape.placeholder.is_some() && matches!(kind, Some("title" | "ctrTitle")),
        fill: solid,
        colours: used,
        outline: line.map(|l| Outline {
            dash: l.dash.map(str::to_owned),
            width: l.width.is_some_and(|w| w != 0),
            coloured: l.colour.is_some(),
        }),
        sizes,
        item,
    }
}

/// The colours a shape's fill is drawn with, as written (0.1's `effective_fill`): a solid
/// fill's (`true`), or each gradient stop's -- a theme gradient's (an `a:fillRef`'s) with the
/// reference's colour for `phClr`, its stop's transforms after the reference's own.
pub(crate) fn fill_colours(resolved: Option<&Resolution>, context: &SheetContext<'_>) -> Vec<(bool, Colour)> {
    let colours = context.colours();
    let Some(Kind::Shape(look)) = resolved.map(|r| &r.kind) else {
        return Vec::new();
    };
    let Some(paint) = look.fill.as_ref() else {
        return Vec::new();
    };
    let stops = |gradient: &GradientFill, reference: Option<&SourceColour>| {
        gradient
            .stops
            .iter()
            .map(|stop| (false, source_colour(&placed(&stop.colour, reference), None, colours)))
            .collect()
    };
    match (&paint.fill, look.fill_source.as_ref()) {
        (
            Resolved::Solid(drawn),
            Some(
                FillSource::Stated {
                    fill: Fill::Solid(stated),
                    ..
                }
                | FillSource::Reference {
                    colour: Some(stated), ..
                },
            ),
        ) => vec![(true, source_colour(stated, Some(hex(drawn.rgb)), colours))],
        (
            Resolved::Gradient(_),
            Some(FillSource::Stated {
                fill: Fill::Gradient(gradient),
                ..
            }),
        ) => stops(gradient, None),
        (Resolved::Gradient(_), Some(FillSource::Reference { idx, colour, .. })) => match context.style_fill(*idx) {
            Some(Fill::Gradient(gradient)) => stops(gradient, colour.as_ref()),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// `colour`, a theme style's, with `reference` (a style reference's colour) for `phClr`.
fn placed(colour: &SourceColour, reference: Option<&SourceColour>) -> SourceColour {
    match (colour, reference) {
        (SourceColour::Scheme { slot, transforms }, Some(reference)) if slot == "phClr" => {
            let mut out = reference.clone();
            let (SourceColour::Srgb { transforms: own, .. }
            | SourceColour::Scheme { transforms: own, .. }
            | SourceColour::System { transforms: own, .. }) = &mut out;
            own.extend(transforms.iter().cloned());
            out
        }
        _ => colour.clone(),
    }
}

fn source_colour(colour: &SourceColour, drawn: Option<String>, colours: &ColourContext) -> Colour {
    let resolved = || colours.resolve(colour).ok().flatten().map(|r| hex(r.rgb));
    let (slot, raw) = match colour {
        SourceColour::Scheme { slot, .. } => (Some(slot.clone()), format!("scheme {slot}")),
        SourceColour::Srgb { hex, .. } => (None, format!("rgb {hex}")),
        SourceColour::System { value, .. } => (None, format!("system {value}")),
    };
    Colour {
        text: stated_text(colour),
        hex: drawn.or_else(resolved),
        slot,
        raw,
    }
}

/// A colour element as written ([`colour_text`]): an sRGB value upper-cased as a stated
/// fill's is ([`stated_text`]), so that one colour is one entry wherever it is used
/// (decision `stated-hex-upper-case-2026-12-02`).
fn element_colour(colour: &Element, colours: &ColourContext) -> Colour {
    let value = attr(colour, "val").unwrap_or("");
    let source = colour_node(colour);
    let text = match source.as_ref().filter(|_| local(colour) == "srgbClr") {
        Some(srgb) => stated_text(srgb),
        None => colour_text(colour),
    };
    Colour {
        text,
        hex: source
            .and_then(|c| colours.resolve(&c).ok().flatten())
            .map(|r| hex(r.rgb)),
        slot: (local(colour) == "schemeClr").then(|| value.to_owned()),
        raw: format!("{} {value}", local(colour)),
    }
}

/// A preset's first adjust value (0.1's `adjustments[0]`): the shape's own `val`, else the
/// preset's default; `None` for a preset without one.
fn first_adjustment(shape: &Shape<'_>, preset: &str) -> Option<f64> {
    let (name, default) = ooxml_drawingml::presets::preset(preset)?.adjustments.first()?;
    let own = child(shape.element, "spPr")
        .and_then(|p| child(p, "prstGeom"))
        .and_then(|g| child(g, "avLst"))
        .into_iter()
        .flat_map(|list| children(list, "gd"))
        .filter(|gd| attr(gd, "name") == Some(name.as_str()))
        .filter_map(|gd| literal(attr(gd, "fmla").unwrap_or("")))
        .last();
    #[allow(clippy::cast_precision_loss, reason = "an adjust value is far below 2^52")]
    Some(own.map_or(*default, |v| v as f64))
}

/// `val <n>`'s `n`.
fn literal(formula: &str) -> Option<i64> {
    let rest = formula.trim().strip_prefix("val")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let number = rest.trim();
    let digits = number.strip_prefix('-').unwrap_or(number);
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| number.parse().ok())
        .flatten()
}

// -- the reply ----------------------------------------------------------------------------

fn pt(emu: f64) -> Value {
    Value::from(round2(emu / EMU_PER_POINT))
}

fn box_json(rect: Rect) -> Value {
    let (x0, y0, x1, y1) = rect;
    json!({"x": pt(x0), "y": pt(y0), "w": pt(x1 - x0), "h": pt(y1 - y0)})
}

fn strings<T: AsRef<str>>(values: &[T], cap: usize) -> Value {
    Value::Array(values.iter().take(cap).map(|v| Value::from(v.as_ref())).collect())
}

fn counts(values: &[(String, usize)]) -> Value {
    Value::Object(values.iter().map(|(k, n)| (k.clone(), Value::from(*n))).collect())
}

/// The facts in points, lists capped (each with its total), as 0.1's `DesignFacts.to_json`.
fn reply(slide: u32, area: Rect, within: f64, facts: Facts) -> Value {
    let mut out = Map::new();
    out.insert("slide".into(), Value::from(format!("s:{slide}")));
    out.insert("area".into(), box_json(area));
    if let Some((families, non_theme)) = facts.palette {
        out.insert(
            "palette".into(),
            json!({
                "families": families.iter().take(12).map(family_json).collect::<Vec<_>>(),
                "accent_families": families.iter().filter(|f| f.accent).count(),
                "non_theme": non_theme.iter().take(12).map(use_json).collect::<Vec<_>>(),
            }),
        );
    }
    if let Some((groups, legends)) = facts.groups {
        out.insert(
            "groups".into(),
            json!({
                "sets": groups.iter().take(10).map(group_json).collect::<Vec<_>>(),
                "total": groups.len(),
                "legends": legends.iter().take(4).map(legend_json).collect::<Vec<_>>(),
            }),
        );
    }
    if let Some((regions, panels)) = facts.empty {
        out.insert(
            "empty".into(),
            json!({
                "regions": regions.iter().map(empty_json).collect::<Vec<_>>(),
                "panels": panels.iter().take(10).map(panel_json).collect::<Vec<_>>(),
            }),
        );
    }
    if let Some((lines, misses)) = facts.alignment {
        out.insert(
            "alignment".into(),
            json!({
                "lines": lines.iter().take(12).map(line_json).collect::<Vec<_>>(),
                "lines_total": lines.len(),
                "near_misses": misses.iter().take(16).map(miss_json).collect::<Vec<_>>(),
                "near_misses_total": misses.len(),
                "within": pt(within),
            }),
        );
    }
    if let Some(vocabulary) = facts.vocabulary {
        out.insert("vocabulary".into(), vocabulary_json(&vocabulary));
    }
    if let Some(sizes) = facts.text_sizes {
        out.insert("text_sizes".into(), Value::Array(sizes.iter().map(size_json).collect()));
    }
    if let Some(crossings) = facts.z_order {
        out.insert(
            "lines_over_text".into(),
            Value::Array(crossings.iter().take(20).map(crossing_json).collect()),
        );
        if crossings.len() > 20 {
            out.insert("lines_over_text_total".into(), Value::from(crossings.len()));
        }
    }
    Value::Object(out)
}

fn use_json(u: &ColourUse) -> Value {
    let mut out = Map::new();
    out.insert("color".into(), Value::from(u.colour.text.clone()));
    out.insert("hex".into(), u.colour.hex.clone().map_or(Value::Null, Value::from));
    out.insert("count".into(), Value::from(u.count));
    out.insert(
        "uses".into(),
        Value::Object(
            u.uses
                .iter()
                .map(|(k, n)| (k.name().to_owned(), Value::from(*n)))
                .collect(),
        ),
    );
    if u.colour.slot.is_none() {
        out.insert("theme".into(), Value::from(false));
    }
    out.insert("shapes".into(), strings(&u.shapes, 12));
    Value::Object(out)
}

fn family_json(f: &Family) -> Value {
    json!({
        "family": f.name,
        "accent": f.accent,
        "theme": f.theme,
        "count": f.count(),
        "variants": f.variants.iter().map(use_json).collect::<Vec<_>>(),
    })
}

fn legend_json(l: &Legend) -> Value {
    let entries: Vec<Value> = l
        .entries
        .iter()
        .take(12)
        .map(|(swatch, text, colour)| json!({"swatch": swatch, "text": text, "color": colour}))
        .collect();
    json!({
        "shapes": strings(&l.shapes, 16),
        "entries": entries,
        "covers": l.covers,
        "misses": l.misses,
    })
}

fn group_json(g: &Group) -> Value {
    json!({
        "preset": g.preset,
        "count": g.shapes.len(),
        "shapes": strings(&g.shapes, 20),
        "size": {"w": pt(g.size.0), "h": pt(g.size.1)},
        "fills": g.fills,
        "hues": g.hues,
        "accent_hues": g.accent_hues,
        "colour_coded": g.fills.len() > 1,
        "legend": g.legend.as_ref().map_or(Value::Null, legend_json),
    })
}

fn empty_json(e: &Empty) -> Value {
    json!({"box": box_json(e.rect), "share": round_to(e.share, 3)})
}

fn panel_json(p: &Panel) -> Value {
    json!({
        "shape": p.shape,
        "fill": p.fill.text,
        "hex": p.fill.hex,
        "lightness": p.lightness.map(|l| round_to(l, 3)),
        "box": box_json(p.rect),
    })
}

fn line_json(l: &AlignLine) -> Value {
    json!({"edge": l.edge, "at": pt(l.at), "shapes": strings(&l.shapes, 16), "count": l.shapes.len()})
}

fn miss_json(m: &NearMiss) -> Value {
    json!({"edge": m.edge, "shape": m.shape, "other": m.other, "offset": pt(m.offset)})
}

fn vocabulary_json(v: &Vocabulary) -> Value {
    let rounded: Vec<Value> = v
        .rounded
        .iter()
        .map(|(radius, count)| json!({"radius": pt(*radius), "count": count}))
        .collect();
    json!({
        "presets": counts(&v.presets),
        "corners": {"square": v.square, "rounded": rounded},
        "dashes": counts(&v.dashes),
        "connectors": counts(&v.connectors),
    })
}

fn size_json(s: &TextSize) -> Value {
    json!({"size": s.size, "count": s.count, "shapes": strings(&s.shapes, 12)})
}

fn crossing_json(c: &LineOverText) -> Value {
    json!({
        "line": c.line,
        "shape": c.shape,
        "crossing": pt(c.crossing),
        "line_in_front": c.line_z > c.shape_z,
        "line_z": c.line_z,
        "shape_z": c.shape_z,
        "shape_opaque": c.shape_opaque,
    })
}

#[cfg(test)]
mod tests;
