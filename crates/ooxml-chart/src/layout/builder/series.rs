//! Owns: what the builder reads off the plot -- its series with their resolved fills,
//! outlines, lines, markers and labels; accent colours and their cycle; category labels;
//! which axes and plots apply; the value axis' reach, scale, ticks and their texts; and the
//! fonts text is drawn in.
//!
//! Must not: place or draw anything.

use super::widths::LinePart;
use super::{at, blanks_as, Builder, Labels, Series};
use crate::layout::consts::{
    ACCENT_KEYS, AXIS_MAX_INTERVALS, MAX_MAJOR_TICKS, MAX_MINOR_TICKS, MINOR_TICKS_PER_MAJOR, TICK_SLACK,
};
use crate::layout::paths::cycle_shift;
use crate::layout::scale::{apply_axis_limits, nice_axis_scale, NiceOptions, Scale, Stated};
use crate::layout::sources::{default_run, text_kern, text_size, text_typeface, text_typeface_ea};
use crate::layout::text::{east_asian_family, font_box, ChartFont};
use crate::model::{Axis, DataLabels, Plot};
use crate::pymath;
use ooxml_base::pynum::{py_max, py_min};
use ooxml_drawingml::drawable::{Colour, Fill};
use ooxml_drawingml::source;
use ooxml_drawingml::text::TextBody;
use ooxml_numfmt::{format_axis_number, format_number, format_serial_in_region, shows_date};
use std::sync::Arc;

/// Whether an outline is stated as `a:noFill`.
pub(crate) fn no_fill_outline(outline: Option<&source::Outline>) -> bool {
    outline.is_some_and(|o| matches!(o.fill, Some(source::Fill::None)))
}

impl<'a> Builder<'a> {
    /// Whether points of a single series take the accents in turn.
    pub fn vary_colors(&self) -> bool {
        if self.is_polar() {
            return self.plot.vary_colors != Some(false);
        }
        self.lone_and_varied()
    }

    /// The plot's series as drawn.
    pub fn series(&self) -> Vec<Series> {
        let mut out = Vec::new();
        for source in &self.plot.series {
            let mut fill = self.resolve.fill(source.fill.as_ref());
            let colour = self.series_colour(fill.as_ref(), source.index);
            if fill.is_none() {
                fill = Some(Fill::Solid(colour.clone()));
            }
            let outline = self.stated_line(source.outline.as_ref(), LinePart::Filled);
            let mut item = Series::new(source.name.as_ref().and_then(|n| n.plain()), colour, fill, outline);
            item.index = Some(source.index);
            item.values = source.values.clone();
            item.format_code = source.format_code.clone();
            // (what a file leaves out: Office 2007 meant no by it, the later ones read it as yes)
            let unsaid = !self.style.office_2007;
            item.inverts = source.invert_if_negative.unwrap_or(unsaid);
            item.inverted_fill = self.resolve.fill(source.inverted_fill.as_ref());
            if self.vary_colors() && source.fill.is_none() && !self.style.accents.is_empty() {
                let count = self.point_colour_count(item.values.len());
                item.vary_fills = (0..item.values.len())
                    .map(|i| Fill::Solid(self.cycle_accent(i, count)))
                    .collect();
            }
            let keyed = self.is_line()
                || (self.is_scatter() && !self.is_bubble())
                || (self.is_radar() && self.radar_style() != "filled");
            if keyed {
                self.read_lined_style(&mut item, source);
                item.line_keyed = self.plot.kind != "line3DChart";
            }
            item.labels = Some(self.read_labels(&[source.data_labels.as_ref(), self.plot.data_labels.as_ref()]));
            item.errors = self.read_errors(source);
            item.label_range = source.label_range.clone().unwrap_or_default();
            if let Some(own) = &source.data_labels {
                for (index, labels) in &own.overrides {
                    let read = self.read_labels(&[Some(labels), Some(own), self.plot.data_labels.as_ref()]);
                    item.point_labels.insert(*index, read);
                }
            }
            for point in &source.data_points {
                let inverts = point.invert_if_negative.unwrap_or(unsaid);
                item.point_inverts.insert(point.index, inverts);
                if let Some(f) = self.resolve.fill(point.fill.as_ref()) {
                    item.point_fills.insert(point.index, f);
                }
                if let Some(o) = self.stated_line(point.outline.as_ref(), LinePart::Filled) {
                    item.point_outlines.insert(point.index, o);
                }
            }
            out.push(item);
        }
        out
    }

