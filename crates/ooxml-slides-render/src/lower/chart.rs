//! Owns: a chart on a slide (`c:chart` in a graphic frame) lowered as pptx2svg 0.3.10's
//! `_resolve_chart` lowers it: its part related from the part the frame sits in, laid out by
//! `ooxml-chart` under PowerPoint's rules ([`ooxml_chart::rules::POWERPOINT`]) in the frame's
//! own space, as a group in the frame:
//! - the text and series defaults of `_chart_style`: the theme's minor face and East Asian
//!   face, the size the chart's `c:txPr` states or 10 pt, `tx1`, the accents, Office 2007's
//!   tick marks where the deck was written by it;
//! - colours, fills and lines through the chart's resolution on the slide
//!   ([`ooxml_slides_layout::chart`]: its `c:clrMapOvr` over the master's map, else the
//!   slide's colours), a picture fill loaded from the chart's part;
//! - a rich title's text as a plain text box's, laid out as the slide's text is.
//!
//! A chart that does not read, holds no kind the layout draws, or has no area is drawn as
//! the empty frame 0.3.10 draws (the caller's).
//!
//! Must not: resolve inheritance (the chart's resolution does), or paint.

use super::{faces, Lowering, Scope};
use ooxml_chart::layout::text::east_asian_family;
use ooxml_chart::layout::{
    accent_colours, chart_text_body, drawable_plots, lay_out, sources::default_font_size, written_by_office_2007,
    ChartInput, ChartStyle, Resolve,
};
use ooxml_colour::SourceColour;
use ooxml_drawingml::drawable::{
    Colour, Element, Fill, Group, Outline, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform,
};
use ooxml_drawingml::source;
use ooxml_drawingml::text::TextBody as SourceBody;
use ooxml_drawingml::tree::Node;
use ooxml_opc::Package;
use ooxml_slides_layout::chart::ChartScope;
use ooxml_slides_layout::resolve::{Element as Resolved, Layer, SheetContext};
use ooxml_slides_layout::text;
use ooxml_xml::view::{self, child};

/// EMU a point.
const EMU_PER_POINT: f64 = 12_700.0;
/// The package relationship naming `docProps/app.xml`.
const EXTENDED_PROPERTIES: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties";

/// One chart's resolution as the layout asks for it.
struct SlideChart<'a> {
    lowering: &'a Lowering<'a>,
    scope: ChartScope<'a>,
    layer: Layer,
}

impl Resolve for SlideChart<'_> {
    fn fill(&self, fill: Option<&source::Fill>) -> Option<Fill> {
        self.lowering.fill(&self.scope.fill(fill?)?)
    }

    fn outline(&self, outline: Option<&source::Outline>) -> Option<Outline> {
        self.scope.outline(outline?).as_ref().map(super::paint::outline)
    }

    fn text(&self, rich: Option<&SourceBody>, text: &str, size: f64, align: &str) -> TextBody {
        let Some(rich) = rich else {
            return TextBody {
                paragraphs: vec![Paragraph {
                    runs: vec![TextRun {
                        text: text.to_owned(),
                        properties: RunProperties {
                            font_size: Some(size),
                            ..RunProperties::default()
                        },
                    }],
                    properties: ParagraphProperties::aligned(align),
                    end_properties: None,
                }],
                properties: chart_text_body(),
            };
        };
        let mut body = self.lowering.fitting.drawable(&self.scope.text(rich), self.layer);
        for paragraph in &mut body.paragraphs {
            paragraph.properties.alignment = Some(align.to_owned());
        }
        body.properties = chart_text_body();
        body
    }

    fn typeface(&self, face: &str) -> Option<String> {
        text::typeface(self.scope.fonts(), Some(face))
    }
}

