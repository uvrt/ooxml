//! Owns: a slide's agent view, as pptx2svg 0.3.10's `agent.py` writes it
//! (`render_slide_to_agent_svg`): a compact SVG for a model to read, not to look at.
//! - Its user units are points (`viewBox="0 0 960 540"` for a 16:9 slide), its root names the
//!   slide's number and the face most of its runs use.
//! - Each shown member is one element, or a `g` holding its geometry and its text, in drawing
//!   order, addressed as the caller asks ([`AgentView`]); a layout's and a master's own
//!   members are marked `data-layer`.
//! - Geometry is the member's box in slide points, numbers to a tenth of a point: an ellipse
//!   an `ellipse`, a line a `line`, any other preset a `rect` of its box with `data-preset`,
//!   rotation a `rotate()` about its centre; a group's members in slide points too.
//! - Colours are the hex with the theme name where a slot chose it
//!   (`ooxml_slides_layout::naming`): `fill="#0B6E79" data-fill="accent1"`; a gradient as its
//!   first stop, a pattern as its foreground, dashes and arrowheads named.
//! - Text is a `text` per shape at its text area's top left, a `tspan` per paragraph and per
//!   run with size, weight, style and colour, fields evaluated, nothing measured or broken.
//! - Pictures, charts, tables and SmartArt are placeholders: a chart with its kind, title and
//!   counts (laid out by `ooxml-chart`, as the render lays it out), a table with its cells'
//!   text, SmartArt with its pieces' text.
//!
//! No glyph, face, picture, filter or `defs`.
//!
//! Must not: resolve (`ooxml-slides-layout` does), lay text out or paint.

use crate::lower::chart::LaidChart;
use crate::lower::Lowering;
use ooxml_colour::ResolvedColour;
use ooxml_drawingml::drawable::{self, BodyProperties, Bullet, Colour, TextBody, Transform};
use ooxml_drawingml::resolve::{Resolved as ResolvedFill, ResolvedOutline};
use ooxml_drawingml::source::Geometry;
use ooxml_slides::{Deck, Sheet, SlideEntry, SlidesError};
use ooxml_slides_layout::resolve::{Element, Kind, Layer, Paint, ResolvedSlide, ShapeLook, TableLook};
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_slides_layout::{Fitting, SheetParts};
use ooxml_xml::escape::quoteattr;
use std::collections::HashMap;
use std::fmt::Write as _;

/// EMU a point.
const EMU_PER_POINT: f64 = 12_700.0;
/// Presets drawn as an `ellipse`.
const ELLIPSES: [&str; 2] = ["ellipse", "flowChartConnector"];
/// Presets drawn as a `line`.
const LINES: [&str; 2] = ["line", "straightConnector1"];
/// PowerPoint's default insets, EMU: left, top, right, bottom.
const DEFAULT_INSETS: [f64; 4] = [91_440.0, 45_720.0, 91_440.0, 45_720.0];

/// How the agent view addresses a member.
pub struct AgentView<'a> {
    /// The attribute the address is written in: `data-pptx-id` (0.3.10's), `data-id` (the
    /// tools').
    pub attribute: &'a str,
    /// A member's address from its layer, its index path in its part's tree and its
    /// `cNvPr@id` (never empty); the layout's and master's members' addresses start `lay:`
    /// and `mst:` (which mark them `data-layer`).
    pub address: &'a dyn Fn(Layer, &[usize], &str) -> String,
}

/// 0.3.10's addresses on slide `slide_id`: the layer's prefix (`mst:`, `lay:`, the slide's
/// id and a point) and the `cNvPr@id`.
pub fn pptx2svg_address(slide_id: u32) -> impl Fn(Layer, &[usize], &str) -> String {
    move |layer, _, id| match layer {
        Layer::Master => format!("mst:{id}"),
        Layer::Layout => format!("lay:{id}"),
        Layer::Slide | Layer::Notes => format!("{slide_id}.{id}"),
    }
}

