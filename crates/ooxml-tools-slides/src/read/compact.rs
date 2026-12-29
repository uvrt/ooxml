//! Owns: `ppt_read_slides`'s `compact` rows ([`rows`]), as pptx-agent 0.1.27's
//! `_compact_row`: one row per shape of each sheet asked for, a group before its members,
//! with what the resolver gives (`ooxml_slides_layout::SheetContext`): the frame (its own, else
//! the placeholder's it inherits), the fill drawn, the size most of its text is drawn at (the
//! inherited size times the stored autofit scale) and the colour it is drawn in with the layer
//! that colour comes from (`text_chain::Source`).
//!
//! Must not: change the deck, or resolve a value itself (the resolver's).

use crate::read::outline::{related, ReadError};
use crate::read::sheet::{Frame, Member, Shape, Sheet};
use ooxml_base::pyfmt::round2;
use ooxml_chart::data::{chart_data, is_dot};
use ooxml_drawingml::resolve::Resolved;
use ooxml_fonts::OfficeTables;
use ooxml_slides::{Deck, EMU_PER_POINT};
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_slides_layout::text_chain::{Layer as TextLayer, Source};
use ooxml_slides_layout::{Element as Resolution, Kind, Layer, SheetContext};
use ooxml_xml::view::{attr, child, children, elements, local};
use ooxml_xml::Element;
use serde_json::{json, Value};
use std::sync::Arc;

/// The columns of a row.
pub(crate) const COLUMNS: [&str; 8] = ["id", "kind", "box", "fill", "size", "color", "text", "group"];

/// Words of a text a row shows before it cuts.
const WORDS: usize = 8;

/// A sheet to list: its part and the prefix of its shapes' addresses (`256`, `L2`).
pub(crate) struct Listed {
    /// The part.
    pub part: String,
    /// The address prefix.
    pub prefix: String,
}

/// One row per shape of each of `sheets`, in order; with the placeholder column where
/// `templates` (a read with a layout or master in it).
///
/// # Errors
/// The package's error for a part it cannot read; a chart whose part is missing (0.1's unit
/// error).
pub(crate) fn rows(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    sheets: &[Listed],
    templates: bool,
) -> Result<Vec<Value>, ReadError> {
    let mut out = Vec::new();
    for listed in sheets {
        let sheet = Sheet::of(deck, &listed.part)?;
        let context = SheetContext::new(deck, office, &listed.part)?;
        let mut shapes = Vec::new();
        walk(sheet.members(), None, &mut shapes);
        for (shape, members, group) in shapes {
            let resolved = context.as_ref().and_then(|c| c.shape(&shape.path));
            let mut row = row(deck, &listed.part, &listed.prefix, &shape, members, resolved.as_ref())?;
            row.push(group.map_or(Value::Null, |g| address(&listed.prefix, Some(g))));
            if templates {
                row.push(placeholder_label(&shape));
            }
            out.push(Value::Array(row));
        }
    }
    Ok(out)
}

/// Every shape with its member count (a group's) and its group's local id, a group first.
fn walk<'t>(members: Vec<Member<'t>>, group: Option<String>, out: &mut Vec<(Shape<'t>, usize, Option<String>)>) {
    for member in members {
        let local = member.shape.local.clone();
        let count = member.members.len();
        out.push((member.shape, count, group.clone()));
        walk(member.members, local, out);
    }
}

fn address(prefix: &str, local: Option<String>) -> Value {
    local.map_or(Value::Null, |l| Value::from(format!("{prefix}.{l}")))
}

/// A row's columns up to its text: id, kind, box, fill, size, colour, text.
fn row(
    deck: &Deck,
    part: &str,
    prefix: &str,
    shape: &Shape<'_>,
    members: usize,
    resolved: Option<&Resolution>,
) -> Result<Vec<Value>, ReadError> {
    let (mut kind, mut fill, mut text, mut size, mut colour) =
        (kind_of(shape), Value::Null, None, Value::Null, Value::Null);
    match shape.kind() {
        "sp" => {
            fill = fill_of(shape, resolved);
            text = words(&shape.text());
            if text.is_some() {
                if let Some((resolution, body)) = resolved.and_then(|r| body_of(r).map(|b| (r, b))) {
                    let runs = drawn_runs(shape, resolution.layer, body);
                    size = dominant_size(&runs, body.properties.font_scale);
                    colour = drawn_colour(&runs);
                }
            }
        }
        "grpSp" => text = Some(format!("{members} shapes")),
        "graphicFrame" => {
            let data = child(shape.element, "graphic").and_then(|g| child(g, "graphicData"));
            if let Some(table) = data.and_then(|d| child(d, "tbl")) {
                kind = "table";
                text = Some(table_text(table));
            } else if let Some(chart) = data.and_then(|d| child(d, "chart")) {
                kind = "chart";
                let missing = || ReadError::MissingChart(format!("{prefix}.{}", shape.local.as_deref().unwrap_or("")));
                text = Some(chart_text(deck, part, chart).ok_or_else(missing)?);
            } else if data.and_then(|d| child(d, "relIds")).is_some() {
                kind = "smartart";
            }
        }
        _ => {}
    }
    let frame = shape.bounds(inherited_frame(shape, resolved));
    Ok(vec![
        address(prefix, shape.local.clone()),
        Value::from(kind),
        frame.map_or(Value::Null, |(x, y, w, h)| {
            json!([points(x), points(y), points(w), points(h)])
        }),
        fill,
        size,
        colour,
        text.filter(|t| !t.is_empty()).map_or(Value::Null, Value::from),
    ])
}

