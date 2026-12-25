//! Owns: a top-level shape's values as `ppt_compare_slides` compares them (pptx-agent
//! 0.1.27's `compare.measure`): its box (points, two decimals; a placeholder's `from` the
//! slide or its layout), its text's size per paragraph level (the size most of the level's
//! characters are drawn at, the autofit scale applied), colour and face (the most
//! characters'), its text's layout (per level: alignment, line spacing, space before and
//! after, bullet, each the level's first paragraph with text's or `mixed`; the frame's
//! anchor, insets, autofit and direction), its fill, its outline's colour and width, its shadow and soft edge; a
//! table's rows, columns, cells' insets and borders ([`table_values`]); with what a fix
//! writes for each.
//!
//! Must not: compare (`ooxml_slides::compare`) or change the deck.

use crate::checks::overrides_of;
use crate::read::compact::{drawn_runs, Drawn};
use crate::read::effects::shadow_json;
use crate::read::geometry::{anchor_name, autofit_name, body_of, colour_text, hex, own_line, stated_text};
use crate::read::sheet::Shape;
use ooxml_base::pyfmt::{general, round, round2};
use ooxml_colour::SourceColour;
use ooxml_drawingml::drawable::Bullet;
use ooxml_drawingml::read::colour::colour_node;
use ooxml_drawingml::resolve::{Resolved, ResolvedEffects, ResolvedOutline};
use ooxml_drawingml::source::Fill;
use ooxml_drawingml::text::Spacing;
use ooxml_slides::compare::{
    number, Measure, Measured, Paragraph, Shape as Compared, TableRows, PARAGRAPH, PROPERTIES,
};
use ooxml_slides::matching::SlideShape;
use ooxml_slides::table::{cell, column_widths, flags, regions, row_heights, rows, table_of};
use ooxml_slides::EMU_PER_POINT;
use ooxml_slides_layout::text::{ResolvedBody, ResolvedParagraph};
use ooxml_slides_layout::text_chain::{Layer, Source};
use ooxml_slides_layout::{FillSource, Kind, Paint, SheetContext, TableCellLook, TableLook};
use ooxml_xml::view::{attr, child};
use ooxml_xml::Element;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The values of `shape` (on the slide `slide`), read as `read`, in `context`; `text_heights`
/// the height each row of the slide's tables needs for its text, by the table's path.
pub(crate) fn measure(
    slide: u32,
    shape: &Shape<'_>,
    read: &SlideShape,
    context: Option<&SheetContext<'_>>,
    text_heights: &dyn Fn() -> Vec<(Vec<usize>, Vec<i64>)>,
) -> Compared {
    let address = format!("{slide}.{}", read.local.as_deref().unwrap_or_default());
    let mut out = Compared {
        address,
        name: read.name.clone(),
        values: BTreeMap::new(),
        paragraphs: Vec::new(),
        overrides: Vec::new(),
        table: None,
    };
    let placeholder = shape.placeholder.is_some();
    if let Some(bounds) = read.bounds {
        let source = placeholder.then(|| if shape.xfrm().is_some() { "slide" } else { "layout" });
        let (x, y, w, h) = bounds;
        #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
        let frame = [("x", x), ("y", y), ("w", w), ("h", h)].map(|(n, e)| (n, e as f64));
        for (name, emu) in frame {
            if !(read.kind == "table" && name == "h") {
                set(
                    &mut out,
                    name,
                    0,
                    Measured {
                        source,
                        ..Measured::of(Measure::Number(points(emu)))
                    },
                );
            }
        }
    }
    let resolved = context.and_then(|c| Some((c, c.shape(&shape.path)?)));
    if let Some(table) = table_of(shape.element) {
        let look = resolved.as_ref().and_then(|(_, r)| match &r.kind {
            Kind::Table(look) => Some(&**look),
            _ => None,
        });
        let needed = text_heights().into_iter().find(|(path, _)| *path == shape.path);
        table_values(&mut out, table, look, needed.map(|(_, rows)| rows));
    }
    if read.kind == "shape" {
        if let Some((context, resolved)) = &resolved {
            if let Some(body) = body_of(resolved) {
                text_values(&mut out, shape, (resolved.layer, body), placeholder);
            }
            if let Kind::Shape(look) = &resolved.kind {
                if let Some(fill) = fill(look.fill_source.as_ref(), context) {
                    set(&mut out, "fill", 0, fill);
                }
            }
        }
    }
    if matches!(read.kind, "shape" | "connector" | "picture") {
        if let Some(line) = own_line(shape) {
            let colours = resolved.as_ref().map(|(c, _)| c.colours());
            if !line.visible {
                set(&mut out, "line", 0, text("none", Some("none")));
            } else if let Some(colour) = line.colour {
                let drawn = colour_node(colour).and_then(|c| colours?.resolve(&c).ok().flatten());
                if let Some(drawn) = drawn {
                    set(&mut out, "line", 0, text(&hex(drawn.rgb), Some(&colour_text(colour))));
                }
            } else if let Some(fade) = &line.fade {
                set(&mut out, "line", 0, text(fade, Some(fade)));
            }
            #[allow(clippy::cast_precision_loss, reason = "a line's EMU are far below 2^52")]
            let width = line.width.filter(|_| line.visible).map(|w| points(w as f64));
            if let Some(width) = width {
                set(&mut out, "line_width", 0, Measured::of(Measure::Number(width)));
            }
        }
        if let Some((_, resolved)) = &resolved {
            let effects = resolved.effects.as_ref();
            set(&mut out, "shadow", 0, shadow(shape, effects));
            let radius = effects.and_then(|e| e.soft_edge).unwrap_or(0.0);
            set(&mut out, "soft_edge", 0, Measured::of(Measure::Number(points(radius))));
        }
    }
    out
}

