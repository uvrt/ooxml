//! Owns: where a bar's label stands -- against the end, the foot or the middle of its bar, the way
//! the bar runs
//! (`powerpoint/observations/chart-negative.json`, chart-negative-2026-12-28; Word the same).
//!
//! Must not: write or draw a label ([`super::labels`] does).

use super::labels::{Anchor, BarSpot};
use super::{at, Builder, Series};
use crate::layout::consts::{DEFAULT_GAP_WIDTH, MIN_BAR_SLOTS};
use crate::layout::scale::Scale;
use crate::layout::three_d::Rect;
use ooxml_base::pynum::{py_max, py_min};

impl Builder<'_> {
    /// Where the label of the bar at `spot` stands.
    pub(super) fn bar_label_anchor(
        &self,
        rect: Rect,
        series: &[Series],
        spot: BarSpot,
        (scale, horizontal): (Scale, bool),
    ) -> Option<Anchor> {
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
        let from = if stacked { 0.0 } else { self.bar_base(scale) };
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
        Some(anchor)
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
            (self.bar_base(scale), value)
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