/// 0.1's kind: `shape`, `picture`, `connector`, `group` or `graphic_frame`.
fn kind_of(shape: &Shape<'_>) -> &'static str {
    kind_word(shape.kind())
}

/// 0.1's kind of a shape element named `local`: `shape`, `picture`, `connector`, `group` or
/// `graphic_frame`.
pub(crate) fn kind_word(local: &str) -> &'static str {
    match local {
        "sp" => "shape",
        "pic" => "picture",
        "cxnSp" => "connector",
        "grpSp" => "group",
        _ => "graphic_frame",
    }
}

/// EMU as whole points, rounded half to even (Python's `round`).
fn points(emu: i64) -> i64 {
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "a deck's EMU are far below 2^52"
    )]
    let rounded = (emu as f64 / EMU_PER_POINT).round_ties_even() as i64;
    rounded
}

/// The frame a placeholder without one of its own is drawn with: the one along its chain.
fn inherited_frame(shape: &Shape<'_>, resolved: Option<&Resolution>) -> Option<Frame> {
    let resolved = resolved?;
    if shape.placeholder.is_none() || (resolved.chain.layout.is_none() && resolved.chain.master.is_none()) {
        return None;
    }
    let t = &resolved.transform;
    #[allow(clippy::cast_possible_truncation, reason = "a frame's EMU fit an i64")]
    let whole = |v: f64| v.round() as i64;
    Some((
        whole(t.offset_x),
        whole(t.offset_y),
        whole(t.extent_width),
        whole(t.extent_height),
    ))
}

/// The fill drawn: a solid fill's colour, another fill's kind; nothing for none.
fn fill_of(shape: &Shape<'_>, resolved: Option<&Resolution>) -> Value {
    let own = child(shape.element, "spPr");
    if own.is_some_and(|p| child(p, "grpFill").is_some()) {
        return Value::from("group");
    }
    let Some(Kind::Shape(look)) = resolved.map(|r| &r.kind) else {
        return Value::Null;
    };
    match look.fill.as_ref().map(|p| &p.fill) {
        Some(Resolved::Solid(colour)) => Value::from(hex(colour.rgb)),
        Some(Resolved::Gradient(_)) => Value::from("gradient"),
        Some(Resolved::Pattern { .. }) => Value::from("pattern"),
        Some(Resolved::Image(_)) => Value::from("image"),
        Some(Resolved::None) | None => Value::Null,
    }
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn body_of(resolved: &Resolution) -> Option<&ResolvedBody> {
    match &resolved.kind {
        Kind::Shape(look) => look.text.as_ref(),
        _ => None,
    }
}

/// A run as the colour and size columns weigh it.
pub(crate) struct Drawn<'e> {
    /// Its text.
    pub text: &'e str,
    /// Its paragraph in its body, from 0.
    pub paragraph: usize,
    /// Its Latin face and its symbol face (`a:sym`), where it has them.
    pub latin: Option<&'e str>,
    pub symbol: Option<&'e str>,
    /// Its characters but surrounding white space.
    pub weight: usize,
    /// Whether it has any text at all.
    pub has_text: bool,
    /// Its size, points, where stated along the way.
    pub size: Option<f64>,
    /// Whether it is drawn bold.
    pub bold: bool,
    /// Whether it is drawn italic.
    pub italic: bool,
    /// Its colour as `#RRGGBB` and where it comes from; `None` where not one solid colour.
    pub colour: Option<(String, String)>,
    /// The colour its own properties write for it (a solid fill's), where they do.
    pub written: Option<&'e Element>,
}

/// The runs of `body` (fields and line breaks among them) with their XML, each weighed;
/// `shape` is on a sheet of `sheet` (a slide, or a layout or master read as one).
pub(crate) fn drawn_runs<'e>(shape: &Shape<'e>, sheet: Layer, body: &'e ResolvedBody) -> Vec<Drawn<'e>> {
    body_runs(child(shape.element, "txBody"), sheet, body)
}

