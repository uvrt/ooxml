//! Owns: where a bar's label stands -- against the end, the foot or the middle of its bar, the way
//! the bar runs, and held inside the chart and off the foot of a bar shorter than it
//! (`powerpoint/observations/chart-negative.json`, chart-negative-2026-12-28; Word the same).
//!
//! Must not: write or draw a label ([`super::labels`] does).

use super::labels::{Anchor, BarSpot};
use super::{at, Builder, Series};
use crate::layout::consts::{
    DATA_LABEL_GAP_PT, DATA_LABEL_INNER_GAP_PT, DEFAULT_GAP_WIDTH, LABEL_BOTTOM_PT, LABEL_SIDE_PT, LABEL_TOP_PT,
    MIN_BAR_SLOTS,
};
use crate::layout::scale::Scale;
use crate::layout::three_d::Rect;
use ooxml_base::pynum::{py_max, py_min};

/// Where a bar's label is held (chart-negative-2026-12-28): inside the chart, and, `foot` given, off
/// the foot of a bar shorter than the label.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Hold {
    /// Where the bar starts, along the way it runs.
    foot: Option<f64>,
    /// Whether it runs down the page, or to the right.
    onward: bool,
    /// Whether it lies.
    pub lying: bool,
}

impl Builder<'_> {
    /// Where the label of the bar at `spot` stands, and how it is held there.
    pub(super) fn bar_label_anchor(
        &self,
        rect: Rect,
        series: &[Series],
        spot: BarSpot,
        (scale, horizontal): (Scale, bool),
    ) -> Option<(Anchor, Option<Hold>)> {
        let (item, value) = (series.get(spot.order)?, spot.value);
        let shape = self.bar_box(rect, series, spot, scale, horizontal)?;
        let position = item
            .labels
            .as_ref()
            .and_then(|l| l.position.clone())
            .filter(|p| !p.is_empty());
        let position = position.unwrap_or_else(|| self.label_default().to_owned());
        let centre_x = (shape.left + shape.right) / 2.0;
        let centre_y = (shape.top + shape.bottom) / 2.0;
        // the way the bar runs (chart-negative-2026-12-28): a stacked one from nought by its sign
        let stacked = self.stacked("clustered");
        let from = if stacked { 0.0 } else { self.crossing_value(scale) };
        let forward = (value >= from) != scale.reversed;
        let position = match position.as_str() {
            // (Office changes these two of lying stacked bars under nought)
            "inEnd" if stacked && horizontal && value < 0.0 => "inBase",
            "inBase" if stacked && horizontal && value < 0.0 => "inEnd",
            position => position,
        };
        let (end, base) = match (horizontal, forward) {
            (true, true) => (shape.right, shape.left),
            (true, false) => (shape.left, shape.right),
            (false, true) => (shape.top, shape.bottom),
            (false, false) => (shape.bottom, shape.top),
        };
        let hold = Hold {
            foot: (!stacked && matches!(position, "ctr" | "inEnd")).then_some(base),
            onward: forward == horizontal,
            lying: horizontal,
        };
        let anchor = if position == "ctr" {
            (centre_x, centre_y, "centre")
        } else if horizontal {
            match (position, forward) {
                ("inEnd", true) => (end, centre_y, "inside-x"),
                ("inEnd", false) => (end, centre_y, "outside-x-flip"),
                ("inBase", true) => (base, centre_y, "outside-x-flip"),
                ("inBase", false) => (base, centre_y, "inside-x"),
                (_, true) => (end, centre_y, "outside-x"),
                (_, false) => (end, centre_y, "outside-x-left"),
            }
        } else {
            match (position, forward) {
                ("inEnd", true) => (centre_x, end, "inside-y"),
                ("inEnd", false) => (centre_x, end, "inside-base-y"),
                ("inBase", true) => (centre_x, base, "inside-base-y"),
                ("inBase", false) => (centre_x, base, "inside-y"),
                (_, true) => (centre_x, end, "outside-y"),
                (_, false) => (centre_x, end, "below"),
            }
        };
        // (not measured on a chart in three dimensions)
        Some((anchor, (!self.is_three_d()).then_some(hold)))
    }

    /// How far a label moves along its bar to be held: its box from `left`, its text `width` wide
    /// in it with `room` more, set by `align`, and from `top` down.
    pub(super) fn held(
        &self,
        hold: Hold,
        (left, width, align): (f64, f64, &str),
        (top, height): (f64, f64),
        room: f64,
    ) -> f64 {
        let (start, end) = if hold.lying {
            let before = match align {
                "l" => 0.0,
                "r" => room,
                _ => room / 2.0,
            };
            (left + before, left + before + width)
        } else {
            (top, top + height)
        };
        // (as far off the foot as a label asked there)
        let gap = if hold.onward == hold.lying {
            DATA_LABEL_GAP_PT
        } else {
            DATA_LABEL_INNER_GAP_PT
        };
        let moved = match hold.foot {
            Some(foot) if hold.onward => py_max(foot + gap - start, 0.0),
            Some(foot) => py_min(foot - gap - end, 0.0),
            None => 0.0,
        };
        let (low, high) = if hold.lying {
            (self.frame.left + LABEL_SIDE_PT, self.frame.right - LABEL_SIDE_PT)
        } else {
            (self.frame.top + LABEL_TOP_PT, self.frame.bottom - LABEL_BOTTOM_PT)
        };
        py_max(py_min(moved, high - end), low - start)
    }

    /// The box a bar's label is placed against (as `draw_bars` stands it).
    fn bar_box(&self, rect: Rect, series: &[Series], spot: BarSpot, scale: Scale, horizontal: bool) -> Option<Rect> {
        let BarSpot {
            order,
            point,
            value,
            count: categories,
        } = spot;
        if categories == 0 {
            return None;
        }
        let stacked = self.stacked("clustered");
        #[allow(clippy::cast_precision_loss)]
        let band = (if horizontal { rect.height() } else { rect.width() }) / categories as f64;
        let gap_width = self.plot.gap_width.unwrap_or(DEFAULT_GAP_WIDTH);
        let slots = if stacked { 1 } else { series.len() };
        #[allow(clippy::cast_precision_loss)]
        let slots_f = slots as f64;
        let overlap = self.plot.overlap.unwrap_or(0.0);
        let size = band
            / py_max(
                slots_f + gap_width / 100.0 - (slots_f - 1.0) * overlap / 100.0,
                MIN_BAR_SLOTS,
            );
        let step = size * (1.0 - overlap / 100.0);
        let cluster = size + step * (slots_f - 1.0);
        let place = self.category_slot(point, categories);
        let index = if horizontal { categories - 1 - place } else { place };
        #[allow(clippy::cast_precision_loss)]
        let band_start = (if horizontal { rect.top } else { rect.left }) + index as f64 * band;
        let centre = band_start + band / 2.0;
        let mut slot = if stacked { 0 } else { order };
        if !stacked && horizontal && self.rules.bars_upward {
            slot = slots - 1 - order;
        }
        #[allow(clippy::cast_precision_loss)]
        let mut offset = centre - cluster / 2.0 + slot as f64 * step;
        if self.categories_reversed() {
            offset = 2.0 * centre - offset - size;
        }
        let (start, end) = if stacked {
            let mut start = 0.0;
            for earlier in series.iter().take(order) {
                let earlier_value = at(&earlier.values, point).filter(|v| *v != 0.0).unwrap_or(0.0);
                if (earlier_value >= 0.0) == (value >= 0.0) {
                    start += earlier_value;
                }
            }
            (start, start + value)
        } else {
            (self.crossing_value(scale), value)
        };
        let start = scale.foot(start, end);
        Some(if horizontal {
            let (x0, x1) = (self.value_to_x(rect, start, scale), self.value_to_x(rect, end, scale));
            Rect::new(py_min(x0, x1), offset, py_max(x0, x1), offset + size)
        } else {
            let (y0, y1) = (self.value_to_y(rect, start, scale), self.value_to_y(rect, end, scale));
            Rect::new(offset, py_min(y0, y1), offset + size, py_max(y0, y1))
        })
    }
}