/// Slide `entry` of `deck`, resolved as `slide` (`ooxml_slides_layout::resolve_slide`), as
/// its agent view: its fields evaluated and its charts laid out by `fitting`, addressed as
/// `view` says.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn agent_slide(
    deck: &Deck,
    entry: &SlideEntry,
    slide: &ResolvedSlide,
    fitting: &Fitting<'_>,
    view: &AgentView<'_>,
) -> Result<String, SlidesError> {
    let number = deck.slides().iter().position(|e| e.id == entry.id).map_or(1, |p| p + 1);
    let lowering = Lowering::new(deck, SheetParts::of_slide(entry), Sheet::Slide(entry.id), fitting)?;
    let mut charts = HashMap::new();
    collect_charts(&lowering, &slide.elements, &|_, _| true, &mut charts);
    let mut writer = Writer {
        view,
        fitting,
        lowering: &lowering,
        charts,
        font: None,
    };
    writer.font = writer.common_family(&slide.elements);
    let (cx, cy) = deck.size();
    #[allow(clippy::cast_precision_loss)]
    let (width, height) = (cx as f64 / EMU_PER_POINT, cy as f64 / EMU_PER_POINT);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" data-slide=\"{number}\"",
        n(width),
        n(height)
    );
    if let Some(font) = &writer.font {
        let _ = write!(out, " font-family={}", quoteattr(font));
    }
    out.push('>');
    out.push_str(&writer.background(slide, width, height));
    for element in &slide.elements {
        out.push_str(&writer.element(element, &Mapper::Identity));
    }
    out.push_str("</svg>");
    Ok(out)
}

/// Every chart of its own the slide `entry` of `deck`, resolved as `slide`, shows and that is
/// `wanted` (by its index path), laid out as its picture draws it (its fonts and numbers
/// `fitting`'s); one that is not laid out is left out.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn laid_charts(
    deck: &Deck,
    entry: &SlideEntry,
    slide: &ResolvedSlide,
    fitting: &Fitting<'_>,
    wanted: &dyn Fn(&[usize]) -> bool,
) -> Result<HashMap<Vec<usize>, LaidChart>, SlidesError> {
    let lowering = Lowering::new(deck, SheetParts::of_slide(entry), Sheet::Slide(entry.id), fitting)?;
    let mut charts = HashMap::new();
    let own = |layer: Layer, path: &[usize]| layer == Layer::Slide && wanted(path);
    collect_charts(&lowering, &slide.elements, &own, &mut charts);
    let laid = |((_, path), chart): (_, Option<LaidChart>)| Some((path, chart?));
    Ok(charts.into_iter().filter_map(laid).collect())
}

/// Every chart frame among `elements` that is `wanted`, laid out, by layer and path.
fn collect_charts(
    lowering: &Lowering<'_>,
    elements: &[Element],
    wanted: &dyn Fn(Layer, &[usize]) -> bool,
    out: &mut ChartMap,
) {
    for element in elements {
        match &element.kind {
            Kind::Frame(what) if what == "chart" && wanted(element.layer, &element.path) => {
                out.insert((element.layer, element.path.clone()), lowering.laid_chart(element));
            }
            Kind::Group { children, .. } => collect_charts(lowering, children, wanted, out),
            _ => {}
        }
    }
}

type ChartMap = HashMap<(Layer, Vec<usize>), Option<LaidChart>>;

// -- numbers and attributes -------------------------------------------------------------------

