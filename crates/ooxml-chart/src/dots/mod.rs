//! Owns: a dot chart that lies down -- its categories down the side, its values along the
//! bottom -- which PowerPoint has no chart of its own for: how it is written (a lying bar
//! series nobody sees carries the categories, a scatter series a series of dots, each dot at
//! its category's place, and the line of `connector` as error bars), when a chart part is one
//! ([`state`]), the plain dot chart it stands for ([`view`]: a line plot of markers, as an
//! upright one is written, so that every read and edit of one serves the other) and that view
//! written back ([`written`]); and the connector of either ([`connector`]).
//!
//! **What tells it.** Its parts fit together or it is not one: a person's own combination of
//! bars and a scatter never is, and one a person took apart ([`State::Broken`]) reads as what
//! it is. How PowerPoint draws and saves it: `powerpoint/observations/chart-lying-dots.json`.
//!
//! Must not: open the workbook (the caller writes [`helper_columns`] beside the table).

mod cells;
mod helpers;
mod view;
mod written;

use crate::data::{Point, Source};
use cells::Cells;
use ooxml_xml::view::{attr, child, children, elements, local};
use ooxml_xml::Element;

pub use helpers::{helper_columns, helper_start, HelperCell, HelperColumn};
pub use view::view;
pub(crate) use written::fresh;
pub use written::written;

/// The header of the places' column, which names the series that carries the categories.
pub(crate) const PLACE: &str = "Dot position";
/// The headers of the range line's columns; the first names its series.
pub(crate) const LINE_FROM: &str = "Line from";
/// The second: how far the line runs.
pub(crate) const LINE_LENGTH: &str = "Line length";

/// The line that leads to a dot chart's dots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connector {
    /// From the category axis to each dot.
    Axis,
    /// Between a category's lowest and highest dot.
    Range,
}

/// Whether a chart part is a lying dot chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// It is none.
    Other,
    /// It is one.
    Lying,
    /// It was one, and no longer fits together: why.
    Broken(&'static str),
}

/// A lying dot chart's parts.
pub(crate) struct Parts<'a> {
    pub(crate) bars: &'a Element,
    pub(crate) scatter: &'a Element,
    /// The series that carries the categories.
    pub(crate) carrier: &'a Element,
    /// The range line's series.
    pub(crate) line: Option<&'a Element>,
    pub(crate) dots: Vec<&'a Element>,
    /// The category axis, the bars' value axis (hidden), the dots' value axis and the axis
    /// of their places (hidden).
    pub(crate) axes: [&'a Element; 4],
    /// Where the places are in the workbook.
    pub(crate) places: Cells,
}

/// Whether the chart part `root` is a lying dot chart, or was one.
#[must_use]
pub fn state(root: &Element) -> State {
    match parts(root) {
        None => State::Other,
        Some(Ok(_)) => State::Lying,
        Some(Err(why)) => State::Broken(why),
    }
}

/// Whether `root` lies: a lying dot chart, or the [`view`] of one.
#[must_use]
pub fn lies(root: &Element) -> bool {
    is_view(root) || state(root) == State::Lying
}

/// Whether `root` is the [`view`] of a lying dot chart: a line plot whose categories run
/// down the side, which no application writes.
pub(crate) fn is_view(root: &Element) -> bool {
    let Some(area) = plot_area(root) else { return false };
    let mut plots = plots(area);
    let one = plots.next().is_some_and(|p| local(p) == "lineChart") && plots.next().is_none();
    one && child(area, "catAx").and_then(|a| val(a, "axPos")) == Some("l")
}

/// The column of the dots' places in the workbook of the lying dot chart `root`.
#[must_use]
pub fn places_column(root: &Element) -> Option<u32> {
    Some(parts(root)?.ok()?.places.column)
}

/// The connector of the dot chart `root`, upright or the [`view`] of one that lies; `None`
/// for a chart without one.
#[must_use]
pub fn connector(root: &Element) -> Option<Connector> {
    let area = plot_area(root)?;
    let mut plots = plots(area);
    let plot = plots.next().filter(|p| local(p) == "lineChart")?;
    if plots.next().is_some() {
        return None;
    }
    if child(plot, "hiLowLines").is_some() {
        return Some(Connector::Range);
    }
    let mut all = children(plot, "ser").peekable();
    all.peek()?;
    all.all(|ser| child(ser, "errBars").is_some_and(to_axis))
        .then_some(Connector::Axis)
}

