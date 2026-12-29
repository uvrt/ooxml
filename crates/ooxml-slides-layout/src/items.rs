//! Owns: a slide's shapes as measured ([`measured_items`], pptx-agent 0.1's `fit._items`): each
//! shape that is not a group, back to front, with its place in that order, the box it draws
//! (a table's rows as fitted), whether it hides what is behind it, whether it holds text,
//! where its text shows and its text area (from its laid-out text, [`crate::fit_slide`]), and a
//! connector's or line's route. What design facts, overlap and z-order checks read.
//!
//! Where text shows (`region`): a shape drawn opaque or outlined shows its whole box; one
//! drawn with neither shows only its ink -- the lines' extent across (each line placed by its
//! paragraph's alignment, at its measured width, [`ooxml_drawingml::layout::LaidLine::width`])
//! and the block's height down (placed by the frame's anchor, less the fifth of its tallest
//! line the last line box draws no ink in). Ink is measured for horizontal text in one column
//! only; otherwise, and where the text was not laid out (a hidden shape), the box stands in.
//!
//! Must not: measure (the caller's measure, through the fits), resolve, or judge.

use crate::fit::{fit_bodies_and_tables, fit_slide_bodies, Fitting, TableFit, TextFit};
use crate::resolve::geometry::{Placement, Point};
use crate::resolve::{Element, Kind, Layer, ResolvedSlide, SheetContext};
use ooxml_drawingml::layout::metrics::{default_line_ratio, line_height_px, paragraph_natural_height};
use ooxml_drawingml::layout::{Anchor, Column, LineContent, TextLayout};
use ooxml_drawingml::resolve::Resolved;
use ooxml_drawingml::text::TextBody;
use ooxml_drawingml::tree::Node;
use ooxml_drawingml::units::px_to_emu;
use ooxml_render::POWERPOINT;
use ooxml_text::DrawingMeasure;

/// A rectangle on the slide, EMU: left, top, right, bottom.
pub type Rect = (f64, f64, f64, f64);

/// What a measured shape is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// `p:sp`.
    Shape,
    /// `p:cxnSp`.
    Connector,
    /// `p:pic`.
    Picture,
    /// A table's graphic frame.
    Table,
    /// Any other graphic frame (a chart, a diagram, an object).
    Frame,
}

/// One shape of a slide as measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Its index path in the slide's shape tree.
    pub path: Vec<usize>,
    /// What it is.
    pub kind: ItemKind,
    /// Its place among the slide's shapes that are not groups, back to front (a shape that
    /// draws nothing keeps its place).
    pub order: usize,
    /// The box it draws.
    pub bounds: Rect,
    /// Whether it hides what is behind it: a picture, a graphic frame, or a shape drawn with
    /// a fill.
    pub opaque: bool,
    /// Whether it is drawn with an outline.
    pub outlined: bool,
    /// Whether it holds text (any but white space; a table's in any cell).
    pub text: bool,
    /// Where its text shows, for a shape that holds text.
    pub region: Option<Rect>,
    /// Its text area (the frame's text rectangle less its insets), for a shape that holds
    /// text.
    pub area: Option<Rect>,
    /// Where its visible lines are, for a shape's horizontal text in one column.
    pub ink: Option<Rect>,
    /// Where those lines' boxes are, whole, as an anchor centres them (`ink` stops a fifth of a line
    /// above the last one's foot): of a text drawn with neither fill nor outline.
    pub line_boxes: Option<Rect>,
    /// A connector's or line's route.
    pub route: Option<Vec<Point>>,
    /// Whether it is a placeholder (`p:ph`, a graphic frame's included).
    pub placeholder: bool,
}

/// The shapes of the slide `sheet` is the context of, resolved as `slide` and fitted with
/// `fitting`, measured, back to front.
#[must_use]
pub fn measured_items(fitting: &Fitting<'_>, slide: &ResolvedSlide, sheet: &SheetContext<'_>) -> Vec<Item> {
    let (texts, tables) = fit_bodies_and_tables(fitting, slide);
    items_of(fitting, slide, sheet, &texts, &tables)
}