/// One decimal at most (a tenth of a point), no trailing zeros, no `-0` (0.3.10's `_n`:
/// Python's `round(value, 1)`, ties to even on the exact value).
fn n(value: f64) -> String {
    let text = format!("{value:.1}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" || text.is_empty() {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// An attribute value: a number (written by [`n`]) or text.
#[derive(Debug, Clone)]
enum Val {
    Num(f64),
    Text(String),
}

impl From<f64> for Val {
    fn from(value: f64) -> Val {
        Val::Num(value)
    }
}

impl From<&str> for Val {
    fn from(value: &str) -> Val {
        Val::Text(value.to_owned())
    }
}

impl From<String> for Val {
    fn from(value: String) -> Val {
        Val::Text(value)
    }
}

/// Attributes in order, a missing one left out.
type Attrs = Vec<(String, Option<Val>)>;

fn pair(name: &str, value: impl Into<Val>) -> (String, Option<Val>) {
    (name.to_owned(), Some(value.into()))
}

fn maybe(name: &str, value: Option<impl Into<Val>>) -> (String, Option<Val>) {
    (name.to_owned(), value.map(Into::into))
}

/// `attrs` written, each ` name="value"` (0.3.10's `_attrs`).
fn attrs(attrs: &[(String, Option<Val>)]) -> String {
    let mut out = String::new();
    for (name, value) in attrs {
        let text = match value {
            None => continue,
            Some(Val::Num(v)) => n(*v),
            Some(Val::Text(t)) => t.clone(),
        };
        let _ = write!(out, " {name}={}", quoteattr(&text));
    }
    out
}

/// Whether `text` is blank as Python's `str.strip` sees it.
fn blank(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

fn pt(emu: f64) -> f64 {
    emu / EMU_PER_POINT
}

/// A box in points: x, y, width, height.
type Box4 = (f64, f64, f64, f64);

/// Maps a box in some child space (points) to slide points.
enum Mapper<'m> {
    Identity,
    Group {
        outer: &'m Mapper<'m>,
        offset: (f64, f64),
        child: (f64, f64),
        scale: (f64, f64),
    },
}

impl Mapper<'_> {
    fn map(&self, b: Box4) -> Box4 {
        match self {
            Mapper::Identity => b,
            Mapper::Group {
                outer,
                offset,
                child,
                scale,
            } => outer.map((
                offset.0 + (b.0 - child.0) * scale.0,
                offset.1 + (b.1 - child.1) * scale.1,
                b.2 * scale.0,
                b.3 * scale.1,
            )),
        }
    }

    /// The mapper of a group framed by `frame` with child space `child`, inside this one.
    fn group<'m>(&'m self, frame: &Transform, child: &Transform) -> Mapper<'m> {
        let (ch_w, ch_h) = (pt(child.extent_width), pt(child.extent_height));
        Mapper::Group {
            outer: self,
            offset: (pt(frame.offset_x), pt(frame.offset_y)),
            child: (pt(child.offset_x), pt(child.offset_y)),
            scale: (
                if ch_w == 0.0 {
                    1.0
                } else {
                    pt(frame.extent_width) / ch_w
                },
                if ch_h == 0.0 {
                    1.0
                } else {
                    pt(frame.extent_height) / ch_h
                },
            ),
        }
    }
}

fn boxed(transform: &Transform, mapper: &Mapper<'_>) -> Box4 {
    mapper.map((
        pt(transform.offset_x),
        pt(transform.offset_y),
        pt(transform.extent_width),
        pt(transform.extent_height),
    ))
}

fn rotation(transform: &Transform, b: Box4) -> Option<String> {
    let angle = transform.rotation.rem_euclid(360.0);
    if angle == 0.0 {
        return None;
    }
    Some(format!(
        "rotate({} {} {})",
        n(angle),
        n(b.0 + b.2 / 2.0),
        n(b.1 + b.3 / 2.0)
    ))
}

fn flip(transform: &Transform) -> Option<String> {
    let flips = format!(
        "{}{}",
        if transform.flip_h { "h" } else { "" },
        if transform.flip_v { "v" } else { "" }
    );
    (!flips.is_empty()).then_some(flips)
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// A colour's attributes: `attribute` (the hex), its opacity under one, and its theme name
/// as `data` (0.3.10's `_color`).
fn colour(attribute: &str, data: &str, rgb_alpha: Option<(String, f64)>, name: Option<&str>) -> Attrs {
    let Some((hex, alpha)) = rgb_alpha else {
        return vec![pair(attribute, "none")];
    };
    let mut out = vec![pair(attribute, hex)];
    if alpha < 1.0 {
        out.push(pair(
            &format!("{attribute}-opacity"),
            ooxml_base::pyfmt::round(alpha, 2),
        ));
    }
    if let Some(name) = name {
        out.push(pair(data, name));
    }
    out
}

fn resolved(c: &ResolvedColour) -> Option<(String, f64)> {
    Some((hex(c.rgb), c.alpha))
}

fn drawn(c: &Colour) -> (String, f64) {
    (c.hex.to_uppercase(), c.alpha)
}

/// A fill's attributes (0.3.10's `fill`).
fn fill(paint: Option<&Paint>) -> Attrs {
    let Some(paint) = paint else {
        return vec![pair("fill", "none")];
    };
    let name = paint.name.as_deref();
    match &paint.fill {
        ResolvedFill::None => vec![pair("fill", "none")],
        ResolvedFill::Solid(c) => colour("fill", "data-fill", resolved(c), name),
        ResolvedFill::Gradient(g) => {
            let mut out = colour(
                "fill",
                "data-fill",
                g.stops.first().and_then(|s| resolved(&s.colour)),
                name,
            );
            out.push(pair("data-fill-kind", "gradient"));
            out
        }
        ResolvedFill::Pattern { foreground, .. } => {
            let mut out = colour("fill", "data-fill", resolved(foreground), name);
            out.push(pair("data-fill-kind", "pattern"));
            out
        }
        ResolvedFill::Image(_) => vec![pair("fill", "none"), pair("data-fill-kind", "picture")],
    }
}

/// An outline's attributes (0.3.10's `stroke`).
fn stroke(outline: Option<&ResolvedOutline>, name: Option<&str>) -> Attrs {
    let Some(outline) = outline else {
        return Vec::new();
    };
    let c = match &outline.fill {
        Some(ResolvedFill::Solid(c)) => Some(c),
        Some(ResolvedFill::Gradient(g)) => g.stops.first().map(|s| &s.colour),
        _ => None,
    };
    let Some(c) = c else {
        return Vec::new();
    };
    let mut out = colour("stroke", "data-stroke", resolved(c), name);
    out.push(pair("stroke-width", pt(outline.width)));
    if !outline.dash.is_empty() && outline.dash != "solid" {
        out.push(pair("data-dash", outline.dash.as_str()));
    }
    for (end, arrow) in [("start", &outline.head), ("end", &outline.tail)] {
        if let Some(arrow) = arrow.as_ref().filter(|a| a.kind != "none") {
            out.push(pair(&format!("data-arrow-{end}"), arrow.kind.as_str()));
        }
    }
    out
}

/// The writer of one slide's view.
struct Writer<'w> {
    view: &'w AgentView<'w>,
    fitting: &'w Fitting<'w>,
    lowering: &'w Lowering<'w>,
    charts: ChartMap,
    /// The face most runs use, written once on the root.
    font: Option<String>,
}

