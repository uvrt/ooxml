//! Owns: how the frame is divided -- the plot rectangle and the bands round it (value and
//! category labels, the title, the legend, axis titles), a 3-D chart's scene inside it, the
//! value axis' room, a polar chart's region -- and the title and background drawn there.
//!
//! Must not: draw marks, axes or the legend.

use super::names::{Names, NamesStand};
use super::second::{Across, Beyond};
use super::widths::LinePart;
use super::{Beside, Builder, Title};
use crate::layout::consts::{
    EDGE_INSET_PT, EMU_PER_POINT, FRAME_PADDING_PT, LEGEND_BAND_PAD_PT, MANUAL_OUTER_INSET_PT,
    RICH_TITLE_FALLBACK_FACE, SECOND_AXIS_INSET_PT, TITLE_BAND_LINES, TITLE_BASELINE_ASCENTS, TOP_INSET_BASE_PT,
    VALUE_LABEL_GAP_EM, WORD_AXIS_TITLE_INSET_PT, WORD_SHORT_PLOT_EM, WORD_SHORT_PLOT_FLOOR_PT, WORD_TITLE_BASELINE_EM,
    WORD_TITLE_BASELINE_PT, WORD_TITLE_PAD_PT,
};
use crate::layout::parts::ChartPart;
use crate::layout::scale::{bottom_axis_intervals, radial_axis_intervals, side_axis_intervals, Scale};
use crate::layout::sources::{
    labels_shown, powerpoint_auto_title, states_colour, title_size, title_states, title_states_defaults,
    title_states_no_font, TitleProperty,
};
use crate::layout::text::{font_box, ChartFont, FontBox};
use crate::layout::three_d::{camera, scene, Rect, Scene, SceneSpec};
use crate::model::{Axis, Crossing, ManualLayout, View3D};
use crate::rules::{AutoTitleRule, PlotLineRule, SideLegendRule, TitleRule, TopRightLegendRule};
use ooxml_base::pynum::{py_max, py_min};
use ooxml_drawingml::drawable::{Element, Fill, Geometry, Outline, Shape, Transform};

/// The texts of `(value, text)` pairs.
pub(crate) fn texts(pairs: &[(f64, String)]) -> Vec<&str> {
    pairs.iter().map(|(_, t)| t.as_str()).collect()
}

/// The widest of `texts` in `font`, 0 for none.
pub(crate) fn widest<'t>(font: &ChartFont, texts: impl IntoIterator<Item = &'t str>) -> f64 {
    texts
        .into_iter()
        .map(|t| font.width(t))
        .fold(None, |m: Option<f64>, w| Some(m.map_or(w, |m| py_max(m, w))))
        .unwrap_or(0.0)
}

/// A plot rectangle's edges as they are worked out: left, top and right, the legend's band
/// at the bottom, and what the right edge was cut by.
struct Edges {
    left: f64,
    top: f64,
    right: f64,
    legend_bottom: f64,
    overhang_left: f64,
    overhang_right: f64,
    second_band: f64,
}

/// What a plot rectangle is laid out with.
pub(crate) struct PlotRectInput<'t, 'a> {
    pub tick_texts: &'t [(f64, String)],
    pub categories: &'t [String],
    pub value_font: &'t ChartFont,
    pub category_font: &'t ChartFont,
    pub scale: Scale,
    pub second: Option<(&'t [(f64, String)], &'t ChartFont)>,
    pub beyond: Beyond<'t, 'a>,
    pub flat: bool,
}

