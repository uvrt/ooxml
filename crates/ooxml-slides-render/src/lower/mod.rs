//! Owns: a resolved slide (or a layout's or master's template view) lowered to drawable
//! elements, as pptx2svg 0.3.10's `resolve/view.py` hands its elements to the painter:
//! - each shown member of the slide, its layout and its master, in drawing order, with what
//!   addresses it: `data-pptx-id` as its layer's prefix (`mst:`, `lay:`, the slide's `sldId`
//!   and a point) and its `cNvPr@id` as stated, `data-pptx-path` as its index path in its
//!   part's tree, its alternative text (`descr`, else its name) and its hyperlink (the
//!   relationship's target as written, read in its own part);
//! - a shape's frame, geometry (a custom geometry's text rectangle with it), fill, outline,
//!   effects and text, fields evaluated (`Fitting::drawable`); a connector's frame, geometry,
//!   outline and effects; a group's frame, child space and members;
//! - a picture's frame, picture (its SVG original preferred, a metafile drawn: [`media`]),
//!   effects, picture effects, crop, stretch, tiling, geometry and outline, or the grey box
//!   0.3.10 draws for a metafile with nothing drawable, or PowerPoint's placeholder for a
//!   picture whose part does not read ([`placeholder`]); an object's preview picture;
//! - a table's frame, grid, each cell's text, fill and edges, and its style's background and
//!   effects;
//! - each fill, a picture fill's picture loaded (a type 0.3.10 cannot embed drawn as no fill),
//!   and the background's fill.
//!
//! - a SmartArt diagram's cached drawing as a group in its frame, in the drawing's child
//!   space, each shape lowered as a slide's is, its relationships read in the drawing's part,
//!   addressed as 0.3.10 addresses it (`data-pptx-id` the frame's id, the top shape's index
//!   and the shape's own id: `267.4/2/0`); a diagram whose drawing does not read as the empty
//!   frame 0.3.10 draws.
//!
//! - a chart laid out in its frame as a group ([`chart`]); a chart that cannot be drawn, an
//!   Office 2016 chart (`cx:chart`) and any other graphic frame as the empty frame 0.3.10
//!   draws.
//!
//! Must not: resolve (the slide arrives resolved), lay out or paint.

pub mod chart;
pub mod faces;
pub mod media;
pub mod paint;
pub mod placeholder;

use ooxml_drawingml::drawable::{
    self, CellBorders, CellSide, Colour, Connector, Element, Fill, Group, Hyperlink, Image, Meta, PartBorder, Shape,
    Table, TableCell, TableRow, TextRect,
};
use ooxml_drawingml::resolve::{Resolved as ResolvedFill, ResolvedImage};
use ooxml_drawingml::source::{Geometry, GeometrySpec};
use ooxml_drawingml::tree::Node;
use ooxml_slides::model::{LayoutPart, MasterPart, SlidePart};
use ooxml_slides::table::format::Side;
use ooxml_slides::{Deck, Sheet, SlidesError};
use ooxml_slides_layout::resolve::{
    Element as Resolved, Kind, Layer, Paint, ResolvedSlide, ShapeLook, TableCellLook, TableLook,
};
use ooxml_slides_layout::{Fitting, SheetParts};
use std::sync::Arc;

/// A sheet lowered: its background's fill and its elements, in drawing order.
#[derive(Debug, Clone, PartialEq)]
pub struct Lowered {
    /// The background's fill, where any part states one.
    pub background: Option<Fill>,
    /// The elements.
    pub elements: Vec<Element>,
    /// For each of `elements` the lowering made, in order, the index of the resolved member it
    /// was lowered from (a member that lowers to nothing has none; an element a painter adds
    /// after them, a template view's tag, has none either).
    pub sources: Vec<usize>,
}

/// The parts a sheet's members are read in, by layer.
struct Sheets {
    slide: Option<Arc<SlidePart>>,
    layout: Option<Arc<LayoutPart>>,
    master: Option<Arc<MasterPart>>,
}