impl Writer<'_> {
    /// The typeface most runs with text use (0.3.10's `_common_family`): first counted wins
    /// a tie.
    fn common_family(&self, elements: &[Element]) -> Option<String> {
        let mut counts: Vec<(String, usize)> = Vec::new();
        let mut count = |family: &str| match counts.iter_mut().find(|(f, _)| f == family) {
            Some((_, k)) => *k += 1,
            None => counts.push((family.to_owned(), 1)),
        };
        self.count_families(elements, &mut count);
        let best = counts.iter().map(|(_, k)| *k).max()?;
        counts.into_iter().find(|(_, k)| *k == best).map(|(f, _)| f)
    }

    fn count_families(&self, elements: &[Element], count: &mut dyn FnMut(&str)) {
        for element in elements {
            match &element.kind {
                Kind::Shape(look) => {
                    if let Some(body) = &look.text {
                        count_body(&self.fitting.drawable(body, element.layer), count);
                    }
                }
                Kind::Group { children, .. } => self.count_families(children, count),
                Kind::Diagram(look) => self.count_families(&look.children, count),
                Kind::Frame(what) if what == "chart" => {
                    if let Some(Some(laid)) = self.charts.get(&(element.layer, element.path.clone())) {
                        count_drawn(&laid.laid.elements, count);
                    }
                }
                _ => {}
            }
        }
    }

    /// The background, where it is not plain white (0.3.10's `background`).
    fn background(&self, slide: &ResolvedSlide, width: f64, height: f64) -> String {
        let Some(paint) = &slide.background else {
            return String::new();
        };
        let pairs = fill(Some(paint));
        let white = pairs
            .first()
            .is_some_and(|(k, v)| k == "fill" && matches!(v, Some(Val::Text(t)) if t == "#FFFFFF"));
        if white && !pairs.iter().any(|(k, _)| k == "fill-opacity") {
            return String::new();
        }
        format!(
            "<rect data-kind=\"background\"{}{}/>",
            attrs(&[pair("width", width), pair("height", height)]),
            attrs(&pairs)
        )
    }

    /// What addresses `element`, and its layer's mark (0.3.10's `_identity`).
    fn identity(&self, element: &Element) -> Attrs {
        let Some(id) = element.info.id.as_deref().filter(|id| !id.is_empty()) else {
            return Vec::new();
        };
        self.identity_of((self.view.address)(element.layer, &element.path, id))
    }

    fn identity_of(&self, address: String) -> Attrs {
        let layer = if address.starts_with("lay:") {
            Some("layout")
        } else if address.starts_with("mst:") {
            Some("master")
        } else {
            None
        };
        vec![pair(self.view.attribute, address), maybe("data-layer", layer)]
    }

    fn element(&self, element: &Element, mapper: &Mapper<'_>) -> String {
        let identity = self.identity(element);
        match &element.kind {
            Kind::Shape(look) => self.shape(element, look, mapper, identity),
            Kind::Connector {
                geometry,
                outline,
                outline_name,
            } => connector(
                element,
                geometry,
                outline.as_ref(),
                outline_name.as_deref(),
                mapper,
                identity,
            ),
            Kind::Group { child, children } => {
                let b = boxed(&element.transform, mapper);
                let inner = mapper.group(&element.transform, child);
                let members: String = children.iter().map(|c| self.element(c, &inner)).collect();
                let mut pairs = identity;
                pairs.push(pair("data-kind", "group"));
                pairs.push(maybe("transform", rotation(&element.transform, b)));
                format!("<g{}>{members}</g>", attrs(&pairs))
            }
            Kind::Diagram(look) => {
                let b = boxed(&element.transform, mapper);
                let inner = mapper.group(&element.transform, &look.child);
                let mut leaves = Vec::new();
                text_leaves(&look.children, &mut leaves);
                let texts: String = leaves
                    .into_iter()
                    .map(|leaf| match &leaf.kind {
                        Kind::Shape(l) => self.shape(leaf, l, &inner, Vec::new()),
                        _ => String::new(),
                    })
                    .collect();
                let body = placeholder("smartart", b, Vec::new(), Some(&element.transform), Vec::new());
                let mut pairs = identity;
                pairs.push(pair("data-kind", "smartart"));
                format!("<g{}>{body}{texts}</g>", attrs(&pairs))
            }
            Kind::Table(look) => self.table(element, look, mapper, identity),
            Kind::Picture { .. } => {
                if !self.lowering.shows_picture(element) {
                    return String::new();
                }
                let b = boxed(&element.transform, mapper);
                placeholder("picture", b, identity, Some(&element.transform), Vec::new())
            }
            Kind::Frame(what) if what == "chart" => match self.charts.get(&(element.layer, element.path.clone())) {
                Some(Some(laid)) => {
                    let b = boxed(&element.transform, mapper);
                    let data = &laid.laid.data;
                    let count = |k: usize| (k > 0).then(|| f64::from(u32::try_from(k).unwrap_or(u32::MAX)));
                    let extra = vec![
                        pair("data-chart", data.kind.as_str()),
                        maybe("data-title", data.title.clone()),
                        maybe("data-series", count(data.series.len())),
                        maybe("data-categories", count(data.categories.len())),
                    ];
                    placeholder("chart", b, identity, Some(&element.transform), extra)
                }
                _ => empty_frame(element, mapper, identity),
            },
            Kind::Frame(what) if what == "ole" && self.lowering.shows_picture(element) => {
                let b = boxed(&element.transform, mapper);
                placeholder("picture", b, identity, Some(&element.transform), Vec::new())
            }
            Kind::Frame(_) => empty_frame(element, mapper, identity),
        }
    }

    /// A shape (0.3.10's `shape`).
    fn shape(&self, element: &Element, look: &ShapeLook, mapper: &Mapper<'_>, identity: Attrs) -> String {
        let t = &element.transform;
        let b = boxed(t, mapper);
        let (x, y, w, h) = b;
        let preset = match &look.geometry {
            Geometry::Preset { name, .. } => name.as_str(),
            Geometry::Custom(_) => "custom",
        };
        let mut paint = fill(look.fill.as_ref());
        paint.extend(stroke(look.outline.as_ref(), look.outline_name.as_deref()));
        let rotate = rotation(t, b);
        let mut flipped = flip(t);
        let tag;
        let mut shape: Attrs;
        if ELLIPSES.contains(&preset) {
            tag = "ellipse";
            shape = vec![
                pair("cx", x + w / 2.0),
                pair("cy", y + h / 2.0),
                pair("rx", w / 2.0),
                pair("ry", h / 2.0),
            ];
        } else if LINES.contains(&preset) {
            tag = "line";
            let (x1, x2) = if t.flip_h { (x + w, x) } else { (x, x + w) };
            let (y1, y2) = if t.flip_v { (y + h, y) } else { (y, y + h) };
            shape = vec![pair("x1", x1), pair("y1", y1), pair("x2", x2), pair("y2", y2)];
            paint.retain(|(k, _)| k != "fill");
            flipped = None;
        } else {
            tag = "rect";
            shape = vec![pair("x", x), pair("y", y), pair("width", w), pair("height", h)];
            if preset == "roundRect" {
                let adjust = match &look.geometry {
                    Geometry::Preset { adjust, .. } => adjust.iter().find(|(k, _)| k == "adj").map(|(_, v)| *v),
                    Geometry::Custom(_) => None,
                };
                let adjust = adjust.unwrap_or(16_667.0).clamp(0.0, 50_000.0);
                shape.push(pair("rx", w.min(h) * adjust / 100_000.0));
            }
        }
        if !["rect", "ellipse", "line"].contains(&preset) && tag != "ellipse" {
            shape.push(pair("data-preset", preset));
        }
        if let Some((kind, _)) = &element.placeholder {
            shape.push(pair("data-placeholder", kind.as_str()));
        }
        let text_box = look.text_transform.as_ref().map_or(b, |tt| boxed(tt, mapper));
        let text = look
            .text
            .as_ref()
            .map(|body| self.text(body, element.layer, text_box, Vec::new()))
            .unwrap_or_default();
        if text.is_empty() {
            let mut all = identity;
            all.extend(shape);
            all.extend(paint);
            all.push(maybe("data-flip", flipped));
            all.push(maybe("transform", rotate));
            return format!("<{tag}{}/>", attrs(&all));
        }
        let mut inner = shape;
        inner.extend(paint);
        inner.push(maybe("data-flip", flipped));
        let mut outer = identity;
        outer.push(maybe("transform", rotate));
        format!("<g{}><{tag}{}/>{text}</g>", attrs(&outer), attrs(&inner))
    }

    /// A table: its frame, and each cell's text in its place (0.3.10's `table`).
    fn table(&self, element: &Element, look: &TableLook, mapper: &Mapper<'_>, identity: Attrs) -> String {
        let b = boxed(&element.transform, mapper);
        let (x0, y0) = (b.0, b.1);
        let widths: Vec<f64> = look.columns.iter().map(|w| pt(*w)).collect();
        let scale_x = if widths.is_empty() {
            1.0
        } else {
            let total: f64 = widths.iter().sum();
            b.2 / (if total == 0.0 { b.2 } else { total }).max(1e-9)
        };
        #[allow(clippy::cast_precision_loss)]
        let rect = placeholder(
            "table",
            b,
            Vec::new(),
            None,
            vec![
                pair("data-rows", look.rows.len() as f64),
                pair("data-columns", widths.len() as f64),
            ],
        );
        let mut cells = String::new();
        let mut y = y0;
        for (r, row) in look.rows.iter().enumerate() {
            let mut x = x0;
            for (c, cell) in row.cells.iter().enumerate() {
                let span = usize::try_from(cell.grid_span.max(1)).unwrap_or(1);
                let width = if c < widths.len() {
                    widths.iter().skip(c).take(span).sum::<f64>() * scale_x
                } else {
                    0.0
                };
                if let Some(body) = cell.text.as_ref().filter(|_| !cell.h_merge && !cell.v_merge) {
                    let at = (x, y, width, pt(row.height));
                    cells.push_str(&self.text(body, element.layer, at, vec![pair("data-cell", format!("{r},{c}"))]));
                }
                if let Some(w) = widths.get(c) {
                    x += w * scale_x;
                }
            }
            y += pt(row.height);
        }
        let mut pairs = identity;
        pairs.push(pair("data-kind", "table"));
        format!("<g{}>{rect}{cells}</g>", attrs(&pairs))
    }

    /// A body's text at its area's top left (0.3.10's `text`); empty where it has none.
    fn text(&self, body: &ResolvedBody, layer: Layer, b: Box4, extra: Attrs) -> String {
        let drawable = self.fitting.drawable(body, layer);
        if drawable
            .paragraphs
            .iter()
            .all(|p| p.runs.iter().all(|r| blank(&r.text)))
        {
            return String::new();
        }
        let props = &drawable.properties;
        let (x, y, w, _) = b;
        let left = x + pt(props.margin_left);
        let right = x + w - pt(props.margin_right);
        let top = y + pt(props.margin_top);
        let area_w = (right - left).max(0.0);
        let scale = if props.font_scale == 0.0 { 1.0 } else { props.font_scale };
        let mut paragraphs = String::new();
        for (index, (paragraph, source)) in drawable.paragraphs.iter().zip(&body.paragraphs).enumerate() {
            let runs: Vec<(&drawable::TextRun, Option<String>)> = paragraph
                .runs
                .iter()
                .zip(&source.runs)
                .filter(|(r, _)| !r.text.is_empty())
                .map(|(r, s)| {
                    let name = s
                        .stated_colour
                        .as_ref()
                        .and_then(|c| ooxml_slides_layout::naming::colour_name(c, None));
                    (r, name)
                })
                .collect();
            let size = runs
                .iter()
                .find_map(|(r, _)| r.properties.font_size.filter(|s| *s != 0.0))
                .or_else(|| {
                    paragraph
                        .end_properties
                        .as_ref()
                        .and_then(|e| e.font_size)
                        .filter(|s| *s != 0.0)
                })
                .unwrap_or(18.0);
            let align = paragraph.properties.alignment.as_deref().unwrap_or("l");
            let anchor_x = match align {
                "ctr" => left + area_w / 2.0,
                "r" => right,
                _ => left,
            };
            let mut pairs = vec![
                pair("x", anchor_x),
                pair("dy", size * scale * if index == 0 { 1.0 } else { 1.2 }),
            ];
            match align {
                "ctr" => pairs.push(pair("text-anchor", "middle")),
                "r" => pairs.push(pair("text-anchor", "end")),
                _ => {}
            }
            match &paragraph.properties.bullet {
                Some(Bullet::Char(c)) => pairs.push(pair("data-bullet", c.as_str())),
                Some(Bullet::AutoNumber { scheme, .. }) => pairs.push(pair("data-bullet", scheme.as_str())),
                _ => {}
            }
            if paragraph.properties.level != 0 {
                #[allow(clippy::cast_precision_loss)]
                pairs.push(pair("data-level", paragraph.properties.level as f64));
            }
            if let [(run, name)] = runs.as_slice() {
                paragraphs.push_str(&self.run(run, name.as_deref(), scale, Some(pairs)));
                continue;
            }
            let spans: String = runs
                .iter()
                .map(|(run, name)| self.run(run, name.as_deref(), scale, None))
                .collect();
            let _ = write!(paragraphs, "<tspan{}>{spans}</tspan>", attrs(&pairs));
        }
        let mut text_pairs = extra;
        text_pairs.push(pair("x", left));
        text_pairs.push(pair("y", top));
        body_pairs(props, scale, &mut text_pairs);
        format!("<text{}>{paragraphs}</text>", attrs(&text_pairs))
    }

    /// A run: its formatting on a `tspan` (on its paragraph's own, `paragraph`, where it is
    /// the only one), bare text where it has none (0.3.10's `run`).
    fn run(&self, run: &drawable::TextRun, name: Option<&str>, scale: f64, paragraph: Option<Attrs>) -> String {
        let p = &run.properties;
        let wrapped = paragraph.is_some();
        let mut pairs = paragraph.unwrap_or_default();
        if let Some(size) = p.font_size.filter(|s| *s != 0.0) {
            pairs.push(pair("font-size", size * scale));
        }
        if p.bold {
            pairs.push(pair("font-weight", "bold"));
        }
        if p.italic {
            pairs.push(pair("font-style", "italic"));
        }
        if p.underline {
            pairs.push(pair("text-decoration", "underline"));
        }
        if let Some(family) = p.font_family.as_deref().filter(|f| !f.is_empty()) {
            if self.font.as_deref() != Some(family) {
                pairs.push(pair("font-family", family));
            }
        }
        if let Some(c) = &p.colour {
            pairs.extend(colour("fill", "data-fill", Some(drawn(c)), name));
        }
        let text = ooxml_xml::escape::text(&run.text.replace('\u{b}', "\n"));
        if pairs.is_empty() && !wrapped {
            return text;
        }
        format!("<tspan{}>{text}</tspan>", attrs(&pairs))
    }
}