/// [`measured_items`] with the slide's bodies and tables fitted already.
pub(crate) fn items_of(
    fitting: &Fitting<'_>,
    slide: &ResolvedSlide,
    sheet: &SheetContext<'_>,
    texts: &[TextFit],
    tables: &[TableFit],
) -> Vec<Item> {
    let mut leaves = Vec::new();
    leaves_of(sheet.own_shapes(), &mut Vec::new(), &mut leaves);
    let mut out = Vec::new();
    for (order, (path, node)) in leaves.into_iter().enumerate() {
        let Some(placement) = sheet.placement(&path) else {
            continue;
        };
        let Some(kind) = kind_of(node) else {
            continue;
        };
        let grid = match node {
            Node::Table(table) => Some((table.columns.iter().sum(), fitted(tables, &path, table))),
            _ => None,
        };
        let Some((x, y, w, h)) = placement.drawn_bounds(grid) else {
            continue;
        };
        // as 0.1's `drawn_bounds`: each of left, top, width and height a whole EMU (ties to even)
        let (x, y, w, h) = (
            x.round_ties_even(),
            y.round_ties_even(),
            w.round_ties_even(),
            h.round_ties_even(),
        );
        let bounds = (x, y, x + w, y + h);
        let shown = shown(&slide.elements, &path);
        let (opaque, outlined) = match kind {
            ItemKind::Picture | ItemKind::Table | ItemKind::Frame => (true, false),
            ItemKind::Connector => (false, false),
            ItemKind::Shape => looks(shown),
        };
        let text = holds_text(node);
        let (mut region, mut area, mut seen) = (None, None, None);
        let mut line_boxes = None;
        if text {
            let laid = (kind == ItemKind::Shape)
                .then(|| texts.iter().find(|t| t.layer == Layer::Slide && t.path == path))
                .flatten();
            let rects = laid.and_then(|fit| text_rects(fit, &placement, fitting));
            let lines = rects.and_then(|(_, [lines, _])| lines);
            seen = rects.and_then(|(_, [_, seen])| seen);
            region = Some(if opaque || outlined {
                bounds
            } else {
                lines.unwrap_or(bounds)
            });
            area = Some(rects.map_or(bounds, |(a, _)| a));
            line_boxes = laid.zip(seen).filter(|_| !opaque && !outlined).map(|(fit, ink)| {
                let foot = px_to_emu(0.2 * tallest_line(fit, fitting.measure));
                (ink.0, ink.1, ink.2, ink.3 + foot)
            });
        }
        out.push(Item {
            path,
            kind,
            order,
            bounds,
            opaque,
            outlined,
            text,
            region,
            area,
            ink: seen,
            line_boxes,
            route: placement.route(),
            placeholder: match node {
                Node::Shape(shape) => shape.placeholder.is_some(),
                Node::Picture(picture) => picture.placeholder.is_some(),
                // as 0.1's `Shape.placeholder`, which reads any frame's `p:nvPr/p:ph`
                Node::Table(table) => table.placeholder.is_some(),
                Node::Frame(frame) => frame.placeholder.is_some(),
                _ => false,
            },
        });
    }
    out
}

/// Every member of `nodes` that is not a group, depth first, with its path.
fn leaves_of<'n>(nodes: &'n [Node], at: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, &'n Node)>) {
    for (index, node) in nodes.iter().enumerate() {
        at.push(index);
        match node {
            Node::Group(group) => leaves_of(&group.children, at, out),
            _ => out.push((at.clone(), node)),
        }
        at.pop();
    }
}

fn kind_of(node: &Node) -> Option<ItemKind> {
    Some(match node {
        Node::Shape(_) => ItemKind::Shape,
        Node::Connector(_) => ItemKind::Connector,
        Node::Picture(_) => ItemKind::Picture,
        Node::Table(_) => ItemKind::Table,
        Node::Frame(_) => ItemKind::Frame,
        Node::Group(_) => return None,
    })
}