/// Whether error bars are the line from the axis to the point: all of its value, back.
pub(crate) fn to_axis(bars: &Element) -> bool {
    val(bars, "errValType") == Some("percentage")
        && val(bars, "errBarType") == Some("minus")
        && val(bars, "val").and_then(|v| v.parse::<f64>().ok()) == Some(100.0)
}

pub(crate) fn plot_area(root: &Element) -> Option<&Element> {
    child(root, "chart").and_then(|c| child(c, "plotArea"))
}

fn plots(area: &Element) -> impl Iterator<Item = &Element> {
    elements(area).filter(|e| crate::model::CHART_GROUP_ELEMENTS.contains(&local(e)))
}

/// `owner`'s `name` element's `val`.
pub(crate) fn val<'a>(owner: &'a Element, name: &str) -> Option<&'a str> {
    child(owner, name).and_then(|e| attr(e, "val"))
}

/// The formula of `owner`'s source `name`, as one run of cells down a column.
fn cells_of(owner: &Element, name: &str) -> Option<Cells> {
    let reference = Source::of(child(owner, name)).reference()?;
    Cells::parse(&ooxml_xml::view::text(child(reference, "f")?))
}

/// The numbers of `owner`'s source `name`, `None` for a blank.
pub(crate) fn numbers(owner: &Element, name: &str) -> Vec<Option<f64>> {
    let points = Source::of(child(owner, name)).points().unwrap_or_default();
    points.iter().map(|p| p.as_ref().and_then(Point::number)).collect()
}

fn named(ser: &Element, name: &str) -> bool {
    let points = Source::of(child(ser, "tx")).points().unwrap_or_default();
    matches!(points.first(), Some(Some(Point::Text(text))) if text == name)
}

/// Whether `owner`'s shape draws neither fill nor line.
fn unseen(owner: &Element) -> bool {
    child(owner, "spPr").is_some_and(|s| child(s, "noFill").is_some() && lineless(s))
}

fn lineless(shape: &Element) -> bool {
    child(shape, "ln").is_some_and(|l| child(l, "noFill").is_some())
}

/// Two numbers the same but for the last digits a workbook calculates them to.
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn all_same(held: &[Option<f64>], wanted: &[f64]) -> bool {
    held.len() == wanted.len() && held.iter().zip(wanted).all(|(h, w)| h.is_some_and(|h| same(h, *w)))
}

/// Each of `count` categories' place along an axis from 0 to 1: the middle of its band.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn places(count: usize) -> Vec<f64> {
    (0..count).map(|k| (k as f64 + 0.5) / count as f64).collect()
}

/// Where each category's range line starts and how far it runs: its lowest value and the
/// way to its highest; a category without values stands at the chart's lowest, without a
/// line, so that it does not stretch the scale.
pub(crate) fn spans(series: &[Vec<Option<f64>>], count: usize) -> (Vec<f64>, Vec<f64>) {
    let lowest = |values: &mut dyn Iterator<Item = f64>| values.reduce(f64::min);
    let all = lowest(&mut series.iter().flatten().filter_map(|v| *v)).unwrap_or(0.0);
    (0..count)
        .map(|at| {
            let mine = || series.iter().filter_map(move |s| s.get(at).copied().flatten());
            let low = lowest(&mut mine());
            let high = mine().reduce(f64::max);
            (low.unwrap_or(all), high.zip(low).map_or(0.0, |(h, l)| h - l))
        })
        .unzip()
}

/// The parts of the lying dot chart `root` is, or why one that was no longer is; `None` for
/// any other chart.
pub(crate) fn parts(root: &Element) -> Option<Result<Parts<'_>, &'static str>> {
    let area = plot_area(root)?;
    let mut plots = plots(area);
    let (bars, scatter) = (plots.next()?, plots.next()?);
    if plots.next().is_some() || local(bars) != "barChart" || local(scatter) != "scatterChart" {
        return None;
    }
    if val(bars, "barDir") != Some("bar") || children(bars, "ser").count() != 1 {
        return None;
    }
    let carrier = child(bars, "ser")?;
    let places = cells_of(carrier, "val")?;
    // told by its name, or by a scatter that stands on the bars' own numbers
    let stands = |ser: &Element| cells_of(ser, "yVal").as_ref() == Some(&places);
    let titled = named(carrier, PLACE);
    if !titled && !(unseen(carrier) && children(scatter, "ser").any(stands)) {
        return None;
    }
    if !titled {
        return Some(Err("the hidden series that carries its categories has another name"));
    }
    Some(fitted(area, (bars, scatter), carrier, places))
}

