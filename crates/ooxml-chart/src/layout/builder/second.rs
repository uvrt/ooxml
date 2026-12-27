//! Owns: charts whose plots stand on two pairs of axes -- which plots are drawn together, which
//! pair is the first, whether the plots share one scale, and where the second pair's axes stand
//! with the room their labels take. Measured in PowerPoint:
//! `powerpoint/observations/chart-combined-plots.json` (chart-combined-plots-2026-12-26).
//!
//! Must not: draw a plot, or work out a scale.

use super::cartesian::Along;
use super::frame::texts;
use super::marks::TickRun;
use super::names::NameRun;
use super::{same_axis, Builder};
use crate::layout::consts::{
    COMBO_CHART_KINDS, FRAME_PADDING_PT, SECOND_AXIS_INSET_PT, SECOND_LINE_GAP_PT, SECOND_NAMES_INSET_PT,
};
use crate::layout::scale::Scale;
use crate::layout::sources::labels_shown;
use crate::layout::text::ChartFont;
use crate::layout::three_d::Rect;
use crate::model::{flat_chart_kind, is_three_d_kind, Axis, Plot};

/// The value axes the drawn plots stand on.
#[derive(Clone, Copy)]
pub(crate) struct ValueAxes<'a> {
    pub first: Option<&'a Axis>,
    pub second: Option<&'a Axis>,
    /// Whether every plot is drawn on one scale, that of the axis not deleted: PowerPoint's
    /// where either value axis is deleted.
    pub shared: bool,
}

/// The second pair's axis across the plot: its names, or a scatter's numbers.
pub(crate) struct Across<'a> {
    pub axis: &'a Axis,
    /// Whether it stands over the plot.
    pub top: bool,
    /// A scatter's x scale and its ticks' texts.
    pub numbers: Option<(Scale, Vec<(f64, String)>)>,
    pub font: ChartFont,
}

impl Across<'_> {
    /// Half of the leftmost and of the rightmost number's width, where it shows numbers.
    pub fn end_halves(&self) -> Option<(f64, f64)> {
        let (scale, ticks) = self.numbers.as_ref().filter(|_| labels_shown(Some(self.axis)))?;
        let half = |t: Option<&(f64, String)>| t.map_or(0.0, |(_, t)| self.font.width(t) / 2.0);
        let (low, high) = (half(ticks.first()), half(ticks.last()));
        Some(if scale.reversed { (high, low) } else { (low, high) })
    }
}

/// A value axis' ticks, each with its text, and their font.
type Ticks<'t> = (&'t [(f64, String)], &'t ChartFont);

/// What the second pair's axes take beside the plot.
#[derive(Clone, Copy, Default)]
pub(crate) struct Beyond<'t, 'a> {
    /// The room left of a second value axis standing left of the first.
    pub left: Option<f64>,
    pub across: Option<&'t Across<'a>>,
}