/// [`drawn_runs`] of a text body `stated` (a shape's, a table cell's) resolved as `body`.
pub(crate) fn body_runs<'e>(stated: Option<&'e Element>, sheet: Layer, body: &'e ResolvedBody) -> Vec<Drawn<'e>> {
    let xml: Vec<&Element> = stated.into_iter().flat_map(|b| children(b, "p")).collect();
    let mut out = Vec::new();
    for (index, paragraph) in body.paragraphs.iter().enumerate() {
        let elements_of: Vec<&Element> = xml
            .get(index)
            .map(|p| elements(p).filter(|e| matches!(local(e), "r" | "fld" | "br")).collect())
            .unwrap_or_default();
        for (k, run) in paragraph.runs.iter().enumerate() {
            let xml = elements_of.get(k);
            let own = xml.and_then(|r| child(r, "rPr"));
            // a line break is a run of the resolver's, not of 0.1's
            let is_break = xml.is_some_and(|r| local(r) == "br");
            let weight = run.text.trim().chars().count();
            let colour = run_colour(own, run, sheet);
            let written = own
                .and_then(|o| {
                    elements(o).find(|e| {
                        matches!(
                            local(e),
                            "solidFill" | "gradFill" | "pattFill" | "blipFill" | "grpFill" | "noFill"
                        )
                    })
                })
                .filter(|f| local(f) == "solidFill")
                .and_then(|f| {
                    elements(f).find(|e| {
                        matches!(
                            local(e),
                            "srgbClr" | "schemeClr" | "sysClr" | "prstClr" | "hslClr" | "scrgbClr"
                        )
                    })
                });
            out.push(Drawn {
                text: &run.text,
                paragraph: index,
                latin: run.properties.font_family.as_deref(),
                symbol: run.properties.font_family_sym.as_deref().filter(|f| !f.is_empty()),
                weight,
                has_text: !is_break && !run.text.is_empty(),
                size: run.properties.font_size,
                bold: run.properties.bold,
                italic: run.properties.italic,
                colour,
                written,
            });
        }
    }
    out
}

/// A run's colour and its source, as 0.1's `color_origin` names it: a layer by the part its
/// properties are in, so a layout's or master's own list style, read as a slide, is
/// `layout` or `master` (0.1's `layer_of`).
fn run_colour(
    own: Option<&Element>,
    run: &ooxml_slides_layout::text::ResolvedRun,
    sheet: Layer,
) -> Option<(String, String)> {
    // a fill that is not one colour, nearest along the chain: no colour (the run's own
    // a:grpFill too, which the resolver does not read)
    if run.sources.other_fill.is_some() {
        return None;
    }
    if let Some(own) = own {
        let fill = elements(own).find(|e| {
            matches!(
                local(e),
                "solidFill" | "gradFill" | "pattFill" | "blipFill" | "grpFill" | "noFill"
            )
        });
        match fill {
            Some(f) if local(f) != "solidFill" => return None,
            None if child(own, "hlinkClick").is_some() => {
                let colour = run.properties.colour.as_ref()?;
                return Some((colour.hex.to_uppercase(), "hyperlink".into()));
            }
            _ => {}
        }
    }
    match (&run.properties.colour, run.sources.colour) {
        (Some(colour), Some(source)) => Some((colour.hex.to_uppercase(), on_sheet(source, sheet).source_name())),
        (Some(colour), None) => Some((colour.hex.to_uppercase(), Source::Run.source_name())),
        (None, _) => Some(("#000000".into(), "default".into())),
    }
}

/// `source` named by the part it is in: the own list style of a shape on a layout or a
/// master is that part's layer.
fn on_sheet(source: Source, sheet: Layer) -> Source {
    match (source, sheet) {
        (Source::Layer(TextLayer::ListStyle, level), Layer::Layout) => Source::Layer(TextLayer::Layout, level),
        (Source::Layer(TextLayer::ListStyle, level), Layer::Master) => Source::Layer(TextLayer::Master, level),
        _ => source,
    }
}