/// A table's drawn height: its rows as fitted, else as stated.
fn fitted(tables: &[TableFit], path: &[usize], table: &ooxml_drawingml::tree::Table) -> f64 {
    tables
        .iter()
        .find(|t| t.layer == Layer::Slide && t.path == path)
        .map_or_else(|| table.rows.iter().map(|r| r.height).sum(), TableFit::height)
}

/// The slide's own member at `path` as shown (`None`: hidden).
pub(crate) fn shown<'e>(elements: &'e [Element], path: &[usize]) -> Option<&'e Element> {
    for element in elements {
        if element.layer != Layer::Slide {
            continue;
        }
        if element.path == path {
            return Some(element);
        }
        if let Kind::Group { children, .. } = &element.kind {
            if path.starts_with(&element.path) {
                return shown(children, path);
            }
        }
    }
    None
}

/// Whether a shown shape is drawn with a fill, and with an outline.
fn looks(shown: Option<&Element>) -> (bool, bool) {
    let Some(Kind::Shape(look)) = shown.map(|e| &e.kind) else {
        return (false, false);
    };
    let filled = look.fill.as_ref().is_some_and(|p| p.fill != Resolved::None);
    let outlined = look.outline.as_ref().is_some_and(|o| o.fill.is_some());
    (filled, outlined)
}

fn holds_text(node: &Node) -> bool {
    let any = |body: Option<&TextBody>| {
        body.is_some_and(|b| {
            b.paragraphs
                .iter()
                .flat_map(|p| &p.runs)
                .any(|r| !r.text.trim().is_empty())
        })
    };
    match node {
        Node::Shape(shape) => any(shape.text.as_ref()),
        Node::Table(table) => table.rows.iter().flat_map(|r| &r.cells).any(|c| any(c.text.as_ref())),
        _ => false,
    }
}

/// Where the slide's own shapes' text is, whatever the shapes are drawn with: each shape's
/// index path and its lines' ink on the slide, for horizontal text in one column.
#[must_use]
pub fn text_inks(fitting: &Fitting<'_>, slide: &ResolvedSlide, sheet: &SheetContext<'_>) -> Vec<(Vec<usize>, Rect)> {
    fit_slide_bodies(fitting, slide)
        .into_iter()
        .filter(|fit| fit.layer == Layer::Slide)
        .filter_map(|fit| {
            let (_, [lines, _]) = text_rects(&fit, &sheet.placement(&fit.path)?, fitting)?;
            Some((fit.path, lines?))
        })
        .collect()
}

/// A laid-out body's text area on the slide, and its ink: of all its lines, and from the first
/// to the last line that shows something. Each is a rectangle in the shape's frame (at its
/// groups' scale) mapped through its placement.
pub(crate) fn text_rects(
    fit: &TextFit,
    placement: &Placement,
    fitting: &Fitting<'_>,
) -> Option<(Rect, [Option<Rect>; 2])> {
    let own = placement.frame.as_ref()?;
    let ratio = |outer: f64, own: f64| if own == 0.0 || outer == 0.0 { 1.0 } else { outer / own };
    let scale = (ratio(fit.outer.0, own.width), ratio(fit.outer.1, own.height));
    let (ox, oy) = fit.area_offset;
    let column = fit.layout.columns.first()?;
    let d = &column.dims;
    let area = (
        ox + px_to_emu(d.left),
        oy + px_to_emu(d.top),
        ox + px_to_emu(d.width - d.right),
        oy + px_to_emu(d.height - d.bottom),
    );
    let area = placement.rect_on_slide(area, scale)?;
    let body = &fit.layout.body;
    let horizontal = body.properties.vert == "horz" && body.properties.columns <= 1;
    let inks = horizontal
        .then(|| ink(&fit.layout, fitting.measure))
        .flatten()
        .unwrap_or_default();
    let inks = inks.map(|rect| {
        let (l, t, r, b) = rect?;
        let rect = (
            ox + px_to_emu(l),
            oy + px_to_emu(t),
            ox + px_to_emu(r),
            oy + px_to_emu(b),
        );
        placement.rect_on_slide(rect, scale)
    });
    Some((area, inks))
}