/// A connector: a `line` between its ends, after its flips and its rotation (0.3.10's
/// `connector`).
fn connector(
    element: &Element,
    geometry: &Geometry,
    outline: Option<&ResolvedOutline>,
    outline_name: Option<&str>,
    mapper: &Mapper<'_>,
    identity: Attrs,
) -> String {
    let t = &element.transform;
    let (x, y, w, h) = boxed(t, mapper);
    let mut ends = [(x, y), (x + w, y + h)];
    if t.flip_h {
        ends = [(x + w, ends[0].1), (x, ends[1].1)];
    }
    if t.flip_v {
        ends = [(ends[0].0, y + h), (ends[1].0, y)];
    }
    let angle = t.rotation.rem_euclid(360.0);
    if angle != 0.0 {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let (sin, cos) = angle.to_radians().sin_cos();
        ends = ends.map(|(px, py)| {
            (
                cx + (px - cx) * cos - (py - cy) * sin,
                cy + (px - cx) * sin + (py - cy) * cos,
            )
        });
    }
    let preset = match geometry {
        Geometry::Preset { name, .. } => name.as_str(),
        Geometry::Custom(_) => "custom",
    };
    let [(x1, y1), (x2, y2)] = ends;
    let mut pairs = identity;
    pairs.extend([pair("x1", x1), pair("y1", y1), pair("x2", x2), pair("y2", y2)]);
    pairs.extend(stroke(outline, outline_name));
    if !LINES.contains(&preset) {
        pairs.push(pair("data-preset", preset));
    }
    format!("<line{}/>", attrs(&pairs))
}