impl<'a> Builder<'a> {
    fn crossed(&self, axis: &Axis) -> Option<&'a Axis> {
        let id = axis.cross_axis_id.as_deref()?;
        self.chart.axes.iter().find(|a| a.axis_id.as_deref() == Some(id))
    }

    /// Whether `axis` stands at the far end of the axis it crosses: right of the plot, or over
    /// it.
    pub(super) fn at_far_end(&self, axis: &Axis) -> bool {
        let reversed = self.crossed(axis).is_some_and(|c| c.orientation == "maxMin");
        (axis.crosses.as_deref() == Some("max")) != reversed
    }

    fn lies(plot: &Plot) -> bool {
        flat_chart_kind(&plot.kind) == "barChart" && plot.bar_direction.as_deref() == Some("bar")
    }

    /// The value axes of a chart's plots, or `None` where they do not pair. The first is the
    /// one at the near end, and of two the first in the file; a scatter's, or one crossing
    /// horizontal bars', is the second.
    pub(super) fn value_axes(&self) -> Option<ValueAxes<'a>> {
        let mut axes: Vec<(Option<&'a Axis>, &'a Plot)> = Vec::new();
        for plot in &self.plots {
            let axis = self.plot_value_axis(plot);
            match axes.iter_mut().find(|(seen, _)| same_axis(*seen, axis)) {
                Some(found) if found.1.kind == "scatterChart" => found.1 = plot,
                Some(_) => {}
                None => axes.push((axis, plot)),
            }
        }
        let place = |axis: Option<&Axis>| self.chart.axes.iter().position(|a| same_axis(Some(a), axis));
        axes.sort_by_key(|(axis, plot)| {
            let far = axis.is_some_and(|a| self.at_far_end(a));
            (!Self::lies(plot), plot.kind == "scatterChart", far, place(*axis))
        });
        match axes.as_slice() {
            [(only, _)] => Some(ValueAxes {
                first: *only,
                second: None,
                shared: false,
            }),
            [(first, plot), (second, _)] => {
                let deleted = |a: &Option<&Axis>| a.is_some_and(|a| a.delete);
                Some(ValueAxes {
                    first: *first,
                    second: *second,
                    shared: !Self::lies(plot) && (deleted(first) || deleted(second)),
                })
            }
            _ => None,
        }
    }

    /// The plot the others are drawn with: on the first value axis, not a scatter. `None` for
    /// plots that are not drawn together.
    pub(super) fn combined_base(&self) -> Option<&'a Plot> {
        let scatter = |p: &Plot| p.kind == "scatterChart";
        let known = |p: &&Plot| COMBO_CHART_KINDS.contains(&flat_chart_kind(&p.kind)) || scatter(p);
        if self.plots.len() < 2 || !self.plots.iter().all(known) {
            return None;
        }
        let lying: Vec<&'a Plot> = self.plots.iter().copied().filter(|p| Self::lies(p)).collect();
        let axes = self.value_axes()?;
        let mixed = self.plots.iter().any(|p| scatter(p)) || !lying.is_empty();
        if mixed && self.plots.iter().any(|p| is_three_d_kind(&p.kind)) {
            return None;
        }
        if let [bars] = lying.as_slice() {
            // (each other plot on an axis of its own, up the side)
            let alone = |p: &&Plot| std::ptr::eq(*p, *bars) || !same_axis(self.plot_value_axis(p), axes.first);
            let upright = |p: &&Plot| std::ptr::eq(*p, *bars) || flat_chart_kind(&p.kind) != "barChart";
            return self.plots.iter().all(|p| alone(p) && upright(p)).then_some(*bars);
        }
        if !lying.is_empty() {
            return None;
        }
        let on_first = |p: &&'a Plot| !scatter(p) && same_axis(self.plot_value_axis(p), axes.first);
        self.plots.iter().copied().find(on_first)
    }

    /// The plots drawn: a combination's in area, bar, line, scatter order, else this one.
    pub fn drawn_plots(&self) -> Vec<&'a Plot> {
        if self.combined_base().is_none() {
            return vec![self.plot];
        }
        let rank = |p: &&Plot| {
            let kinds = COMBO_CHART_KINDS.iter();
            let place = kinds.clone().position(|k| *k == flat_chart_kind(&p.kind));
            place.unwrap_or(COMBO_CHART_KINDS.len())
        };
        let mut sorted = self.plots.clone();
        sorted.sort_by_key(rank);
        sorted
    }

    /// The room left of a second value axis that stands left of the first.
    pub(super) fn second_inset(&self, texts: &[&str], font: &ChartFont, shown: bool) -> f64 {
        if shown && !texts.is_empty() {
            self.value_label_band(texts, font)
        } else {
            SECOND_AXIS_INSET_PT
        }
    }

    /// The band the labels of `across` take: its numbers' line, or its names as they stand.
    fn across_labels_band(&mut self, across: &Across<'a>, names: &[String], width: f64) -> f64 {
        if across.numbers.is_some() {
            return self.numbers_band(&across.font);
        }
        let standing = self.names_along(&across.font, names, width, Some(across.axis));
        self.names_band(&across.font, names, &standing)
    }

    /// The band under (or over) the plot for the second pair's `across`, and how far its line
    /// stands off the plot, where the first pair's own band is `band` (`shown`: it has labels).
    pub(super) fn across_band(
        &mut self,
        across: &Across<'a>,
        names: &[String],
        width: f64,
        first: (f64, bool),
    ) -> (f64, f64) {
        let (band, shown) = first;
        let own = if labels_shown(Some(across.axis)) {
            self.across_labels_band(across, names, width)
        } else if shown {
            SECOND_NAMES_INSET_PT
        } else {
            band
        };
        if across.top {
            return (own, 0.0);
        }
        let gap = if shown {
            band - SECOND_AXIS_INSET_PT
        } else if self.first_line_under() {
            SECOND_LINE_GAP_PT
        } else {
            0.0
        };
        (own + gap, gap)
    }

    /// Whether the first pair has an axis line under the plot: not deleted, drawn, nor over it.
    fn first_line_under(&self) -> bool {
        let axis = if self.horizontal() {
            self.value_axis()
        } else {
            self.category_axis()
        };
        axis.is_some_and(|a| !a.delete && !self.at_far_end(a) && self.axis_outline(a.outline.as_ref()).is_some())
    }

    /// The second value axis, drawn: its line, ticks and labels.
    pub(super) fn draw_second_value_axis(&mut self, rect: Rect, axis: &Axis, scale: Scale, font: &ChartFont) {
        let (far, at) = self.second_place(rect, axis);
        let shown = labels_shown(Some(axis));
        if !axis.delete {
            let outline = self.axis_outline(axis.outline.as_ref());
            self.line(at, rect.top, at, rect.bottom, outline.as_ref());
        }
        if !self.is_three_d() {
            let (majors, minors) = self.value_tick_positions(rect, scale, Some(axis), false);
            let run = TickRun {
                vertical: true,
                // (PowerPoint's stand at the first axis where this one has no labels)
                at: if far || shown { at } else { rect.left },
                outward: if far { 1.0 } else { -1.0 },
                majors: &majors,
                minors: &minors,
            };
            self.draw_ticks(Some(axis), font, &run);
        }
    }

    /// Whether the second value axis stands at the plot's far end, and where.
    fn second_place(&self, rect: Rect, axis: &Axis) -> (bool, f64) {
        match self.at_far_end(axis) {
            true => (true, rect.right),
            false => (false, rect.left - self.beside.second.0),
        }
    }

    /// The second value axis' labels.
    pub(super) fn draw_second_value_labels(&mut self, rect: Rect, axis: &Axis, scale: Scale, (ticks, font): Ticks<'_>) {
        if !labels_shown(Some(axis)) {
            return;
        }
        let (far, at) = self.second_place(rect, axis);
        let placed: Vec<(f64, String)> = ticks
            .iter()
            .map(|(v, text)| (self.value_to_y(rect, *v, scale), text.clone()))
            .collect();
        self.note_heights(Some(axis), font, &placed);
        if far {
            self.named(self.labels_of(Some(axis)), None, |b| {
                b.labels_down_right(rect, &placed, font)
            });
        } else {
            self.named(self.labels_of(Some(axis)), None, |b| {
                b.labels_down_left(rect, &placed, font, Some(at));
            });
        }
    }

    /// The second pair's axis across the plot, drawn: its line, ticks and labels.
    pub(super) fn draw_across(&mut self, rect: Rect, across: &Across<'a>, names: &[String]) {
        let at = if across.top {
            rect.top
        } else {
            rect.bottom + self.beside.second.1
        };
        let outline = self.axis_outline(across.axis.outline.as_ref());
        self.line(rect.left, at, rect.right, at, outline.as_ref());
        let (majors, minors) = match &across.numbers {
            Some((scale, _)) => self.value_tick_positions(rect, *scale, Some(across.axis), true),
            None => self.category_tick_positions(rect.left, rect.width(), 1.0, names.len(), Some(across.axis)),
        };
        let shown = labels_shown(Some(across.axis));
        let run = TickRun {
            vertical: false,
            // (PowerPoint's stand at the first axis where this one has no labels)
            at: if across.top || shown { at } else { rect.bottom },
            outward: if across.top { -1.0 } else { 1.0 },
            majors: &majors,
            minors: &minors,
        };
        self.draw_ticks(Some(across.axis), &across.font, &run);
        if !shown {
            return;
        }
        let part = self.labels_of(Some(across.axis));
        self.named(part, None, |b| match &across.numbers {
            Some((scale, ticks)) => {
                let placed: Vec<(f64, String)> = ticks
                    .iter()
                    .map(|(v, text)| (b.to_position(Along::X, rect, *v, *scale), text.clone()))
                    .collect();
                let labels_at = if across.top {
                    // the line's place in the band over the plot, as if a line stood over it
                    at - b.numbers_band(&across.font) + FRAME_PADDING_PT - b.label_drop(&across.font)
                } else {
                    at
                };
                b.note_widths(Some(across.axis), &across.font, &placed);
                b.labels_along_bottom(&placed, &across.font, labels_at);
            }
            None => {
                let standing = b.names_along(&across.font, names, rect.width(), Some(across.axis));
                b.note_names_along(Some(across.axis), &across.font, names, &standing, rect);
                let run = NameRun {
                    font: &across.font,
                    axis_y: at,
                    over: across.top,
                };
                b.draw_names(rect, names, &standing, &run);
            }
        });
    }

    /// The right band a second value axis takes, and the room one at the left does.
    pub(super) fn second_sides<'t>(
        &self,
        axes: &ValueAxes<'a>,
        second: Option<Ticks<'t>>,
    ) -> (Option<Ticks<'t>>, Option<f64>) {
        let Some(axis) = axes.second else { return (None, None) };
        let shown = second.filter(|_| labels_shown(axes.second));
        if self.at_far_end(axis) {
            return (shown, None);
        }
        let inset = second.map(|(ticks, font)| self.second_inset(&texts(ticks), font, shown.is_some()));
        (None, inset.filter(|_| !axis.delete))
    }
}
