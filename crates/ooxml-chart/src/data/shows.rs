//! Owns: what a chart's series show their points as ([`Shows`]: filled shapes, markers with a
//! line or without, a line alone, an area), so that a point's colour is written where it is
//! seen, whether a series' values are shown as percentages, which series show labels and which are
//! on a second pair of axes.
//!
//! Must not: change the part, or decide how a series is drawn (`crate::layout`).

use super::look::{look, plots, series, Said};
use super::Ser;
use ooxml_numfmt::{classify, Kind};
use ooxml_xml::view::{attr, child, children, local, text};
use ooxml_xml::Element;

/// What a series shows its points as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    /// Bars, slices or bubbles, each filled.
    Filled,
    /// Markers with no line between them (a dot chart's, a scatter's).
    Markers,
    /// A line with markers.
    MarkedLine,
    /// A line alone: a point has nothing of its own to colour.
    Line,
    /// One area (an area chart's, a filled radar's): a point has nothing of its own.
    Area,
}

impl Shows {
    /// Whether a point is seen as a marker.
    #[must_use]
    pub fn marked(self) -> bool {
        matches!(self, Shows::Markers | Shows::MarkedLine)
    }
}

/// What each series shows, plot by plot in the plot area's order (as
/// [`super::chart_data`] lists them).
#[must_use]
pub fn series_shows(root: &Element) -> Vec<Shows> {
    series(root).into_iter().map(|(plot, ser)| shows(plot, ser)).collect()
}

/// The plot each series is drawn in (`line`, `scatter`), as [`super::chart_data`] names them.
#[must_use]
pub fn series_plots(root: &Element) -> Vec<&str> {
    series(root)
        .into_iter()
        .map(|(plot, _)| super::plot_type(local(plot)))
        .collect()
}

fn value<'a>(owner: &'a Element, name: &str) -> Option<&'a str> {
    child(owner, name).and_then(|e| attr(e, "val"))
}

fn shows(plot: &Element, ser: &Element) -> Shows {
    let radar = value(plot, "radarStyle");
    // where a series says nothing of its markers, its plot does
    let unsaid = match local(plot) {
        "lineChart" => child(plot, "marker").is_some_and(super::on),
        "radarChart" if radar == Some("filled") => return Shows::Area,
        "radarChart" => radar == Some("marker"),
        "scatterChart" => true,
        "line3DChart" | "stockChart" => false,
        "areaChart" | "area3DChart" | "surfaceChart" | "surface3DChart" => return Shows::Area,
        _ => return Shows::Filled,
    };
    let marked = child(ser, "marker")
        .and_then(|m| value(m, "symbol"))
        .map_or(unsaid, |symbol| symbol != "none");
    let line = child(ser, "spPr")
        .and_then(|s| child(s, "ln"))
        .and_then(|l| child(l, "noFill"))
        .is_none();
    match (marked, line) {
        (true, false) => Shows::Markers,
        (true, true) => Shows::MarkedLine,
        _ => Shows::Line,
    }
}

/// Whether each series' values are shown as percentages (0.85 as 85 %): by the number format
/// of its own value labels where they show values, else of its values, else of the value axis.
#[must_use]
pub fn shown_as_percentages(root: &Element) -> Vec<bool> {
    let percent = |code: &str| classify(code, None).is_some_and(|c| c.kind == Kind::Percent);
    // a format an owner states itself, not the one linked to the values
    let own = |owner: Option<&Element>| {
        owner
            .and_then(|o| child(o, "numFmt"))
            .filter(|f| !matches!(attr(f, "sourceLinked"), Some("1" | "true")))
            .and_then(|f| attr(f, "formatCode"))
            .map(percent)
    };
    let axis = child(root, "chart")
        .and_then(|c| child(c, "plotArea"))
        .and_then(|p| super::axis_of(p, "value"));
    series(root)
        .into_iter()
        .map(|(plot, ser)| {
            let labels = child(ser, "dLbls")
                .or_else(|| child(plot, "dLbls"))
                .filter(|l| child(l, "showVal").is_some_and(super::on));
            let values = Ser::of(ser)
                .values
                .cache()
                .and_then(|c| child(c, "formatCode"))
                .map(|code| percent(&text(code)));
            own(labels)
                .or_else(|| values.filter(|percent| *percent))
                .or_else(|| own(axis))
                .unwrap_or(false)
        })
        .collect()
}

/// What a label may show of its point.
const LABELS: [&str; 5] = ["showVal", "showPercent", "showCatName", "showSerName", "showBubbleSize"];

/// Whether each series' points show labels: as its own say, else as its plot's do.
#[must_use]
pub fn labelled(root: &Element) -> Vec<bool> {
    let on = |labels: &Element, part: &str| child(labels, part).is_some_and(super::on);
    let show = |labels: &Element| !on(labels, "delete") && LABELS.iter().any(|part| on(labels, part));
    let labels = |(plot, ser): (_, _)| child(ser, "dLbls").or_else(|| child(plot, "dLbls"));
    series(root)
        .into_iter()
        .map(|of| labels(of).is_some_and(show))
        .collect()
}

/// Whether each series is drawn on other axes than the first plot's.
#[must_use]
pub fn second_axis(root: &Element) -> Vec<bool> {
    let axes = |plot: &Element| -> Vec<String> {
        let ids = children(plot, "axId").filter_map(|id| attr(id, "val"));
        ids.map(str::to_owned).collect()
    };
    let first = plots(root).first().map(|plot| axes(plot)).unwrap_or_default();
    let apart = |plot: &Element| axes(plot).iter().any(|id| !first.contains(id));
    series(root).into_iter().map(|(plot, _)| apart(plot)).collect()
}

/// The colour (`RRGGBB`) the point `index` of a series `ser` that shows `shows` is stated to
/// have, its own or else its series'; `None` for another kind of colour, or where a point's
/// own shape states none (it is automatic then, not its series').
#[must_use]
pub fn point_colour(ser: &Element, shows: Shows, index: usize) -> Option<String> {
    let (part, key) = if shows.marked() {
        ("marker", "marker_fill")
    } else {
        ("spPr", "fill")
    };
    let wanted = index.to_string();
    let owner = ooxml_xml::view::children(ser, "dPt")
        .find(|p| value(p, "idx") == Some(wanted.as_str()))
        .filter(|p| child(p, part).is_some())
        .unwrap_or(ser);
    look(owner).into_iter().find_map(|(name, said)| match said {
        Said::Text(colour) if name == key && is_hex(&colour) => Some(colour.to_uppercase()),
        _ => None,
    })
}

fn is_hex(colour: &str) -> bool {
    colour.len() == 6 && colour.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether the `c:marker` `owner` holds states an outline of another look than its fill's: one
/// a person sees apart from it, which a new fill leaves as it is.
#[must_use]
pub(crate) fn outlined_apart(owner: &Element) -> bool {
    let said = look(owner);
    let of = |key: &str| said.iter().find(|(name, _)| *name == key).map(|(_, said)| said);
    of("marker_line").is_some_and(|line| of("marker_fill") != Some(line))
}

#[cfg(test)]
#[path = "shows_tests.rs"]
mod tests;
