//! Owns: fit and overflow -- every text body a resolved slide shows laid out in its frame, as
//! pptx2svg 0.3.10 lays it out and as PowerPoint draws the file as it stands: the resolved
//! body made drawable (each field evaluated for the slide, [`crate::fields`]; a picture
//! bullet whose image is missing or not drawable left out, as 0.3.10 leaves it), its frame
//! (the shape's, through its groups' scales and its geometry's text rectangle, as the painter
//! takes it: `ooxml_render::text::text_frame`), laid out by `ooxml_drawingml::layout` under
//! PowerPoint's rules (a stored `normAutofit` applied, the shape's extent kept), and the facts
//! read from it ([`TextFit`]): lines, the scale applied, the height the text takes against the
//! height it has; and every table's rows' heights as drawn ([`TableFit`]: each row grown to
//! its tallest single-row cell's text, `ooxml_drawingml::layout::table::row_heights`, the
//! function the painter draws the table with). A fitting given a deck's kept bodies
//! ([`crate::laid::LayoutMemo`]) lays out again only the bodies that changed.
//!
//! Must not: measure (the caller hands the measure in), paint, or lay out a graphic frame's
//! content (the painter's).

use crate::fields::{evaluate, Clock, FieldContext};
use crate::items::{ink, Rect};
use crate::laid::KeptLayouts;
use crate::opacity::PictureOpacity;
use crate::resolve::template::{ResolvedTemplate, TemplateKind};
use crate::resolve::{Element, Kind, Layer, ResolvedSlide, ShapeLook, TableLook};
use crate::room::{per_line, text_room, Height, NoRoom, Room};
use crate::text::{ResolvedBody, ResolvedParagraph};
use crate::text_chain::DEFAULT_SIZE;
use ooxml_drawingml::drawable::{self, Paragraph, RunProperties, TextBody, TextRect, TextRun, Transform};
use ooxml_drawingml::layout::table::TableNeeds;
use ooxml_drawingml::layout::{lay_out, vertical, LineContent, TextLayout};
use ooxml_drawingml::source::{Geometry, GeometrySpec};
use ooxml_drawingml::units::{emu_to_px, px_to_emu};
use ooxml_fonts::OfficeTables;
use ooxml_numfmt::{Locale, EN_US};
use ooxml_render::element::{folded, group_scale, is_uniform};
use ooxml_render::geometry::TextGeometry;
use ooxml_render::text::text_frame_at;
use ooxml_render::{DrawingRules, POWERPOINT};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_text::DrawingMeasure;
use std::sync::Arc;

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
    /// The parts of the sheet and those above it, where its shapes' pictures are read.
    pub parts: SheetParts<'a>,
    /// The slide's number as shown; `None` on a template view, which is no slide (a
    /// slide-number field shows its own text there).
    pub slide_number: Option<i64>,
    /// The clock a date field shows.
    pub now: Clock,
    /// The caller's language (a date field without a measured one is drawn in it).
    pub language: Option<&'a str>,
    /// How a chart's numbers and dates are written (Word's `EngineOptions::numbers`): en-US
    /// unless the caller says.
    pub numbers: &'a Locale,
    /// The measure.
    pub measure: &'a dyn DrawingMeasure,
    /// The Office tables a chart's or a metafile's text is measured with (the font bundle's).
    pub office: &'a Arc<OfficeTables>,
    /// Where the bodies it lays out are kept across the deck's versions (`None`: each laid
    /// out every time).
    pub kept: Option<KeptLayouts<'a>>,
    /// Who reads the see-through parts of its pictures (`None`: nobody, each counts as opaque).
    pub pictures: Option<&'a dyn PictureOpacity>,
}

/// The part each layer of a sheet's shapes is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SheetParts<'a> {
    /// The slide's.
    pub slide: Option<&'a str>,
    /// The layout's.
    pub layout: Option<&'a str>,
    /// The master's.
    pub master: Option<&'a str>,
    /// The notes page's.
    pub notes: Option<&'a str>,
}

