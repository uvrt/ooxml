//! Owns: a resolved slide lowered to drawable elements, as pptx2svg 0.3.10's `resolve/view.py`
//! hands its elements to the painter:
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
//! Must not: resolve (the slide arrives resolved), lay out or paint. Charts, diagrams and
//! the other graphic frames but objects are R3c's: not lowered yet.

pub mod faces;
pub mod media;
pub mod paint;
pub mod placeholder;

use ooxml_drawingml::drawable::{
    self, CellBorders, Colour, Connector, Element, Fill, Group, Hyperlink, Image, Meta, Shape, Table, TableCell,
    TableRow, TextRect,
};
use ooxml_drawingml::resolve::Resolved as ResolvedFill;
use ooxml_drawingml::source::{Geometry, GeometrySpec, ImageFill};
use ooxml_drawingml::tree::Node;
use ooxml_slides::model::{LayoutPart, MasterPart, SlidePart};
use ooxml_slides::{Deck, SlideEntry, SlidesError};
use ooxml_slides_layout::resolve::{
    Element as Resolved, Kind, Layer, Paint, ResolvedSlide, ShapeLook, TableCellLook, TableLook,
};
use ooxml_slides_layout::Fitting;
use std::sync::Arc;

/// A slide lowered: its background's fill and its elements, in drawing order.
#[derive(Debug, Clone, PartialEq)]
pub struct Lowered {
    /// The background's fill, where any part states one.
    pub background: Option<Fill>,
    /// The elements.
    pub elements: Vec<Element>,
}

/// The parts a slide's members are read in, by layer.
struct Sheets {
    slide: Option<Arc<SlidePart>>,
    layout: Option<Arc<LayoutPart>>,
    master: Option<Arc<MasterPart>>,
}

/// One slide's lowering.
struct Lowering<'a> {
    deck: &'a Deck,
    entry: &'a SlideEntry,
    fitting: &'a Fitting<'a>,
    sheets: Sheets,
    pictures: media::Pictures<'a>,
}

