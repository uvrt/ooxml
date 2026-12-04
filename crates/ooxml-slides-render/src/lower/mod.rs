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
//! - the background's fill.
//!
//! Must not: resolve (the slide arrives resolved), lay out or paint. Pictures, picture fills
//! and bullets, tables and graphic frames are R3b's and R3c's: not lowered yet.

pub mod faces;
pub mod media;
pub mod paint;

use ooxml_drawingml::drawable::{self, Connector, Element, Fill, Group, Hyperlink, Meta, Shape, TextRect};
use ooxml_drawingml::source::{Geometry, GeometrySpec};
use ooxml_drawingml::tree::Node;
use ooxml_slides::model::{LayoutPart, MasterPart, SlidePart};
use ooxml_slides::{Deck, SlideEntry, SlidesError};
use ooxml_slides_layout::resolve::{Element as Resolved, Kind, Layer, ResolvedSlide, ShapeLook};
use ooxml_slides_layout::Fitting;
use std::sync::Arc;

/// A slide lowered: its background's fill and its elements, in drawing order.
#[derive(Debug, Clone, PartialEq)]
pub struct Lowered {
    /// The background's fill, where any part states one (a picture fill: `None` for now).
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
    };
    Ok(Lowered {
        background: slide.background.as_ref().and_then(|p| paint::fill(&p.fill)),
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
                    fill: look.fill.as_ref().and_then(|p| paint::fill(&p.fill)),
                    outline: look.outline.as_ref().map(paint::outline),
                    text: look.text.as_ref().map(|t| {
                        let mut body = self.fitting.drawable(t, element.layer);
                        let part = self.sheet(element.layer).map(|(_, part)| part);
                        media::picture_bullets(self.deck, t, part, &mut body);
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
            Kind::Picture { .. } | Kind::Table(_) | Kind::Frame(_) => return None,
        })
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