/// A placeholder for what the view does not draw (0.3.10's `_placeholder`).
fn placeholder(kind: &str, b: Box4, identity: Attrs, transform: Option<&Transform>, extra: Attrs) -> String {
    let mut pairs = identity;
    pairs.extend([
        pair("data-kind", kind),
        pair("x", b.0),
        pair("y", b.1),
        pair("width", b.2),
        pair("height", b.3),
        pair("fill", "none"),
    ]);
    pairs.extend(extra);
    if let Some(t) = transform {
        pairs.push(maybe("transform", rotation(t, b)));
    }
    format!("<rect{}/>", attrs(&pairs))
}

/// A frame drawn as nothing but its place, as the render's empty frame (a shape of its box
/// with no fill).
fn empty_frame(element: &Element, mapper: &Mapper<'_>, identity: Attrs) -> String {
    let t = &element.transform;
    let b = boxed(t, mapper);
    let mut pairs = identity;
    pairs.extend([
        pair("x", b.0),
        pair("y", b.1),
        pair("width", b.2),
        pair("height", b.3),
        pair("fill", "none"),
        maybe("data-flip", flip(t)),
        maybe("transform", rotation(t, b)),
    ]);
    format!("<rect{}/>", attrs(&pairs))
}

/// The shapes with a text body among `elements`, groups looked into (0.3.10's
/// `_text_leaves`).
fn text_leaves<'e>(elements: &'e [Element], out: &mut Vec<&'e Element>) {
    for element in elements {
        match &element.kind {
            Kind::Group { children, .. } => text_leaves(children, out),
            Kind::Shape(look) if look.text.is_some() => out.push(element),
            _ => {}
        }
    }
}

