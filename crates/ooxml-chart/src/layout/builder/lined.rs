//! Owns: how a line, scatter or radar series and each of its points look -- the series' line
//! and marker, a point's own (`c:dPt`), and the accents its points take in turn -- and drawing
//! a series' line in stretches of one look, with its markers. Measured in PowerPoint:
//! `powerpoint/observations/chart-point-markers.json` (chart-point-markers-2026-12-26).
//!
//! Must not: work out where a point stands.

use super::series::no_fill_outline;
use super::{Builder, Series};
use crate::layout::consts::{
    marker_preset, DEFAULT_LINE_SERIES_WIDTH_EMU, DEFAULT_MARKER_CYCLE, DEFAULT_MARKER_OUTLINE_EMU,
    DEFAULT_MARKER_SIZE_PT, NAMED_MARKER_SIZE_PT, RADAR_MARKER_SIZE_PT,
};
use crate::layout::paths::Point;
use crate::layout::three_d::Rect;
use crate::model::{DataPoint, Marker};
use ooxml_drawingml::drawable::{Colour, Fill, Outline};
use ooxml_drawingml::source;

/// A point drawn: which one it is, and where it stands.
pub(crate) type Placed = (usize, Point);

/// A marker as drawn.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MarkerLook {
    /// `None` where no marker is shown.
    pub symbol: Option<String>,
    pub size: f64,
    pub fill: Option<Fill>,
    pub outline: Option<Outline>,
}

impl Default for MarkerLook {
    fn default() -> MarkerLook {
        MarkerLook {
            symbol: None,
            size: DEFAULT_MARKER_SIZE_PT,
            fill: None,
            outline: None,
        }
    }
}

/// What is automatic where the chart states nothing: the place in the cycle of symbols, and
/// the colour.
struct Automatic {
    place: i64,
    colour: Colour,
}

/// The symbol a marker names (`auto` names none).
fn named(marker: Option<&Marker>) -> Option<String> {
    marker.and_then(|m| m.symbol.clone()).filter(|s| s != "auto")
}

fn stated_size(marker: Option<&Marker>) -> Option<f64> {
    marker.and_then(|m| m.size).filter(|s| *s != 0.0)
}

impl Series {
    /// The marker of point `index`: its own, else the series'.
    pub fn marker_at(&self, index: usize) -> &MarkerLook {
        i64::try_from(index)
            .ok()
            .and_then(|k| self.point_markers.get(&k))
            .unwrap_or(&self.marker)
    }

    /// The line that ends at point `index`: its own, else the series'.
    pub(super) fn line_at(&self, index: usize) -> Option<&Outline> {
        i64::try_from(index)
            .ok()
            .and_then(|k| self.point_lines.get(&k))
            .unwrap_or(&self.line)
            .as_ref()
    }
}

