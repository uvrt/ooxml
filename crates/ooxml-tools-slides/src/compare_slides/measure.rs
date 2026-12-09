//! Owns: a top-level shape's values as `ppt_compare_slides` compares them (pptx-agent
//! 0.1.27's `compare.measure`): its box (points, two decimals; a placeholder's `from` the
//! slide or its layout), its text's size per paragraph level (the size most of the level's
//! characters are drawn at, the autofit scale applied), colour and face (the most
//! characters'), its text's layout (per level: alignment, line spacing, space before and
//! after, bullet, each the level's first paragraph with text's or `mixed`; the frame's
//! anchor, insets, autofit and direction), its fill and its outline's colour and width;
//! with what a fix writes for each.
//!
//! Must not: compare (`ooxml_slides::compare`) or change the deck.

use crate::checks::overrides_of;
use crate::read::compact::{drawn_runs, Drawn};
use crate::read::geometry::{anchor_name, autofit_name, body_of, colour_text, hex, own_line, stated_text};
use crate::read::sheet::Shape;
use ooxml_base::pyfmt::{round, round2};
use ooxml_colour::SourceColour;
use ooxml_drawingml::drawable::Bullet;
use ooxml_drawingml::read::colour::colour_node;
use ooxml_drawingml::source::Fill;
use ooxml_drawingml::text::Spacing;
use ooxml_slides::compare::{number, Measure, Measured, Paragraph, Shape as Compared, PARAGRAPH, PROPERTIES};
use ooxml_slides::matching::SlideShape;
use ooxml_slides::EMU_PER_POINT;
use ooxml_slides_layout::text::{ResolvedBody, ResolvedParagraph};
use ooxml_slides_layout::text_chain::{Layer, Source};
use ooxml_slides_layout::{FillSource, Kind, SheetContext};
use ooxml_xml::view::{attr, child, children};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The values of `shape` (on the slide `slide`), read as `read`, in `context`.
pub(crate) fn measure(
    slide: u32,
    shape: &Shape<'_>,
    read: &SlideShape,
    context: Option<&SheetContext<'_>>,
) -> Compared {
    let address = format!("{slide}.{}", read.local.as_deref().unwrap_or_default());
    let mut out = Compared {
        address,
        name: read.name.clone(),
        values: BTreeMap::new(),
        paragraphs: Vec::new(),
        overrides: Vec::new(),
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
            }
            #[allow(clippy::cast_precision_loss, reason = "a line's EMU are far below 2^52")]
            let width = line.width.filter(|_| line.visible).map(|w| points(w as f64));
            if let Some(width) = width {
                set(&mut out, "line_width", 0, Measured::of(Measure::Number(width)));
            }
        }
    }
    out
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
        layout_values(out, shape, body);
    }
    if let Some(key) = dominant(&colours) {
        if let Some((_, fix, source)) = colour_fix.iter().find(|(k, ..)| k == key) {
            let value = Measured {
                value: Measure::Text(key.clone()),
                source: placeholder.then_some(*source),
                fix: Some(Value::from(fix.as_str())),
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
///
/// The chain reads an alignment or anchor PowerPoint draws as another (`dist` as `just`,
/// `just` as `t`) as the one drawn; the shape's own value is reported as written.
fn layout_values(out: &mut Compared, shape: &Shape<'_>, body: &ResolvedBody) {
    let text_body = child(shape.element, "txBody");
    let own: Vec<Option<&str>> = text_body
        .into_iter()
        .flat_map(|b| children(b, "p"))
        .map(|p| child(p, "pPr").and_then(|p| attr(p, "algn")))
        .collect();
    let mut levels: BTreeMap<i64, Vec<Layout>> = BTreeMap::new();
    for (index, paragraph) in body.paragraphs.iter().enumerate().filter(|(_, p)| has_text(p)) {
        levels
            .entry(paragraph.properties.level.clamp(0, 8))
            .or_default()
            .push(paragraph_layout(paragraph, own.get(index).copied().flatten()));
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
    let stated = text_body
        .and_then(|b| child(b, "bodyPr"))
        .and_then(|b| attr(b, "anchor"));
    let anchor = anchor_name(stated.unwrap_or(&p.anchor));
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

/// A paragraph's [`PARAGRAPH`] values, each with the `ppt_format_text` keys that give it;
/// `own_align` its own `a:pPr@algn` as written.
fn paragraph_layout(paragraph: &ResolvedParagraph, own_align: Option<&str>) -> Layout {
    let p = &paragraph.properties;
    let align = match own_align.or(p.alignment.as_deref()).unwrap_or("l") {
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