impl<'a> SheetParts<'a> {
    /// Slide `entry`'s parts.
    #[must_use]
    pub fn of_slide(entry: &'a SlideEntry) -> SheetParts<'a> {
        SheetParts {
            slide: Some(&entry.part),
            layout: entry.layout.as_deref(),
            master: entry.master.as_deref(),
            notes: entry.notes.as_deref(),
        }
    }

    /// A template view's parts: a layout and its master, or a master.
    #[must_use]
    pub fn of_template(template: &'a ResolvedTemplate) -> SheetParts<'a> {
        let own = Some(template.template.part.as_str());
        match template.kind {
            TemplateKind::Layout => SheetParts {
                layout: own,
                master: template.template.master.as_deref(),
                ..SheetParts::default()
            },
            TemplateKind::Master => SheetParts {
                master: own,
                ..SheetParts::default()
            },
        }
    }

    /// The sheet's own part: the slide's, else the template's.
    fn sheet(self) -> &'a str {
        self.slide.or(self.layout).or(self.master).unwrap_or_default()
    }

    /// The part of `layer`'s shapes.
    fn of(self, layer: Layer) -> Option<&'a str> {
        match layer {
            Layer::Slide => self.slide,
            Layer::Layout => self.layout,
            Layer::Master => self.master,
            Layer::Notes => self.notes,
        }
    }
}

impl<'a> Fitting<'a> {
    /// The fitting of slide `entry` of `deck` (its number from its position and
    /// `firstSlideNum`).
    pub fn new(
        deck: &'a Deck,
        entry: &'a SlideEntry,
        now: Clock,
        measure: &'a dyn DrawingMeasure,
        office: &'a Arc<OfficeTables>,
    ) -> Self {
        let position = deck.slides().iter().position(|e| e.id == entry.id).unwrap_or(0);
        Fitting {
            deck,
            parts: SheetParts::of_slide(entry),
            slide_number: Some(i64::try_from(position).unwrap_or(0) + deck.properties().first_slide_number),
            now,
            language: None,
            numbers: &EN_US,
            measure,
            office,
            kept: None,
            pictures: None,
        }
    }

    /// This fitting, its bodies kept in `kept` (each laid out again only where it, its frame
    /// or its measure changed).
    #[must_use]
    pub fn keeping(self, kept: KeptLayouts<'a>) -> Self {
        Fitting {
            kept: Some(kept),
            ..self
        }
    }

    /// The fitting of `template`'s view in `deck`: no slide number.
    pub fn template(
        deck: &'a Deck,
        template: &'a ResolvedTemplate,
        now: Clock,
        measure: &'a dyn DrawingMeasure,
        office: &'a Arc<OfficeTables>,
    ) -> Self {
        Fitting {
            deck,
            parts: SheetParts::of_template(template),
            slide_number: None,
            now,
            language: None,
            numbers: &EN_US,
            measure,
            office,
            kept: None,
            pictures: None,
        }
    }
}

/// One table's rows as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct TableFit {
    /// The layer its frame is on.
    pub layer: Layer,
    /// Its frame's index path in its part's tree.
    pub path: Vec<usize>,
    /// Each row's height, EMU in the table's own space: `a:tr@h`, or what the row's text needs
    /// where that is more.
    pub row_heights: Vec<f64>,
    /// What its cells' text needs, from which any row's height follows.
    pub needs: TableNeeds,
    /// Its cells with a word cut in two, by row and place in the row, from 0.
    pub broken: Vec<((usize, usize), Vec<Broken>)>,
}

impl TableFit {
    /// The fit of the table at `path` on `layer`, its rows stated `stated` EMU tall, whose cells need
    /// `needs`.
    fn of((layer, path): (Layer, Vec<usize>), stated: &[f64], needs: TableNeeds) -> TableFit {
        let broken = needs.cells.iter().map(|cell| {
            let words = cell.words.iter().map(|(p, word)| (*p, word));
            ((cell.row, cell.column), broken::told(words, |need| need))
        });
        TableFit {
            layer,
            path,
            row_heights: needs.heights(stated).iter().map(|h| h.height).collect(),
            broken: broken.filter(|(_, words)| !words.is_empty()).collect(),
            needs,
        }
    }

    /// The rows' heights added up, EMU: the table's drawn height.
    pub fn height(&self) -> f64 {
        self.row_heights.iter().sum()
    }

    /// Each row's height its text needs, EMU in the table's own space, the stated height left
    /// out.
    #[must_use]
    pub fn text_heights(&self) -> Vec<f64> {
        let rows = self.needs.heights(&vec![0.0; self.row_heights.len()]);
        rows.iter().map(|h| h.height).collect()
    }
}

