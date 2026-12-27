//! Owns: a chart's points as a scale's values (`style_by_value`): each point's number as a
//! reader sees it and the colour it has now, or why it has none to give ([`scale_points`]);
//! and the edit that colours points where they are seen -- a bar, slice or bubble its fill, a
//! marker its fill and outline ([`coloured`]).
//!
//! Must not: choose a value's step (the session does), or find a chart (its format does).

use crate::names::{category_names, series_names};
use crate::style::{ChartStyleEdit, StyleAction};
use crate::ChartWords;
use ooxml_chart::data::{
    chart_data, point_colour, series_elements, series_shows, shown_as_percentages, Point, Shows, Unreadable,
};
use ooxml_chart::dots::{self, State};
use ooxml_chart::edit::SeriesFormat;
use ooxml_tools::scales::ChartPoint;
use ooxml_xml::view::child;
use ooxml_xml::Element;

/// Points of one series given one colour, as colours are written (`#2E7D32`, `accent1`).
#[derive(Debug, Clone, PartialEq)]
pub struct Colour {
    /// The series' position.
    pub series: usize,
    /// The points' positions.
    pub points: Vec<usize>,
    /// Their colour.
    pub colour: String,
}

/// A point's look with `colour` where a series that shows `shows` shows its points; `None`
/// where a point has nothing of its own to colour.
pub(crate) fn painted(shows: Shows, colour: Option<String>) -> Option<SeriesFormat> {
    let mut look = SeriesFormat::default();
    match shows {
        Shows::Filled => look.fill = Some(colour),
        Shows::Markers | Shows::MarkedLine => look.marker_fill = Some(colour),
        Shows::Line | Shows::Area => return None,
    }
    Some(look)
}

/// The edit that gives points of the chart `address` their `colours`.
#[must_use]
pub fn coloured(address: &str, colours: Vec<Colour>, words: ChartWords) -> ChartStyleEdit {
    ChartStyleEdit {
        address: address.to_owned(),
        action: StyleAction::Colours(colours),
        words,
        notes: Vec::new(),
    }
}

/// A value a chart holds for a scale: the point, the colour (`RRGGBB`) it is stated to have
/// now, and why it cannot be coloured.
#[derive(Debug, Clone, PartialEq)]
pub struct PointValue {
    /// The point.
    pub point: ChartPoint,
    /// Its colour now.
    pub now: Option<String>,
    /// Why it cannot be coloured.
    pub skip: Option<String>,
}

/// The points of the chart part `root`, series by series (only `series`, where given); a
/// series whose points cannot be coloured as one value, with why.
///
/// # Errors
/// [`Unreadable`]: a chart whose data the model cannot read.
pub fn scale_points(root: &Element, series: Option<usize>) -> Result<Vec<PointValue>, Unreadable> {
    let whole = ChartPoint::default();
    if let State::Broken(why) = dots::state(root) {
        let skip = Some(format!("a horizontal dot chart taken apart by hand: {why}"));
        return Ok(vec![PointValue {
            point: whole,
            now: None,
            skip,
        }]);
    }
    let view = dots::view(root);
    let root = view.as_ref().unwrap_or(root);
    let data = chart_data(root)?;
    let categories = category_names(&data);
    let (names, shows, percents) = (series_names(&data), series_shows(root), shown_as_percentages(root));
    let mut out = Vec::new();
    for (index, ser) in series_elements(root).into_iter().enumerate() {
        if series.is_some_and(|wanted| wanted != index) {
            continue;
        }
        let shows = shows.get(index).copied().unwrap_or(Shows::Area);
        let percent = percents.get(index).copied().unwrap_or_default();
        let name = names.get(index).filter(|n| !n.is_empty()).cloned();
        let whole = ChartPoint {
            series: index,
            name: name.unwrap_or_else(|| index.to_string()),
            percent,
            ..ChartPoint::default()
        };
        if let Some(why) = nothing_own(shows) {
            out.push(PointValue {
                point: whole,
                now: None,
                skip: Some(why.to_owned()),
            });
            continue;
        }
        let values = data.series.get(index).map(|s| s.values.as_slice()).unwrap_or_default();
        for (at, value) in values.iter().enumerate() {
            let number = value.as_ref().and_then(Point::number);
            out.push(PointValue {
                point: ChartPoint {
                    point: at,
                    category: Some(categories.get(at).cloned().unwrap_or_else(|| at.to_string())),
                    value: number.map_or(0.0, |n| if percent { hundredfold(n) } else { n }),
                    ..whole.clone()
                },
                now: point_colour(ser, shows, at),
                skip: number.is_none().then(|| "no value".to_owned()),
            });
        }
    }
    Ok(out)
}

/// What is said of the chart `address` some of whose `series` were coloured by value: which,
/// where it has several, and that a legend it shows no longer tells them apart. (A chart
/// with one series lists its points in the legend, as the picture shows.)
#[must_use]
pub fn coloured_series(root: &Element, address: &str, series: &[usize]) -> Vec<String> {
    let view = dots::view(root);
    let root = view.as_ref().unwrap_or(root);
    let names = chart_data(root).map(|data| series_names(&data)).unwrap_or_default();
    if series.is_empty() || names.len() < 2 {
        return Vec::new();
    }
    let legend = child(root, "chart").and_then(|c| child(c, "legend")).is_some();
    let named = |at: &usize| {
        names
            .get(*at)
            .filter(|n| !n.is_empty())
            .cloned()
            .unwrap_or_else(|| at.to_string())
    };
    let said: Vec<String> = series.iter().map(named).collect();
    let mut out = vec![format!("{address}: series coloured: {}", said.join(", "))];
    // (those a call before coloured too)
    let own_points = |(at, ser): &(usize, &Element)| series.contains(at) || child(ser, "dPt").is_some();
    let coloured = series_elements(root).into_iter().enumerate().filter(own_points).count();
    if coloured > 1 && legend {
        out.push(format!(
            "{address}: the legend tells its series apart by colours their points no longer have; to colour one series, \
             name it: {address}/series{}",
            series.first().copied().unwrap_or_default()
        ));
    }
    out
}

fn nothing_own(shows: Shows) -> Option<&'static str> {
    match shows {
        Shows::Line => {
            Some("a line without markers: give it some with edit_chart format_series, style {marker: circle}")
        }
        Shows::Area => Some("one area: its points have no colour of their own"),
        _ => None,
    }
}

/// `number` times 100 without the digits a float adds (0.07 is 7, not 7.000000000000001).
fn hundredfold(number: f64) -> f64 {
    let exact = number * 100.0;
    format!("{exact:.12e}").parse().unwrap_or(exact)
}

#[cfg(test)]
mod tests {
    use super::hundredfold;

    #[test]
    fn a_share_is_its_percentage_without_a_floats_digits() {
        assert_eq!(hundredfold(0.07).to_bits(), 7f64.to_bits());
        assert_eq!(hundredfold(0.85).to_bits(), 85f64.to_bits());
        assert_eq!(hundredfold(1.0 / 3.0).to_bits(), 33.333_333_333_33f64.to_bits());
    }
}