    /// Data labels read through their cascade, the first stating each flag winning.
    pub fn read_labels(&self, sources: &[Option<&DataLabels>]) -> Labels {
        let present: Vec<&DataLabels> = sources.iter().flatten().copied().collect();
        if present.iter().any(|s| s.delete == Some(true)) {
            return Labels::default();
        }
        let flag = |get: fn(&DataLabels) -> Option<bool>| present.iter().find_map(|s| get(s)).unwrap_or(false);
        let number_format = present.iter().find(|s| s.number_format.is_some()).and_then(|s| {
            if s.number_format_source_linked == Some(true) {
                None
            } else {
                s.number_format.clone()
            }
        });
        let mut labels = Labels {
            show_value: flag(|s| s.show_value),
            show_category: flag(|s| s.show_category_name),
            show_series: flag(|s| s.show_series_name),
            show_percent: flag(|s| s.show_percent),
            show_bubble_size: flag(|s| s.show_bubble_size),
            position: present
                .iter()
                .find_map(|s| s.position.clone().filter(|p| !p.is_empty())),
            number_format,
            font: None,
            colour: None,
            text: present.first().and_then(|s| s.text.clone()),
            show_range: flag(|s| s.show_range),
            fill: None,
        };
        if labels.anything() {
            labels.fill = self.box_fill(present.iter().find_map(|s| s.fill.as_ref()));
            let bodies: Vec<Option<&TextBody>> = present.iter().map(|s| s.text_properties.as_ref()).collect();
            let font = self.data_label_font(&bodies);
            labels.colour = Some(font.colour.clone().unwrap_or_else(|| self.style.colour.clone()));
            labels.font = Some(font);
        }
        labels
    }

    /// The colour the first body (then the chart's) states for its default run.
    pub fn text_colour(&self, sources: &[Option<&TextBody>]) -> Option<Colour> {
        let chart = self.chart.text_properties.as_ref();
        for source in sources.iter().copied().chain(std::iter::once(chart)) {
            if let Some(colour) = default_run(source).and_then(|r| r.colour.clone()) {
                if let Some(Fill::Solid(c)) = self.resolve.fill(Some(&source::Fill::Solid(colour))) {
                    return Some(c);
                }
            }
        }
        None
    }

    fn point_colour_count(&self, points: usize) -> usize {
        if self.is_of_pie() {
            points + 1
        } else {
            points
        }
    }

    /// The accent for `index` (Python's `accents[index % len(accents)]`).
    pub(super) fn accent(&self, index: i64) -> Option<Colour> {
        let count = i64::try_from(self.style.accents.len()).ok().filter(|c| *c > 0)?;
        self.style
            .accents
            .get(usize::try_from(index.rem_euclid(count)).ok()?)
            .cloned()
    }

    /// The accent for point `index` of `count`, shifted on each repetition past six.
    pub fn cycle_accent(&self, index: usize, count: usize) -> Colour {
        let accents = &self.style.accents;
        let base = accents
            .get(index % accents.len().max(1))
            .cloned()
            .unwrap_or_else(|| Colour::opaque("#4472C4"));
        if count <= ACCENT_KEYS.len() {
            return base;
        }
        Colour {
            hex: cycle_shift(&base.hex, index / ACCENT_KEYS.len()),
            alpha: base.alpha,
        }
    }

    fn series_colour(&self, fill: Option<&Fill>, index: i64) -> Colour {
        if let Some(Fill::Solid(c)) = fill {
            return c.clone();
        }
        self.accent(index).unwrap_or_else(|| Colour::opaque("#4472C4"))
    }

