//! Owns: a series' or one point's colours, lines and markers changed in the chart part
//! (ooxml-edit's `ChartStyling.format_series`, `format_point`, `_format`,
//! `charts/styling.py`): what each kind of series takes checked (a fill for areas, markers
//! for lines), the series' `c:spPr` -- or the point's `c:dPt`, made from its series' look
//! (`_data_point`) -- given its fill, line and an empty effect list, and its marker. A point's
//! marker is written whole, fill and outline: a part of a look a point leaves out is automatic
//! in Office, not its series'.
//!
//! Must not: resolve the series or point by name (the tool's handler does).

use super::format::{chart_colour, effects, points_to_emu, set_fill, set_line, set_marker, MarkerLook};
use super::make::Make;
use super::points::reference;
use super::series::POINT_SOURCES;
use super::{ChartTree, DataError};
use crate::data::outlined_apart;
use ooxml_colour::spec::ColourSpec;
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};

/// Plots whose series are areas (`_FILLED`), and lines (`_LINED`).
const FILLED: [&str; 9] = [
    "barChart",
    "bar3DChart",
    "pieChart",
    "pie3DChart",
    "doughnutChart",
    "ofPieChart",
    "areaChart",
    "area3DChart",
    "bubbleChart",
];
const LINED: [&str; 5] = ["lineChart", "line3DChart", "scatterChart", "radarChart", "stockChart"];

/// A series' or a point's look as `format_series` takes it: each `None` stays as it is; a
/// colour (a specification, [`chart_colour`]) `Some(None)` is none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SeriesFormat {
    /// A bar's, slice's, area's or bubble's colour.
    pub fill: Option<Option<String>>,
    /// A line series' line, the others' outline.
    pub line: Option<Option<String>>,
    /// The line's width in points.
    pub line_width: Option<ooxml_base::pyfmt::PyNumber>,
    /// The line's dash (`ST_PresetLineDashVal`).
    pub dash: Option<String>,
    /// The marker's symbol (`ST_MarkerStyle`).
    pub marker: Option<String>,
    /// The marker's size, 2-72.
    pub marker_size: Option<i64>,
    /// The marker's fill (and outline: Office outlines a marker in its fill colour; a point's
    /// whose series outlines its markers in another keeps that).
    pub marker_fill: Option<Option<String>>,
}

impl SeriesFormat {
    fn markers(&self) -> bool {
        self.marker.is_some() || self.marker_size.is_some() || self.marker_fill.is_some()
    }
}

impl ChartTree {
    /// Give the series at `series` (or its points `points`, positions from 0) `look`
    /// (`_format`).
    ///
    /// # Errors
    /// [`DataError`] (`FormatError`, `IndexError`) for a fill on a line, markers on a series
    /// without, a line width past 0-1584 points or a point the series does not have.
    pub fn format_series(
        &mut self,
        address: &str,
        series: usize,
        points: Option<&[usize]>,
        look: &SeriesFormat,
    ) -> Result<(), DataError> {
        let Some((path, _)) = self.series(series) else {
            return Err(DataError(format!("{address}: no series {series}")));
        };
        let plot = path
            .split_last()
            .and_then(|(_, p)| super::path::at(&self.root, p))
            .map_or_else(String::new, |p| local(p).to_owned());
        let filled = if plot == "radarChart" {
            let at = path.split_last().and_then(|(_, p)| super::path::at(&self.root, p));
            at.and_then(|p| child(p, "radarStyle")).and_then(|s| attr(s, "val")) == Some("filled")
        } else {
            FILLED.contains(&plot.as_str())
        };
        if look.fill.is_some() && !filled {
            let kind: String = plot.chars().take(plot.chars().count().saturating_sub(5)).collect();
            return Err(DataError(format!(
                "{address}: a {kind} series is a line; colour it with line, or its markers with marker_fill"
            )));
        }
        if look.markers() && (filled || !LINED.contains(&plot.as_str())) {
            return Err(DataError(format!(
                "{address}: only line, scatter and radar series have markers"
            )));
        }
        let colour = |given: &Option<Option<String>>| -> Result<Option<Option<ColourSpec>>, DataError> {
            given
                .as_ref()
                .map(|spec| spec.as_deref().map(chart_colour).transpose())
                .transpose()
        };
        let (fill, line, marker_fill) = (colour(&look.fill)?, colour(&look.line)?, colour(&look.marker_fill)?);
        let width = look.line_width.map(points_to_emu).transpose()?;
        if let Some(points) = points {
            let count = self.series_point_count(series);
            if let Some(point) = points.iter().find(|p| **p >= count) {
                return Err(DataError(format!("{address}: no point {point} (have {count})")));
            }
        }
        let make = Make::of(&self.root);
        let give = |owner: &mut Owned, order, marker_line: Option<Option<&ColourSpec>>| {
            let shape = owner.child_or_insert("spPr", Some(order), || make.c("spPr"));
            if let Some(fill) = &fill {
                set_fill(shape, &make, fill.as_ref());
            }
            if line.is_some() || width.is_some() || look.dash.is_some() {
                let colour = line.as_ref().and_then(Option::as_ref);
                set_line(shape, &make, colour, line.is_none(), width, look.dash.as_deref());
            }
            effects(shape, &make);
            if look.markers() {
                let marker = MarkerLook {
                    symbol: look.marker.as_deref(),
                    size: look.marker_size,
                    fill: marker_fill.as_ref().map(Option::as_ref),
                    line: marker_line,
                };
                set_marker(owner, order, &make, &marker);
            }
        };
        let marker_line = marker_fill.as_ref().map(Option::as_ref);
        self.change_series(series, |ser| {
            let Some(points) = points else {
                give(ser, schema::SER, marker_line);
                return;
            };
            let mut known = known_points(ser);
            for &point in points {
                let Some(own) = data_point(ser, &mut known, &make, &plot, point) else {
                    continue;
                };
                let apart = own.place("marker").is_some() && outlined_apart(&own.clone().close());
                give(own, schema::DATA_POINT, marker_line.filter(|_| !apart));
            }
        });
        Ok(())
    }

