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
//! - its numbers and dates in the caller's locale ([`ooxml_slides_layout::Fitting::numbers`]), as PowerPoint
//!   writes them in the computer's, whatever the chart's `c:lang` or a code's `[$-413]` says of
//!   the separators (powerpoint/observations/chart-locale-powerpoint.json);
//! - a rich title's text as a plain text box's, laid out as the slide's text is.
//!
//! A chart that does not read, holds no kind the layout draws, or has no area is drawn as
//! the empty frame 0.3.10 draws (the caller's).
//!
//! Must not: resolve inheritance (the chart's resolution does), or paint.

use super::{faces, Lowering, Scope};
use ooxml_chart::layout::text::east_asian_family;
use ooxml_chart::layout::{
    accent_colours, chart_text_body, drawable_plots, lay_out, office_2007, sources::default_font_size, ChartInput,
    ChartStyle, Laid, Resolve,
};
use ooxml_chart::model::Chart;
use ooxml_chart::rules::POWERPOINT;
use ooxml_colour::SourceColour;
use ooxml_drawingml::drawable::{
    Colour, Element, Fill, Group, Outline, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform,
};
use ooxml_drawingml::source;
use ooxml_drawingml::text::{Capitals, Kern, TextBody as SourceBody};
use ooxml_drawingml::tree::Node;
use ooxml_opc::Package;
use ooxml_slides_layout::chart::ChartScope;
use ooxml_slides_layout::resolve::{Element as Resolved, Layer, SheetContext};
use ooxml_slides_layout::text;
use std::sync::Arc;

/// EMU a point.
const EMU_PER_POINT: f64 = 12_700.0;
/// The automatic title of a `c:title` without text, in en-US (the words of
/// chart-auto-title-2026-12-09's observation).
const DEFAULT_TITLE: &str = "Chart Title";

/// A chart laid out in its frame, with the theme's text and background colour as it shows them.
pub struct LaidChart {
    /// The layout.
    pub laid: Laid,
    /// The text colour (`tx1`).
    pub text: Option<Colour>,
    /// The background colour (`bg1`).
    pub ground: Option<Colour>,
}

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
            // the chart's layout measures the letters typed, at their face's own advances, kerned from
            // the size `rich` says
            for run in &mut paragraph.runs {
                run.properties.capitals = Capitals::None;
                if let Kern::From(kern) = run.properties.kern {
                    run.properties.kern = Kern::ExactFrom(kern);
                }
            }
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
        let mut children = self.chart_laid(element, scope)?.laid.elements;
        name_east_asian_faces(&mut children);
        let (width, height) = (element.transform.extent_width, element.transform.extent_height);
        Some(Element::Group(Box::new(Group {
            transform: element.transform,
            child_transform: Transform::of(0.0, 0.0, width, height),
            children,
            effects: None,
            meta: self.meta(element, scope, None),
        })))
    }

    /// The chart `element` (a frame of the sheet's own tree) shows, laid out in its frame;
    /// `None` where it does not read, holds nothing the layout draws, or has no area.
    pub(crate) fn laid_chart(&self, element: &Resolved) -> Option<LaidChart> {
        self.chart_laid(element, self.sheet(element.layer)?)
    }

    fn chart_laid(&self, element: &Resolved, scope: Scope<'_>) -> Option<LaidChart> {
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
        let sheet = SheetContext::new(self.deck, self.fitting.office, own).ok()??;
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
            style: chart_style(&resolution.scope, &chart, package),
            resolve: &resolution,
            rules: &POWERPOINT,
            locale: self.fitting.numbers,
            default_title: Some(DEFAULT_TITLE.to_owned()),
            office: Arc::clone(self.fitting.office),
        };
        Some(LaidChart {
            laid: lay_out(&input),
            text: scheme(&resolution.scope, "tx1"),
            ground: scheme(&resolution.scope, "bg1"),
        })
    }
}

/// A theme colour in the chart's colours.
fn scheme(scope: &ChartScope<'_>, slot: &str) -> Option<Colour> {
    let slot = SourceColour::Scheme {
        slot: slot.into(),
        transforms: Vec::new(),
    };
    scope.colours().resolve(&slot).ok().flatten().map(Colour::from)
}

/// The chart's text and series defaults in PowerPoint (`_chart_style`), measured on
/// `authoring-integration.pptx` and `real-financial-report.pptx`: the theme's minor Latin
/// face at the chart's size, `tx1`, the accents, and the East Asian face of the theme's body
/// collection before its heading's (its `a:ea`, then its Japanese face); under Office's chart
/// style (`c14:style`), its grey lines (chart-style-line-2026-12-09); and the theme's first line,
/// whose width others follow (chart-line-widths-2026-12-30).
fn chart_style(scope: &ChartScope<'_>, chart: &Chart, package: &Package) -> ChartStyle {
    let fonts = scope.fonts();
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
        font_size: default_font_size(chart),
        colour: scheme(scope, "tx1").unwrap_or_else(|| Colour::opaque("#000000")),
        accents: accent_colours(|slot| scheme(scope, slot)),
        font_family_ea,
        office_2007: office_2007(package),
        line_colour: chart.chart_style.then(|| format!("#{}", POWERPOINT.chart_style_line)),
        first_line: scope.first_line(),
    }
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