    /// The category labels: the first plot's series that states any, padded with numbers.
    pub fn categories(&self, series: &[Series], labels: bool) -> Vec<String> {
        let longest = series.iter().map(|s| s.values.len()).max().unwrap_or(0);
        let mut names: Vec<String> = Vec::new();
        'plots: for plot in &self.plots {
            for source in &plot.series {
                if source.categories.iter().any(|c| !c.is_empty()) {
                    names = if labels {
                        self.category_texts(source)
                    } else {
                        source.categories.clone()
                    };
                    break;
                }
            }
            if !names.is_empty() {
                break 'plots;
            }
        }
        let have = names.len();
        names.extend((have..longest).map(|i| (i + 1).to_string()));
        names
    }

    /// A series' category labels with numbers and dates written through their codes.
    pub fn category_texts(&self, source: &crate::model::Series) -> Vec<String> {
        let mut names = source.categories.clone();
        // (a scatter's x, plain whatever format they state: chart-combined-plots-2026-12-26)
        if let (None, Some(xs)) = (&source.category_values, &source.x_values) {
            for (name, x) in names.iter_mut().zip(xs) {
                if let Some(x) = *x {
                    *name = self.number_text(x, None);
                }
            }
            return names;
        }
        let Some(values) = source.category_values.as_ref().filter(|v| !v.is_empty()) else {
            return names;
        };
        let own = source.category_point_format_codes.clone().unwrap_or_default();
        for (index, value) in values.iter().enumerate() {
            let Some(value) = *value else { continue };
            if index >= names.len() {
                continue;
            }
            let code = own
                .get(index)
                .cloned()
                .flatten()
                .filter(|c| !c.is_empty())
                .or_else(|| source.category_format_code.clone());
            if let Some(name) = names.get_mut(index) {
                *name = self.number_text(value, code.as_deref());
            }
        }
        names
    }

    /// `value` as a label or a name shows it through `code`: a date as the computer's region
    /// writes it, where the document's rules say so.
    pub fn number_text(&self, value: f64, code: Option<&str>) -> String {
        let date1904 = self.chart.date1904;
        let day = (self.rules.region_dates && shows_date(code, value))
            .then(|| format_serial_in_region(value, code, self.locale, date1904))
            .flatten();
        day.unwrap_or_else(|| format_number(value, code, self.locale, date1904))
    }

    /// The axis the plot's `position`th `c:axId` names.
    pub fn axis_for(&self, position: usize) -> Option<&'a Axis> {
        axis_for_plot(self.chart, self.plot, position)
    }

    /// The first axis of `kind`.
    pub fn axis_of_kind(&self, kind: &str) -> Option<&'a Axis> {
        self.chart.axes.iter().find(|a| a.kind == kind)
    }

    /// The value axis (the plot's second, else the first `valAx`).
    pub fn value_axis(&self) -> Option<&'a Axis> {
        self.axis_for(1).or_else(|| self.axis_of_kind("valAx"))
    }

    /// The category axis (the plot's first, else the first `catAx`).
    pub fn category_axis(&self) -> Option<&'a Axis> {
        self.axis_for(0).or_else(|| self.axis_of_kind("catAx"))
    }

    /// `plot`'s value axis.
    pub fn plot_value_axis(&self, plot: &Plot) -> Option<&'a Axis> {
        axis_for_plot(self.chart, plot, 1).or_else(|| self.axis_of_kind("valAx"))
    }

    /// Whether any drawn plot keys its legend with a line.
    pub fn any_line_keyed(&mut self) -> bool {
        self.drawn_plots()
            .into_iter()
            .any(|plot| self.for_plot(plot, |b| b.is_line_keyed()))
    }

    /// Whether this plot keys its legend with a line.
    pub fn is_line_keyed(&self) -> bool {
        ((self.is_line() && self.plot.kind != "line3DChart")
            || (self.is_scatter() && !self.is_bubble())
            || (self.is_radar() && self.radar_style() != "filled"))
            && self.draws_a_rule()
    }

    fn draws_a_rule(&self) -> bool {
        self.plot.series.iter().any(|s| !no_fill_outline(s.outline.as_ref()))
    }

    /// The numbers a value axis must reach: each value, or where each part of a stack ends, and the
    /// ends of their error bars; a point without a value is 0 where it is drawn as one
    /// (chart-far-axis-2026-12-28).
    pub fn axis_reach(&self, series: &[Series]) -> Vec<f64> {
        let ends = |item: &Series, index: usize, value: f64| -> Vec<f64> {
            let errors = item.errors.iter().filter(|e| !e.of_x);
            let reach = errors.filter_map(|e| e.reaches.get(index).copied());
            reach.flat_map(|r| r.ends().map(|end| value + end)).collect()
        };
        let zero = blanks_as(self.chart.display_blanks_as.as_deref(), self.is_area()) == "zero";
        let blank = zero.then_some(0.0);
        let mut numbers = Vec::new();
        if self.stacked("clustered") {
            let length = series.iter().map(|s| s.values.len()).max().unwrap_or(0);
            for index in 0..length {
                let column: Vec<f64> = series.iter().filter_map(|s| at(&s.values, index)).collect();
                let sides = [column.iter().any(|v| *v > 0.0), column.iter().any(|v| *v < 0.0)];
                for (above, _) in [true, false].into_iter().zip(sides).filter(|(_, any)| *any) {
                    let side = column
                        .iter()
                        .copied()
                        .filter(|v| if above { *v > 0.0 } else { *v < 0.0 });
                    numbers.push(pymath::sum(side));
                }
                let (mut above, mut below) = (0.0, 0.0);
                for item in series {
                    let missing = blank.filter(|_| index < item.values.len());
                    let Some(value) = at(&item.values, index).or(missing) else {
                        continue;
                    };
                    let top = if value >= 0.0 { &mut above } else { &mut below };
                    *top += value;
                    numbers.push(*top);
                    numbers.extend(ends(item, index, *top));
                }
            }
            return numbers;
        }
        for item in series {
            for (index, value) in item.values.iter().enumerate() {
                let Some(value) = value.or(blank) else {
                    continue;
                };
                numbers.push(value);
                numbers.extend(ends(item, index, value));
            }
        }
        numbers
    }

    /// The value axis' scale for `series` (or `numbers`).
    pub fn scale(
        &mut self,
        series: &[Series],
        axis: Option<&'a Axis>,
        radial_pt: Option<f64>,
        numbers: Option<Vec<f64>>,
    ) -> Scale {
        if self.grouping_or("") == "percentStacked" {
            return Scale::new(0.0, 1.0, 0.1);
        }
        let mut numbers = numbers.unwrap_or_else(|| self.axis_reach(series));
        if numbers.is_empty() {
            // (no value at all: an axis as for 0 and 1)
            numbers = vec![0.0, 1.0];
        }
        let horizontal = self.horizontal();
        let (low, high) = min_max(&numbers);
        let strict = !(self.is_radar() || self.is_three_d());
        let scaled = |intervals: i64| {
            nice_axis_scale(
                low,
                high,
                NiceOptions {
                    intervals,
                    strict,
                    stated: Stated::of(axis),
                    ..NiceOptions::default()
                },
            )
        };
        let provisional = scaled(AXIS_MAX_INTERVALS);
        let intervals = self.value_axis_intervals(axis, horizontal, Some(provisional), radial_pt);
        let scale = if intervals >= AXIS_MAX_INTERVALS {
            provisional
        } else {
            scaled(intervals)
        };
        apply_axis_limits(scale, axis)
    }

    /// Each major tick's value and text.
    pub fn tick_texts(&self, scale: Scale, axis: Option<&Axis>) -> Vec<(f64, String)> {
        // shares are per cent, unless the axis has a code of its own
        let own = axis.is_some_and(|a| a.number_format_source_linked == Some(false));
        let code = if self.grouping_or("") == "percentStacked" && !own {
            Some("0%".into())
        } else {
            self.axis_format(axis)
        };
        let mut values = tick_values(scale);
        if values.is_empty() {
            values.push(scale.minimum);
        }
        let text = |v: f64| {
            let shown = rounded_tick(v, scale);
            format_axis_number(shown, code.as_deref(), self.locale, self.chart.date1904)
        };
        values.into_iter().map(|v| (v, text(v))).collect()
    }

    fn axis_format(&self, axis: Option<&Axis>) -> Option<String> {
        let axis = axis?;
        let own = axis.number_format.clone().filter(|f| f != "General");
        if own.as_deref().is_some_and(|o| !o.is_empty()) && axis.number_format_source_linked != Some(true) {
            return own;
        }
        if axis.number_format_source_linked == Some(false) {
            return None;
        }
        for source in &self.plot.series {
            if let Some(code) = source.format_code.as_ref().filter(|c| !c.is_empty() && *c != "General") {
                return Some(code.clone());
            }
        }
        own
    }

    /// The font of data labels whose text properties are `sources`.
    fn data_label_font(&self, sources: &[Option<&TextBody>]) -> ChartFont {
        let chart = self.chart.text_properties.as_ref();
        let stated = sources.iter().copied().chain([chart]).find_map(text_kern);
        ChartFont {
            kern: self.rules.kern(stated),
            ..self.font(sources)
        }
    }

    /// The face, size and colour names are drawn in, from their bodies and then the chart's.
    fn font(&self, sources: &[Option<&TextBody>]) -> ChartFont {
        let (mut size, mut typeface, mut typeface_ea) = (None, None, None);
        let chart = self.chart.text_properties.as_ref();
        for source in sources.iter().copied().chain(std::iter::once(chart)) {
            size = size.or_else(|| text_size(source));
            typeface = typeface.or_else(|| text_typeface(source));
            typeface_ea = typeface_ea.or_else(|| text_typeface_ea(source));
        }
        let family = typeface
            .filter(|t| !t.is_empty())
            .and_then(|t| self.resolve.typeface(t))
            .filter(|f| !f.is_empty())
            .or_else(|| self.style.font_family.clone());
        let resolved_ea = typeface_ea
            .filter(|t| !t.is_empty())
            .and_then(|t| self.resolve.typeface(t));
        let family_ea = east_asian_family(&[resolved_ea.as_deref(), self.style.font_family_ea.as_deref()]);
        let size = size.unwrap_or(self.style.font_size);
        ChartFont {
            box_: font_box(&self.office, family.as_deref(), size),
            box_ea: family_ea.as_deref().map(|f| font_box(&self.office, Some(f), size)),
            family,
            family_ea,
            colour: self.text_colour(sources),
            kern: self.rules.names_kern(),
            office: Arc::clone(&self.office),
        }
    }

    /// An axis' label font.
    pub fn label_font(&self, axis: Option<&Axis>) -> ChartFont {
        self.font(&[axis.and_then(|a| a.text_properties.as_ref())])
    }

    /// The legend's font.
    pub fn legend_font(&self) -> ChartFont {
        self.font(&[self.chart.legend.as_ref().and_then(|l| l.text_properties.as_ref())])
    }
}