    /// The most points any source of the series at `series` holds (`_Series.count`).
    #[must_use]
    pub fn series_point_count(&self, series: usize) -> usize {
        let Some((_, ser)) = self.series(series) else { return 0 };
        let mut owned = Owned::open(ser);
        POINT_SOURCES
            .into_iter()
            .filter_map(|which| reference(&mut owned, which).map(|mut s| s.count()))
            .max()
            .unwrap_or(0)
    }
}

/// The series' `c:dPt`s: each one's `c:idx` and its place. Read once for all the points of an
/// edit, as reading one opened costs its whole element.
fn known_points(ser: &Owned) -> Vec<(Option<String>, usize)> {
    let idx = |at| {
        ser.read(at)
            .and_then(|d| child(&d, "idx").and_then(|n| attr(n, "val")).map(str::to_owned))
    };
    ser.places("dPt").into_iter().map(|at| (idx(at), at)).collect()
}

/// The series' `c:dPt` for point `index` among the `known` (kept true), made from the series'
/// look where there is none (`_data_point`), opened; one there given the series' marker and
/// shape where it has none.
fn data_point<'a>(
    ser: &'a mut Owned,
    known: &mut Vec<(Option<String>, usize)>,
    make: &Make,
    plot: &str,
    index: usize,
) -> Option<&'a mut Owned> {
    let wanted = index.to_string();
    let found = known
        .iter()
        .find(|(idx, _)| idx.as_deref() == Some(wanted.as_str()))
        .map(|(_, at)| *at);
    let series_own = |name: &str| ser.place(name).and_then(|at| ser.read(at)).map(|e| Owned::open(&e));
    let marker = LINED.contains(&plot).then(|| series_own("marker")).flatten();
    let shape = series_own("spPr");
    // the point found, put back opened where it was, with what it left to its series stated
    // (it is about to be given a part of it)
    if let Some((at, mut point)) = found.and_then(|at| ser.remove(at).map(|point| (at, point))) {
        for (name, own) in [("marker", marker), ("spPr", shape)] {
            if let (None, Some(own)) = (point.place(name), own) {
                point.insert_ordered(Some(schema::DATA_POINT), own);
            }
        }
        return Some(ser.put(at, point));
    }
    let mut point = make.c("dPt").with(make.c("idx").with_attr("val", &wanted));
    if matches!(plot, "barChart" | "bar3DChart" | "bubbleChart") {
        point.push(make.c("invertIfNegative").with_attr("val", "0"));
    }
    if let Some(marker) = marker {
        point.push(marker);
    }
    point.push(make.c("bubble3D").with_attr("val", "0"));
    if let Some(shape) = shape {
        point.push(shape);
    }
    let later = known.iter().position(|(idx, _)| {
        idx.as_deref()
            .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|v| v.parse::<u64>().ok())
            .is_some_and(|v| v > index as u64)
    });
    let at = match later.and_then(|k| known.get(k)) {
        Some(&(_, at)) => {
            ser.insert(at, point);
            at
        }
        None => ser.insert_ordered(Some(schema::SER), point),
    };
    for (_, place) in known.iter_mut().filter(|(_, place)| *place >= at) {
        *place += 1;
    }
    known.insert(later.unwrap_or(known.len()), (Some(wanted), at));
    ser.at(at)
}
