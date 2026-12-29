//! Owns: a table as elements: the style's background, each cell's fill and text, its rows grown to
//! their text, and the borders over the fills.
//!
//! Must not: lay text out, or choose between the lines two cells state for one edge.

use crate::context::Painter;
use crate::effect::render_effects;
use crate::fill::fill_attrs;
use crate::shape::{line_attrs, placed};
use crate::text::render_text_body;
use crate::units::emu_to_px;
use ooxml_drawingml::drawable::{CellBorders, CellSide, Outline, Table, Transform};
use ooxml_drawingml::layout::table::row_heights;
use ooxml_scene::markup::{Element, Op, Sep, Tag, Value};

fn borders(b: &CellBorders, cell: (f64, f64, f64, f64), painter: &mut Painter<'_>) -> Vec<Element> {
    let (x, y, w, h) = cell;
    let edges = [
        (&b.top, (x, y, x + w, y)),
        (&b.bottom, (x, y + h, x + w, y + h)),
        (&b.left, (x, y, x, y + h)),
        (&b.right, (x + w, y, x + w, y + h)),
    ];
    edges
        .into_iter()
        .filter_map(|(outline, ends)| border(outline.as_ref()?, ends, painter))
        .collect()
}

/// A border from one end to the other; none where it draws nothing.
fn border(outline: &Outline, (x1, y1, x2, y2): (f64, f64, f64, f64), painter: &mut Painter<'_>) -> Option<Element> {
    outline.fill.as_ref()?;
    let mut line = Element::empty(Tag::Line)
        .num("x1", x1)
        .num("y1", y1)
        .num("x2", x2)
        .num("y2", y2);
    let styles = line_attrs(Some(outline), &line, &Transform::default(), painter);
    line.attrs.extend(styles);
    Some(line)
}

fn offsets(sizes: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut out = vec![0.0];
    let mut at = 0.0;
    for size in sizes {
        at += emu_to_px(size);
        out.push(at);
    }
    out
}

/// A table: the style's background, each cell's fill and text, then every border.
pub fn render_table(table: &Table, painter: &mut Painter<'_>) -> Element {
    let filter = render_effects(table.effects.as_ref(), painter, None);
    let mut g = placed(&table.transform, filter);
    let columns = offsets(table.columns.iter().copied());
    let heights = row_heights(table, painter.rules.layout(), painter.measurer, painter.group_scale);
    let rows = offsets(heights.iter().copied());
    let last = |v: &[f64]| v.last().copied().unwrap_or(0.0);
    if let Some(background) = &table.background {
        let (w, h) = (last(&columns), last(&rows));
        let mut r = Element::empty(Tag::Rect)
            .word("x", "0")
            .word("y", "0")
            .num("width", w)
            .num("height", h);
        r.attrs
            .extend(fill_attrs(Some(background), painter, Some((0.0, 0.0, w, h)), None));
        g.push(r);
    }
    let mut lines = Vec::new();
    for (r, row) in table.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            if cell.h_merge || cell.v_merge || c + 1 >= columns.len() {
                continue;
            }
            let at = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(0.0);
            let (x, y) = (at(&columns, c), at(&rows, r));
            let end_c = usize::try_from(c as i64 + cell.grid_span)
                .unwrap_or(c)
                .min(columns.len() - 1);
            let end_r = usize::try_from(r as i64 + cell.row_span)
                .unwrap_or(r)
                .min(rows.len() - 1);
            let (w, h) = (at(&columns, end_c) - x, at(&rows, end_r) - y);
            cell_contents(table, (r, c), (x, y, w, h), &heights, painter, &mut g, &mut lines);
            for part in cell.borders.iter().flat_map(|b| &b.parts) {
                let across = (at(&columns, part.at), at(&columns, part.at + 1));
                let down = (at(&rows, part.at), at(&rows, part.at + 1));
                let ends = match part.side {
                    CellSide::Top => (across.0, y, across.1, y),
                    CellSide::Bottom => (across.0, y + h, across.1, y + h),
                    CellSide::Left => (x, down.0, x, down.1),
                    CellSide::Right => (x + w, down.0, x + w, down.1),
                };
                lines.extend(border(&part.line, ends, painter));
            }
        }
    }
    for line in lines {
        g.push(line);
    }
    g
}

fn cell_contents(
    table: &Table,
    at: (usize, usize),
    cell_box: (f64, f64, f64, f64),
    heights: &[f64],
    painter: &mut Painter<'_>,
    g: &mut Element,
    lines: &mut Vec<Element>,
) {
    let (r, c) = at;
    let Some(cell) = table.rows.get(r).and_then(|row| row.cells.get(c)) else {
        return;
    };
    let (x, y, w, h) = cell_box;
    let marked = painter.edit_marks && table.meta.element_id.is_some();
    let mut target = Vec::new();
    if let Some(fill) = &cell.fill {
        let mut rect = Element::empty(Tag::Rect)
            .num("x", x)
            .num("y", y)
            .num("width", w)
            .num("height", h);
        rect.attrs.extend(fill_attrs(Some(fill), painter, Some(cell_box), None));
        target.push(rect);
    } else if marked {
        target.push(
            Element::empty(Tag::Rect)
                .num("x", x)
                .num("y", y)
                .num("width", w)
                .num("height", h)
                .word("fill", "none"),
        );
    }
    if let Some(b) = &cell.borders {
        lines.extend(borders(b, cell_box, painter));
    }
    if let Some(body) = &cell.text {
        let span = usize::try_from(cell.row_span.max(1)).unwrap_or(1);
        let frame = Transform {
            extent_width: table.cell_width(c, cell.grid_span),
            extent_height: heights.iter().skip(r).take(span).sum(),
            ..Transform::default()
        };
        let text = render_text_body(body, &frame, painter, None, 0.0);
        if !text.is_empty() {
            let mut tg = Element::open(Tag::G).with(
                "transform",
                Value::Transform(vec![Op::Translate(x, y, Sep::CommaSpace)]),
            );
            if marked {
                tg.set("data-pptx-text", Value::Word("cell".into()));
            }
            target.push(tg.holding(text));
        }
    }
    match (&table.meta.element_id, marked) {
        (Some(id), true) => g.push(
            Element::open(Tag::G)
                .with("data-pptx-id", Value::Text(format!("{id}/cell{r},{c}")))
                .holding(target),
        ),
        _ => {
            for e in target {
                g.push(e);
            }
        }
    }
}
