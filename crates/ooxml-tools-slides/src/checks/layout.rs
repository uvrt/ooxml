//! Owns: a slide's shapes as the layout facts weigh them ([`boxes`]: 0.1's `feedback._boxes`,
//! `_sizes_of`, `_explicit_size`, `_fill_of` and `_line_ends`), and a fact as the checks list
//! it ([`fact_json`]).
//!
//! Must not: judge a layout (`ooxml_slides_layout::layout_facts` does).

use crate::read::design_facts::fill_colours;
use crate::read::geometry::own_line;
use crate::read::sheet::{Member, Shape, Sheet};
use ooxml_drawingml::resolve::Resolved;
use ooxml_slides_layout::layout_facts::{BoxKind, LayoutBox, LayoutFact};
use ooxml_slides_layout::resolve::{Element, Kind, ResolvedSlide};
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_slides_layout::text_chain::Source;
use ooxml_slides_layout::{Item, ItemKind, SheetContext};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The presets drawn as a line, not a box.
const LINES: [&str; 10] = [
    "line",
    "straightConnector1",
    "bentConnector2",
    "bentConnector3",
    "bentConnector4",
    "bentConnector5",
    "curvedConnector2",
    "curvedConnector3",
    "curvedConnector4",
    "curvedConnector5",
];

/// A fact as the checks list it: `{"kind", "fact", "fix"}`, one that is so on several alike
/// shapes with `more`, how many others, and no fix: moving one would break what they share.
pub(super) fn fact_json(fact: &LayoutFact) -> Value {
    let mut out = Map::new();
    out.insert("kind".into(), Value::from(fact.kind.name()));
    out.insert("fact".into(), Value::from(fact.text.as_str()));
    if fact.more > 0 {
        out.insert("more".into(), Value::from(fact.more));
    } else {
        out.insert("fix".into(), Value::from(fact.fix_text()));
    }
    Value::Object(out)
}