/// One text body laid out: where it is, the layout, and the facts read from it.
#[derive(Debug, Clone, PartialEq)]
pub struct TextFit {
    /// The layer its shape is on.
    pub layer: Layer,
    /// Its shape's index path in its part's tree.
    pub path: Vec<usize>,
    /// The frame it is laid out in, EMU: its geometry's text rectangle in the shape's frame
    /// at its groups' scale.
    pub frame: Transform,
    /// The shape's frame at its groups' scale, EMU (width, height): what `frame` is cut from.
    pub outer: (f64, f64),
    /// Where `frame`'s top-left corner sits in the shape's frame at its groups' scale, EMU.
    pub area_offset: (f64, f64),
    /// The layout.
    pub layout: TextLayout<'static>,
    /// The words of it cut in two for want of width.
    pub broken: Vec<Broken>,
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

    /// How many characters a full line of it holds, on average.
    #[must_use]
    pub fn per_line(&self) -> usize {
        per_line(&self.layout)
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

impl Fitting<'_> {
    /// The media type of the picture `rel` names in `part`, where it is there and drawable.
    fn picture(&self, part: &str, rel: &str) -> Option<(String, f64)> {
        let package = self.deck.package();
        let target = package.relationships(part).ok()?.get(rel)?.target_part.clone()?;
        let proportion = ooxml_drawingml::picture_header::proportion(&package.read(&target).ok()??);
        let stated = package
            .content_types()
            .ok()
            .and_then(|t| t.of(&target).map(str::to_owned));
        let mime = stated.unwrap_or_else(|| "image/png".into());
        PICTURE_TYPES.contains(&mime.as_str()).then_some((mime, proportion))
    }

    fn paragraph(&self, p: &ResolvedParagraph, part: Option<&str>) -> Paragraph {
        let fields = FieldContext {
            slide_number: self.slide_number,
            now: self.now,
            language: self.language,
        };
        let mut properties = p.properties.clone();
        if let Some((rel, owner)) = &p.picture_bullet {
            let picture = owner.as_deref().or(part).and_then(|at| self.picture(at, rel));
            properties.bullet = picture.map(|(mime, proportion)| drawable::Bullet::Picture {
                data: std::sync::Arc::default(),
                mime,
                proportion,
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
        let part = self.parts.of(layer);
        let mut paragraphs: Vec<Paragraph> = Vec::with_capacity(body.paragraphs.len());
        for p in &body.paragraphs {
            let mut made = self.paragraph(p, part);
            if made.runs.is_empty() && made.end_properties.is_none() {
                made.end_properties = Some(unstated_end(paragraphs.last(), p.default_size));
            }
            paragraphs.push(made);
        }
        TextBody {
            paragraphs,
            properties: body.properties.clone(),
        }
    }
}

/// How an empty paragraph whose end the file does not state ends, `before` the one before it: as that
/// one does, in its stated end or its last run; the body's first at the size it inherits
/// (`powerpoint/observations/windows/breaks.json`, the boxes f; decision text-breaks-2026-12-30).
fn unstated_end(before: Option<&Paragraph>, inherited: f64) -> RunProperties {
    let of = |p: &Paragraph| p.end_properties.clone().or(p.runs.last().map(|r| r.properties.clone()));
    before.and_then(of).unwrap_or_else(|| RunProperties {
        font_size: Some(inherited),
        ..RunProperties::default()
    })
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

mod across;
mod broken;
mod smaller;
pub use across::{Across, Widths};
pub use broken::Broken;
pub use smaller::Less;

/// `laid` with a body of its own.
fn owned(laid: TextLayout<'_>) -> TextLayout<'static> {
    TextLayout {
        body: std::borrow::Cow::Owned(laid.body.into_owned()),
        typed: laid.typed,
        frame: laid.frame,
        columns: laid.columns,
        stacked: laid.stacked,
    }
}

struct Walk<'a, 'f> {
    fitting: &'f Fitting<'a>,
    /// Whether a body without text is kept too (laid out with no columns: its frame only).
    empty_too: bool,
    rules: DrawingRules,
    out: Vec<TextFit>,
    tables: Vec<TableFit>,
    /// The one shape or table to lay out (`None`: all).
    only: Option<Only<'f>>,
    /// That table as it was measured.
    table: Option<(drawable::Table, (f64, f64))>,
}

/// One shape or table of a slide, laid out alone.
#[derive(Clone, Copy)]
struct Only<'f> {
    path: &'f [usize],
    /// The text laid out in the shape instead of its own.
    text: Option<&'f dyn Fn(TextBody, (f64, f64)) -> TextBody>,
}

impl Walk<'_, '_> {
    fn element(&mut self, element: &Element, transform: Transform, scale: (f64, f64)) {
        let group = matches!(element.kind, Kind::Group { .. });
        let at = (element.layer, element.path.as_slice());
        if !group && self.only.is_some_and(|only| at != (Layer::Slide, only.path)) {
            return;
        }
        match &element.kind {
            Kind::Shape(look) => self.shape(element, look, &transform, scale),
            Kind::Table(look) => self.table(element, look, scale),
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

    fn table(&mut self, element: &Element, look: &TableLook, scale: (f64, f64)) {
        let cell = |c: &crate::resolve::TableCellLook| drawable::TableCell {
            text: (c.text.as_ref()).map(|t| self.fitting.drawable(t, element.layer)),
            grid_span: c.grid_span,
            row_span: c.row_span,
            h_merge: c.h_merge,
            v_merge: c.v_merge,
            ..drawable::TableCell::default()
        };
        let table = drawable::Table {
            columns: look.columns.clone(),
            rows: look
                .rows
                .iter()
                .map(|r| drawable::TableRow {
                    height: r.height,
                    cells: r.cells.iter().map(cell).collect(),
                })
                .collect(),
            ..drawable::Table::default()
        };
        let needs = TableNeeds::of(&table, self.rules.layout(), self.fitting.measure, scale);
        let stated: Vec<f64> = table.rows.iter().map(|r| r.height).collect();
        let place = (element.layer, element.path.clone());
        self.tables.push(TableFit::of(place, &stated, needs));
        if self.only.is_some() {
            self.table = Some((table, scale));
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
        let (frame, area_offset) = text_frame_at(transform, scale, geometry, outline, &self.rules);
        let mut text = self.fitting.drawable(body, element.layer);
        let other = self.only.and_then(|only| only.text);
        if let Some(other) = other {
            text = other(text, (frame.extent_width, frame.extent_height));
        }
        let (rules, measure) = (self.rules.layout(), self.fitting.measure);
        let lay = |text: &TextBody| owned(lay_out(text, &frame, rules, measure));
        let layout = match self.fitting.kept.filter(|_| other.is_none()) {
            Some(kept) => {
                let at = (self.fitting.parts.sheet(), element.layer, element.path.as_slice());
                kept.memo.laid(at, text, &frame, kept.measure, lay)
            }
            None => lay(&text),
        };
        if layout.columns.is_empty() && !self.empty_too {
            return;
        }
        let scale_of_groups = scale;
        let properties = &layout.body.properties;
        let turned = vertical(&properties.vert) || properties.vert == "vert270";
        let columns = properties.columns.max(1) as f64;
        // the extent the lines run along, the shape's `more` EMU larger
        let along = |more: f64| {
            let mut wider = *transform;
            let (extent, scale) = if turned {
                (&mut wider.extent_height, scale.1)
            } else {
                (&mut wider.extent_width, scale.0)
            };
            *extent += if scale == 0.0 { more } else { more / scale };
            let frame = text_frame_at(&wider, scale_of_groups, geometry, outline, &self.rules).0;
            if turned {
                frame.extent_height
            } else {
                frame.extent_width
            }
        };
        let lines = layout.columns.iter().flat_map(|c| &c.lines);
        let words = lines.filter_map(|l| Some((l.paragraph, l.broken.as_ref()?)));
        let broken = broken::told(words, |need| {
            broken::extent_for(need * columns, |more| along(more) - along(0.0))
        });
        self.out.push(TextFit {
            layer: element.layer,
            path: element.path.clone(),
            frame,
            outer: if scale.0 == 0.0 || scale.1 == 0.0 {
                (transform.extent_width, transform.extent_height)
            } else {
                (transform.extent_width * scale.0, transform.extent_height * scale.1)
            },
            area_offset,
            layout,
            broken,
        });
    }
}

/// Every text body `slide` shows, laid out, in drawing order (a body without text is left
/// out: it has no lines).
pub fn fit_slide(fitting: &Fitting<'_>, slide: &ResolvedSlide) -> Vec<TextFit> {
    walk(fitting, slide, false).out
}

/// Every text body `slide` shows, laid out, in drawing order, a body without text included
/// (its layout has no columns: only its frame).
pub fn fit_slide_bodies(fitting: &Fitting<'_>, slide: &ResolvedSlide) -> Vec<TextFit> {
    walk(fitting, slide, true).out
}

/// A table laid out alone ([`fit_table`]).
pub struct OneTable<'f> {
    /// Its rows as drawn and what its cells need.
    pub fit: TableFit,
    /// The table as measured, a cell not resolved ([`crate::resolve::resolve_table`]) without its text.
    pub table: drawable::Table,
    scale: (f64, f64),
    measure: &'f dyn DrawingMeasure,
}

impl<'f> OneTable<'f> {
    /// `table`, the frame at `place` (its layer and path), laid out by `measure` at its groups' `scale`.
    #[must_use]
    pub fn new(
        place: (Layer, Vec<usize>),
        table: drawable::Table,
        scale: (f64, f64),
        measure: &'f dyn DrawingMeasure,
    ) -> Self {
        let stated: Vec<f64> = table.rows.iter().map(|r| r.height).collect();
        let needs = TableNeeds::of(&table, POWERPOINT.layout(), measure, scale);
        OneTable {
            fit: TableFit::of(place, &stated, needs),
            table,
            scale,
            measure,
        }
    }
}

impl OneTable<'_> {
    /// Each row's stored height, EMU.
    #[must_use]
    pub fn stated(&self) -> Vec<f64> {
        self.table.rows.iter().map(|r| r.height).collect()
    }

    /// How many columns its grid has.
    #[must_use]
    pub fn columns(&self) -> usize {
        self.table.columns.len()
    }

    /// The text of the cell at `row` and place `column` in it; `None` where a merged cell covers it.
    #[must_use]
    pub fn text(&self, (row, column): (usize, usize)) -> Option<&TextBody> {
        let cell = self.cell((row, column))?;
        (!cell.h_merge && !cell.v_merge).then_some(cell.text.as_ref()?)
    }

    fn cell(&self, (row, column): (usize, usize)) -> Option<&drawable::TableCell> {
        self.table.rows.get(row)?.cells.get(column)
    }

    /// The size of the text of row `row`, points: the largest of its paragraphs with text; of a row
    /// without any, the largest its cells give what is typed in them.
    #[must_use]
    pub fn text_size(&self, row: usize) -> f64 {
        self.table.rows.get(row).map_or(DEFAULT_SIZE, smaller::row_size)
    }

    /// The rows the cell stands in: its own and those it spans.
    #[must_use]
    pub fn rows_of(&self, at: (usize, usize)) -> std::ops::Range<usize> {
        let span = self
            .cell(at)
            .map_or(1, |c| usize::try_from(c.row_span).unwrap_or(1).max(1));
        at.0..(at.0 + span).min(self.table.rows.len())
    }

    /// The width of the cell's text, EMU as drawn on the slide.
    #[must_use]
    pub fn width_of(&self, (row, column): (usize, usize)) -> f64 {
        let span = self.cell((row, column)).map_or(1, |c| c.grid_span);
        self.table.cell_width(column, span) * self.scale.0
    }

    /// What the cell's text is laid out in, its rows `height` EMU tall together (in the table's own
    /// space).
    fn frame_of(&self, at: (usize, usize), height: f64) -> Transform {
        Transform {
            extent_width: self.width_of(at),
            extent_height: height * self.scale.1,
            ..Transform::default()
        }
    }

    /// Where the cell stands in the table, its rows as drawn and with all it covers, EMU in the table's
    /// own space.
    #[must_use]
    pub fn place_of(&self, at: (usize, usize)) -> Rect {
        let rows = |to: usize| self.fit.row_heights.iter().take(to).sum::<f64>();
        let left: f64 = self.table.columns.iter().take(at.1).sum();
        let span = self.cell(at).map_or(1, |c| c.grid_span);
        let spanned = self.rows_of(at);
        let right = left + self.table.cell_width(at.1, span);
        (left, rows(spanned.start), right, rows(spanned.end))
    }

    /// The cell's text laid out where it stands in the table, whose frame is `own` EMU wide and high; `None`
    /// where a merged cell covers it or it has no text.
    pub(crate) fn cell_fit(&self, at: (usize, usize), own: (f64, f64)) -> Option<TextFit> {
        let text = self.text(at)?;
        let (left, top, _, bottom) = self.place_of(at);
        let frame = self.frame_of(at, bottom - top);
        let (sx, sy) = self.scale;
        Some(TextFit {
            layer: self.fit.layer,
            path: self.fit.path.clone(),
            outer: (own.0 * sx, own.1 * sy),
            area_offset: (left * sx, top * sy),
            layout: owned(lay_out(text, &frame, POWERPOINT.layout(), self.measure)),
            broken: Vec::new(),
            frame,
        })
    }

    /// Where the visible lines of the cell's text are, its rows `height` EMU tall together (in the table's
    /// own space): left, top, right and bottom from the cell's corner, EMU; `None` where it has none, or
    /// they are turned or in columns.
    #[must_use]
    pub fn ink(&self, at: (usize, usize), height: f64) -> Option<Rect> {
        let text = self.text(at)?;
        let frame = self.frame_of(at, height);
        let level = text.properties.vert == "horz" && text.properties.columns <= 1;
        let layout = level.then(|| lay_out(text, &frame, POWERPOINT.layout(), self.measure))?;
        let [_, seen] = ink(&layout)?;
        let (left, top, right, bottom) = seen?;
        let (sx, sy) = self.scale;
        let emu = |px: f64, scale: f64| px_to_emu(px) / if scale == 0.0 { 1.0 } else { scale };
        Some((emu(left, sx), emu(top, sy), emu(right, sx), emu(bottom, sy)))
    }

    /// How much of `text` in the cell keeps it no taller than `height` EMU (in the table's own
    /// space), and how many of its characters a line holds.
    pub fn room(&self, at: (usize, usize), text: &TextBody, height: f64) -> (Result<Room, NoRoom>, usize) {
        let frame = self.frame_of(at, height);
        let layout = lay_out(text, &frame, POWERPOINT.layout(), self.measure);
        let room = if text.properties.vert == "horz" {
            let height = Height {
                available: px_to_emu(layout.frame.1).round_ties_even() as i64,
                insets: emu_to_px(text.properties.margin_top + text.properties.margin_bottom),
                allowance: false,
            };
            text_room(&layout, height)
        } else {
            Err(NoRoom::Turned)
        };
        (room, per_line(&layout))
    }
}

/// The table at `path` on `slide`, nothing else of the slide laid out.
pub fn fit_table<'f>(fitting: &'f Fitting<'_>, slide: &ResolvedSlide, path: &[usize]) -> Option<OneTable<'f>> {
    let only = Only { path, text: None };
    let mut walked = walk_only(fitting, slide, false, Some(only));
    let (table, scale) = walked.table.take()?;
    Some(OneTable {
        fit: walked.tables.pop()?,
        table,
        scale,
        measure: fitting.measure,
    })
}

/// The shape at `path` on `slide` with the text `text` makes of its own
/// and its text area's size (EMU), laid out; nothing else
/// of the slide is, and nothing is kept.
pub fn fit_shape_with(
    fitting: &Fitting<'_>,
    slide: &ResolvedSlide,
    path: &[usize],
    text: &dyn Fn(TextBody, (f64, f64)) -> TextBody,
) -> Option<TextFit> {
    let only = Only { path, text: Some(text) };
    walk_only(fitting, slide, true, Some(only)).out.pop()
}

/// Every table `slide` shows, its rows as drawn, in drawing order.
pub fn fit_tables(fitting: &Fitting<'_>, slide: &ResolvedSlide) -> Vec<TableFit> {
    walk(fitting, slide, false).tables
}

/// Every text body and every table `slide` shows, from one walk.
pub fn fit_bodies_and_tables(fitting: &Fitting<'_>, slide: &ResolvedSlide) -> (Vec<TextFit>, Vec<TableFit>) {
    let walked = walk(fitting, slide, false);
    (walked.out, walked.tables)
}

fn walk<'a, 'f>(fitting: &'f Fitting<'a>, slide: &ResolvedSlide, empty_too: bool) -> Walk<'a, 'f> {
    walk_only(fitting, slide, empty_too, None)
}

fn walk_only<'a, 'f>(
    fitting: &'f Fitting<'a>,
    slide: &ResolvedSlide,
    empty_too: bool,
    only: Option<Only<'f>>,
) -> Walk<'a, 'f> {
    let mut walk = Walk {
        fitting,
        empty_too,
        rules: POWERPOINT,
        out: Vec::new(),
        tables: Vec::new(),
        only,
        table: None,
    };
    for element in &slide.elements {
        walk.element(element, element.transform, (1.0, 1.0));
    }
    walk
}
