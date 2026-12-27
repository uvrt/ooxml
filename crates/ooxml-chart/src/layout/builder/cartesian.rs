//! Owns: cartesian charts -- bars, lines, areas, stock and surface charts and their
//! combinations, with a secondary value axis -- and scatter and bubble charts (two value
//! axes, their crossing, bubbles and point labels).
//!
//! Must not: lay out a polar chart.

use super::frame::{texts, PlotRectInput};
use super::second::{Across, Beyond, ValueAxes};
use super::series::axis_for_plot;
use super::{same_axis, Builder, Group, Series};
use crate::layout::consts::EDGE_INSET_PT;
use crate::layout::data::ChartData;
use crate::layout::scale::Scale;
use crate::layout::text::ChartFont;
use crate::layout::three_d::Rect;
use crate::model::Axis;

/// A cartesian chart's plots and axes: each plot drawn as a group, its series and (a
/// scatter's) x values and scale, the shared categories, the value (and secondary) and
/// category axes with the groups on each, their scales, fonts and tick texts, and the second
/// pair's axis across the plot.
struct Combo<'a> {
    groups: Vec<Group<'a>>,
    drawn: Vec<Vec<Series>>,
    x_values: Vec<Vec<Vec<Option<f64>>>>,
    x_scales: Vec<Option<Scale>>,
    series: Vec<Series>,
    categories: Vec<String>,
    values: ValueAxes<'a>,
    category_axis: Option<&'a Axis>,
    primary: Vec<usize>,
    secondary: Vec<usize>,
    scale: Scale,
    second_scale: Option<Scale>,
    tick_texts: Vec<(f64, String)>,
    second_texts: Option<Vec<(f64, String)>>,
    value_font: ChartFont,
    category_font: ChartFont,
    second_font: Option<ChartFont>,
    across: Option<Across<'a>>,
}

/// Which way a value maps to a position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Along {
    X,
    Y,
}

impl<'a> Builder<'a> {
    /// A position along `along` for `value`.
    pub fn to_position(&self, along: Along, rect: Rect, value: f64, scale: Scale) -> f64 {
        match along {
            Along::X => self.value_to_x(rect, value, scale),
            Along::Y => self.value_to_y(rect, value, scale),
        }
    }

    /// A bar, line, area, stock or surface chart, or a combination of them.
    pub fn build_cartesian(&mut self) -> ChartData {
        let mut combo = self.combo();
        self.combo_scales(&mut combo);
        self.combo_across(&mut combo);
        let second = combo.second_texts.as_deref().zip(combo.second_font.as_ref());
        let (second, left) = self.second_sides(&combo.values, second);
        let plot_rect = self.plot_rect(&PlotRectInput {
            tick_texts: &combo.tick_texts,
            categories: &combo.categories,
            value_font: &combo.value_font,
            category_font: &combo.category_font,
            scale: combo.scale,
            second,
            beyond: Beyond {
                left,
                across: combo.across.as_ref(),
            },
            flat: false,
        });
        let second_band = match second {
            Some((t, f)) if !t.is_empty() => self.value_label_band(&texts(t), f) - EDGE_INSET_PT,
            _ => 0.0,
        };
        for group in &mut combo.groups {
            group.state.scene = self.group.scene;
        }
        self.draw_background(plot_rect, None);
        self.draw_title();
        self.draw_axis_titles(plot_rect);
        self.draw_combo_back(&mut combo, plot_rect);
        self.draw_combo_axes(&combo, plot_rect);
        self.draw_combo_front(&mut combo, plot_rect, second_band);
        let mut data = self.chart_data(&combo.series, None, Some(combo.scale));
        data.bar_direction = Some(self.plot.bar_direction.clone().unwrap_or_else(|| "col".into()));
        data
    }

