//! Owns: a laid-out chart made ready to weigh ([`Pieces`]): each of its texts with its name, its
//! runs' colours and sizes, where its ink lies and what the chart draws behind it, all in the
//! chart's own frame; and the colours a fix may take.
//!
//! Must not: weigh a text, or know where the chart stands on its slide.

use super::super::alike::Scope;
use super::super::covers::Outline;
use super::super::{cells, Beneath, Candidate};
use crate::checks::chart_labels::{self, ChartLabels};
use crate::read::compact::Drawn;
use ooxml_chart::data::{axis_name_at, series_indices};
use ooxml_chart::layout::parts::{text_ink, ChartPart, TextPart};
use ooxml_chart::rules::POWERPOINT;
use ooxml_drawingml::drawable::{Colour, Element as Drawable, Fill};
use ooxml_fonts::OfficeTables;
use ooxml_slides_layout::items::Rect;
use ooxml_slides_render::LaidChart;
use ooxml_xml::Element;
use serde_json::Value;

/// The parts of a text's height it is cut in.
const DOWN: f64 = 3.0;

/// A run of a chart's text.
struct Run {
    text: String,
    /// The line of its text it is on.
    line: usize,
    latin: Option<String>,
    symbol: Option<String>,
    colour: String,
    size: Option<f64>,
    bold: bool,
}

/// One text of a chart, ready to weigh in its colour or in another.
pub(crate) struct Piece {
    pub part: String,
    pub scope: Scope,
    /// The `part` of `set_text_style` that colours it.
    pub styled: &'static str,
    pub words: String,
    runs: Vec<Run>,
    /// What the chart draws behind it, topmost first.
    pub own: Vec<Beneath>,
    /// Where its ink lies, and the cells it is cut in, EMU in the chart's frame.
    pub ink: Rect,
    pub cells: Vec<Rect>,
}

impl Piece {
    /// Its runs as they are weighed, in `colour` where one is given.
    pub fn runs(&self, colour: Option<&str>) -> Vec<Drawn<'_>> {
        let mut out = Vec::with_capacity(self.runs.len());
        for run in &self.runs {
            let weight = run.text.trim().chars().count();
            out.push(Drawn {
                text: &run.text,
                paragraph: run.line,
                latin: run.latin.as_deref(),
                symbol: run.symbol.as_deref(),
                weight,
                has_text: weight > 0,
                size: run.size,
                bold: run.bold,
                italic: false,
                colour: Some((colour.unwrap_or(&run.colour).to_owned(), String::new())),
                written: None,
            });
        }
        out
    }
}

/// A chart ready to weigh.
pub(crate) struct Pieces {
    /// Its texts, in drawing order.
    pub texts: Vec<Piece>,
    /// Its axes whose labels do not fit, of a chart anywhere.
    pub labels: Vec<ChartLabels>,
    /// The colours a fix may take, the best first, each as `edit_chart` takes it and as drawn.
    pub colours: Vec<(&'static str, String)>,
}

impl Pieces {
    /// The one size, points, all text `styled` so is drawn at, where it is one.
    pub fn size(&self, styled: &str) -> Option<Value> {
        let runs = self.texts.iter().filter(|p| p.styled == styled).flat_map(|p| &p.runs);
        let mut sizes = runs.map(|run| run.size);
        let first = sizes.next()??;
        #[allow(clippy::cast_possible_truncation, reason = "a whole number of points")]
        let whole = first as i64;
        let one = sizes.all(|size| size == Some(first));
        one.then(|| {
            if first.fract() == 0.0 {
                Value::from(whole)
            } else {
                Value::from(first)
            }
        })
    }