impl Lowering<'_> {
    /// The chart `element` shows, laid out in its frame; `None` where it does not read,
    /// holds nothing the layout draws, or has no area.
    pub(super) fn chart(&self, element: &Resolved, scope: Scope<'_>) -> Option<Element> {
        let Some(Node::Frame(frame)) = Self::node(element, scope) else {
            return None;
        };
        let package = self.deck.package();
        let part = package
            .relationships(scope.part)
            .ok()?
            .get(frame.fallback.as_deref()?)?
            .target_part
            .clone()?;
        let tree = package.tree(&part).ok()??;
        let chart = ooxml_chart::chart_space(tree.root())?;
        let plots = drawable_plots(&chart);
        let (width, height) = (element.transform.extent_width, element.transform.extent_height);
        if plots.is_empty() || width <= 0.0 || height <= 0.0 {
            return None;
        }
        let own = self.parts.slide.or(self.parts.layout).or(self.parts.master)?;
        let sheet = SheetContext::new(self.deck, own).ok()??;
        let resolution = SlideChart {
            lowering: self,
            scope: sheet.chart(chart.color_map_override.as_deref(), &part),
            layer: element.layer,
        };
        let input = ChartInput {
            chart: &chart,
            plot: plots.first().copied()?,
            plots: plots.clone(),
            width_pt: width / EMU_PER_POINT,
            height_pt: height / EMU_PER_POINT,
            style: chart_style(&resolution.scope, default_font_size(&chart), package),
            resolve: &resolution,
            rules: &ooxml_chart::rules::POWERPOINT,
            locale: &ooxml_numfmt::Locale::default(),
            default_title: None,
        };
        let mut children = lay_out(&input).elements;
        name_east_asian_faces(&mut children);
        Some(Element::Group(Box::new(Group {
            transform: element.transform,
            child_transform: Transform::of(0.0, 0.0, width, height),
            children,
            meta: self.meta(element, scope, None),
        })))
    }
}

/// The chart's text and series defaults in PowerPoint (`_chart_style`), measured on
/// `authoring-integration.pptx` and `real-financial-report.pptx`: the theme's minor Latin
/// face at the chart's size, `tx1`, the accents, and the East Asian face of the theme's body
/// collection before its heading's (its `a:ea`, then its Japanese face).
fn chart_style(scope: &ChartScope<'_>, font_size: f64, package: &Package) -> ChartStyle {
    let fonts = scope.fonts();
    let scheme = |slot: &str| {
        let slot = SourceColour::Scheme {
            slot: slot.into(),
            transforms: Vec::new(),
        };
        scope.colours().resolve(&slot).ok().flatten().map(Colour::from)
    };
    let japanese = |c: &ooxml_drawingml::read::theme::FontCollection| {
        c.scripts.iter().find(|(s, _)| s == "Jpan").map(|(_, f)| f.clone())
    };
    let font_family_ea = fonts.and_then(|f| {
        let (minor_jp, major_jp) = (japanese(&f.minor), japanese(&f.major));
        east_asian_family(&[
            f.minor.east_asian.as_deref(),
            minor_jp.as_deref(),
            f.major.east_asian.as_deref(),
            major_jp.as_deref(),
        ])
    });
    ChartStyle {
        font_family: fonts.and_then(|f| f.minor.latin.clone()).filter(|s| !s.is_empty()),
        font_size,
        colour: scheme("tx1").unwrap_or_else(|| Colour::opaque("#000000")),
        accents: accent_colours(scheme),
        font_family_ea,
        office_2007: written_by_office_2007(app_version(package).as_deref()),
        line_colour: None,
    }
}

/// `AppVersion` from the deck's extended properties, found through the package's own
/// relationship (`read_app_version`).
fn app_version(package: &Package) -> Option<String> {
    let rels = package.relationships("").ok()?;
    let part = rels
        .iter()
        .find(|r| r.rel_type == EXTENDED_PROPERTIES)?
        .target_part
        .clone()?;
    let tree = package.tree(&part).ok()??;
    let node = child(tree.root(), "AppVersion")?;
    Some(view::text(node).trim().to_owned()).filter(|t| !t.is_empty())
}

/// Each run of the chart's shapes with East Asian text naming the face that draws it, as the
/// slide's own text does ([`faces`]).
fn name_east_asian_faces(elements: &mut [Element]) {
    for element in elements {
        match element {
            Element::Shape(shape) => {
                if let Some(body) = shape.text.as_mut() {
                    faces::name_east_asian_faces(body);
                }
            }
            Element::Group(group) => name_east_asian_faces(&mut group.children),
            Element::Connector(_) | Element::Image(_) | Element::Table(_) => {}
        }
    }
}