    /// The plots drawn, their series, categories and axes.
    fn combo(&mut self) -> Combo<'a> {
        let mut groups: Vec<Group<'a>> = self.drawn_plots().into_iter().map(|p| self.group_for(p)).collect();
        if self.any_line_keyed() {
            self.group.line_legend_keys = true;
            for group in &mut groups {
                group.state.line_legend_keys = true;
            }
        }
        let mut drawn: Vec<Vec<Series>> = Vec::new();
        let mut x_values = Vec::new();
        for group in &mut groups {
            let series = self.in_group(group, |b| b.series());
            let xs = |b: &mut Self| series.iter().enumerate().map(|(i, s)| b.x_values(i, s)).collect();
            x_values.push(self.in_group(group, xs));
            drawn.push(series);
        }
        let series: Vec<Series> = drawn.iter().flatten().cloned().collect();
        let categories = self.categories(&series, true);
        let alone = ValueAxes {
            first: self.value_axis(),
            second: None,
            shared: false,
        };
        let values = Some(groups.len() > 1).filter(|g| *g).and_then(|_| self.value_axes());
        let values = values.unwrap_or(alone);
        let (value_axis, second_axis) = (values.first, values.second);
        let category_axis = self.category_axis();
        let attached = |b: &Self, axis: Option<&Axis>| -> Vec<usize> {
            let on = |g: &Group<'a>| same_axis(b.plot_value_axis(g.plot), axis);
            (0..groups.len()).filter(|&i| groups.get(i).is_some_and(on)).collect()
        };
        let mut primary = attached(self, value_axis);
        if primary.is_empty() {
            primary = vec![0];
        }
        let secondary = if second_axis.is_some() {
            attached(self, second_axis)
        } else {
            Vec::new()
        };
        let value_font = self.label_font(value_axis);
        let category_font = self.label_font(category_axis);
        Combo {
            x_scales: vec![None; groups.len()],
            groups,
            drawn,
            x_values,
            series,
            categories,
            values,
            category_axis,
            primary,
            secondary,
            scale: Scale::new(0.0, 1.0, 1.0),
            second_scale: None,
            tick_texts: Vec::new(),
            second_texts: None,
            value_font,
            category_font,
            second_font: None,
            across: None,
        }
    }

    /// The primary and secondary scales, and their tick texts.
    fn combo_scales(&mut self, combo: &mut Combo<'a>) {
        let (mut value_axis, second_axis) = (combo.values.first, combo.values.second);
        let every: Vec<usize> = (0..combo.groups.len()).collect();
        let shared = combo.values.shared;
        if shared && value_axis.is_some_and(|a| a.delete) && second_axis.is_some_and(|a| !a.delete) {
            value_axis = second_axis;
        }
        let on = if shared { &every } else { &combo.primary };
        let x_values = if self.horizontal() {
            self.lying_x_values(combo)
        } else {
            Vec::new()
        };
        let scale = self.axis_scale((&mut combo.groups, &combo.drawn), on, value_axis, x_values);
        combo.scale = scale;
        self.group.bands_scale = Some(scale);
        for group in &mut combo.groups {
            group.state.bands_scale = Some(scale);
        }
        let lead = combo.primary.first().copied().unwrap_or(0);
        combo.tick_texts = match combo.groups.get_mut(lead) {
            Some(group) => self.in_group(group, |b| b.tick_texts(scale, value_axis)),
            None => self.tick_texts(scale, value_axis),
        };
        if combo.secondary.is_empty() {
            return;
        }
        let second_scale = if shared {
            scale
        } else {
            self.axis_scale(
                (&mut combo.groups, &combo.drawn),
                &combo.secondary,
                second_axis,
                Vec::new(),
            )
        };
        combo.second_scale = Some(second_scale);
        combo.second_font = Some(self.label_font(second_axis));
        let first = combo.secondary.first().copied().unwrap_or(0);
        combo.second_texts = combo
            .groups
            .get_mut(first)
            .map(|g| self.in_group(g, |b| b.tick_texts(second_scale, second_axis)));
    }

    /// Whether a scatter's `x_axis` is one of its own: shown, and not the first pair's.
    fn own_x_axis(&self, combo: &Combo<'a>, plot: &crate::model::Plot) -> Option<&'a Axis> {
        let axis = axis_for_plot(self.chart, plot, 0).filter(|a| !a.delete)?;
        (!same_axis(Some(axis), combo.category_axis)).then_some(axis)
    }

    /// The x values of the scatters that take the horizontal bars' value axis for their own.
    fn lying_x_values(&self, combo: &Combo<'a>) -> Vec<f64> {
        let mut numbers = Vec::new();
        for ((group, drawn), xs) in combo.groups.iter().zip(&combo.drawn).zip(&combo.x_values) {
            if group.plot.kind == "scatterChart" && self.own_x_axis(combo, group.plot).is_none() {
                numbers.extend(Self::x_reach(drawn, xs));
            }
        }
        numbers
    }

    /// Each scatter's x scale -- its own axis', or where that is not shown the first pair's (a
    /// category a step) -- and the second pair's axis across the plot, where it is shown.
    fn combo_across(&mut self, combo: &mut Combo<'a>) {
        for index in 0..combo.groups.len() {
            let Some(plot) = combo.groups.get(index).map(|g| g.plot) else {
                continue;
            };
            let scatter = plot.kind == "scatterChart";
            let own = self.own_x_axis(combo, plot);
            let mut numbers = None;
            if scatter {
                let xs = match (combo.drawn.get(index), combo.x_values.get(index)) {
                    (Some(drawn), Some(xs)) => Self::x_reach(drawn, xs),
                    _ => Vec::new(),
                };
                let scale = match own {
                    Some(axis) => self.scatter_scale(&xs, own, true, 0.0).reversed_for(Some(axis)),
                    None if self.horizontal() => combo.scale,
                    None => self.category_scale(combo.categories.len(), combo.category_axis),
                };
                if let Some(slot) = combo.x_scales.get_mut(index) {
                    *slot = Some(scale);
                }
                numbers = Some(scale);
            }
            let Some(axis) = own.filter(|_| combo.across.is_none() && combo.secondary.contains(&index)) else {
                continue;
            };
            let texts = match (numbers, combo.groups.get_mut(index)) {
                (Some(scale), Some(group)) => Some((scale, self.in_group(group, |b| b.tick_texts(scale, own)))),
                _ => None,
            };
            combo.across = Some(Across {
                axis,
                top: self.at_far_end(axis),
                numbers: texts,
                font: self.label_font(own),
            });
        }
    }

    /// The category axis as a scale: category `n` (from 1) at `n`.
    fn category_scale(&self, count: usize, axis: Option<&Axis>) -> Scale {
        #[allow(clippy::cast_precision_loss)]
        let count = count.max(1) as f64;
        let half = if self.points_on_ticks() && count > 1.0 {
            0.0
        } else {
            0.5
        };
        Scale::new(1.0 - half, count + half, 1.0).reversed_for(axis)
    }

    /// The scale group `index` is drawn on.
    fn group_scale(combo: &Combo<'a>, index: usize) -> Scale {
        if combo.secondary.contains(&index) {
            combo.second_scale.unwrap_or(combo.scale)
        } else {
            combo.scale
        }
    }

    /// The gridlines and every plot's marks.
    fn draw_combo_back(&mut self, combo: &mut Combo<'a>, plot_rect: Rect) {
        let (value_axis, second_axis, category_axis) = (combo.values.first, combo.values.second, combo.category_axis);
        if let (Some(&i), Some(s)) = (combo.secondary.first(), combo.second_scale) {
            if let Some(group) = combo.groups.get_mut(i) {
                self.in_group(group, |b| b.draw_gridlines(plot_rect, s, second_axis, false));
            }
        }
        if let Some((axis, (scale, _))) = combo.across.as_ref().and_then(|a| Some((a.axis, a.numbers.as_ref()?))) {
            self.scatter_gridlines(plot_rect, axis, *scale, (Along::X, f64::NAN, true));
        }
        if self.draws_a_scene() {
            self.draw_scene_gridlines(plot_rect, combo.scale, value_axis);
            self.draw_scene_floor(plot_rect, combo.scale, category_axis);
        } else {
            self.draw_gridlines(plot_rect, combo.scale, value_axis, true);
            self.draw_category_gridlines(plot_rect, category_axis, combo.categories.len());
        }
        for index in 0..combo.groups.len() {
            let scale = Self::group_scale(combo, index);
            let items = combo.drawn.get(index).cloned().unwrap_or_default();
            let categories = combo.categories.clone();
            let x_scale = combo.x_scales.get(index).copied().flatten();
            let xs = combo.x_values.get(index).cloned().unwrap_or_default();
            if let Some(group) = combo.groups.get_mut(index) {
                self.in_group(group, |b| match x_scale {
                    Some(x_scale) => {
                        for (at, (item, xs)) in items.iter().zip(&xs).enumerate() {
                            b.draw_scatter_series(plot_rect, at, item, xs, (x_scale, scale));
                        }
                    }
                    None => b.draw_marks(plot_rect, &items, &categories, scale),
                });
            }
        }
    }

    /// The axis lines, ticks and labels, the secondary axis' too.
    fn draw_combo_axes(&mut self, combo: &Combo<'a>, plot_rect: Rect) {
        let (value_axis, category_axis) = (combo.values.first, combo.category_axis);
        let fonts = (&combo.value_font, &combo.category_font);
        self.draw_axis_lines(plot_rect, combo.scale, value_axis, category_axis);
        let count = combo.categories.len();
        self.draw_axis_ticks(plot_rect, combo.scale, (value_axis, category_axis), count, fonts);
        let ticks = combo.second_texts.as_deref().zip(combo.second_font.as_ref());
        let second = combo.values.second.zip(combo.second_scale).zip(ticks);
        let second = second.map(|((axis, scale), ticks)| (axis, scale, ticks));
        if let Some((axis, scale, (_, font))) = second {
            self.draw_second_value_axis(plot_rect, axis, scale, font);
        }
        let axes = (value_axis, category_axis);
        self.draw_labels(
            plot_rect,
            combo.scale,
            &combo.tick_texts,
            &combo.categories,
            axes,
            fonts,
        );
        if let Some((axis, scale, ticks)) = second {
            self.draw_second_value_labels(plot_rect, axis, scale, ticks);
        }
        if let Some(across) = &combo.across {
            self.draw_across(plot_rect, across, &combo.categories);
        }
    }

    /// Every plot's data labels, and the legend.
    fn draw_combo_front(&mut self, combo: &mut Combo<'a>, plot_rect: Rect, second_band: f64) {
        for index in 0..combo.groups.len() {
            let scale = Self::group_scale(combo, index);
            let items = combo.drawn.get(index).cloned().unwrap_or_default();
            let categories = combo.categories.clone();
            let x_scale = combo.x_scales.get(index).copied().flatten();
            let xs = combo.x_values.get(index).cloned().unwrap_or_default();
            if let Some(group) = combo.groups.get_mut(index) {
                self.in_group(group, |b| match x_scale {
                    Some(x_scale) => b.draw_scatter_labels(plot_rect, &items, &xs, (x_scale, scale)),
                    None => b.draw_data_labels(plot_rect, &items, &categories, scale),
                });
            }
        }
        let legend_rect = if self.group.scene.is_none() {
            plot_rect
        } else {
            self.three_d_region(combo.scale)
        };
        if self.is_surface() {
            let mut bands = self.band_series(combo.scale, combo.values.first);
            if matches!(self.legend_position(), Some("l" | "r")) {
                bands.reverse();
            }
            self.draw_legend(legend_rect, &bands, second_band);
        } else {
            let series = combo.series.clone();
            self.draw_legend(legend_rect, &series, second_band);
        }
    }

    /// The scale an axis takes over the plots attached to it and `numbers`, from the first's
    /// settings.
    fn axis_scale(
        &mut self,
        plots: (&mut [Group<'a>], &[Vec<Series>]),
        pairs: &[usize],
        axis: Option<&'a Axis>,
        mut numbers: Vec<f64>,
    ) -> Scale {
        let (groups, drawn) = plots;
        for &index in pairs {
            let items = drawn.get(index).cloned().unwrap_or_default();
            if let Some(group) = groups.get_mut(index) {
                numbers.extend(self.in_group(group, |b| b.axis_reach(&items)));
            }
        }
        let lead = pairs.first().copied().unwrap_or(0);
        let lead_series = drawn.get(lead).cloned().unwrap_or_default();
        let scale = match groups.get_mut(lead) {
            Some(group) if group.plot.kind == "scatterChart" => {
                self.in_group(group, |b| b.scatter_scale(&numbers, axis, false, 0.0))
            }
            Some(group) => self.in_group(group, |b| b.scale(&lead_series, axis, None, Some(numbers))),
            None => self.scale(&lead_series, axis, None, Some(numbers)),
        };
        if self.is_three_d() {
            scale
        } else {
            scale.reversed_for(axis)
        }
    }

    fn draw_marks(&mut self, rect: Rect, series: &[Series], categories: &[String], scale: Scale) {
        if self.is_surface() {
            if self.draws_a_scene() {
                self.draw_scene_surface(rect, series, categories, scale);
            }
        } else if self.draws_a_scene() && (self.is_area() || self.is_line()) {
            self.draw_scene_ribbons(rect, series, categories, scale);
        } else if self.is_area() {
            self.draw_areas(rect, series, categories, scale);
        } else if self.is_line() {
            if !self.is_stock() {
                self.draw_hi_low_lines(rect, series, categories, scale);
            }
            self.draw_lines(rect, series, categories, scale);
            if self.is_stock() {
                self.draw_hi_low_lines(rect, series, categories, scale);
                self.draw_up_down_bars(rect, series, categories, scale);
            }
        } else {
            self.draw_bars(rect, series, categories, scale);
        }
    }
}