/// The shadow as drawn, `none` or its colour, blur, distance and angle in one text; its fix
/// the `shadow` that writes it.
fn shadow(shape: &Shape<'_>, effects: Option<&ResolvedEffects>) -> Measured {
    let Some(drawn) = effects.and_then(|e| e.outer_shadow.as_ref()) else {
        return text("none", Some("none"));
    };
    let fix = shadow_json(shape, drawn);
    let said = |name: &str| {
        fix.get(name)
            .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
    };
    let parts: Vec<String> = ["blur", "distance", "angle"]
        .iter()
        .filter_map(|name| Some(format!("{name} {}", said(name)?)))
        .collect();
    let colour = hex(drawn.colour.rgb);
    let opacity = general(drawn.colour.alpha * 100.0, 4);
    Measured {
        fix: Some(Value::Object(fix.clone())),
        ..Measured::of(Measure::Text(format!("{colour} {opacity}% {}", parts.join(" "))))
    }
}

fn set(shape: &mut Compared, name: &str, level: i64, value: Measured) {
    if let Some(index) = PROPERTIES.iter().position(|p| *p == name) {
        shape.values.insert((index, level), value);
    }
}

fn text(value: &str, fix: Option<&str>) -> Measured {
    Measured {
        fix: fix.map(Value::from),
        ..Measured::of(Measure::Text(value.to_owned()))
    }
}

/// EMU as points, two decimals.
fn points(emu: f64) -> f64 {
    round2(emu / EMU_PER_POINT)
}

/// The part a text property is stated in: `slide` for the shape's own, else the layout's,
/// the master's, or `default`.
fn sheet_of(source: Option<Source>) -> &'static str {
    match source {
        Some(
            Source::Run | Source::Paragraph | Source::Layer(Layer::ListStyle | Layer::FontRef | Layer::TableStyle, _),
        ) => "slide",
        Some(Source::Layer(Layer::Layout, _)) => "layout",
        Some(Source::Layer(Layer::Master | Layer::MasterText(_), _)) => "master",
        _ => "default",
    }
}

/// Weights by value, in the order met.
type Weights<T> = Vec<(T, usize)>;

fn weigh<T: PartialEq>(weights: &mut Weights<T>, value: T, weight: usize) {
    match weights.iter_mut().find(|(v, _)| *v == value) {
        Some((_, w)) => *w += weight,
        None => weights.push((value, weight)),
    }
}

/// The value with the most weight, the first met of those tied.
fn dominant<T>(weights: &Weights<T>) -> Option<&T> {
    let best = weights.iter().map(|(_, w)| *w).max()?;
    weights.iter().find(|(_, w)| *w == best).map(|(v, _)| v)
}

