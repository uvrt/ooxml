//! Owns: the checks' facts about a slide's charts (pptx-agent 0.1's `chart_text`): each chart
//! whose shown rich title states no font, with the `edit_chart` call that states it
//! (`chart_title_font`, [`title_font_fix`]); and the size each piece of a chart's text is
//! drawn at, with where it comes from ([`chart_text`], for `small_text`): its title, axis
//! titles, axis labels, data labels and legend, by the cascade the chart layout draws with
//! (`ooxml_chart::layout::sources`). The chart part is read through ooxml-chart's model.
//!
//! Must not: change the deck, or decide how a chart is drawn (`ooxml_chart::layout`).

use crate::read::sheet::Sheet;
use ooxml_base::pyfmt::{fixed6_trimmed, round2};
use ooxml_chart::edit::create::POWERPOINT_LOOK;
use ooxml_chart::layout::consts::DEFAULT_CHART_FONT_PT;
use ooxml_chart::layout::sources::{powerpoint_auto_title_size, title_states_no_font};
use ooxml_chart::model::{Chart, ChartText, DataLabels};
use ooxml_chart::read::chart_space;
use ooxml_drawingml::text::{ListStyle, TextBody};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};

/// The theme's body font, as `edit_chart`'s `style.font` names it.
const THEME_FONT: &str = "+mn-lt";

/// The parts of a chart's text, named as `edit_chart`'s `set_text_style` names them.
pub(super) const PARTS: [&str; 5] = ["title", "axis_titles", "axis_labels", "data_labels", "legend"];
/// What PowerPoint draws a title in when nothing on the way states a size.
const TITLE_DEFAULT: f64 = 18.0;

/// One piece of a chart's text: its part ([`PARTS`]), the size it is drawn at, points, and
/// where that size comes from.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PieceSize {
    pub part: &'static str,
    pub size: f64,
    pub source: String,
}

/// What the checks say of the text in a slide's charts.
pub(super) struct ChartTexts {
    /// Each chart's path, address and the size of each piece of its text; none where no size is
    /// asked.
    pub pieces: Vec<(Vec<usize>, String, Vec<PieceSize>)>,
    /// The titles that state no font, each with the call that states it.
    pub titles: Vec<Value>,
}

/// The texts of the charts on the slide `entry`; their sizes where `sized`.
pub(super) fn texts(deck: &Deck, entry: &SlideEntry, sized: bool) -> ChartTexts {
    let found = charts(deck, &entry.part, entry.id);
    let defaults = deck.properties().default_text_style.as_ref();
    let titles = found
        .iter()
        .filter_map(|(_, address, chart)| title_font_fix(address, chart))
        .collect();
    let pieces = found
        .into_iter()
        .filter(|_| sized)
        .map(|(path, address, chart)| (path, address, chart_text(&chart, defaults)))
        .collect();
    ChartTexts { pieces, titles }
}

/// The charts of `part` (a slide), groups looked into: each frame's index path, its address
/// and its chart as the model reads it (a frame whose chart part is missing or unreadable
/// left out).
fn charts(deck: &Deck, part: &str, slide: u32) -> Vec<(Vec<usize>, String, Chart)> {
    let Ok(sheet) = Sheet::of(deck, part) else {
        return Vec::new();
    };
    sheet
        .shapes()
        .iter()
        .filter(|s| s.kind() == "graphicFrame")
        .filter_map(|s| {
            let local = s.local.as_deref()?;
            let chart = chart_of(deck, part, s.element)?;
            Some((s.path.clone(), format!("{slide}.{local}"), chart))
        })
        .collect()
}

/// The chart a graphic frame on `part` shows, read through ooxml-chart's model.
fn chart_of(deck: &Deck, part: &str, frame: &Element) -> Option<Chart> {
    let target = crate::charts::frame_chart_part(deck.package(), part, frame)?;
    let tree = deck.package().tree(&target).ok().flatten()?;
    chart_space(tree.root())
}