/// The axis `plot`'s `position`th `c:axId` names.
pub(crate) fn axis_for_plot<'a>(chart: &'a crate::model::Chart, plot: &Plot, position: usize) -> Option<&'a Axis> {
    let wanted = plot.axis_ids.get(position)?;
    chart
        .axes
        .iter()
        .find(|a| a.axis_id.as_deref() == Some(wanted.as_str()))
}

/// Python's `min(values), max(values)` of a non-empty list.
pub(crate) fn min_max(values: &[f64]) -> (f64, f64) {
    let first = values.first().copied().unwrap_or(0.0);
    values
        .iter()
        .skip(1)
        .fold((first, first), |(lo, hi), v| (py_min(lo, *v), py_max(hi, *v)))
}

/// A tick to the fifteen digits its scale's farther end has: steps of 0.2 from -1 meet 0, and
/// steps of 123.456789 from -617.28395 end at -0.000005, as PowerPoint writes them.
fn rounded_tick(value: f64, scale: Scale) -> f64 {
    let reach = scale.minimum.abs().max(scale.maximum.abs());
    #[allow(clippy::cast_possible_truncation)]
    let digit = 10f64.powi(reach.log10().floor() as i32 - 14);
    if digit.is_normal() {
        (value / digit).round() * digit
    } else {
        value
    }
}