/// The text's size per level, colour, face and layout.
fn text_values(
    out: &mut Compared,
    shape: &Shape<'_>,
    (layer, body): (ooxml_slides_layout::Layer, &ResolvedBody),
    placeholder: bool,
) {
    let drawn = drawn_runs(shape, layer, body);
    let mut drawn = drawn.iter();
    let scale = body.properties.font_scale;
    let mut sizes: BTreeMap<i64, Weights<f64>> = BTreeMap::new();
    let mut size_source: Vec<((i64, f64), &'static str)> = Vec::new();
    let (mut colours, mut faces): (Weights<String>, Weights<String>) = (Vec::new(), Vec::new());
    let mut colour_fix: Vec<(String, String, &'static str)> = Vec::new();
    for paragraph in &body.paragraphs {
        let level = paragraph.properties.level;
        for run in &paragraph.runs {
            let Some(Drawn { weight, colour, .. }) = drawn.next() else {
                continue;
            };
            if *weight == 0 {
                continue;
            }
            let size = round2(run.properties.font_size.unwrap_or(18.0) * scale);
            weigh(sizes.entry(level).or_default(), size, *weight);
            if placeholder && !size_source.iter().any(|(k, _)| *k == (level, size)) {
                size_source.push(((level, size), sheet_of(run.sources.size)));
            }
            if let Some((key, source)) = colour {
                weigh(&mut colours, key.clone(), *weight);
                if !colour_fix.iter().any(|(k, ..)| k == key) {
                    let fix = if source == "hyperlink" {
                        "hlink".to_owned()
                    } else {
                        run.stated_colour.as_ref().map_or_else(|| key.clone(), stated_text)
                    };
                    colour_fix.push((key.clone(), fix, sheet_of(run.sources.colour)));
                }
            }
            if let Some(face) = &run.properties.font_family {
                weigh(&mut faces, face.clone(), *weight);
            }
        }
    }
    for (level, weights) in &sizes {
        if let Some(size) = dominant(weights) {
            let source = size_source.iter().find(|(k, _)| *k == (*level, *size)).map(|(_, s)| *s);
            set(
                out,
                "size",
                *level,
                Measured {
                    source,
                    ..Measured::of(Measure::Number(*size))
                },
            );
        }
    }
    out.paragraphs = body
        .paragraphs
        .iter()
        .map(|p| Paragraph {
            level: p.properties.level,
            text: has_text(p),
            template_size: p.template_size,
        })
        .collect();
    if placeholder {
        out.overrides = overrides_of(body).keys().map(|(level, _)| *level).collect();
    }
    if !sizes.is_empty() {
        layout_values(out, body);
    }
    if let Some(key) = dominant(&colours) {
        if let Some((_, fix, source)) = colour_fix.iter().find(|(k, ..)| k == key) {
            let value = Measured {
                source: placeholder.then_some(*source),
                fix: Some(Value::from(fix.as_str())),
                ..Measured::of(Measure::Text(key.clone()))
            };
            set(out, "color", 0, value);
        }
    }
    if let Some(face) = dominant(&faces) {
        set(out, "font", 0, Measured::of(Measure::Text(face.clone())));
    }
}

fn has_text(paragraph: &ResolvedParagraph) -> bool {
    paragraph.runs.iter().any(|r| !r.text.trim().is_empty())
}

/// The text's layout as drawn: per level the first paragraph with text's, `mixed` where
/// another of the level differs; and the frame's.
fn layout_values(out: &mut Compared, body: &ResolvedBody) {
    let mut levels: BTreeMap<i64, Vec<Layout>> = BTreeMap::new();
    for paragraph in body.paragraphs.iter().filter(|p| has_text(p)) {
        levels
            .entry(paragraph.properties.level.clamp(0, 8))
            .or_default()
            .push(paragraph_layout(paragraph));
    }
    for (level, seen) in &levels {
        for (index, name) in PARAGRAPH.iter().enumerate() {
            let Some(first) = seen.first().and_then(|s| s.get(index)) else {
                continue;
            };
            let mixed = seen.iter().any(|s| s.get(index).map(|v| &v.0) != Some(&first.0));
            let value = if mixed {
                Measured::of(Measure::Text("mixed".into()))
            } else {
                Measured {
                    fix: first.1.clone(),
                    ..Measured::of(measure_of(&first.0))
                }
            };
            set(out, name, *level, value);
        }
    }
    let p = &body.properties;
    let anchor = anchor_name(&p.anchor);
    let fix = matches!(anchor, "top" | "middle" | "bottom").then(|| json!({"anchor": anchor}));
    set(
        out,
        "anchor",
        0,
        Measured {
            fix,
            ..text(anchor, None)
        },
    );
    let insets = [p.margin_left, p.margin_top, p.margin_right, p.margin_bottom].map(points);
    set(out, "insets", 0, Measured::of(Measure::Series(insets.to_vec())));
    let autofit = autofit_name(&p.auto_fit);
    set(
        out,
        "autofit",
        0,
        Measured {
            fix: Some(json!({"autofit": autofit})),
            ..text(autofit, None)
        },
    );
    set(out, "direction", 0, text(&p.vert, None));
}

fn measure_of(value: &Value) -> Measure {
    match value.as_f64() {
        Some(n) => Measure::Number(n),
        None => Measure::Text(value.as_str().unwrap_or_default().to_owned()),
    }
}

/// A paragraph's [`PARAGRAPH`] values, each with what a fix writes for it.
type Layout = [(Value, Option<Value>); 5];

/// A paragraph's [`PARAGRAPH`] values, each with the `ppt_format_text` keys that give it.
fn paragraph_layout(paragraph: &ResolvedParagraph) -> Layout {
    let p = &paragraph.properties;
    let align = match p.alignment.as_deref().unwrap_or("l") {
        "l" => "left",
        "ctr" => "center",
        "r" => "right",
        "just" => "justify",
        "dist" => "distributed",
        "justLow" => "justify_low",
        "thaiDist" => "thai_distributed",
        other => other,
    };
    let align_fix = matches!(align, "left" | "center" | "right" | "justify").then(|| json!({"align": align}));
    let line = match &p.line_spacing {
        Some(Spacing::Points(v)) => (Value::from(format!("{}pt", number(v / 100.0))), None),
        Some(Spacing::Percent(v)) => {
            let multiple = number(round(v / 100_000.0, 2));
            let fix = (0.1..=10.0)
                .contains(&multiple.as_f64().unwrap_or_default())
                .then(|| json!({"line_spacing": multiple}));
            (multiple, fix)
        }
        None => (Value::from(1), Some(json!({"line_spacing": 1}))),
    };
    let space = |name: &str, stated: Option<&Spacing>| match stated {
        Some(Spacing::Percent(v)) => (
            Value::from(format!("{}%", number(round(v / 100_000.0 * 100.0, 2)))),
            None,
        ),
        other => {
            let hundredths = match other {
                Some(Spacing::Points(v)) => *v,
                _ => 0.0,
            };
            let at = number(points((hundredths / 100.0 * EMU_PER_POINT).round_ties_even()));
            let fix = (at.as_f64().unwrap_or_default() <= 1000.0).then(|| json!({ name: at }));
            (at, fix)
        }
    };
    let bullet = match (&p.bullet, &paragraph.picture_bullet) {
        (_, Some(_)) => (Value::from("picture"), None),
        (None | Some(Bullet::None), None) => (Value::from("none"), Some(json!({"bullet": "none"}))),
        (Some(Bullet::Char(c)), None) => (
            Value::from(format!("char {c}")),
            (c == "\u{2022}").then(|| json!({"bullet": "bullet"})),
        ),
        (Some(Bullet::AutoNumber { scheme, .. }), None) => (
            Value::from(format!("autonum {scheme}")),
            (scheme == "arabicPeriod").then(|| json!({"bullet": "number"})),
        ),
        (Some(Bullet::Picture { .. }), None) => (Value::from("picture"), None),
    };
    let (before, after) = &paragraph.stated_spacing;
    [
        (Value::from(align), align_fix),
        line,
        space("space_before", before.as_ref()),
        space("space_after", after.as_ref()),
        bullet,
    ]
}

/// The fill as drawn (0.1's `effective_fill`): a solid one's colour (its fix the colour as
/// written), `default` where nothing states one, else its kind (`none`, `gradient`...).
fn fill(source: Option<&FillSource>, context: &SheetContext<'_>) -> Option<Measured> {
    let solid = |colour: Option<&SourceColour>| match colour {
        None => Some(text("solid", None)),
        Some(colour) => {
            let drawn = context.colours().resolve(colour).ok().flatten()?;
            Some(text(&hex(drawn.rgb), Some(&stated_text(colour))))
        }
    };
    let kind = |fill: &Fill| match fill {
        Fill::Solid(colour) => solid(Some(colour)),
        Fill::None => Some(text("none", Some("none"))),
        Fill::Gradient(_) => Some(text("gradient", None)),
        Fill::Image(_) => Some(text("image", None)),
        Fill::Pattern(_) => Some(text("pattern", None)),
        Fill::Group => Some(text("group", None)),
    };
    match source {
        None => Some(text("default", Some("inherit"))),
        Some(FillSource::Stated { fill, .. }) => kind(fill),
        Some(FillSource::Reference { idx: 0, .. }) => Some(text("none", Some("none"))),
        Some(FillSource::Reference { idx, colour, .. }) => match context.style_fill(*idx) {
            None | Some(Fill::Solid(_)) => solid(colour.as_ref()),
            Some(other) => kind(other),
        },
    }
}

/// A table's values (0.1's `_table_values`): with the Header Row flag on, its header row's
/// drawn height, fill and text size; its body rows' height (the height most of them are
/// drawn at, the least of those tied) with their count; its columns' widths; its cells'
/// insets and borders (the most common of each). A row is drawn at its stored height, or at
/// what its text needs (`needed`) where that is more.
fn table_values(out: &mut Compared, table: &Element, look: Option<&TableLook>, needed: Option<Vec<i64>>) {
    let stored = row_heights(table);
    let heights: Vec<i64> = match needed {
        Some(needed) if needed.len() == stored.len() => stored.iter().zip(needed).map(|(s, n)| (*s).max(n)).collect(),
        _ => stored,
    };
    let header = flags(table).on("first_row") && heights.len() > 1;
    out.table = Some(TableRows {
        rows: rows(table).count(),
        header,
    });
    if let (true, Some(first)) = (header, heights.first()) {
        let height = Measured {
            fix: Some(number(exact(emu(*first)))),
            ..Measured::of(Measure::Number(points(emu(*first))))
        };
        set(out, "header_h", 0, height);
        if let Some(fill) = look.and_then(header_fill) {
            set(out, "header_fill", 0, text(&fill, Some(&fill)));
        }
        if let Some(size) = look.and_then(header_size) {
            set(out, "header_size", 0, Measured::of(Measure::Number(size)));
        }
    }
    let body: Vec<(f64, i64)> = heights
        .iter()
        .skip(usize::from(header))
        .map(|h| (points(emu(*h)), *h))
        .collect();
    let mut counts: Weights<f64> = Vec::new();
    for (at, _) in &body {
        weigh(&mut counts, *at, 1);
    }
    let most = counts.iter().map(|(_, n)| *n).max();
    let typical = counts
        .iter()
        .filter(|(_, n)| Some(*n) == most)
        .map(|(v, _)| *v)
        .min_by(f64::total_cmp);
    if let Some((typical, height)) = typical.and_then(|t| body.iter().find(|(at, _)| *at == t)) {
        let row = Measured {
            fix: Some(number(exact(emu(*height)))),
            rows: Some(body.len()),
            ..Measured::of(Measure::Number(*typical))
        };
        set(out, "row_h", 0, row);
    }
    let widths = column_widths(table);
    let value = Measure::Series(widths.iter().map(|w| points(emu(*w))).collect());
    let fix = widths.iter().map(|w| number(exact(emu(*w)))).collect();
    set(
        out,
        "widths",
        0,
        Measured {
            fix: Some(fix),
            ..Measured::of(value)
        },
    );
    if let Some(sides) = cell_insets(table, widths.len()) {
        set(out, "insets", 0, Measured::of(Measure::Series(sides)));
    }
    if let Some(borders) = look.and_then(borders) {
        set(out, "borders", 0, Measured::of(Measure::Text(borders)));
    }
}

/// EMU as a float.
#[allow(clippy::cast_precision_loss, reason = "a table's EMU are far below 2^52")]
fn emu(value: i64) -> f64 {
    value as f64
}

/// The text size most of the header row's characters are drawn at (its cells' own, a
/// merged-over cell left out).
fn header_size(look: &TableLook) -> Option<f64> {
    let mut sizes: Weights<f64> = Vec::new();
    for cell in look.rows.first()?.cells.iter().filter(|c| !spanned(c)) {
        for paragraph in cell.text.iter().flat_map(|t| &t.paragraphs) {
            for run in &paragraph.runs {
                let weight = run.text.trim().chars().count();
                if weight > 0 {
                    weigh(&mut sizes, run.properties.font_size.unwrap_or(18.0), weight);
                }
            }
        }
    }
    dominant(&sizes).copied()
}

/// The insets (left, top, right, bottom, points) most of the table's cells have, a cell a
/// merge covers left out: each its `a:tcPr` margins, else PowerPoint's defaults.
fn cell_insets(table: &Element, columns: usize) -> Option<Vec<f64>> {
    let mut insets: Weights<Vec<f64>> = Vec::new();
    let merged = regions(table);
    let grid = (0..rows(table).count()).flat_map(|row| (0..columns).map(move |column| (row, column)));
    for (row, column) in grid {
        let covered = merged
            .iter()
            .any(|r| r.contains(row, column) && (r.top, r.left) != (row, column));
        if covered {
            continue;
        }
        let properties = cell(table, row, column).and_then(|c| child(c, "tcPr"));
        let side = |name: &str, default: i64| {
            let stated = properties
                .and_then(|p| attr(p, name))
                .and_then(|v| v.parse::<i64>().ok());
            points(emu(stated.unwrap_or(default)))
        };
        let sides = vec![
            side("marL", 91_440),
            side("marT", 45_720),
            side("marR", 91_440),
            side("marB", 45_720),
        ];
        weigh(&mut insets, sides, 1);
    }
    dominant(&insets).cloned()
}

/// EMU as points to four decimals: a fix's length, which gives back the EMU it came from.
fn exact(emu: f64) -> f64 {
    round(emu / EMU_PER_POINT, 4)
}

/// Whether a cell is covered by another's merge.
fn spanned(cell: &TableCellLook) -> bool {
    cell.h_merge || cell.v_merge
}

/// A resolved fill as compared: `#RRGGBB`, `none`, or its kind.
fn paint(fill: Option<&Resolved>) -> String {
    match fill {
        None | Some(Resolved::None) => "none".into(),
        Some(Resolved::Solid(colour)) => hex(colour.rgb),
        Some(Resolved::Gradient(_)) => "gradient".into(),
        Some(Resolved::Pattern { .. }) => "pattern".into(),
        Some(Resolved::Image(_)) => "image".into(),
    }
}

/// The fill most of the header row's cells are drawn with (their own, else the table
/// style's).
fn header_fill(look: &TableLook) -> Option<String> {
    let mut fills: Weights<String> = Vec::new();
    for cell in look.rows.first()?.cells.iter().filter(|c| !spanned(c)) {
        weigh(&mut fills, paint(cell.fill.as_ref().map(|p: &Paint| &p.fill)), 1);
    }
    dominant(&fills).cloned()
}

/// The cells' borders as drawn, the most common line on each side: `1 #FFFFFF` (points and
/// colour) where every side has the same, else `top 1 #FFFFFF; bottom none; ...`.
fn borders(look: &TableLook) -> Option<String> {
    let mut sides: [(&str, Weights<String>); 4] = [
        ("top", Vec::new()),
        ("bottom", Vec::new()),
        ("left", Vec::new()),
        ("right", Vec::new()),
    ];
    for cell in look.rows.iter().flat_map(|r| &r.cells).filter(|c| !spanned(c)) {
        let b = &cell.borders;
        for ((_, weights), line) in sides.iter_mut().zip([&b.top, &b.bottom, &b.left, &b.right]) {
            weigh(weights, border(line.as_ref()), 1);
        }
    }
    let common: Vec<(&str, &String)> = sides
        .iter()
        .filter_map(|(side, weights)| Some((*side, dominant(weights)?)))
        .collect();
    let (_, first) = common.first()?;
    if common.iter().all(|(_, v)| v == first) {
        return Some((*first).clone());
    }
    let each: Vec<String> = common.iter().map(|(side, v)| format!("{side} {v}")).collect();
    Some(each.join("; "))
}

/// One side's line: `none`, or its width (points) and paint.
fn border(line: Option<&ResolvedOutline>) -> String {
    let Some(line) = line else {
        return "none".into();
    };
    let drawn = paint(line.fill.as_ref());
    if drawn == "none" || line.width == 0.0 {
        return "none".into();
    }
    format!("{} {drawn}", number(points(line.width)))
}
