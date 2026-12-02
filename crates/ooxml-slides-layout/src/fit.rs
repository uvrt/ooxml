//! Owns: fit and overflow -- every text body a resolved slide shows laid out in its frame, as
//! pptx2svg 0.3.10 lays it out and as PowerPoint draws the file as it stands: the resolved
//! body made drawable (each field evaluated for the slide, [`crate::fields`]; a picture
//! bullet whose image is missing or not drawable left out, as 0.3.10 leaves it), its frame
//! (the shape's, through its groups' scales and its geometry's text rectangle, as the painter
//! takes it: `ooxml_render::text::text_frame`), laid out by `ooxml_drawingml::layout` under
//! PowerPoint's rules (a stored `normAutofit` applied, the shape's extent kept), and the facts
//! read from it ([`TextFit`]): lines, the scale applied, the height the text takes against the
//! height it has.
//!
//! Must not: measure (the caller hands the measure in), paint, or lay out a table's cells or a
//! graphic frame's content (the painter's).

use crate::fields::{evaluate, Clock, FieldContext};
use crate::resolve::{Element, Kind, Layer, ResolvedSlide, ShapeLook};
use crate::text::{ResolvedBody, ResolvedParagraph};
use ooxml_drawingml::drawable::{self, Paragraph, TextBody, TextRect, TextRun, Transform};
use ooxml_drawingml::layout::{lay_out, LineContent, TextLayout};
use ooxml_drawingml::source::{Geometry, GeometrySpec};
use ooxml_render::element::{folded, group_scale, is_uniform};
use ooxml_render::geometry::TextGeometry;
use ooxml_render::text::text_frame;
use ooxml_render::{DrawingRules, POWERPOINT};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_text::DrawingMeasure;

/// The image types a picture bullet is drawn from (0.3.10's `SUPPORTED_IMAGE_MIME_TYPES`).
const PICTURE_TYPES: [&str; 8] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/bmp",
    "image/tiff",
    "image/svg+xml",
    "image/webp",
    "image/x-icon",
];

/// What fitting a slide's text needs beside the slide: the deck, the measure, the clock and
/// the caller's language.
pub struct Fitting<'a> {
    /// The deck.
    pub deck: &'a Deck,
    /// The slide's entry.
    pub entry: &'a SlideEntry,
    /// The slide's number as shown.
    pub slide_number: i64,
    /// The clock a date field shows.
    pub now: Clock,
    /// The caller's language (a date field without a measured one is drawn in it).
    pub language: Option<&'a str>,
    /// The measure.
    pub measure: &'a dyn DrawingMeasure,
}

impl<'a> Fitting<'a> {
    /// The fitting of slide `entry` of `deck` (its number from its position and
    /// `firstSlideNum`).
    pub fn new(deck: &'a Deck, entry: &'a SlideEntry, now: Clock, measure: &'a dyn DrawingMeasure) -> Self {
        let position = deck.slides().iter().position(|e| e.id == entry.id).unwrap_or(0);
        Fitting {
            deck,
            entry,
            slide_number: i64::try_from(position).unwrap_or(0) + deck.properties().first_slide_number,
            now,
            language: None,
            measure,
        }
    }
}

/// One text body laid out: where it is, the layout, and the facts read from it.
#[derive(Debug, Clone, PartialEq)]
pub struct TextFit {
    /// The layer its shape is on.
    pub layer: Layer,
    /// Its shape's index path in its part's tree.
    pub path: Vec<usize>,
    /// The frame it is laid out in, EMU.
    pub frame: Transform,
    /// The layout.
    pub layout: TextLayout<'static>,
}

impl TextFit {
    /// Its lines, over every column (a stacked `wordArtVert` body's: its stacks).
    pub fn lines(&self) -> usize {
        if let Some(s) = &self.layout.stacked {
            return s.lines.len();
        }
        self.layout.columns.iter().map(|c| c.lines.len()).sum()
    }

    /// The lines that hold text.
    pub fn text_lines(&self) -> usize {
        if let Some(s) = &self.layout.stacked {
            return s.lines.iter().filter(|l| !l.glyphs.is_empty()).count();
        }
        self.layout
            .columns
            .iter()
            .flat_map(|c| &c.lines)
            .filter(|l| matches!(l.content, LineContent::Text { .. }))
            .count()
    }

    /// The scale its sizes were drawn at (the stored `normAutofit` scale, 1 where none).
    pub fn scale(&self) -> f64 {
        self.layout
            .columns
            .first()
            .map_or(self.layout.body.properties.font_scale, |c| c.scale)
    }

    /// How far its text runs past the height its box gives it, px (negative: room left),
    /// over its columns the most (a stacked `wordArtVert` body: its stacks past the box's
    /// width, which they fill left to right).
    pub fn overflow(&self) -> f64 {
        if let Some(s) = &self.layout.stacked {
            let d = &s.dims;
            return s.text_width - (d.width - d.left - d.right);
        }
        self.layout
            .columns
            .iter()
            .map(|c| c.text_height - (c.dims.height - c.dims.top - c.dims.bottom))
            .fold(f64::NEG_INFINITY, f64::max)
    }
}