/// Where a one-column horizontal body's text is in its frame, px: across, its lines from the
/// leftmost start to the rightmost end; down, its block placed by the anchor (0.1's `ink`).
/// Then the same of the lines from the first to the last with a visible character or a drawn
/// bullet: blank lines around them are left out.
pub(crate) fn ink(layout: &TextLayout<'_>, measure: &dyn DrawingMeasure) -> Option<[Option<Rect>; 2]> {
    let column = layout.columns.first()?;
    let body = &layout.body;
    let d = &column.dims;
    let wraps = body.properties.wrap != "none";
    let text_width = d.width - d.left - d.right;
    let mut across = [(f64::INFINITY, f64::NEG_INFINITY); 2];
    let (mut above, mut below) = (None, 0.0);
    for line in &column.lines {
        let LineContent::Text { segments, bullet } = &line.content else {
            continue;
        };
        if segments.iter().all(|s| s.text.is_empty()) {
            continue;
        }
        let shows = bullet.is_some() || segments.iter().any(|s| !s.text.trim().is_empty());
        if shows {
            above.get_or_insert(line.baseline - column.lines.first()?.baseline);
            below = column.lines.last()?.baseline - line.baseline;
        }
        let margin = body
            .paragraphs
            .get(line.paragraph)
            .and_then(|p| p.properties.margin_left)
            .map_or(0.0, ooxml_drawingml::units::emu_to_px);
        let width = line.drawn_width();
        let start = match line.anchor {
            Anchor::Start => line.x,
            Anchor::Middle => line.x - width / 2.0,
            Anchor::End => line.x - width,
        };
        let end = if wraps {
            start + width.min(text_width - margin)
        } else {
            start + width
        };
        for (left, right) in across.iter_mut().take(if shows { 2 } else { 1 }) {
            (*left, *right) = (left.min(start), right.max(end));
        }
    }
    let [(left, right), (seen_left, seen_right)] = across;
    if !left.is_finite() {
        return None;
    }
    let tallest = column_tallest(layout, column, measure);
    let text = column.text_height;
    let anchor = ooxml_drawingml::layout::justify::vertical_anchor(&body.properties.anchor, POWERPOINT.justify);
    let top = d.block_top(anchor, text, POWERPOINT.anchor_room);
    let bottom = top + (text - 0.2 * tallest).max(0.0);
    let seen = above.map(|above| (seen_left, top + above, seen_right, bottom - below));
    Some([Some((left, top, right, bottom)), seen])
}

/// The tallest line of `column`'s paragraphs that hold text, px, `a:lnSpc` applied.
fn column_tallest(layout: &TextLayout<'_>, column: &Column, measure: &dyn DrawingMeasure) -> f64 {
    let body = &layout.body;
    let paragraphs = body.paragraphs.get(column.paragraphs.clone()).unwrap_or_default();
    let ratio = default_line_ratio(paragraphs, measure);
    paragraphs
        .iter()
        .filter(|p| p.runs.iter().any(|r| !r.text.is_empty()))
        .map(|p| {
            let natural = paragraph_natural_height(p, column.default_size, column.scale, ratio, measure);
            line_height_px(p, natural, body.properties.line_reduction)
        })
        .fold(0.0, f64::max)
}

/// The tallest line of a laid-out body's paragraphs that hold text, px (0.1's
/// `TextBodyMeasure.tallest_line`).
pub(crate) fn tallest_line(fit: &TextFit, measure: &dyn DrawingMeasure) -> f64 {
    fit.layout
        .columns
        .iter()
        .map(|column| column_tallest(&fit.layout, column, measure))
        .fold(0.0, f64::max)
}

#[cfg(test)]
mod tests;