impl<'a> Builder<'a> {
    /// The camera this plot is drawn through, where one applies.
    pub fn three_d_view(&self) -> Option<&'a View3D> {
        camera(
            self.chart.view_3d.as_ref(),
            &self.plot.kind,
            self.plot.series.len().max(1),
            self.plot.grouping.as_deref(),
        )
    }

    /// The flat plot region a 3-D scene stands in.
    pub fn three_d_region(&mut self, scale: Scale) -> Rect {
        let value_axis = self.value_axis();
        let category_axis = self.category_axis();
        let ticks = self.tick_texts(scale, value_axis);
        let series = self.series();
        let categories = self.categories(&series, true);
        let value_font = self.label_font(value_axis);
        let category_font = self.label_font(category_axis);
        self.plot_rect(&PlotRectInput {
            tick_texts: &ticks,
            categories: &categories,
            value_font: &value_font,
            category_font: &category_font,
            scale,
            second: None,
            beyond: Beyond::default(),
            flat: true,
        })
    }

    fn three_d_reservation(&mut self, scale: Option<Scale>) -> f64 {
        let (Some(view), Some(scale)) = (self.three_d_view(), scale) else {
            return 0.0;
        };
        let region = self.three_d_region(scale);
        let face = self.three_d_scene(region, view).map_or(region, |s| s.face);
        py_max(0.0, region.height() - face.height())
    }

    /// The scene a region holds for this plot.
    pub fn three_d_scene(&self, region: Rect, view: &View3D) -> Option<Scene> {
        let count = self.categories(&self.series(), true).len().max(1);
        let across = if self.points_on_ticks() {
            (count - 1).max(1)
        } else {
            count
        };
        let spec = SceneSpec {
            kind: &self.plot.kind,
            series: self.plot.series.len().max(1),
            gap_depth: self.plot.gap_depth,
            grouping: self.plot.grouping.as_deref(),
            categories: count,
            gap_width: self.plot.gap_width,
            bar_direction: self.plot.bar_direction.as_deref(),
            across: Some(across),
        };
        scene(region, view, &spec)
    }

    fn axis_band_height(&mut self, scale: Option<Scale>) -> f64 {
        let mut height = self.frame.height();
        if let Some(title) = self.title_box() {
            height -= self.title_band(&title);
        }
        if matches!(self.legend_position(), Some("b" | "t" | "tr")) && !self.legend_overlays() {
            let font = self.legend_font();
            height -= self.legend_band_height(&font);
        }
        height -= self.axis_title_band("b");
        height - self.three_d_reservation(scale)
    }

    /// The width a horizontal value axis' intervals are counted over: a manual plot's own
    /// (`chart-layout-powerpoint.json`, outer-bar; a vertical axis keeps the automatic
    /// layout's height, outer-arial-14), else the frame less the side legend and axis title.
    fn axis_band_width(&mut self) -> f64 {
        if let Some(manual) = self.manual_layout(false) {
            return self.placed(manual).width();
        }
        let mut width = self.frame.width();
        if matches!(self.legend_position(), Some("l" | "r")) && !self.legend_overlays() {
            let font = self.legend_font();
            width -= self.legend_side_width(&font);
        }
        width - self.axis_title_band("l")
    }

    /// How many intervals a value axis has room for.
    pub fn value_axis_intervals(
        &mut self,
        axis: Option<&'a Axis>,
        horizontal: bool,
        provisional: Option<Scale>,
        radial_pt: Option<f64>,
    ) -> i64 {
        let font = self.label_font(axis);
        if let Some(radial) = radial_pt {
            return radial_axis_intervals(radial, font.box_.pitch());
        }
        if !horizontal {
            return side_axis_intervals(self.axis_band_height(provisional), font.box_.pitch());
        }
        let wide = provisional.map_or(0.0, |p| widest(&font, texts(&self.tick_texts(p, axis))));
        bottom_axis_intervals(self.axis_band_width(), font.size(), wide)
    }

    /// The band value labels take beside the plot.
    pub fn value_label_band(&self, texts: &[&str], font: &ChartFont) -> f64 {
        Self::side_band(widest(font, texts.iter().copied()), font)
    }

    fn side_band(width: f64, font: &ChartFont) -> f64 {
        FRAME_PADDING_PT + width + font.box_.descent + VALUE_LABEL_GAP_EM * font.size()
    }

    /// The plot rectangle: the frame less every band round it (and a 3-D scene's face).
    pub fn plot_rect(&mut self, input: &PlotRectInput<'_, 'a>) -> Rect {
        self.beside = Beside::default();
        self.names = None;
        if let Some(manual) = self.manual_layout(input.flat) {
            return self.manual_plot_rect(manual, input);
        }
        let (mut edges, mut bottom) = self.plot_edges(input);
        if self.horizontal() && labels_shown(self.category_axis()) {
            let axis = self.category_axis();
            let standing = self.names_down(input.category_font, input.categories, bottom - edges.top, axis);
            let plain = standing.plain();
            self.names = Some(standing);
            if !plain {
                (edges, bottom) = self.plot_edges(input);
            }
        }
        let region = Rect::new(edges.left, edges.top, edges.right, bottom);
        let view = if input.flat { None } else { self.three_d_view() };
        let Some(view) = view else {
            return region;
        };
        match self.three_d_scene(region, view) {
            Some(found) => {
                self.group.scene = Some(found);
                found.face
            }
            None => region,
        }
    }

    /// The plot's edges, and its bottom.
    fn plot_edges(&mut self, input: &PlotRectInput<'_, 'a>) -> (Edges, f64) {
        let mut edges = self.plot_sides(input);
        let side = edges.left;
        edges.top = self.frame.top
            + if self.horizontal() {
                EDGE_INSET_PT
            } else {
                self.top_inset(&input.value_font.box_)
            };
        if let Some(across) = input.beyond.across.filter(|a| a.top && labels_shown(Some(a.axis))) {
            let width = edges.right - edges.left;
            edges.top = self.frame.top + self.across_band(across, input.categories, width, (0.0, false)).0;
        }
        if let Some(title) = self.title_box() {
            edges.top += self.title_band(&title);
        }
        self.plot_legend_bands(input, &mut edges);
        let overhang = self.legend_overhang(input);
        if overhang > 0.0 {
            self.beside.legend = Some(edges.right);
            edges.right -= overhang;
        }
        edges.left += self.axis_title_band("l");
        let over = self.names_over(input.scale) && input.beyond.across.is_none_or(|a| !a.top);
        if !self.horizontal() && labels_shown(self.category_axis()) && !input.categories.is_empty() {
            self.room_for_names(input, &mut edges, side);
        }
        if over {
            let band = self.upright_names_band(input, edges.right - edges.left);
            let line = edges.top + band - self.top_inset(&input.value_font.box_);
            let bottom = self.plot_bottom(input, &edges);
            if let Some(top) = self.names_stand(input.scale).edge(line, bottom) {
                edges.top = py_max(edges.top, top);
            }
        }
        if edges.right - edges.left < 1.0 {
            edges.right = edges.left + 1.0;
        }
        let bottom = self.plot_bottom(input, &edges);
        (edges, bottom)
    }

    /// The names along the plot chosen for the room between `edges`, and the edges moved in for
    /// the outer ones. `side`: the left edge before the legend's and the axis title's bands.
    fn room_for_names(&mut self, input: &PlotRectInput<'_, 'a>, edges: &mut Edges, side: f64) {
        let (left, right) = (edges.left - edges.overhang_left, edges.right + edges.overhang_right);
        let axis = self.category_axis();
        let mut standing = self.names_along(input.category_font, input.categories, right - left, axis);
        standing.spare = left - (self.frame.left + EDGE_INSET_PT + edges.left - side);
        if !standing.plain() && !self.is_three_d() {
            let bounds = (self.frame.left + EDGE_INSET_PT + edges.left - side, right);
            let count = input.categories.len();
            let moved = self.names_reach(&standing, count, input.category_font, ((left, right), bounds));
            (edges.left, edges.right) = moved;
        }
        self.names = Some(standing);
    }

    /// The plot's manual layout where it places the plot: PowerPoint's rule, on a flat plot
    /// (or the flat region a 3-D scene stands in).
    fn manual_layout(&self, flat: bool) -> Option<ManualLayout> {
        self.chart
            .plot_layout
            .filter(|_| self.rules.manual_plot_layout && (flat || self.three_d_view().is_none()))
    }

    /// The rectangle a manual layout states, in the frame.
    pub(super) fn placed(&self, manual: ManualLayout) -> Rect {
        let frame = self.frame;
        let (width, height) = (frame.width(), frame.height());
        Rect::new(
            frame.left + manual.left * width,
            frame.top + manual.top * height,
            frame.left + manual.right * width,
            frame.top + manual.bottom * height,
        )
    }

    /// The plot a manual layout places (chart-manual-layout-2026-12-09, measured in
    /// `chart-rules-powerpoint.json` and `chart-layout-powerpoint.json`): an inner rectangle as
    /// stated; inside an outer one, the bands the automatic layout gives the axis labels, each
    /// [`MANUAL_OUTER_INSET_PT`] less, and at the other edges room for the end labels' boxes
    /// only. A side legend stands where the automatic layout puts it, and the axis titles off
    /// the plot's label bands; the title and legend take no room from it.
    fn manual_plot_rect(&mut self, manual: ManualLayout, input: &PlotRectInput<'_, 'a>) -> Rect {
        let frame = self.frame;
        let mut automatic = self.plot_sides(input);
        self.plot_legend_bands(input, &mut automatic);
        self.beside.legend = Some(automatic.right);
        let placed = self.placed(manual);
        if self.horizontal() {
            let axis = self.category_axis();
            self.names = Some(self.names_down(input.category_font, input.categories, placed.height(), axis));
        }
        let plot = if manual.inner {
            placed
        } else {
            self.frame = Rect::new(
                placed.left - MANUAL_OUTER_INSET_PT,
                placed.top,
                placed.right,
                placed.bottom + MANUAL_OUTER_INSET_PT,
            );
            let edges = self.plot_sides(input);
            let horizontal = self.horizontal();
            let (top, right) = if horizontal {
                (placed.top, placed.right - self.last_label_box(input))
            } else {
                (placed.top + input.value_font.box_.line_height() / 2.0, placed.right)
            };
            let band = self.bottom_band(input, right - edges.left);
            self.frame = frame;
            let bottom = py_max(placed.bottom + MANUAL_OUTER_INSET_PT - band, top + 1.0);
            Rect::new(edges.left, top, right, bottom)
        };
        self.beside.titles = Some(self.title_frame(plot, input));
        plot
    }

    /// A manual plot and the bands its axis labels take left of and under it, which its axis
    /// titles stand off (`chart-layout-powerpoint.json`, inner-*, outer-titles).
    fn title_frame(&mut self, plot: Rect, input: &PlotRectInput<'_, 'a>) -> Rect {
        let sides = self.plot_sides(input);
        let left_band = sides.left - self.frame.left;
        let bottom_band = self.bottom_band(input, plot.width());
        Rect::new(plot.left - left_band, plot.top, plot.right, plot.bottom + bottom_band)
    }

    /// Half of the first and of the last value label's width along a horizontal value axis,
    /// where PowerPoint lets them overhang the plot's ends (chart-bar-axis-labels-2026-12-09);
    /// 0 otherwise.
    fn end_label_halves(&self, input: &PlotRectInput<'_, 'a>) -> (f64, f64) {
        if let Some(turn) = self.numbers_turn(self.value_axis()) {
            return (0.0, input.value_font.box_.line_height() * turn.to_radians().cos());
        }
        if !(self.horizontal() && labels_shown(self.value_axis())) || self.is_three_d() {
            return (0.0, 0.0);
        }
        let width = |t: Option<&(f64, String)>| t.map_or(0.0, |(_, t)| input.value_font.width(t) / 2.0);
        let (low, high) = (width(input.tick_texts.first()), width(input.tick_texts.last()));
        if input.scale.reversed {
            (high, low)
        } else {
            (low, high)
        }
    }

    /// Half the last value label's box (the label and an em) a manual outer layout keeps
    /// inside it at the right of a horizontal value axis (`chart-layout-powerpoint.json`,
    /// outer-bar); 0 where the end labels do not overhang.
    fn last_label_box(&self, input: &PlotRectInput<'_, 'a>) -> f64 {
        let (_, last) = self.end_label_halves(input);
        if last > 0.0 {
            last + input.value_font.size() / 2.0
        } else {
            0.0
        }
    }

    /// How far the last value label overhangs the plot's right end beside a side legend
    /// (chart-bar-axis-labels-2026-12-09), Word's top-right column too (chart-negative-2026-12-28).
    fn legend_overhang(&self, input: &PlotRectInput<'_, 'a>) -> f64 {
        let column = self.rules.top_right_legend == TopRightLegendRule::Column;
        let side = match self.legend_position() {
            Some("r") => true,
            Some("tr") => column,
            _ => false,
        };
        if side && !self.legend_overlays() {
            self.end_label_halves(input).1
        } else {
            0.0
        }
    }

    /// The plot's left and right edges before the legend: the value (or category) labels'
    /// band, the overhang of labels standing on the end ticks, a secondary axis' band.
    fn plot_sides(&mut self, input: &PlotRectInput<'_, 'a>) -> Edges {
        let frame = self.frame;
        let (show_values, show_categories) = (labels_shown(self.value_axis()), labels_shown(self.category_axis()));
        let horizontal = self.horizontal();
        let tick_labels = texts(input.tick_texts);
        let categories: Vec<&str> = input.categories.iter().map(String::as_str).collect();
        let mut left = frame.left + EDGE_INSET_PT;
        // lying bars' names, beside the axis line (chart-bar-axis-labels-2026-12-09)
        let stand = (horizontal && show_categories && !self.is_three_d()).then(|| self.names_stand(input.scale));
        let category_band = show_categories && stand.is_none_or(|s| s.outside() && !s.forward);
        if (horizontal && category_band) || (!horizontal && show_values) {
            let (labels, font) = if horizontal {
                (&categories, input.category_font)
            } else {
                (&tick_labels, input.value_font)
            };
            let standing = self.names.as_ref().filter(|_| horizontal);
            left = frame.left
                + match standing {
                    Some(standing) => Self::side_band(standing.widest(), font),
                    None => self.value_label_band(labels, font),
                };
        }
        if let Some(second) = input.beyond.left {
            let labelled = if horizontal { category_band } else { show_values };
            let gap = if labelled {
                left - frame.left - SECOND_AXIS_INSET_PT
            } else {
                0.0
            };
            self.beside.second.0 = gap;
            left = frame.left + py_max(second, if labelled { 0.0 } else { EDGE_INSET_PT }) + gap;
        }
        let (mut overhang_left, mut overhang_right) = (0.0, 0.0);
        if show_categories && !categories.is_empty() && !horizontal && self.points_on_ticks() {
            let first = input.category_font.width(categories.first().copied().unwrap_or("")) / 2.0;
            let labelled = left;
            overhang_right = input.category_font.width(categories.last().copied().unwrap_or("")) / 2.0;
            left = py_max(left, frame.left + EDGE_INSET_PT + first);
            overhang_left = left - labelled;
        }
        let names_band = stand.map(|stand| {
            let own = self.names.as_ref().map(Names::widest);
            let wide = own.unwrap_or_else(|| widest(input.category_font, categories.iter().copied()));
            (stand, Self::side_band(wide, input.category_font))
        });
        let mut second_band = match input.second {
            Some((second, font)) if !second.is_empty() => self.value_label_band(&texts(second), font),
            _ => EDGE_INSET_PT,
        };
        if let Some((stand, band)) = names_band.filter(|(stand, _)| stand.forward) {
            let right = stand.edge(frame.right - band, left);
            second_band = py_max(second_band, right.map_or(0.0, |right| frame.right - right));
        }
        let mut right = frame.right - second_band - overhang_right;
        // (the end labels' halves stand beside a second value axis' labels, not past them)
        let held = |right: f64, half: f64| py_min(right, frame.right - EDGE_INSET_PT - overhang_right - half);
        let (first, last) = self.end_label_halves(input);
        if first > 0.0 || last > 0.0 {
            left = py_max(left, frame.left + EDGE_INSET_PT + first);
            right = held(right, last);
        } else if horizontal && show_values && self.numbers_turn(self.value_axis()).is_none() {
            right = held(right, widest(input.value_font, tick_labels.iter().copied()) / 2.0);
        }
        if let Some((first, last)) = input.beyond.across.and_then(Across::end_halves) {
            left = py_max(left, frame.left + EDGE_INSET_PT + first);
            right = held(right, last);
        }
        if let Some((stand, band)) = names_band.filter(|(stand, _)| !stand.forward && !stand.outside()) {
            left = py_max(left, stand.edge(frame.left + band, right).unwrap_or(left));
        }
        Edges {
            left,
            top: frame.top,
            right,
            legend_bottom: 0.0,
            overhang_left,
            overhang_right,
            second_band,
        }
    }

    /// The legend's band taken from the plot's edges.
    fn plot_legend_bands(&mut self, input: &PlotRectInput<'_, 'a>, edges: &mut Edges) {
        let legend = self.legend_position();
        if legend.is_none() || self.legend_overlays() {
            return;
        }
        let frame = self.frame;
        let legend_font = self.legend_font();
        let band = self.legend_band_height(&legend_font);
        let top_column = legend == Some("tr") && self.rules.top_right_legend == TopRightLegendRule::Column;
        if legend == Some("b") {
            edges.legend_bottom = band;
        } else if top_column {
            let named = self.legend_names().iter().filter(|n| !n.is_empty()).count();
            #[allow(clippy::cast_precision_loss)]
            let rows = named as f64;
            edges.top += rows * super::legend::legend_row_pitch(&legend_font.box_, 1);
            edges.legend_bottom = LEGEND_BAND_PAD_PT;
        } else if matches!(legend, Some("t" | "tr")) {
            edges.top += band;
        }
        if legend == Some("r") || top_column {
            edges.right = frame.right
                - self.legend_side_width(&legend_font)
                - (edges.second_band - EDGE_INSET_PT)
                - edges.overhang_right;
            // (three dimensions as fitted before: how the end numbers stand there was not measured)
            let fitted = self.is_three_d() && self.rules.side_legend == SideLegendRule::Word;
            if fitted && self.horizontal() && labels_shown(self.value_axis()) {
                edges.right -= widest(input.value_font, texts(input.tick_texts)) / 2.0;
            }
        } else if legend == Some("l") {
            edges.left += self.legend_side_width(&legend_font) - EDGE_INSET_PT;
        }
    }

    /// The plot's bottom: over the category (or value) labels' band, or the top inset, the
    /// legend's band and an axis title's; a short plot's shortfall shared (Word's).
    fn plot_bottom(&mut self, input: &PlotRectInput<'_, 'a>, edges: &Edges) -> f64 {
        let frame = self.frame;
        let mut bottom = frame.bottom - edges.legend_bottom - self.bottom_band(input, edges.right - edges.left);
        bottom -= self.axis_title_band("b");
        let top = edges.top;
        if let Some(stand) = self.names_in_plot(input.scale) {
            let band = self.upright_names_band(input, edges.right - edges.left);
            let line = frame.bottom - edges.legend_bottom - self.axis_title_band("b") - band;
            bottom = py_min(bottom, stand.edge(line, top).unwrap_or(bottom));
        }
        if self.rules.short_plot && !self.horizontal() && !self.is_three_d() {
            let shortfall = WORD_SHORT_PLOT_EM * input.value_font.size() - (bottom - top);
            if shortfall > 0.0 {
                bottom = py_max(top + WORD_SHORT_PLOT_FLOOR_PT, bottom + shortfall / 2.0);
            }
        } else if bottom - top < 1.0 {
            bottom = top + 1.0;
        }
        bottom
    }

    /// Where the names of upright bars, lines and areas stand, where that is under their line
    /// inside the plot.
    fn names_in_plot(&self, scale: Scale) -> Option<NamesStand> {
        if self.horizontal() || self.is_three_d() || !labels_shown(self.category_axis()) {
            return None;
        }
        Some(self.names_stand(scale)).filter(|stand| !stand.forward && !stand.outside())
    }

    /// The band the category names take beside a plot `width` wide, as they stand.
    fn upright_names_band(&mut self, input: &PlotRectInput<'_, 'a>, width: f64) -> f64 {
        let standing = match self.names.take() {
            Some(standing) => standing,
            None => self.names_along(input.category_font, input.categories, width, self.category_axis()),
        };
        let band = self.names_band(input.category_font, input.categories, &standing);
        self.names = Some(standing);
        band
    }

    /// The band under a plot `width` wide: its category (or value) labels', else the top
    /// inset.
    fn bottom_band(&mut self, input: &PlotRectInput<'_, 'a>, width: f64) -> f64 {
        let horizontal = self.horizontal();
        let category_axis = self.category_axis();
        let show_bottom = if horizontal {
            labels_shown(self.value_axis())
        } else {
            labels_shown(category_axis)
        };
        // (in three dimensions, whose plot is not divided so: whether they are asked at its foot)
        let foot = |a: &Axis| a.tick_label_position.as_deref() == Some("low") || a.crossing() == Crossing::Minimum;
        let labels_under_plot = show_bottom
            && !self.names_over(input.scale)
            && match self.is_three_d() {
                true => horizontal || input.scale.minimum >= 0.0 || category_axis.is_some_and(foot),
                false => self.names_in_plot(input.scale).is_none(),
            };
        let band = if labels_under_plot && !horizontal {
            self.upright_names_band(input, width)
        } else if labels_under_plot {
            match self.numbers_turn(self.value_axis()) {
                // (PowerPoint leaves upright numbers the room of level ones)
                Some(turn) if turn.abs() < 90.0 => {
                    let standing = Self::turned_numbers(input.value_font, &texts(input.tick_texts), turn);
                    self.names_band(input.value_font, &[], &standing)
                }
                _ => self.numbers_band(input.value_font),
            }
        } else {
            self.top_inset(&input.value_font.box_)
        };
        let Some(across) = input.beyond.across.filter(|a| !a.top) else {
            return band;
        };
        let (band, gap) = self.across_band(across, input.categories, width, (band, labels_under_plot));
        self.beside.second.1 = gap;
        band
    }

    /// The frame's height less the title's and a legend's bands.
    pub(super) fn furniture_height(&mut self) -> f64 {
        let mut height = self.frame.height();
        if let Some(title) = self.title_box() {
            height -= self.title_band(&title);
        }
        if matches!(self.legend_position(), Some("b" | "t" | "tr")) && !self.legend_overlays() {
            let font = self.legend_font();
            height -= self.legend_band_height(&font);
        }
        height
    }

    /// A pie's, doughnut's or radar's region.
    pub fn polar_region(&mut self) -> Rect {
        let frame = self.frame;
        let (mut left, mut right) = (frame.left + EDGE_INSET_PT, frame.right - EDGE_INSET_PT);
        let (mut top, mut bottom) = (frame.top + EDGE_INSET_PT, frame.bottom - EDGE_INSET_PT);
        if let Some(title) = self.title_box() {
            top = frame.top + self.title_band(&title) + EDGE_INSET_PT;
        }
        let legend = self.legend_position();
        if legend.is_some() && !self.legend_overlays() {
            let font = self.legend_font();
            let band = self.legend_band_height(&font);
            match legend {
                Some("b") => bottom -= band,
                Some("t" | "tr") => top += band,
                Some("r") => right = frame.right - self.legend_side_width(&font),
                Some("l") => left += self.legend_side_width(&font) - EDGE_INSET_PT,
                _ => {}
            }
        }
        if right - left < 1.0 {
            right = left + 1.0;
        }
        if bottom - top < 1.0 {
            bottom = top + 1.0;
        }
        Rect::new(left, top, right, bottom)
    }

    /// The plot's inset from the frame over its highest value label.
    pub fn top_inset(&self, label: &FontBox) -> f64 {
        py_max(EDGE_INSET_PT, TOP_INSET_BASE_PT + label.line_height() / 2.0)
    }

    /// The legend's position (`r` for an unknown one), `None` without a legend.
    pub fn legend_position(&self) -> Option<&'static str> {
        let legend = self.chart.legend.as_ref()?;
        Some(
            match legend.position.as_deref().filter(|p| !p.is_empty()).unwrap_or("r") {
                "b" => "b",
                "t" => "t",
                "l" => "l",
                "tr" => "tr",
                _ => "r",
            },
        )
    }

    /// Whether the legend is drawn over the plot.
    pub fn legend_overlays(&self) -> bool {
        self.chart.legend.as_ref().is_some_and(|l| l.overlay)
    }

    /// The title's body and box, resolved once.
    pub fn title(&mut self) -> Option<Title> {
        if let Some(cached) = &self.group.title {
            return cached.clone();
        }
        let built = self.build_title();
        self.group.title = Some(built.clone());
        built
    }

    fn build_title(&mut self) -> Option<Title> {
        let mut text = self.title_text();
        if text.is_none() && self.group.default_title_wanted {
            self.group.title_hidden = true;
            text = Some(String::new());
        }
        let text = text?;
        if self.chart.title.is_none() && self.rules.auto_title == AutoTitleRule::PowerPoint {
            let auto = powerpoint_auto_title(self.chart, &text);
            let size = crate::layout::sources::powerpoint_auto_title_size(self.chart);
            let size = auto
                .paragraphs
                .first()
                .and_then(|p| p.runs.first())
                .and_then(|r| r.properties.as_ref())
                .and_then(|p| p.size)
                .unwrap_or(size);
            return Some(self.resolved_text(Some(&auto), &text, size, None, None));
        }
        let size = title_size(self.chart.title.as_ref());
        let rich = self.chart.title.as_ref().and_then(|t| t.rich.as_ref());
        let (mut face, mut bold) = (None, None);
        if self.rules.rich_title_fonts {
            if title_states_no_font(self.chart) {
                (face, bold) = (Some(RICH_TITLE_FALLBACK_FACE.to_owned()), Some(false));
            } else if title_states_defaults(self.chart) {
                bold = Some(true);
                if !title_states(self.chart, TitleProperty::Typeface) {
                    face = self.resolve.typeface("+mn-lt");
                }
            }
            if title_states(self.chart, TitleProperty::Bold) {
                bold = None;
            }
        }
        Some(self.resolved_text(rich, &text, size, face, bold))
    }

    /// A title's body through the consumer, its face, weight, size and colour settled.
    pub fn resolved_text(
        &self,
        rich: Option<&ooxml_drawingml::text::TextBody>,
        text: &str,
        size: f64,
        face: Option<String>,
        bold: Option<bool>,
    ) -> Title {
        let mut body = self.resolve.text(rich, text, size, "ctr");
        for run in body.paragraphs.iter_mut().flat_map(|p| p.runs.iter_mut()) {
            if let Some(face) = &face {
                run.properties.font_family = Some(face.clone());
            }
            if let Some(bold) = bold {
                run.properties.bold = bold;
            }
        }
        let first = body.paragraphs.iter().flat_map(|p| p.runs.first()).next();
        let family = first.and_then(|r| r.properties.font_family.clone());
        let size = first
            .and_then(|r| r.properties.font_size)
            .filter(|s| *s != 0.0)
            .unwrap_or(size);
        let colour = if states_colour(rich) {
            None
        } else {
            self.text_colour(&[])
        };
        for run in body.paragraphs.iter_mut().flat_map(|p| p.runs.iter_mut()) {
            if run.properties.font_size.is_none() {
                run.properties.font_size = Some(size);
            }
            if let Some(colour) = &colour {
                run.properties.colour = Some(colour.clone());
            }
        }
        (body, font_box(&self.office, family.as_deref(), size))
    }

    /// The title's box, where there is a title.
    pub fn title_box(&mut self) -> Option<FontBox> {
        self.title().map(|t| t.1)
    }

    /// The title text shown.
    pub fn title_text(&mut self) -> Option<String> {
        if self.rules.auto_title == AutoTitleRule::Word {
            return self.shown_title_text();
        }
        let chart = self.chart;
        if chart.auto_title_deleted {
            return None;
        }
        match &chart.title {
            Some(title) => title.plain().filter(|t| !t.is_empty()),
            None if chart.title_stated => {
                self.group.default_title_wanted = self.default_title.is_none();
                self.default_title.clone()
            }
            None if chart.auto_title_deleted_stated => self.sole_series_name(),
            None => None,
        }
    }

    fn shown_title_text(&mut self) -> Option<String> {
        let chart = self.chart;
        if let Some(plain) = chart.title.as_ref().and_then(|t| t.plain()).filter(|t| !t.is_empty()) {
            return Some(plain);
        }
        let name = self.sole_series_name();
        if chart.title_stated || chart.title.is_some() {
            if !chart.auto_title_deleted && name.is_some() {
                return name;
            }
            self.group.default_title_wanted = self.default_title.is_none();
            return self.default_title.clone();
        }
        if chart.auto_title_deleted_stated && !chart.auto_title_deleted {
            return name;
        }
        None
    }

    fn sole_series_name(&self) -> Option<String> {
        let series: Vec<&crate::model::Series> = self.plots.iter().flat_map(|p| p.series.iter()).collect();
        match series.as_slice() {
            [only] => only.name.as_ref().and_then(|n| n.plain()),
            _ => None,
        }
    }

    /// The chart space's fill and line, and the plot area's.
    pub fn draw_background(&mut self, rect: Rect, plot: Option<Rect>) {
        let rules = self.rules;
        let mut fill = self.resolve.fill(self.chart.fill.as_ref());
        let mut outline = self.stated_line(self.chart.outline.as_ref(), LinePart::ChartArea);
        if self.chart.fill.is_none() {
            if let Some(colour) = rules.chart_fill {
                fill = Some(Fill::solid(&format!("#{colour}")));
            }
        }
        if self.chart.outline.is_none() {
            if let Some((colour, width)) = rules.chart_line {
                outline = Some(Outline::solid(
                    width,
                    ooxml_drawingml::drawable::Colour::opaque(&format!("#{colour}")),
                ));
            }
        }
        if !matches!(fill, None | Some(Fill::None)) || outline.is_some() {
            self.rect(self.frame, fill, outline, "rect");
        }
        let mut plot_fill = self.resolve.fill(self.chart.plot_area_fill.as_ref());
        let mut rect = rect;
        if let Some(colour) = rules.plot_fill {
            if let Some(plot) = plot {
                rect = plot;
            }
            if self.chart.plot_area_fill.is_none() && !(self.is_polar() && !self.is_radar()) {
                plot_fill = Some(Fill::solid(&format!("#{colour}")));
            }
        }
        let plot_line = if rules.plot_line == PlotLineRule::UnderGridlines {
            self.stated_line(self.chart.plot_area_outline.as_ref(), LinePart::PlotArea)
        } else {
            None
        };
        if !matches!(plot_fill, None | Some(Fill::None)) {
            self.rect(rect, plot_fill, plot_line, "rect");
        } else if plot_line.is_some() {
            self.rect(rect, None, plot_line, "rect");
        }
    }

    /// The band a title takes.
    pub fn title_band(&self, title: &FontBox) -> f64 {
        match self.rules.title {
            TitleRule::Pitch => title.pitch() + WORD_TITLE_PAD_PT,
            TitleRule::Lines => TITLE_BAND_LINES * title.line_height(),
        }
    }

    /// The title, drawn.
    pub fn draw_title(&mut self) {
        let Some((body, box_)) = self.title() else {
            return;
        };
        if self.group.title_hidden {
            return;
        }
        let baseline = match self.rules.title {
            TitleRule::Pitch => self.frame.top + WORD_TITLE_BASELINE_PT + WORD_TITLE_BASELINE_EM * box_.size,
            TitleRule::Lines => self.frame.top + TITLE_BASELINE_ASCENTS * box_.ascent,
        };
        self.named(ChartPart::Title, None, |b| {
            b.text(body, b.frame.left, b.frame.width(), baseline, &box_);
        });
    }

    /// The axis titles by side, resolved once.
    pub fn axis_titles(&mut self) -> Vec<(String, super::AxisTitle<'a>)> {
        if let Some(found) = &self.group.axis_titles {
            return found.clone();
        }
        let found = self.find_axis_titles();
        self.group.axis_titles = Some(found.clone());
        found
    }

    fn find_axis_titles(&mut self) -> Vec<(String, super::AxisTitle<'a>)> {
        let mut found: Vec<(String, super::AxisTitle<'a>)> = Vec::new();
        if !self.rules.axis_titles {
            return found;
        }
        let cartesian =
            !(self.is_polar() || self.is_of_pie() || self.is_three_d() || self.is_stock() || self.is_surface());
        let mut horizontal = self.horizontal();
        let (category_axis, value_axis) = if self.is_scatter() || self.is_bubble() {
            horizontal = false;
            self.scatter_axes()
        } else {
            (self.category_axis(), self.value_axis())
        };
        // (over lying bars a scatter's x axis is the one with the numbers a reader sees)
        let numbers = self.plots.iter().find(|p| horizontal && p.kind == "scatterChart");
        let numbers = numbers.and_then(|p| super::series::axis_for_plot(self.chart, p, 0));
        for axis in &self.chart.axes {
            if !axis.title_stated || axis.delete {
                continue;
            }
            let Some(title) = axis.title.as_ref().filter(|t| t.plain().is_some_and(|p| !p.is_empty())) else {
                self.not_drawn("default");
                continue;
            };
            let is_category = category_axis.is_some_and(|c| std::ptr::eq(c, axis));
            let is_value = value_axis.into_iter().chain(numbers).any(|v| std::ptr::eq(v, axis));
            if !cartesian || !(is_value || is_category) {
                self.not_drawn("chart");
                continue;
            }
            let side = if horizontal == is_category { "l" } else { "b" };
            let rotation = title
                .rich
                .as_ref()
                .and_then(|r| r.properties.as_ref())
                .and_then(|p| p.rotation);
            let wanted = if side == "l" { -5_400_000.0 } else { 0.0 };
            let misplaced = axis.position.as_deref().is_some_and(|p| p != side)
                || found.iter().any(|(s, _)| s == side)
                || rotation.is_some_and(|r| r != wanted);
            if misplaced {
                self.not_drawn("placement");
                continue;
            }
            let plain = title.plain().unwrap_or_default();
            let (body, box_) = self.resolved_text(title.rich.as_ref(), &plain, title_size(Some(title)), None, None);
            found.push((side.to_owned(), (axis, body, box_)));
        }
        found
    }

    fn not_drawn(&mut self, reason: &str) {
        if !self.axis_titles_not_drawn.iter().any(|r| r == reason) {
            self.axis_titles_not_drawn.push(reason.to_owned());
        }
    }

    /// The band an axis title on `side` takes.
    pub fn axis_title_band(&mut self, side: &str) -> f64 {
        self.axis_titles()
            .iter()
            .find(|(s, _)| s == side)
            .map_or(0.0, |(_, t)| t.2.pitch() + WORD_TITLE_PAD_PT)
    }

    /// The axis titles, drawn beside `rect`.
    pub fn draw_axis_titles(&mut self, rect: Rect) {
        let titles = self.axis_titles();
        if titles.is_empty() {
            return;
        }
        let legend = if self.legend_overlays() {
            None
        } else {
            self.legend_position()
        };
        // Under a manual plot layout the titles stand off its label bands, the left one's
        // baseline on the band's edge, and the legend takes no room from them.
        let placed = self.beside.titles;
        let bottom_band = self.axis_title_band("b");
        if let Some((_, (axis, body, box_))) = titles.iter().find(|(s, _)| s == "b") {
            let mut edge = placed.map_or(self.frame.bottom, |p| p.bottom + bottom_band);
            if legend == Some("b") && placed.is_none() {
                let font = self.legend_font();
                edge -= self.legend_band_height(&font);
            }
            let baseline = edge - WORD_AXIS_TITLE_INSET_PT - box_.descent;
            let width = self.frame.width();
            let part = ChartPart::AxisTitle(self.axis_place(Some(axis)));
            let left = rect.left + rect.width() / 2.0 - width / 2.0;
            self.named(part, None, |b| b.text(body.clone(), left, width, baseline, box_));
        }
        if let Some((_, (axis, body, box_))) = titles.iter().find(|(s, _)| s == "l") {
            let baseline_x = if let Some(placed) = placed {
                placed.left
            } else {
                let mut edge = self.frame.left;
                if legend == Some("l") {
                    let font = self.legend_font();
                    edge += self.legend_side_width(&font) - EDGE_INSET_PT;
                }
                edge + WORD_AXIS_TITLE_INSET_PT + box_.gap + box_.ascent
            };
            let width = self.frame.height();
            let height = box_.line_height() * 1.5;
            let centre_x = baseline_x - (self.first_baseline(box_) - height / 2.0);
            let centre_y = rect.top + rect.height() / 2.0;
            self.named(ChartPart::AxisTitle(self.axis_place(Some(axis))), None, Self::note_text);
            self.elements.push(Element::Shape(Box::new(Shape {
                transform: Transform {
                    rotation: -90.0,
                    ..Transform::of(
                        (centre_x - width / 2.0) * EMU_PER_POINT,
                        (centre_y - height / 2.0) * EMU_PER_POINT,
                        width * EMU_PER_POINT,
                        height * EMU_PER_POINT,
                    )
                },
                geometry: Geometry::preset("rect"),
                fill: None,
                outline: None,
                text: Some(body.clone()),
                ..Shape::default()
            })));
        }
    }
}