/// `chart_title_font`'s entry for a chart: the `edit_chart` call that states the font of its
/// shown rich title that states no face (0.1's `title_font_fix`), or `None`. The size is
/// stated where the title's runs state none: what `edit_chart add` writes for a new title.
fn title_font_fix(address: &str, chart: &Chart) -> Option<Value> {
    let title = chart.title.as_ref()?;
    if chart.auto_title_deleted || title.plain().is_none() || !title_states_no_font(chart) {
        return None;
    }
    let mut style = Map::new();
    style.insert("font".into(), Value::from(THEME_FONT));
    let sized = title.rich.as_ref().is_some_and(|rich| {
        rich.paragraphs
            .iter()
            .flat_map(|p| &p.runs)
            .any(|r| r.properties.as_ref().and_then(|p| p.size).is_some_and(|s| s != 0.0))
    });
    if !sized {
        style.insert("size".into(), Value::from(f64::from(POWERPOINT_LOOK.title) / 100.0));
    }
    style.insert("bold".into(), Value::from(false));
    Some(json!({
        "chart": address,
        "fix": {"action": "set_text_style", "target": address, "part": "title", "style": Value::Object(style)},
    }))
}

/// A `c:txPr`'s size: its first paragraph default's that is stated at all (0.1's `_txpr`).
fn stated(body: Option<&TextBody>) -> Option<f64> {
    body?
        .paragraphs
        .iter()
        .find_map(|p| p.properties.as_ref().and_then(|p| p.default_run.as_ref()))
        .and_then(|r| r.size)
        .filter(|s| *s != 0.0)
}

/// The text `chart` shows, one piece per part's place, in [`PARTS`] order (0.1's
/// `chart_text`); `defaults` the presentation's default text style, which a title falls back
/// to as a text box does.
fn chart_text(chart: &Chart, defaults: Option<&ListStyle>) -> Vec<PieceSize> {
    let wide = stated(chart.text_properties.as_ref());
    let labels = |bodies: &[(Option<&TextBody>, &str)]| label_size(bodies, wide);
    let piece = |part: &'static str, (size, source): (f64, String)| PieceSize { part, size, source };
    let mut out = Vec::new();
    if chart.title_stated {
        match &chart.title {
            None => out.push(piece("title", auto_title_size(chart, wide))),
            Some(title) => out.extend(
                title_sizes(title, chart.title_text_properties.as_ref(), defaults, "title")
                    .into_iter()
                    .map(|found| piece("title", found)),
            ),
        }
    }
    for axis in chart.axes.iter().filter(|a| !a.delete && a.title_stated) {
        let empty = ChartText::default();
        let title = axis.title.as_ref().unwrap_or(&empty);
        out.extend(
            title_sizes(title, axis.title_text_properties.as_ref(), defaults, "axis title")
                .into_iter()
                .map(|found| piece("axis_titles", found)),
        );
    }
    for axis in chart
        .axes
        .iter()
        .filter(|a| !a.delete && a.tick_label_position.as_deref() != Some("none"))
    {
        let which = match axis.kind.as_str() {
            "catAx" => "category",
            "valAx" => "value",
            "dateAx" => "date",
            "serAx" => "series",
            _ => "the",
        };
        let source = format!("the {which} axis' text properties");
        out.push(piece(
            "axis_labels",
            labels(&[(axis.text_properties.as_ref(), &source)]),
        ));
    }
    out.extend(data_label_sizes(chart, wide));
    if let Some(legend) = &chart.legend {
        out.push(piece(
            "legend",
            labels(&[(legend.text_properties.as_ref(), "the legend's text properties")]),
        ));
    }
    out
}