/// The major ticks' values.
pub(crate) fn tick_values(scale: Scale) -> Vec<f64> {
    steps_along(scale, scale.unit, MAX_MAJOR_TICKS)
}

/// The minor ticks' values.
pub(crate) fn minor_tick_values(scale: Scale, axis: Option<&Axis>) -> Vec<f64> {
    let stated = axis.and_then(|a| a.minor_unit).filter(|u| *u > 0.0);
    steps_along(
        scale,
        stated.unwrap_or(scale.unit / MINOR_TICKS_PER_MAJOR),
        MAX_MINOR_TICKS,
    )
}

/// The minimum and every whole `step` from it that is not past the maximum
/// (chart-ticks-2026-12-28); none where there would be more than `most`.
fn steps_along(scale: Scale, step: f64, most: usize) -> Vec<f64> {
    let steps = (scale.maximum - scale.minimum) / step;
    #[allow(clippy::cast_precision_loss)]
    if step <= 0.0 || !step.is_finite() || !steps.is_finite() || steps <= 0.0 || steps > most as f64 {
        return Vec::new();
    }
    let end = scale.maximum + TICK_SLACK * scale.minimum.abs().max(scale.maximum.abs());
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let nearest = steps.round() as usize;
    #[allow(clippy::cast_precision_loss)]
    let at = |i: usize| scale.minimum + i as f64 * step;
    (0..=nearest).map(at).filter(|v| *v <= end).collect()
}