/// The shape tree a member's path leads into, with its part: its layer's sheet, or a
/// diagram's drawing below its frame.
#[derive(Clone, Copy)]
struct Scope<'s> {
    /// The tree.
    shapes: &'s [Node],
    /// Its part.
    part: &'s str,
    /// How many leading steps of a member's path lead to the tree (a diagram frame's path).
    depth: usize,
    /// A diagram's id prefix: the layer's and the frame's id (`267.4`, `dgm` where the frame
    /// states none).
    diagram: Option<&'s str>,
}

/// One sheet's lowering.
pub(crate) struct Lowering<'a> {
    deck: &'a Deck,
    parts: SheetParts<'a>,
    address: Sheet,
    fitting: &'a Fitting<'a>,
    sheets: Sheets,
    pictures: media::Pictures<'a>,
}

/// `resolved`, the sheet `address` of `deck` (a slide, or a layout's or master's template
/// view) resolved, its members read in `parts`, lowered, its text fitted by `fitting`. A
/// slide's own members are addressed under its id (`256.4`), a layout's under `lay:` and a
/// master's under `mst:`, on a slide and on a template view alike (as 0.3.10 addresses them).
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn lower_sheet(
    deck: &Deck,
    parts: SheetParts<'_>,
    address: Sheet,
    resolved: &ResolvedSlide,
    fitting: &Fitting<'_>,
) -> Result<Lowered, SlidesError> {
    let lowering = Lowering::new(deck, parts, address, fitting)?;
    let (mut elements, mut sources) = (Vec::new(), Vec::new());
    for (index, element) in resolved.elements.iter().enumerate() {
        if let Some(lowered) = lowering
            .sheet(element.layer)
            .and_then(|scope| lowering.element(element, scope))
        {
            elements.push(lowered);
            sources.push(index);
        }
    }
    Ok(Lowered {
        background: resolved.background.as_ref().and_then(|p| lowering.fill(p)),
        elements,
        sources,
    })
}

/// The member at index `path` of `shapes`.
fn node_at<'n>(shapes: &'n [Node], path: &[usize]) -> Option<&'n Node> {
    let (&first, rest) = path.split_first()?;
    let mut node = shapes.get(first)?;
    for &index in rest {
        let Node::Group(group) = node else {
            return None;
        };
        node = group.children.get(index)?;
    }
    Some(node)
}

impl<'a> Lowering<'a> {
    /// The lowering of the sheet `address` of `deck`, its members read in `parts`, its text
    /// fitted by `fitting`.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub(crate) fn new(
        deck: &'a Deck,
        parts: SheetParts<'a>,
        address: Sheet,
        fitting: &'a Fitting<'a>,
    ) -> Result<Lowering<'a>, SlidesError> {
        let slide = match parts.slide {
            Some(part) => deck.slide_part(part)?,
            None => None,
        };
        let layout = match parts.layout {
            Some(part) => deck.layout(part)?,
            None => None,
        };
        let master = match parts.master {
            Some(part) => deck.master(part)?,
            None => None,
        };
        Ok(Lowering {
            deck,
            parts,
            address,
            fitting,
            sheets: Sheets { slide, layout, master },
            pictures: media::Pictures::new(deck),
        })
    }

    /// Whether `element`, a picture or an object of the sheet's own tree (not a diagram's
    /// drawing), lowers to a picture: a picture that names one, an object with a preview that
    /// draws (the agent view's placeholder stands where the render draws one).
    pub(crate) fn shows_picture(&self, element: &Resolved) -> bool {
        let Some(scope) = self.sheet(element.layer) else {
            return false;
        };
        match (&element.kind, Self::node(element, scope)) {
            (Kind::Picture { .. }, Some(Node::Picture(p))) => {
                p.blip.is_some()
                    || self
                        .pictures
                        .preferring_vector(scope.part, p.svg.as_deref(), None)
                        .is_some()
            }
            (Kind::Frame(what), Some(_)) if what == "ole" => {
                matches!(self.object(element, scope), Some(Element::Image(_)))
            }
            _ => false,
        }
    }
}