/// The size of labels' text: the innermost `c:txPr` of `bodies` that states one, else the
/// chart's own, else the chart default (0.1's `labels`).
fn label_size(bodies: &[(Option<&TextBody>, &str)], wide: Option<f64>) -> (f64, String) {
    for (body, source) in bodies {
        if let Some(points) = stated(*body) {
            return (points, (*source).to_owned());
        }
    }
    match wide {
        Some(points) => (points, "the chart's text properties".to_owned()),
        None => (
            DEFAULT_CHART_FONT_PT,
            format!("the chart default of {} pt", fixed6_trimmed(DEFAULT_CHART_FONT_PT)),
        ),
    }
}

/// The data labels' sizes, series by series, each shown point's after its series'.
fn data_label_sizes(chart: &Chart, wide: Option<f64>) -> Vec<PieceSize> {
    let labels = |bodies: &[(Option<&TextBody>, &str)]| label_size(bodies, wide);
    let piece_of = |part: &'static str, (size, source): (f64, String)| PieceSize { part, size, source };
    let mut out = Vec::new();
    for plot in &chart.plots {
        let group = plot.data_labels.as_ref();
        for series in &plot.series {
            let own = series.data_labels.as_ref();
            if shown(&[own, group]) {
                out.push(piece_of(
                    "data_labels",
                    labels(&[
                        (tp(own), "the series' data labels"),
                        (tp(group), "the chart's data labels"),
                    ]),
                ));
            }
            for (_, point) in own.map(|o| o.overrides.as_slice()).unwrap_or_default() {
                if !shown(&[Some(point), own, group]) {
                    continue;
                }
                let inherited = labels(&[
                    (point.text_properties.as_ref(), "a point's data label"),
                    (tp(own), "the series' data labels"),
                    (tp(group), "the chart's data labels"),
                ]);
                let runs: Vec<Option<f64>> = point
                    .text
                    .as_ref()
                    .and_then(|t| t.rich.as_ref())
                    .map(|rich| {
                        rich.paragraphs
                            .iter()
                            .flat_map(|p| &p.runs)
                            .filter(|r| !r.text.trim().is_empty())
                            .map(|r| r.properties.as_ref().and_then(|p| p.size).filter(|s| *s != 0.0))
                            .collect()
                    })
                    .unwrap_or_default();
                if runs.is_empty() {
                    out.push(piece_of("data_labels", inherited.clone()));
                }
                for size in runs {
                    let found = match size {
                        Some(size) => (size, "a point's data label".to_owned()),
                        None => inherited.clone(),
                    };
                    out.push(piece_of("data_labels", found));
                }
            }
        }
    }
    out
}

/// A data labels' own `c:txPr`.
fn tp(labels: Option<&DataLabels>) -> Option<&TextBody> {
    labels.and_then(|d| d.text_properties.as_ref())
}

/// Whether data labels show anything: no `c:delete` on the way, and a show flag whose
/// innermost statement is true (0.1's `_shown`).
fn shown(sources: &[Option<&DataLabels>]) -> bool {
    let present: Vec<&DataLabels> = sources.iter().flatten().copied().collect();
    if present.is_empty() || present.iter().any(|s| s.delete == Some(true)) {
        return false;
    }
    let flags: [fn(&DataLabels) -> Option<bool>; 6] = [
        |d| d.show_value,
        |d| d.show_category_name,
        |d| d.show_series_name,
        |d| d.show_percent,
        |d| d.show_bubble_size,
        |d| d.show_range,
    ];
    flags
        .iter()
        .any(|flag| present.iter().find_map(|s| flag(s)) == Some(true))
}

/// `(size, source)` of an automatic chart title (0.1's `_auto_title_size`).
fn auto_title_size(chart: &Chart, wide: Option<f64>) -> (f64, String) {
    let size = powerpoint_auto_title_size(chart);
    if stated(chart.title_text_properties.as_ref()).is_some() {
        return (size, "the title's text properties".to_owned());
    }
    match wide {
        Some(wide) => (
            size,
            format!(
                "1.2 times the chart's text properties ({} pt), rounded",
                fixed6_trimmed(wide)
            ),
        ),
        None => (
            size,
            format!(
                "PowerPoint's default {} pt for an automatic title",
                fixed6_trimmed(size)
            ),
        ),
    }
}