/// The slide's boxes and its lines' end points, from its measured `items`.
pub(super) fn boxes(
    sheet: &Sheet,
    slide: &ResolvedSlide,
    context: &SheetContext<'_>,
    items: &[Item],
    slide_id: u32,
) -> (Vec<LayoutBox>, Vec<(f64, f64)>) {
    let mut shapes: HashMap<Vec<usize>, (Shape<'_>, Vec<String>)> = HashMap::new();
    index(sheet.members(), &mut Vec::new(), slide_id, &mut shapes);
    let resolved: HashMap<&Vec<usize>, &Element> = slide
        .elements
        .iter()
        .filter(|e| e.layer == ooxml_slides_layout::resolve::Layer::Slide)
        .map(|e| (&e.path, e))
        .collect();
    let mut out = Vec::new();
    let mut ends = Vec::new();
    for item in items {
        let Some((shape, groups)) = shapes.get(&item.path) else {
            continue;
        };
        let preset = match item.kind {
            ItemKind::Shape => shape.preset().map(str::to_owned),
            ItemKind::Picture => Some("picture".to_owned()),
            ItemKind::Table | ItemKind::Frame => Some("graphic_frame".to_owned()),
            ItemKind::Connector => None,
        };
        let line = item.kind == ItemKind::Connector || preset.as_deref().is_some_and(|p| LINES.contains(&p));
        if line {
            if let Some(route) = &item.route {
                if let (Some(first), Some(last)) = (route.first(), route.last()) {
                    ends.push(*first);
                    ends.push(*last);
                }
            }
            continue;
        }
        let (x0, y0, x1, y1) = item.bounds;
        if x1 - x0 <= 0.0 || y1 - y0 <= 0.0 {
            continue;
        }
        let Some(local) = shape.local.as_deref() else {
            continue;
        };
        let element = resolved.get(&item.path).copied();
        let look = match element.map(|e| &e.kind) {
            Some(Kind::Shape(look)) if item.kind == ItemKind::Shape => Some(look),
            _ => None,
        };
        let is_shape = item.kind == ItemKind::Shape;
        let text = if is_shape {
            shape.text().trim().to_owned()
        } else {
            String::new()
        };
        let (filled, fill) = if is_shape {
            fill_of(shape, element, look.map(|l| &**l), context)
        } else {
            (false, None)
        };
        let body = look.and_then(|l| l.text.as_ref());
        out.push(LayoutBox {
            id: format!("{slide_id}.{local}"),
            kind: match item.kind {
                ItemKind::Shape => BoxKind::Shape,
                ItemKind::Picture => BoxKind::Picture,
                _ => BoxKind::Frame,
            },
            bounds: item.bounds,
            sizes: body.filter(|_| !text.is_empty()).and_then(sizes_of),
            explicit_size: body.is_some_and(explicit_size),
            text,
            preset,
            placeholder: shape.placeholder.is_some(),
            turned: shape.turned(),
            filled,
            fill,
            groups: groups.clone(),
        });
    }
    (out, ends)
}

/// Whether a shape is filled or outlined, and its fill as 0.1 names it (a colour, else the
/// fill's kind).
fn fill_of(
    shape: &Shape<'_>,
    element: Option<&Element>,
    look: Option<&ooxml_slides_layout::resolve::ShapeLook>,
    context: &SheetContext<'_>,
) -> (bool, Option<String>) {
    let paint = look
        .and_then(|l| l.fill.as_ref())
        .filter(|p| !matches!(p.fill, Resolved::None));
    let fill = paint.map(|p| match fill_colours(element, context).as_slice() {
        [(true, colour)] => colour.text.clone(),
        _ => kind_name(&p.fill).to_owned(),
    });
    let line = own_line(shape).filter(|l| l.visible);
    let outlined = line.is_some_and(|l| l.width.is_some_and(|w| w != 0) || l.colour.is_some() || l.fade.is_some());
    (paint.is_some() || outlined, fill)
}

/// Every shape of `members` by its path, with the groups it is in (innermost first).
fn index<'t>(
    members: Vec<Member<'t>>,
    groups: &mut Vec<String>,
    slide_id: u32,
    out: &mut HashMap<Vec<usize>, (Shape<'t>, Vec<String>)>,
) {
    for member in members {
        let id = member.shape.local.as_ref().map(|l| format!("{slide_id}.{l}"));
        if let Some(id) = &id {
            groups.insert(0, id.clone());
        }
        index(member.members, groups, slide_id, out);
        if id.is_some() {
            groups.remove(0);
        }
        out.insert(member.shape.path.clone(), (member.shape, groups.clone()));
    }
}

/// A fill's kind, as 0.1 names a fill that is not one colour.
fn kind_name(fill: &Resolved) -> &'static str {
    match fill {
        Resolved::None => "none",
        Resolved::Solid(_) => "solid",
        Resolved::Gradient(_) => "gradient",
        Resolved::Pattern { .. } => "pattern",
        _ => "picture",
    }
}

/// Each paragraph's size, points, the size most of its characters have (`None` for a
/// paragraph without text); `None` where autofit may shrink the text.
fn sizes_of(body: &ResolvedBody) -> Option<Vec<Option<f64>>> {
    if body.properties.auto_fit == "normAutofit" {
        return None;
    }
    let scale = body.properties.font_scale;
    Some(
        body.paragraphs
            .iter()
            .map(|p| {
                let mut counts: Vec<(f64, usize)> = Vec::new();
                for run in &p.runs {
                    let weight = run.text.trim().chars().count();
                    if weight == 0 {
                        continue;
                    }
                    let drawn = ooxml_base::pyfmt::round2(run.properties.font_size.unwrap_or(18.0) * scale);
                    let size = ooxml_base::pyfmt::round(drawn, 1);
                    match counts.iter_mut().find(|(s, _)| *s == size) {
                        Some((_, n)) => *n += weight,
                        None => counts.push((size, weight)),
                    }
                }
                // the first of the most, as Python's max takes it
                let mut best: Option<(f64, usize)> = None;
                for (size, n) in counts {
                    if best.is_none_or(|(_, m)| n > m) {
                        best = Some((size, n));
                    }
                }
                best.map(|(size, _)| size)
            })
            .collect(),
    )
}

/// Whether a run with text states its own size.
fn explicit_size(body: &ResolvedBody) -> bool {
    body.paragraphs
        .iter()
        .flat_map(|p| &p.runs)
        .any(|r| !r.text.trim().is_empty() && r.sources.size == Some(Source::Run))
}