/// `slide`, slide `entry` of `deck` resolved, lowered, its text fitted by `fitting`.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn lower_slide(
    deck: &Deck,
    entry: &SlideEntry,
    slide: &ResolvedSlide,
    fitting: &Fitting<'_>,
) -> Result<Lowered, SlidesError> {
    let layout = match entry.layout.as_deref() {
        Some(part) => deck.layout(part)?,
        None => None,
    };
    let master = match entry.master.as_deref() {
        Some(part) => deck.master(part)?,
        None => None,
    };
    let lowering = Lowering {
        deck,
        entry,
        fitting,
        sheets: Sheets {
            slide: deck.slide_part(&entry.part)?,
            layout,
            master,
        },
        pictures: media::Pictures::new(deck),
    };
    Ok(Lowered {
        background: slide.background.as_ref().and_then(|p| lowering.fill(p)),
        elements: slide.elements.iter().filter_map(|e| lowering.element(e)).collect(),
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

impl Lowering<'_> {
    /// The shape tree and part of `layer`.
    fn sheet(&self, layer: Layer) -> Option<(&[Node], &str)> {
        let s = &self.sheets;
        match layer {
            Layer::Slide => Some((&s.slide.as_ref()?.sheet.shapes, &self.entry.part)),
            Layer::Layout => Some((&s.layout.as_ref()?.sheet.shapes, self.entry.layout.as_deref()?)),
            Layer::Master => Some((&s.master.as_ref()?.sheet.shapes, self.entry.master.as_deref()?)),
            Layer::Notes => None,
        }
    }

    /// What addresses `element`: its id, its path, its alternative text, its hyperlink (`rel`,
    /// read in its layer's part).
    fn meta(&self, element: &Resolved, rel: Option<&str>) -> Meta {
        let prefix = match element.layer {
            Layer::Master => "mst:".to_owned(),
            Layer::Layout => "lay:".to_owned(),
            Layer::Slide | Layer::Notes => format!("{}.", self.entry.id),
        };
        let info = &element.info;
        let path: Vec<String> = element.path.iter().map(ToString::to_string).collect();
        Meta {
            alt_text: info.alt_text.clone().or_else(|| info.name.clone()),
            hyperlink: rel.and_then(|rel| self.hyperlink(element.layer, rel)),
            element_id: info
                .id
                .as_deref()
                .filter(|id| !id.is_empty())
                .map(|id| format!("{prefix}{id}")),
            element_path: Some(path.join("-")).filter(|p| !p.is_empty()),
        }
    }

    /// A hyperlink relationship's target, as written.
    fn hyperlink(&self, layer: Layer, rel: &str) -> Option<Hyperlink> {
        let (_, part) = self.sheet(layer)?;
        let rels = self.deck.package().relationships(part).ok()?;
        rels.get(rel).map(|r| Hyperlink {
            url: r.target.clone(),
            tooltip: None,
        })
    }

    /// The source node `element` was resolved from.
    fn node(&self, element: &Resolved) -> Option<&Node> {
        let (shapes, _) = self.sheet(element.layer)?;
        node_at(shapes, &element.path)
    }

    fn element(&self, element: &Resolved) -> Option<Element> {
        let effects = element.effects.as_ref().map(paint::effects);
        Some(match &element.kind {
            Kind::Shape(look) => {
                let rel = match self.node(element) {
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
                        let part = self.sheet(element.layer).map(|(_, part)| part);
                        self.pictures.picture_bullets(t, part, &mut body);
                        faces::name_east_asian_faces(&mut body);
                        body
                    }),
                    text_transform: None,
                    text_rect: text_rect(look),
                    effects,
                    meta: self.meta(element, rel),
                }))
            }
            Kind::Connector { geometry, outline } => Element::Connector(Box::new(Connector {
                transform: element.transform,
                geometry: paint::geometry(geometry),
                outline: outline.as_ref().map(paint::outline),
                effects,
                meta: self.meta(element, None),
            })),
            Kind::Group { child, children } => Element::Group(Box::new(Group {
                transform: element.transform,
                child_transform: *child,
                children: children.iter().filter_map(|c| self.element(c)).collect(),
                meta: self.meta(element, None),
            })),
            Kind::Picture { .. } => return self.picture(element),
            Kind::Frame(what) if what == "ole" => return self.object(element),
            Kind::Table(look) => Element::Table(Box::new(self.table(element, look))),
            Kind::Frame(_) => return None,
        })
    }

    /// A table: its grid, each cell's text (laid out as a shape's is, its picture bullets
    /// loaded), fill and edges, and its style's background.
    fn table(&self, element: &Resolved, look: &TableLook) -> Table {
        let part = self.sheet(element.layer).map(|(_, part)| part);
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
            meta: self.meta(element, None),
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
    fn image_fill(&self, image: &ImageFill, part: &str) -> Option<Fill> {
        let media = self
            .pictures
            .preferring_vector(part, image.svg.as_deref(), Some(&image.blip))?
            .drawable()?;
        media::supported(&media.mime).then(|| Fill::Image {
            data: media.data,
            mime: media.mime.clone(),
            tile: image.tile.as_ref().map(paint::tile),
        })
    }

    /// A picture: none where its picture does not read; a grey box for a metafile with
    /// nothing drawable.
    fn picture(&self, element: &Resolved) -> Option<Element> {
        let (
            Some(Node::Picture(p)),
            Kind::Picture {
                geometry,
                outline,
                blip_effects,
            },
        ) = (self.node(element), &element.kind)
        else {
            return None;
        };
        let (_, part) = self.sheet(element.layer)?;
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
                self.meta(element, p.hyperlink.as_deref()),
            ));
        };
        let Some(media) = media.drawable() else {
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
                meta: self.meta(element, None),
            })));
        };
        Some(Element::Image(Box::new(Image {
            transform: element.transform,
            data: media.data,
            mime: media.mime,
            effects: element.effects.as_ref().map(paint::effects),
            blip_effects: blip_effects.as_ref().map(paint::blip_effects),
            src_rect: p.src_rect.map(paint::insets),
            stretch: p.stretch.map(paint::insets),
            tile: p.tile.as_ref().map(paint::tile),
            geometry: geometry.as_ref().map(paint::geometry),
            outline: outline.as_ref().map(paint::outline),
            meta: self.meta(element, p.hyperlink.as_deref()),
        })))
    }

    /// An object (`p:oleObj`) drawn as its preview picture, else as an empty frame (0.3.10's
    /// `_empty_graphic_frame`).
    fn object(&self, element: &Resolved) -> Option<Element> {
        let Some(Node::Frame(frame)) = self.node(element) else {
            return None;
        };
        let (_, part) = self.sheet(element.layer)?;
        let preview = frame
            .fallback
            .as_deref()
            .and_then(|rel| self.pictures.media(part, rel))
            .and_then(media::Media::drawable)
            .filter(|m| media::supported(&m.mime));
        let Some(media) = preview else {
            return Some(Element::Shape(Box::new(Shape {
                transform: element.transform,
                geometry: drawable::Geometry::default(),
                fill: None,
                outline: None,
                text: None,
                text_transform: None,
                text_rect: None,
                effects: None,
                meta: self.meta(element, None),
            })));
        };
        Some(Element::Image(Box::new(Image {
            transform: element.transform,
            data: media.data,
            mime: media.mime,
            effects: None,
            blip_effects: None,
            src_rect: None,
            stretch: None,
            tile: None,
            geometry: None,
            outline: None,
            meta: self.meta(element, None),
        })))
    }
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