fn fitted<'a>(
    area: &'a Element,
    (bars, scatter): (&'a Element, &'a Element),
    carrier: &'a Element,
    places: Cells,
) -> Result<Parts<'a>, &'static str> {
    if !unseen(carrier) {
        return Err("the hidden series that carries its categories is shown");
    }
    let mut dots: Vec<&Element> = children(scatter, "ser").collect();
    let line = dots.first().copied().filter(|s| named(s, LINE_FROM));
    if line.is_some() {
        dots.remove(0);
    }
    if dots.is_empty() {
        return Err("it has no series of dots left");
    }
    let count = Source::of(child(carrier, "cat")).count().unwrap_or(0);
    let names = cells_of(carrier, "cat").filter(|names| names.beside(&places));
    if count == 0 || names.is_none() || places.first < 2 {
        return Err("its categories and its dots' places are not side by side in its workbook");
    }
    let wanted = self::places(count);
    let stands = |ser: &Element| {
        cells_of(ser, "yVal").as_ref() == Some(&places)
            && all_same(&numbers(ser, "yVal"), &wanted)
            && numbers(ser, "xVal").len() == count
    };
    if !all_same(&numbers(carrier, "val"), &wanted) || !dots.iter().copied().chain(line).all(stands) {
        return Err("its dots no longer stand one to a category");
    }
    let axes = axes(area, bars, scatter)?;
    let joined = |bars: &Element| val(bars, "errDir") != Some("y") && to_axis(bars);
    let bare = dots.iter().filter(|d| child(d, "errBars").is_none()).count();
    let straight = dots.iter().filter_map(|d| child(d, "errBars")).all(joined);
    if !straight || (bare != 0 && bare != dots.len()) || (line.is_some() && bare == 0) {
        return Err("the lines to its dots are not all of one kind");
    }
    if let Some(line) = line {
        let values: Vec<Vec<Option<f64>>> = dots.iter().map(|d| numbers(d, "xVal")).collect();
        let (from, length) = spans(&values, count);
        let runs = child(line, "errBars").map(|b| numbers(b, "plus")).unwrap_or_default();
        if !all_same(&numbers(line, "xVal"), &from) || !all_same(&runs, &length) {
            return Err("its lines no longer run from the lowest to the highest dot");
        }
    }
    Ok(Parts {
        bars,
        scatter,
        carrier,
        line,
        dots,
        axes,
        places,
    })
}

/// The axis of `plot` that is a `kind` and stands at one of `sides`.
fn axis_of<'a>(area: &'a Element, plot: &Element, kind: &'static str, sides: &[&str]) -> Option<&'a Element> {
    let ids: Vec<&str> = children(plot, "axId").filter_map(|i| attr(i, "val")).collect();
    children(area, kind).find(|a| {
        val(a, "axId").is_some_and(|id| ids.contains(&id)) && val(a, "axPos").is_some_and(|p| sides.contains(&p))
    })
}

/// The four axes, the hidden two hidden and the dots' places fixed to the categories'.
fn axes<'a>(area: &'a Element, bars: &Element, scatter: &Element) -> Result<[&'a Element; 4], &'static str> {
    let (down, along) = (["l", "r"], ["b", "t"]);
    let found = [
        axis_of(area, bars, "catAx", &down),
        axis_of(area, bars, "valAx", &along),
        axis_of(area, scatter, "valAx", &along),
        axis_of(area, scatter, "valAx", &down),
    ];
    let [Some(names), Some(bars_own), Some(values), Some(places)] = found else {
        return Err("one of its axes is gone or stands elsewhere");
    };
    if children(area, "valAx").count() != 3 || children(area, "catAx").count() != 1 {
        return Err("it has another axis");
    }
    let hidden = |axis: &Element| {
        val(axis, "tickLblPos") == Some("none")
            && child(axis, "spPr").is_some_and(lineless)
            && child(axis, "title").is_none()
    };
    if !hidden(bars_own) || !hidden(places) {
        return Err("an axis that was hidden is shown");
    }
    let scaling = |axis: &'a Element, name: &str| child(axis, "scaling").and_then(|s| val(s, name));
    let bound = |name| scaling(places, name).and_then(|v| v.parse::<f64>().ok());
    if bound("min") != Some(0.0) || bound("max") != Some(1.0) {
        return Err("the hidden axis of its dots' places has another scale");
    }
    if scaling(places, "orientation") != scaling(names, "orientation") {
        return Err("its categories run one way and its dots the other");
    }
    Ok([names, bars_own, values, places])
}

#[cfg(test)]
mod tests;