    /// The chart `chart` of the part `root`.
    pub fn of(chart: &LaidChart, root: &Element, office: &OfficeTables) -> Pieces {
        let series = series_indices(root);
        let numbered = |wanted: Option<i64>| {
            let wanted = wanted?;
            series.iter().position(|index| *index == wanted)
        };
        let axis = |place: Option<usize>| place.and_then(|place| axis_name_at(root, place)).unwrap_or("secondary");
        // a part's name, what makes its texts alike and what colours them
        let named = |part: ChartPart| {
            Some(match part {
                ChartPart::Title => ("title".to_owned(), Scope("title", ""), "title"),
                ChartPart::AxisTitle(place) => {
                    let name = axis(place);
                    (format!("axis_title:{name}"), Scope("axis_title", name), "axis_titles")
                }
                ChartPart::AxisLabel { axis: place, .. } => {
                    let name = axis(place);
                    (format!("axis:{name}"), Scope("axis", name), "axis_labels")
                }
                ChartPart::Legend { series, point } => {
                    let name = match (point, series) {
                        (Some(point), _) => format!("legend:{point}"),
                        (None, Some(_)) => format!("legend:{}", numbered(series)?),
                        (None, None) => "legend".to_owned(),
                    };
                    (name, Scope("legend", ""), "legend")
                }
                ChartPart::Label { series, point } => {
                    let name = format!("label:{}/{point}", numbered(series)?);
                    (name, Scope("label", ""), "data_labels")
                }
            })
        };
        let lines = chart.laid.texts.chunk_by(|a, b| a.part == b.part);
        let pieces = lines.filter_map(|lines| {
            let (part, scope, styled) = named(lines.first()?.part)?;
            piece(chart, lines, office, (part, scope, styled))
        });
        Pieces {
            texts: pieces.collect(),
            labels: chart_labels::of_chart("", root, &chart.laid.crowded),
            colours: colours(chart),
        }
    }
}

/// One text of the chart, its `lines`, named `named`; `None` where it shows no word.
fn piece(
    chart: &LaidChart,
    lines: &[TextPart],
    office: &OfficeTables,
    (part, scope, styled): (String, Scope, &'static str),
) -> Option<Piece> {
    let elements = &chart.laid.elements;
    let (mut words, mut runs, mut ink) = (Vec::new(), Vec::new(), None::<Rect>);
    for (at, line) in lines.iter().enumerate() {
        let Some(Drawable::Shape(shape)) = elements.get(line.element) else {
            continue;
        };
        let text = shape.text.iter().flat_map(|b| &b.paragraphs).flat_map(|p| &p.runs);
        let mut said = String::new();
        for run in text {
            said.push_str(&run.text);
            let look = &run.properties;
            runs.push(Run {
                text: run.text.clone(),
                line: at,
                latin: look.font_family.clone(),
                symbol: look.font_family_sym.clone().filter(|f| !f.is_empty()),
                colour: look.colour.as_ref().map_or_else(String::new, |c| c.hex.to_uppercase()),
                size: look.font_size,
                bold: look.bold,
            });
        }
        words.push(said);
        if let Some(own) = text_ink(office, &POWERPOINT, shape) {
            ink = Some(ink.map_or(own, |all| {
                (all.0.min(own.0), all.1.min(own.1), all.2.max(own.2), all.3.max(own.3))
            }));
        }
    }
    let words = words.join(" ");
    if words.trim().is_empty() {
        return None;
    }
    let ink = ink?;
    let cut = cells(ink, (ink.3 - ink.1) / DOWN);
    let own_box = lines.first().and_then(|l| l.fill.as_deref()).map(fill_of);
    let mut own: Vec<Beneath> = own_box.into_iter().collect();
    let before = lines.first()?.element;
    for element in elements.iter().take(before).rev() {
        let Drawable::Shape(shape) = element else { continue };
        let Some(fill) = shape.fill.as_ref().filter(|f| !matches!(f, Fill::None)) else {
            continue;
        };
        if !Outline::meets(shape, ink) {
            continue;
        }
        let outline = Outline::of(shape);
        let covered: Vec<bool> = cut
            .iter()
            .map(|(l, t, r, b)| outline.holds(((l + r) / 2.0, (t + b) / 2.0)))
            .collect();
        if covered.iter().any(|c| *c) {
            own.push(match fill_of(fill) {
                Beneath::Colours(colours) => Beneath::Cut(colours, covered),
                told => told,
            });
        }
    }
    Some(Piece {
        part,
        scope,
        styled,
        words,
        runs,
        own,
        ink,
        cells: cut,
    })
}

/// The colours a fix may take, the best first: the theme's text and background colour as the
/// chart shows them, then black and white; each as `edit_chart` takes it, and as drawn.
fn colours(chart: &LaidChart) -> Vec<(&'static str, String)> {
    let theme = ["text1", "background1"].into_iter().zip([&chart.text, &chart.ground]);
    let theme = theme.filter_map(|(name, colour)| Some((name, colour.as_ref()?.hex.to_uppercase())));
    theme
        .chain(["#000000", "#FFFFFF"].map(|hex| (hex, hex.to_owned())))
        .collect()
}

/// A fill the chart draws, as contrast weighs it: a picture cannot be told.
fn fill_of(fill: &Fill) -> Beneath {
    let of = |c: &Colour| -> Candidate { (c.hex.to_uppercase(), c.alpha) };
    Beneath::Colours(match fill {
        Fill::Solid(colour) => vec![of(colour)],
        Fill::Gradient(gradient) => gradient.stops.iter().map(|s| of(&s.colour)).collect(),
        Fill::Pattern {
            foreground, background, ..
        } => vec![of(foreground), of(background)],
        Fill::Image { .. } => return Beneath::Opaque,
        Fill::None => Vec::new(),
    })
}