/// `(size, source)` for each run of a title's text, once per size and source (one entry when
/// it has no text): the run, its paragraph's defaults, the title's own `c:txPr`, its list
/// style, then the presentation's default text style, else 18 pt (0.1's `_title_sizes`).
fn title_sizes(
    title: &ChartText,
    own: Option<&TextBody>,
    defaults: Option<&ListStyle>,
    what: &str,
) -> Vec<(f64, String)> {
    let rich = title.rich.as_ref();
    let paragraphs = rich.map(|r| r.paragraphs.as_slice()).unwrap_or_default();
    let mut runs: Vec<(
        Option<&ooxml_drawingml::text::Paragraph>,
        Option<&ooxml_drawingml::text::TextRun>,
    )> = paragraphs
        .iter()
        .flat_map(|p| {
            p.runs
                .iter()
                .filter(|r| !r.text.trim().is_empty())
                .map(move |r| (Some(p), Some(r)))
        })
        .collect();
    if runs.is_empty() {
        runs.push((paragraphs.first(), None));
    }
    let mut found: Vec<(f64, String)> = Vec::new();
    for (paragraph, run) in runs {
        let properties = paragraph.and_then(|p| p.properties.as_ref());
        let level = properties.and_then(|p| p.level).unwrap_or(0).max(0) as usize;
        let listed = rich
            .and_then(|r| r.list_style.as_ref())
            .and_then(|l| l.levels.get(level))
            .and_then(Option::as_ref);
        let size = |p: Option<f64>| p.filter(|s| *s != 0.0);
        let mut candidates: Vec<(Option<f64>, String)> = vec![
            (
                size(run.and_then(|r| r.properties.as_ref()).and_then(|p| p.size)),
                format!("the {what}'s run"),
            ),
            (
                size(properties.and_then(|p| p.default_run.as_ref()).and_then(|r| r.size)),
                format!("the {what}'s paragraph"),
            ),
            (stated(own), format!("the {what}'s text properties")),
            (
                size(listed.and_then(|p| p.default_run.as_ref()).and_then(|r| r.size)),
                format!("the {what}'s list style"),
            ),
        ];
        if let Some(node) = defaults.and_then(|d| d.levels.get(level)).and_then(Option::as_ref) {
            let suffix = if level == 0 {
                String::new()
            } else {
                format!(", level {}", level + 1)
            };
            candidates.push((
                size(node.default_run.as_ref().and_then(|r| r.size)),
                format!("the presentation's default text style{suffix}"),
            ));
        }
        let (points, source) = candidates
            .into_iter()
            .find_map(|(points, source)| points.map(|p| (p, source)))
            .unwrap_or_else(|| {
                (
                    TITLE_DEFAULT,
                    format!("PowerPoint's default {} pt", fixed6_trimmed(TITLE_DEFAULT)),
                )
            });
        let entry = (round2(points), source);
        if !found.contains(&entry) {
            found.push(entry);
        }
    }
    found
}

/// A chart's text drawn below `minimum` points, once per part, size and source, smallest
/// first within a part, the parts in [`PARTS`] order (0.1's `chart_text_below`).
pub(super) fn chart_text_below(pieces: Vec<PieceSize>, minimum: f64) -> Vec<PieceSize> {
    let mut found: Vec<PieceSize> = Vec::new();
    for piece in pieces.into_iter().filter(|p| p.size < minimum) {
        if !found.contains(&piece) {
            found.push(piece);
        }
    }
    let rank = |part: &str| PARTS.iter().position(|p| *p == part).unwrap_or(PARTS.len());
    found.sort_by(|a, b| rank(a.part).cmp(&rank(b.part)).then(a.size.total_cmp(&b.size)));
    found
}