impl Lowering<'_> {
    /// The shape tree and part of `layer`.
    fn sheet(&self, layer: Layer) -> Option<Scope<'_>> {
        let s = &self.sheets;
        let (shapes, part) = match layer {
            Layer::Slide => (&s.slide.as_ref()?.sheet.shapes, self.parts.slide?),
            Layer::Layout => (&s.layout.as_ref()?.sheet.shapes, self.parts.layout?),
            Layer::Master => (&s.master.as_ref()?.sheet.shapes, self.parts.master?),
            Layer::Notes => return None,
        };
        Some(Scope {
            shapes,
            part,
            depth: 0,
            diagram: None,
        })
    }

    /// The id prefix of `layer`'s members: `mst:`, `lay:`, the slide's id and a point.
    fn layer_prefix(&self, layer: Layer) -> String {
        match layer {
            Layer::Master => "mst:".to_owned(),
            Layer::Layout => "lay:".to_owned(),
            Layer::Slide | Layer::Notes => format!("{}.", self.address),
        }
    }

    /// What addresses `element`: its id, its path, its alternative text, its hyperlink (`rel`,
    /// read in its scope's part).
    fn meta(&self, element: &Resolved, scope: Scope<'_>, rel: Option<&str>) -> Meta {
        let prefix = match (scope.diagram, element.path.get(scope.depth)) {
            (Some(diagram), Some(index)) => format!("{diagram}/{index}/"),
            _ => self.layer_prefix(element.layer),
        };
        let info = &element.info;
        let path: Vec<String> = element.path.iter().map(ToString::to_string).collect();
        Meta {
            alt_text: info.alt_text.clone().or_else(|| info.name.clone()),
            hyperlink: rel.and_then(|rel| self.hyperlink(scope.part, rel)),
            element_id: info
                .id
                .as_deref()
                .filter(|id| !id.is_empty())
                .map(|id| format!("{prefix}{id}")),
            element_path: Some(path.join("-")).filter(|p| !p.is_empty()),
        }
    }

    /// A hyperlink relationship's target, as written.
    fn hyperlink(&self, part: &str, rel: &str) -> Option<Hyperlink> {
        let rels = self.deck.package().relationships(part).ok()?;
        rels.get(rel).map(|r| Hyperlink {
            url: r.target.clone(),
            tooltip: None,
        })
    }

    /// The source node `element` was resolved from.
    fn node<'s>(element: &Resolved, scope: Scope<'s>) -> Option<&'s Node> {
        node_at(scope.shapes, element.path.get(scope.depth..)?)
    }

    fn element(&self, element: &Resolved, scope: Scope<'_>) -> Option<Element> {
        let effects = element.effects.as_ref().map(paint::effects);
        Some(match &element.kind {
            Kind::Shape(look) => {
                let rel = match Self::node(element, scope) {
                    Some(Node::Shape(s)) => s.hyperlink.as_deref(),
                    _ => None,
                };
                Element::Shape(Box::new(Shape {
                    transform: element.transform,
                    geometry: paint::geometry(&look.geometry),
                    fill: look.fill.as_ref().and_then(|p| self.fill(p)),
                    outline: look.outline.as_ref().map(paint::outline),
                    text: look.text.as_ref().map(|t| {
                        let mut body = self.fitting.drawable(t, element.layer);
                        self.pictures.picture_bullets(t, Some(scope.part), &mut body);
                        faces::name_east_asian_faces(&mut body);
                        body
                    }),
                    text_transform: look.text_transform,
                    text_rect: text_rect(look),
                    effects,
                    three_d: element.three_d.as_ref().map(paint::three_d),
                    meta: self.meta(element, scope, rel),
                }))
            }
            Kind::Connector { geometry, outline, .. } => Element::Connector(Box::new(Connector {
                transform: element.transform,
                geometry: paint::geometry(geometry),
                outline: outline.as_ref().map(paint::outline),
                effects,
                meta: self.meta(element, scope, None),
            })),
            Kind::Group { child, children } => Element::Group(Box::new(Group {
                transform: element.transform,
                child_transform: *child,
                children: children.iter().filter_map(|c| self.element(c, scope)).collect(),
                effects,
                meta: self.meta(element, scope, None),
            })),
            Kind::Diagram(look) => {
                let own = element.info.id.as_deref().filter(|id| !id.is_empty()).unwrap_or("dgm");
                let diagram = format!("{}{own}", self.layer_prefix(element.layer));
                let inside = Scope {
                    shapes: &look.shapes,
                    part: &look.part,
                    depth: element.path.len(),
                    diagram: Some(&diagram),
                };
                Element::Group(Box::new(Group {
                    transform: element.transform,
                    child_transform: look.child,
                    children: look.children.iter().filter_map(|c| self.element(c, inside)).collect(),
                    effects: None,
                    meta: self.meta(element, scope, None),
                }))
            }
            Kind::Picture { .. } => return self.picture(element, scope),
            Kind::Frame(what) if what == "ole" => return self.object(element, scope),
            Kind::Frame(what) if what == "chart" => {
                return self
                    .chart(element, scope)
                    .or_else(|| Some(empty_frame(self.meta(element, scope, None), element)))
            }
            Kind::Table(look) => Element::Table(Box::new(self.table(element, scope, look))),
            Kind::Frame(_) => return Some(empty_frame(self.meta(element, scope, None), element)),
        })
    }

    /// A table: its grid, each cell's text (laid out as a shape's is, its picture bullets
    /// loaded), fill and edges, and its style's background.
    fn table(&self, element: &Resolved, scope: Scope<'_>, look: &TableLook) -> Table {
        let part = Some(scope.part);
        let cell = |c: &TableCellLook| TableCell {
            text: c.text.as_ref().map(|t| {
                let mut body = self.fitting.drawable(t, element.layer);
                self.pictures.picture_bullets(t, part, &mut body);
                faces::name_east_asian_faces(&mut body);
                body
            }),
            fill: c.fill.as_ref().and_then(|p| self.fill(p)),
            borders: Some(CellBorders {
                top: c.borders.top.as_ref().map(paint::outline),
                bottom: c.borders.bottom.as_ref().map(paint::outline),
                left: c.borders.left.as_ref().map(paint::outline),
                right: c.borders.right.as_ref().map(paint::outline),
                parts: (c.borders.parts.iter())
                    .map(|part| PartBorder {
                        side: match part.side {
                            Side::Top => CellSide::Top,
                            Side::Bottom => CellSide::Bottom,
                            Side::Left => CellSide::Left,
                            Side::Right => CellSide::Right,
                        },
                        at: part.at,
                        line: paint::outline(&part.line),
                    })
                    .collect(),
            }),
            grid_span: c.grid_span,
            row_span: c.row_span,
            h_merge: c.h_merge,
            v_merge: c.v_merge,
        };
        Table {
            transform: element.transform,
            rows: look
                .rows
                .iter()
                .map(|r| TableRow {
                    height: r.height,
                    cells: r.cells.iter().map(cell).collect(),
                })
                .collect(),
            columns: look.columns.clone(),
            background: look.background.as_ref().and_then(|p| self.fill(p)),
            effects: look.effects.as_ref().map(paint::effects),
            meta: self.meta(element, scope, None),
        }
    }

    /// A fill, a picture fill's picture loaded in the part it is read in.
    fn fill(&self, paint: &Paint) -> Option<Fill> {
        match &paint.fill {
            ResolvedFill::Image(image) => self.image_fill(image, &paint.part),
            other => paint::fill(other),
        }
    }

    /// A picture fill: none where its picture does not read, or is of a type 0.3.10 cannot
    /// embed (`image/jpg` among them), or a metafile with nothing drawable.
    fn image_fill(&self, image: &ResolvedImage, part: &str) -> Option<Fill> {
        let stated = &image.stated;
        let media = self
            .pictures
            .preferring_vector(part, stated.svg.as_deref(), Some(&stated.blip))?
            .drawable(self.fitting.office)?;
        media::supported(&media.mime).then(|| Fill::Image {
            data: media.data,
            mime: media.mime.clone(),
            tile: stated.tile.as_ref().map(paint::tile),
            effects: image.effects.as_deref().map(paint::blip_effects),
        })
    }

    /// A picture: none where its picture does not read; a grey box for a metafile with
    /// nothing drawable.
    fn picture(&self, element: &Resolved, scope: Scope<'_>) -> Option<Element> {
        let (
            Some(Node::Picture(p)),
            Kind::Picture {
                geometry,
                outline,
                blip_effects,
            },
        ) = (Self::node(element, scope), &element.kind)
        else {
            return None;
        };
        let part = scope.part;
        // a picture PowerPoint cannot display draws its placeholder in the frame (decision
        // picture-placeholder-2026-12-05): one it names whose part does not read, or whose
        // header refuses it (a side over 65,535 px, a GIF over the picture budget); a picture
        // that names none draws nothing
        let media = self
            .pictures
            .preferring_vector(part, p.svg.as_deref(), p.blip.as_deref());
        let shown = match media {
            None => {
                p.blip.as_ref()?;
                None
            }
            Some(m) => ooxml_raster::refused_by_header(&m.data).is_none().then_some(m),
        };
        let Some(media) = shown else {
            return Some(placeholder::placeholder(
                &element.transform,
                geometry.as_ref().map(paint::geometry),
                outline.as_ref().map(paint::outline),
                self.fitting.language,
                self.meta(element, scope, p.hyperlink.as_deref()),
            ));
        };
        let Some(media) = media.drawable(self.fitting.office) else {
            return Some(Element::Shape(Box::new(Shape {
                transform: element.transform,
                geometry: drawable::Geometry::default(),
                fill: Some(Fill::Solid(Colour {
                    hex: "#e0e0e0".into(),
                    alpha: 1.0,
                })),
                outline: None,
                text: None,
                text_transform: None,
                text_rect: None,
                effects: None,
                three_d: None,
                meta: self.meta(element, scope, None),
            })));
        };
        Some(Element::Image(Box::new(Image {
            transform: element.transform,
            data: media.data,
            mime: media.mime,
            effects: element.effects.as_ref().map(paint::effects),
            blip_effects: blip_effects.as_ref().map(paint::blip_effects),
            three_d: element.three_d.as_ref().map(paint::three_d),
            src_rect: p.src_rect.map(paint::insets),
            stretch: p.stretch.map(paint::insets),
            tile: p.tile.as_ref().map(paint::tile),
            geometry: geometry.as_ref().map(paint::geometry),
            outline: outline.as_ref().map(paint::outline),
            meta: self.meta(element, scope, p.hyperlink.as_deref()),
        })))
    }

    /// An object (`p:oleObj`) drawn as its preview picture, else as an empty frame (0.3.10's
    /// `_empty_graphic_frame`).
    fn object(&self, element: &Resolved, scope: Scope<'_>) -> Option<Element> {
        let Some(Node::Frame(frame)) = Self::node(element, scope) else {
            return None;
        };
        let part = scope.part;
        let preview = frame
            .fallback
            .as_deref()
            .and_then(|rel| self.pictures.media(part, rel))
            .and_then(|m| m.drawable(self.fitting.office))
            .filter(|m| media::supported(&m.mime));
        let Some(media) = preview else {
            return Some(empty_frame(self.meta(element, scope, None), element));
        };
        Some(Element::Image(Box::new(Image {
            transform: element.transform,
            data: media.data,
            mime: media.mime,
            effects: None,
            blip_effects: None,
            three_d: None,
            src_rect: None,
            stretch: None,
            tile: None,
            geometry: None,
            outline: None,
            meta: self.meta(element, scope, None),
        })))
    }
}

/// A frame drawn as nothing but its place (0.3.10's `_empty_graphic_frame`): an object with
/// no preview, a diagram whose drawing does not read, a chart that cannot be drawn, any other
/// graphic frame.
fn empty_frame(meta: Meta, element: &Resolved) -> Element {
    Element::Shape(Box::new(Shape {
        transform: element.transform,
        geometry: drawable::Geometry::default(),
        fill: None,
        outline: None,
        text: None,
        text_transform: None,
        text_rect: None,
        effects: None,
        three_d: None,
        meta,
    }))
}

/// A custom geometry's text rectangle, with the adjustments and guides it is evaluated with.
fn text_rect(look: &ShapeLook) -> Option<TextRect> {
    if !matches!(look.geometry, Geometry::Custom(_)) {
        return None;
    }
    let rect = look.text_rect.as_ref()?;
    let (adjustments, guides) = match &rect.geometry {
        Some(GeometrySpec::Custom {
            adjustments, guides, ..
        }) => (adjustments.clone(), guides.clone()),
        _ => (Vec::new(), Vec::new()),
    };
    Some(drawable::TextRect {
        adjustments,
        guides,
        rect: rect.rect.clone(),
    })
}