impl Builder<'_> {
    /// The line and marker of `item`, and those of its points that have their own.
    pub(super) fn read_lined_style(&self, item: &mut Series, source: &crate::model::Series) {
        let accent = self.accent(source.index);
        let stated = self.resolve.outline(source.outline.as_ref()).and_then(|o| o.fill);
        if let Some(Fill::Solid(c)) = &stated {
            item.colour = c.clone();
        } else if let Some(accent) = &accent {
            item.colour = accent.clone();
        }
        let width_drawn = self.rules.stated_line_width;
        item.line = self.line_look(source.outline.as_ref(), &item.colour, width_drawn);
        item.smooth = source.smooth != Some(false);
        let automatic = Automatic {
            place: source.index,
            colour: accent.unwrap_or_else(|| item.colour.clone()),
        };
        item.marker = self.marker_look(source.marker.as_ref(), None, &automatic);
        let varied = self.lone_and_varied() && !self.style.accents.is_empty();
        if varied {
            self.vary_points(item, source, stated.is_none());
        }
        for point in &source.data_points {
            let own = match usize::try_from(point.index) {
                Ok(index) if varied => self.varied(index, item.values.len()),
                _ => Automatic {
                    place: automatic.place,
                    colour: automatic.colour.clone(),
                },
            };
            self.read_point_style(item, source, point, &own);
        }
    }

    /// Whether the chart has one series, whose points take the accents in turn unless it states
    /// that they do not. A combination chart's never do.
    pub(super) fn lone_and_varied(&self) -> bool {
        self.plot.vary_colors != Some(false) && self.lone_series()
    }

    /// Whether the chart has one series in all.
    pub(super) fn lone_series(&self) -> bool {
        self.plots.iter().map(|p| p.series.len()).sum::<usize>() == 1
    }

    /// The accents a lone series' points take in turn, each its marker's and the line's to it,
    /// where the series states no look of its own for them.
    fn vary_points(&self, item: &mut Series, source: &crate::model::Series, line: bool) {
        for (index, key) in (0..item.values.len()).zip(0i64..) {
            let own = self.varied(index, item.values.len());
            let marker = self.marker_look(source.marker.as_ref(), None, &own);
            item.point_markers.insert(key, marker);
            if let (true, Some(series)) = (line, &item.line) {
                let mut varied = series.clone();
                varied.fill = Some(Fill::Solid(own.colour));
                item.point_lines.insert(key, Some(varied));
            }
        }
    }

    fn varied(&self, index: usize, count: usize) -> Automatic {
        Automatic {
            place: i64::try_from(index).unwrap_or(0),
            colour: self.cycle_accent(index, count),
        }
    }

    /// A `c:dPt`: its `c:marker` is its marker's look, its `c:spPr` the line's to it.
    fn read_point_style(
        &self,
        item: &mut Series,
        source: &crate::model::Series,
        point: &DataPoint,
        automatic: &Automatic,
    ) {
        if let Some(own) = &point.marker {
            let look = self.marker_look(source.marker.as_ref(), Some(own), automatic);
            item.point_markers.insert(point.index, look);
        }
        if point.styled {
            let line = self.line_look(point.outline.as_ref(), &automatic.colour, true);
            item.point_lines.insert(point.index, line);
        }
    }

    /// The line `stated` draws, automatic in the colour (`colour`) and the width it leaves out:
    /// without a colour, its own width only with `width_drawn`. `None` for a stated no line.
    fn line_look(&self, stated: Option<&source::Outline>, colour: &Colour, width_drawn: bool) -> Option<Outline> {
        if no_fill_outline(stated) {
            return None;
        }
        let mut line = match self.resolve.outline(stated) {
            Some(mut o) if o.fill.is_some() => {
                if stated.is_some_and(|s| s.width.is_none()) {
                    o.width = DEFAULT_LINE_SERIES_WIDTH_EMU;
                }
                o
            }
            other => {
                let width = other.filter(|_| width_drawn).map(|o| o.width);
                Outline::solid(width.unwrap_or(DEFAULT_LINE_SERIES_WIDTH_EMU), colour.clone())
            }
        };
        if line.line_cap.is_none() {
            line.line_cap = Some("round".into());
        }
        Some(line)
    }

    /// The marker of a series, or of its point with a `c:marker` of its own. A point's takes
    /// the series' symbol where it names none, and its size too, but 5 pt where it names a
    /// symbol; its `c:spPr` stands in the series' place whole, what it leaves out automatic.
    fn marker_look(&self, series: Option<&Marker>, point: Option<&Marker>, automatic: &Automatic) -> MarkerLook {
        let cycled = || {
            let place = usize::try_from(automatic.place.rem_euclid(6)).unwrap_or(0);
            DEFAULT_MARKER_CYCLE.get(place).map(|s| (*s).to_owned())
        };
        let own = named(point);
        let size = stated_size(point)
            .or_else(|| own.is_some().then_some(NAMED_MARKER_SIZE_PT))
            .or_else(|| stated_size(series))
            .unwrap_or(if self.is_radar() {
                RADAR_MARKER_SIZE_PT
            } else {
                DEFAULT_MARKER_SIZE_PT
            });
        let look = point.filter(|m| m.styled).or(series);
        MarkerLook {
            symbol: own.or_else(|| named(series)).or_else(cycled).filter(|s| s != "none"),
            size,
            fill: look
                .and_then(|m| self.resolve.fill(m.fill.as_ref()))
                .or_else(|| Some(Fill::Solid(automatic.colour.clone()))),
            outline: self.marker_outline(look, &automatic.colour),
        }
    }

    /// The line round a marker: the one stated, automatic in what it leaves out; none where it
    /// is stated as no line.
    fn marker_outline(&self, look: Option<&Marker>, automatic: &Colour) -> Option<Outline> {
        let stated = look.and_then(|m| m.outline.as_ref());
        if no_fill_outline(stated) {
            return None;
        }
        let coloured = |mut line: Outline| {
            line.fill = line.fill.or_else(|| Some(Fill::Solid(automatic.clone())));
            if stated.is_some_and(|s| s.width.is_none()) {
                line.width = DEFAULT_MARKER_OUTLINE_EMU;
            }
            line
        };
        let line = self.resolve.outline(stated).map(coloured);
        line.or_else(|| Some(Outline::solid(DEFAULT_MARKER_OUTLINE_EMU, automatic.clone())))
    }

    /// A series' line through each of `runs`, then the markers of `points`.
    pub(super) fn draw_lined(&mut self, runs: &[Vec<Placed>], points: &[Option<Placed>], item: &Series, smooth: bool) {
        for run in runs {
            self.draw_run(run, item, smooth);
        }
        for (index, point) in points.iter().flatten() {
            let look = item.marker_at(*index);
            if look.symbol.is_some() {
                self.marker(*point, look);
            }
        }
    }

    /// The line through `run`, in stretches of one look: the points' own first, the series'
    /// over them, as PowerPoint paints them.
    fn draw_run(&mut self, run: &[Placed], item: &Series, smooth: bool) {
        let points: Vec<Point> = run.iter().map(|(_, p)| *p).collect();
        let mut stretches: Vec<(usize, usize, Option<&Outline>)> = Vec::new();
        for (end, (index, _)) in run.iter().enumerate().skip(1) {
            let line = item.line_at(*index);
            match stretches.last_mut() {
                Some(last) if last.2 == line => last.1 = end,
                _ => stretches.push((end - 1, end, line)),
            }
        }
        let (series, own): (Vec<_>, Vec<_>) = stretches.into_iter().partition(|s| s.2 == item.line.as_ref());
        for (from, to, line) in own.into_iter().chain(series) {
            if let Some(line) = line {
                self.polyline_part(&points, (from, to), line, smooth);
            }
        }
    }

    /// A marker at `centre`.
    pub(super) fn marker(&mut self, centre: Point, look: &MarkerLook) {
        let half = look.size / 2.0;
        let rect = Rect::new(centre.0 - half, centre.1 - half, centre.0 + half, centre.1 + half);
        let preset = marker_preset(look.symbol.as_deref().unwrap_or("")).unwrap_or("ellipse");
        self.rect(rect, look.fill.clone(), look.outline.clone(), preset);
    }
}
