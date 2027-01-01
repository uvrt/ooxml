//! Owns: a text body drawn in its frame (ooxml-common's `textbody.render_text_body`): the
//! frame unscaled out of an enclosing group and shrunk to its geometry's text rectangle,
//! laid out (`ooxml_drawingml::layout`), and drawn -- each column's lines as spans, its
//! highlights, sheared italics and picture bullets, turned for vertical text (a stacked
//! `wordArtVert` body's characters each upright in its column) and
//! `bodyPr@rot` -- and `spAutoFit`'s height in the caller's space.
//!
//! Must not: lay text out, or draw the shape the text belongs to.

use super::bullet::{bullet_spans, picture_element};
use super::highlight::{line_highlights, Highlight};
use super::ligatures::apart;
use super::line::{leading, render_line, LineContext, Oblique, Segment};
use crate::context::Painter;
use crate::geometry::{text_area, TextGeometry};
use crate::rules::DrawingRules;
use crate::units::{emu_to_px, px_to_emu};
use ooxml_drawingml::drawable::{BodyProperties, RunProperties, TextBody, Transform};
use ooxml_drawingml::layout::metrics::hyphenated;
use ooxml_drawingml::layout::stacked::Stacked;
use ooxml_drawingml::layout::{lay_out, sp_autofit_needed, vertical, Column, LaidLine, LineContent, TextLayout};
use ooxml_drawingml::text::Kern;
use ooxml_scene::markup::{Element, Op, Sep, Tag, Value};

fn translate(x: f64, y: f64) -> Op {
    Op::Translate(x, y, Sep::CommaSpace)
}

fn group(ops: Vec<Op>, children: Vec<Element>) -> Element {
    Element::open(Tag::G)
        .with("transform", Value::Transform(ops))
        .holding(children)
}

/// The frame laid out in slide units inside a group scaled uniformly by `scale`, and the
/// scale that puts it back.
fn unscaled(transform: &Transform, scale: (f64, f64)) -> (Transform, Option<Op>) {
    let (sx, sy) = scale;
    if (sx, sy) == (1.0, 1.0) || sx == 0.0 || sy == 0.0 {
        return (*transform, None);
    }
    let frame = Transform {
        extent_width: transform.extent_width * sx,
        extent_height: transform.extent_height * sy,
        ..*transform
    };
    (frame, Some(Op::Scale(1.0 / sx, 1.0 / sy, Sep::CommaSpace)))
}

fn area(
    frame: Transform,
    geometry: Option<TextGeometry<'_>>,
    outline_width: f64,
    rules: &DrawingRules,
) -> (Transform, f64, f64) {
    if geometry.is_none() {
        return (frame, 0.0, 0.0);
    }
    let (l, t, r, b) = text_area(geometry, frame.extent_width, frame.extent_height, outline_width, rules);
    if (l, t, r, b) == (0.0, 0.0, frame.extent_width, frame.extent_height) {
        return (frame, 0.0, 0.0);
    }
    let shrunk = Transform {
        extent_width: (r - l).max(0.0),
        extent_height: (b - t).max(0.0),
        ..frame
    };
    (shrunk, l, t)
}

/// The frame a shape's text is laid out in (EMU): the shape's `transform` unscaled out of
/// the uniform scale `group_scale` its enclosing groups apply, shrunk to `geometry`'s text
/// rectangle, less the rules' share of the outline's width.
pub fn text_frame(
    transform: &Transform,
    group_scale: (f64, f64),
    geometry: Option<TextGeometry<'_>>,
    outline_width: f64,
    rules: &DrawingRules,
) -> Transform {
    text_frame_at(transform, group_scale, geometry, outline_width, rules).0
}

/// [`text_frame`], and where its text area's top-left corner sits in the unscaled frame,
/// EMU: the geometry's text rectangle's offset (the outline's share included), as the
/// painter translates the text by it.
pub fn text_frame_at(
    transform: &Transform,
    group_scale: (f64, f64),
    geometry: Option<TextGeometry<'_>>,
    outline_width: f64,
    rules: &DrawingRules,
) -> (Transform, (f64, f64)) {
    let (frame, _) = unscaled(transform, group_scale);
    let (frame, left, top) = area(frame, geometry, outline_width, rules);
    (frame, (left, top))
}