fn count_body(body: &TextBody, count: &mut dyn FnMut(&str)) {
    for paragraph in &body.paragraphs {
        for run in &paragraph.runs {
            if let Some(family) = run.properties.font_family.as_deref().filter(|f| !f.is_empty()) {
                if !blank(&run.text) {
                    count(family);
                }
            }
        }
    }
}

fn count_drawn(elements: &[drawable::Element], count: &mut dyn FnMut(&str)) {
    for element in elements {
        match element {
            drawable::Element::Shape(shape) => {
                if let Some(body) = &shape.text {
                    count_body(body, count);
                }
            }
            drawable::Element::Group(group) => count_drawn(&group.children, count),
            _ => {}
        }
    }
}

/// A body's own properties on its `text` where they are not the default: its insets, its
/// anchor, its font scale, no wrapping, vertical text.
fn body_pairs(props: &BodyProperties, scale: f64, pairs: &mut Attrs) {
    let insets = [
        props.margin_left,
        props.margin_top,
        props.margin_right,
        props.margin_bottom,
    ];
    if insets != DEFAULT_INSETS {
        let written: Vec<String> = insets.iter().map(|v| n(pt(*v))).collect();
        pairs.push(pair("data-insets", written.join(" ")));
    }
    match props.anchor.as_str() {
        "t" => {}
        "ctr" => pairs.push(pair("data-anchor", "middle")),
        "b" => pairs.push(pair("data-anchor", "bottom")),
        other => pairs.push(pair("data-anchor", other)),
    }
    if scale < 1.0 {
        pairs.push(pair("data-font-scale", ooxml_base::pyfmt::round(scale, 3)));
    }
    if props.wrap == "none" {
        pairs.push(pair("data-wrap", "none"));
    }
    if !props.vert.is_empty() && props.vert != "horz" {
        pairs.push(pair("data-vert", props.vert.as_str()));
    }
}

#[cfg(test)]
mod tests;