fn part_of(entry: &SlideEntry, layer: Layer) -> Option<&str> {
    match layer {
        Layer::Slide => Some(entry.part.as_str()),
        Layer::Layout => entry.layout.as_deref(),
        Layer::Master => entry.master.as_deref(),
        Layer::Notes => entry.notes.as_deref(),
    }
}

impl Fitting<'_> {
    /// The media type of the picture `rel` names in `part`, where it is there and drawable.
    fn picture(&self, part: &str, rel: &str) -> Option<String> {
        let package = self.deck.package();
        let target = package.relationships(part).ok()?.get(rel)?.target_part.clone()?;
        package.read(&target).ok()??;
        let stated = package
            .content_types()
            .ok()
            .and_then(|t| t.of(&target).map(str::to_owned));
        let mime = stated.unwrap_or_else(|| "image/png".into());
        PICTURE_TYPES.contains(&mime.as_str()).then_some(mime)
    }

    fn paragraph(&self, p: &ResolvedParagraph, part: Option<&str>) -> Paragraph {
        let fields = FieldContext {
            slide_number: self.slide_number,
            now: self.now,
            language: self.language,
        };
        let mut properties = p.properties.clone();
        if let Some((rel, owner)) = &p.picture_bullet {
            let mime = owner.as_deref().or(part).and_then(|at| self.picture(at, rel));
            properties.bullet = mime.map(|mime| drawable::Bullet::Picture {
                data: String::new(),
                mime,
            });
        }
        Paragraph {
            runs: p
                .runs
                .iter()
                .map(|r| TextRun {
                    text: evaluate(r.field_type.as_deref(), &r.text, r.lang.as_deref(), &fields),
                    properties: r.properties.clone(),
                })
                .collect(),
            properties,
            end_properties: p.end.clone(),
        }
    }

    /// `body`, of a shape on `layer`, as the layout reads it.
    pub fn drawable(&self, body: &ResolvedBody, layer: Layer) -> TextBody {
        let part = part_of(self.entry, layer);
        TextBody {
            paragraphs: body.paragraphs.iter().map(|p| self.paragraph(p, part)).collect(),
            properties: body.properties.clone(),
        }
    }
}

fn custom_rect(look: &ShapeLook) -> Option<TextRect> {
    let rect = look.text_rect.as_ref()?;
    let (adjustments, guides) = match &rect.geometry {
        Some(GeometrySpec::Custom {
            adjustments, guides, ..
        }) => (adjustments.clone(), guides.clone()),
        _ => (Vec::new(), Vec::new()),
    };
    Some(TextRect {
        adjustments,
        guides,
        rect: rect.rect.clone(),
    })
}

struct Walk<'a, 'f> {
    fitting: &'f Fitting<'a>,
    rules: DrawingRules,
    out: Vec<TextFit>,
}

impl Walk<'_, '_> {
    fn element(&mut self, element: &Element, transform: Transform, scale: (f64, f64)) {
        match &element.kind {
            Kind::Shape(look) => self.shape(element, look, &transform, scale),
            Kind::Group { child, children } => {
                let (sx, sy) = group_scale(&transform, child);
                for c in children {
                    if is_uniform(sx, sy) {
                        self.element(c, c.transform, (scale.0 * sx, scale.1 * sy));
                    } else {
                        let frame = folded(&c.transform, (sx, sy), (child.offset_x, child.offset_y));
                        self.element(c, frame, scale);
                    }
                }
            }
            _ => {}
        }
    }

    fn shape(&mut self, element: &Element, look: &ShapeLook, transform: &Transform, scale: (f64, f64)) {
        let Some(body) = &look.text else {
            return;
        };
        let custom = custom_rect(look);
        let geometry = match (&look.geometry, &custom) {
            (Geometry::Preset { name, .. }, _) if name == "rect" => None,
            (Geometry::Preset { name, adjust }, _) => Some(TextGeometry::Preset(name, adjust)),
            (Geometry::Custom(_), Some(rect)) => Some(TextGeometry::Custom(rect)),
            (Geometry::Custom(_), None) => None,
        };
        let outline = look.outline.as_ref().map_or(0.0, |o| o.width);
        let frame = text_frame(transform, scale, geometry, outline, &self.rules);
        let text = self.fitting.drawable(body, element.layer);
        let laid = lay_out(&text, &frame, self.rules.layout(), self.fitting.measure);
        if laid.columns.is_empty() {
            return;
        }
        let layout = TextLayout {
            body: std::borrow::Cow::Owned(laid.body.into_owned()),
            frame: laid.frame,
            columns: laid.columns,
            stacked: laid.stacked,
        };
        self.out.push(TextFit {
            layer: element.layer,
            path: element.path.clone(),
            frame,
            layout,
        });
    }
}

/// Every text body `slide` shows, laid out, in drawing order (a body without text is left
/// out: it has no lines).
pub fn fit_slide(fitting: &Fitting<'_>, slide: &ResolvedSlide) -> Vec<TextFit> {
    let mut walk = Walk {
        fitting,
        rules: POWERPOINT,
        out: Vec::new(),
    };
    for element in &slide.elements {
        walk.element(element, element.transform, (1.0, 1.0));
    }
    walk.out
}