/// A text body drawn in `transform`'s box, in `geometry`'s text rectangle where given.
pub fn render_text_body(
    text: &TextBody,
    transform: &Transform,
    painter: &mut Painter<'_>,
    geometry: Option<TextGeometry<'_>>,
    outline_width: f64,
) -> Vec<Element> {
    let (frame, undo) = unscaled(transform, painter.group_scale);
    let (frame, left, top) = area(frame, geometry, outline_width, &painter.rules);
    let layout = lay_out(text, &frame, painter.rules.layout(), painter.measurer);
    let mut rendered: Vec<Element> = match &layout.stacked {
        Some(stacked) => render_stacked(&layout, stacked, painter),
        None => layout
            .columns
            .iter()
            .flat_map(|column| render_column(&layout, column, painter))
            .collect(),
    };
    if !rendered.is_empty() && (left != 0.0 || top != 0.0) {
        rendered = vec![group(vec![translate(emu_to_px(left), emu_to_px(top))], rendered)];
    }
    if let (false, Some(op)) = (rendered.is_empty(), undo) {
        rendered = vec![group(vec![op], rendered)];
    }
    rendered
}

/// One column drawn: its highlights, its text, its sheared italics and its picture
/// bullets, turned for vertical text.
fn render_column(layout: &TextLayout<'_>, column: &Column, painter: &Painter<'_>) -> Vec<Element> {
    let mut spans = Vec::new();
    let mut highlights: Vec<Highlight> = Vec::new();
    let mut obliques: Vec<Oblique> = Vec::new();
    for line in &column.lines {
        draw_line(
            layout,
            column,
            line,
            painter,
            (&mut spans, &mut highlights, &mut obliques),
        );
    }
    if spans.is_empty() && obliques.is_empty() {
        return Vec::new();
    }
    let y_start = column.y_start;
    let text_el = Element::open(Tag::Text)
        .word("x", "0")
        .num("y", y_start)
        .word("xml:space", "preserve")
        .holding(spans);
    let text_el = apart(text_el, &painter.rules);
    let mut out: Vec<Element> = highlights.iter().map(|h| h.element(y_start)).collect();
    out.push(text_el);
    out.extend(obliques.iter().map(|o| apart(o.element(y_start), &painter.rules)));
    out.extend(column.pictures.iter().filter_map(|p| {
        layout
            .paragraph(p.paragraph)
            .and_then(|paragraph| picture_element(p, &paragraph.properties, y_start))
    }));
    let (width, height) = layout.frame;
    turned(out, &layout.body.properties, width, height)
}

/// A stacked `wordArtVert` body drawn (`wordartvert-stacked-2026-12-02`): each character
/// upright on its baseline, centred in its line's column, turned only by `bodyPr@rot`.
fn render_stacked(layout: &TextLayout<'_>, stacked: &Stacked, painter: &Painter<'_>) -> Vec<Element> {
    let mut out = Vec::new();
    let body = &layout.body.properties;
    for line in &stacked.lines {
        let Some(paragraph) = layout.paragraph(line.paragraph) else {
            continue;
        };
        for glyph in &line.glyphs {
            if glyph.text.trim().is_empty() {
                continue;
            }
            let Some(run) = paragraph.runs.get(glyph.run) else {
                continue;
            };
            // the size the layout stacked it at, its scale and a superscript's share applied;
            // stacked letters gain no spacing
            let properties = RunProperties {
                font_size: Some(glyph.size),
                baseline: 0.0,
                small: false,
                spacing: 0.0,
                kern: Kern::Always,
                ..run.properties.clone()
            };
            let context = LineContext {
                x: line.x + line.width / 2.0 + glyph.aside,
                anchor: "middle",
                origin: stacked.dims.left,
                stops: &[],
                default_tab: body.default_tab_size,
                tab_hang: None,
                default_size: glyph.size,
                scale: 1.0,
                baseline: 0.0,
                spread: None,
            };
            let segment = Segment {
                text: glyph.text.clone(),
                properties: &properties,
            };
            let mut obliques = Vec::new();
            let spans = render_line(&[segment], None, &context, painter, &mut obliques);
            if !spans.is_empty() {
                let text = Element::open(Tag::Text)
                    .num("y", glyph.baseline)
                    .word("xml:space", "preserve")
                    .holding(spans);
                out.push(apart(text, &painter.rules));
            }
            out.extend(
                obliques
                    .iter()
                    .map(|o| apart(o.element(glyph.baseline), &painter.rules)),
            );
        }
    }
    let (width, height) = layout.frame;
    rotated(out, body, width, height)
}