/// The size most of the text's characters are drawn at (the first of those tied): the
/// stated size, else 18 pt, times `scale`, two decimals.
fn dominant_size(runs: &[Drawn<'_>], scale: f64) -> Value {
    let mut weights: Vec<(f64, usize)> = Vec::new();
    for run in runs.iter().filter(|r| r.weight > 0) {
        let size = round2(run.size.unwrap_or(18.0) * scale);
        match weights.iter_mut().find(|(s, _)| *s == size) {
            Some((_, w)) => *w += run.weight,
            None => weights.push((size, run.weight)),
        }
    }
    let Some(best) = weights.iter().map(|(_, w)| *w).max() else {
        return Value::Null;
    };
    let size = weights.iter().find(|(_, w)| *w == best).map_or(0.0, |(s, _)| *s);
    number(size)
}

/// A size as 0.1 writes it: whole where whole.
pub(crate) fn number(size: f64) -> Value {
    if size.fract() == 0.0 && size.abs() < 1e15 {
        #[allow(clippy::cast_possible_truncation, reason = "checked whole and small")]
        return Value::from(size as i64);
    }
    Value::from(size)
}

/// The colour the text is drawn in with where most of it comes from; `mixed` for more
/// than one colour.
fn drawn_colour(runs: &[Drawn<'_>]) -> Value {
    match drawn_colour_and_source(runs) {
        None => Value::Null,
        Some((hex, Some(source))) => Value::from(format!("{hex} {source}")),
        Some((hex, None)) => Value::from(hex),
    }
}

/// The colour the text is drawn in and where most of it comes from (0.1's `_drawn_color`):
/// `("mixed", None)` for more than one colour, `None` for none.
pub(crate) fn drawn_colour_and_source(runs: &[Drawn<'_>]) -> Option<(String, Option<String>)> {
    let mut colours: Vec<(String, Vec<(String, usize)>)> = Vec::new();
    for run in runs.iter().filter(|r| r.weight > 0) {
        let Some((hex, source)) = &run.colour else {
            continue;
        };
        if !colours.iter().any(|(h, _)| h == hex) {
            colours.push((hex.clone(), Vec::new()));
        }
        let Some((_, sources)) = colours.iter_mut().find(|(h, _)| h == hex) else {
            continue;
        };
        match sources.iter_mut().find(|(s, _)| s == source) {
            Some((_, w)) => *w += run.weight,
            None => sources.push((source.clone(), run.weight)),
        }
    }
    match colours.as_slice() {
        [] => None,
        [(hex, sources)] => {
            let best = sources.iter().map(|(_, w)| *w).max().unwrap_or(0);
            let source = sources.iter().find(|(_, w)| *w == best).map(|(s, _)| s.clone());
            Some((hex.clone(), source))
        }
        _ => Some(("mixed".into(), None)),
    }
}

/// The first words of a text, and how many it has when they are not all; `None` for none.
fn words(text: &str) -> Option<String> {
    let all: Vec<&str> = text.split_whitespace().collect();
    if all.len() <= WORDS {
        return Some(all.join(" "));
    }
    let shown: Vec<&str> = all.iter().take(WORDS).copied().collect();
    Some(format!("{}… ({} words)", shown.join(" "), all.len()))
}

/// `3×4: first cell's words`.
fn table_text(table: &Element) -> String {
    let rows: Vec<&Element> = children(table, "tr").collect();
    let columns = child(table, "tblGrid").map_or(0, |g| children(g, "gridCol").count());
    let first = rows
        .first()
        .and_then(|r| children(r, "tc").next())
        .and_then(|c| child(c, "txBody"))
        .map(body_text)
        .unwrap_or_default();
    format!("{}×{}: {}", rows.len(), columns, words(&first).unwrap_or_default())
}

/// A text body's text: paragraphs joined by `\n`, a line break `\v`.
pub(crate) fn body_text(body: &Element) -> String {
    children(body, "p")
        .map(ooxml_drawingml::read::text::paragraph_text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `bar, 2 series`: the first plot's type (`dot` for a dot chart) and the series count;
/// `None` where the chart's part is missing.
fn chart_text(deck: &Deck, part: &str, chart: &Element) -> Option<String> {
    let id = chart.attribute(Some(crate::read::outline::REL), "id");
    let tree = related(deck.package(), part, id).and_then(|p| deck.package().tree(&p).ok().flatten())?;
    let root = tree.root();
    let Ok(data) = chart_data(root) else {
        return Some("chart, 0 series".into());
    };
    let kind = if is_dot(root) {
        if ooxml_chart::dots::lies(root) {
            "horizontal dot".to_owned()
        } else {
            "dot".to_owned()
        }
    } else {
        data.types.first().cloned().unwrap_or_else(|| "chart".into())
    };
    Some(format!("{kind}, {} series", data.series.len()))
}

/// A layout's or master's placeholder as the row labels it: `title`, `content 1`.
fn placeholder_label(shape: &Shape<'_>) -> Value {
    let Some(ph) = shape.placeholder else {
        return Value::Null;
    };
    let kind = attr(ph, "type").unwrap_or("content");
    match attr(ph, "idx") {
        Some(idx) => Value::from(format!("{kind} {idx}")),
        None => Value::from(kind),
    }
}

#[cfg(test)]
mod tests;