type Drawn<'o> = (&'o mut Vec<Element>, &'o mut Vec<Highlight>, &'o mut Vec<Oblique>);

fn draw_line(layout: &TextLayout<'_>, column: &Column, line: &LaidLine, painter: &Painter<'_>, out: Drawn<'_>) {
    let (spans, highlights, obliques) = out;
    let Some(paragraph) = layout.paragraph(line.paragraph) else {
        return;
    };
    let anchor = line.anchor.svg();
    let LineContent::Text { segments, bullet } = &line.content else {
        let mut t = Element::open(Tag::Tspan);
        t.attrs = leading(line.x, Some(line.dy), anchor);
        t.push_text(" ");
        spans.push(t);
        return;
    };
    let empty = RunProperties::default();
    let props = &paragraph.properties;
    let hyphenated = line.hyphen.then(|| hyphenated(segments));
    let segments: Vec<Segment<'_>> = hyphenated
        .as_ref()
        .unwrap_or(segments)
        .iter()
        .map(|s| Segment {
            text: s.text.clone(),
            properties: paragraph.runs.get(s.run).map_or(&empty, |r| &r.properties),
        })
        .collect();
    if let Some(b) = bullet {
        let first = b
            .first_run
            .and_then(|r| paragraph.runs.get(r))
            .map_or(&empty, |r| &r.properties);
        spans.extend(bullet_spans(props, b.text_size, first, &b.text, b.x, line.dy, painter));
    }
    let context = LineContext {
        x: line.x,
        anchor,
        origin: column.dims.left + column.offset,
        stops: &props.tab_stops,
        default_tab: layout.body.properties.default_tab_size,
        tab_hang: line.tab_hang,
        default_size: column.default_size,
        scale: column.scale,
        baseline: line.baseline,
        spread: line.spread,
    };
    let line_dy = if bullet.is_some() { None } else { Some(line.dy) };
    spans.extend(render_line(&segments, line_dy, &context, painter, obliques));
    highlights.extend(line_highlights(
        &segments,
        (line.x, anchor),
        line.baseline,
        (column.default_size, column.scale),
        line.spread,
        painter,
    ));
}

fn turned(mut out: Vec<Element>, body: &BodyProperties, width: f64, height: f64) -> Vec<Element> {
    if vertical(&body.vert) {
        out = vec![group(vec![translate(width, 0.0), Op::Rotate(90.0)], out)];
    } else if body.vert == "vert270" {
        out = vec![group(vec![translate(0.0, height), Op::Rotate(-90.0)], out)];
    }
    rotated(out, body, width, height)
}

/// `out` turned by `bodyPr@rot` about the frame's centre.
fn rotated(mut out: Vec<Element>, body: &BodyProperties, width: f64, height: f64) -> Vec<Element> {
    if body.rotation != 0.0 {
        out = vec![group(
            vec![Op::RotateAbout(
                body.rotation,
                width / 2.0,
                height / 2.0,
                Sep::CommaSpace,
            )],
            out,
        )];
    }
    out
}

/// `spAutoFit`'s height for a body in `transform`, EMU in the caller's space; `None` where
/// the text already fits.
pub fn sp_autofit_height(
    text: &TextBody,
    transform: &Transform,
    painter: &Painter<'_>,
    geometry: Option<TextGeometry<'_>>,
    outline_width: f64,
) -> Option<f64> {
    let (frame, _) = unscaled(transform, painter.group_scale);
    let whole = frame.extent_height;
    let (frame, _, _) = area(frame, geometry, outline_width, &painter.rules);
    let outside = whole - frame.extent_height;
    let (_, scale_y) = painter.group_scale;
    let required = sp_autofit_needed(
        text,
        emu_to_px(frame.extent_width),
        emu_to_px(frame.extent_height),
        painter.rules.layout(),
        painter.measurer,
    )?;
    let divisor = if scale_y == 0.0 { 1.0 } else { scale_y };
    Some((px_to_emu(required) + outside) / divisor)
}
