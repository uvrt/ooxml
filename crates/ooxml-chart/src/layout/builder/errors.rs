//! Owns: error bars (`c:errBars`) -- how far each point's reaches, by amount, percentage,
//! standard deviation or error, or its own numbers, and its line with the caps at its ends.
//! Measured in PowerPoint: `powerpoint/observations/chart-combined-plots.json`
//! (chart-combined-plots-2026-12-26).
//!
//! Must not: work out where a point stands, or what an axis' scale is.

use super::cartesian::Along;
use super::{at, Builder, Series};
use crate::layout::consts::ERROR_CAP_PT;
use crate::layout::scale::Scale;
use crate::layout::three_d::Rect;
use crate::model::ErrorBars;
use crate::pymath;
use ooxml_base::pynum::{py_max, py_min};
use ooxml_drawingml::drawable::{Fill, Outline};

/// One point's error bar, each end as its distance from the point's value: where it starts
/// (0, or the mean where it shows a deviation), and its low and high ends where it has them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Reach {
    start: f64,
    minus: Option<f64>,
    plus: Option<f64>,
}

impl Reach {
    /// The ends drawn.
    pub fn ends(self) -> impl Iterator<Item = f64> {
        [self.minus, self.plus].into_iter().flatten()
    }
}

/// A series' error bars as drawn: along the x values (a scatter's or bubbles') or the values.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Errors {
    pub of_x: bool,
    pub reaches: Vec<Reach>,
    caps: bool,
    outline: Option<Outline>,
}

/// A point an error bar is drawn at: its place across the bars, its value as drawn, and the
/// share of the value's size that is drawn (under 1 in a stack to 100 %).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ErrorSpot {
    pub point: usize,
    pub across: f64,
    pub value: f64,
    pub share: f64,
}

impl ErrorSpot {
    /// A point drawn at `value`, itself a share of `total` in a stack to 100 %.
    pub fn new(point: usize, across: f64, value: f64, total: Option<f64>) -> Self {
        let share = total.filter(|t| *t != 0.0).map_or(1.0, |t| 1.0 / t);
        Self {
            point,
            across,
            value,
            share,
        }
    }
}

/// The mean of `values` and their sample deviation.
fn deviation(values: &[f64]) -> (f64, f64) {
    #[allow(clippy::cast_precision_loss)]
    let count = values.len() as f64;
    let mean = pymath::sum(values.iter().copied()) / py_max(count, 1.0);
    let squares = pymath::sum(values.iter().map(|v| (v - mean) * (v - mean)));
    (mean, (squares / py_max(count - 1.0, 1.0)).sqrt())
}

/// How far the bars of `stated` reach from each of `values`.
fn reaches(stated: &ErrorBars, values: &[Option<f64>]) -> Vec<Reach> {
    let known: Vec<f64> = values.iter().flatten().copied().collect();
    let (mean, spread) = deviation(&known);
    let given = stated.value.unwrap_or(0.0);
    // one number of its own stands for every point
    let own = |list: &[Option<f64>], index: usize| match list {
        [only] => *only,
        list => at(list, index),
    };
    let sides = stated.sides.as_deref().unwrap_or("both");
    let reach = |(index, value): (usize, &Option<f64>)| {
        // (a blank's is drawn only where the blank is drawn as 0)
        let value = value.unwrap_or(0.0);
        let (mut start, mut minus, mut plus) = (0.0, Some(given), Some(given));
        match stated.kind.as_deref() {
            Some("percentage") => (minus, plus) = (Some(value * given / 100.0), Some(value * given / 100.0)),
            Some("stdDev") => {
                start = mean - value;
                (minus, plus) = (Some(spread * given), Some(spread * given));
            }
            Some("stdErr") => {
                #[allow(clippy::cast_precision_loss)]
                let error = spread / (known.len() as f64).sqrt();
                (minus, plus) = (Some(error), Some(error));
            }
            Some("cust") => (minus, plus) = (own(&stated.minus, index), own(&stated.plus, index)),
            _ => {}
        }
        // (an end that is no finite number, as the error of blanks alone, is not there)
        let shown = |amount: Option<f64>, way: f64, other: &str| {
            let end = amount.filter(|a| *a != 0.0 && sides != other).map(|a| start + way * a);
            end.filter(|end| (value + end).is_finite())
        };
        Reach {
            start,
            minus: shown(minus, -1.0, "plus"),
            plus: shown(plus, 1.0, "minus"),
        }
    };
    values.iter().enumerate().map(reach).collect()
}

impl Builder<'_> {
    /// The error bars `source` draws: none on a polar or 3-D chart.
    pub(super) fn read_errors(&self, source: &crate::model::Series) -> Vec<Errors> {
        if self.is_polar() || self.is_three_d() {
            return Vec::new();
        }
        let read = |stated: &ErrorBars| {
            let of_x = self.is_scatter() && stated.direction.as_deref() == Some("x");
            let values = if of_x {
                source.x_values.as_deref().unwrap_or(&[])
            } else {
                &source.values
            };
            Errors {
                of_x,
                reaches: reaches(stated, values),
                caps: !stated.no_end_cap,
                outline: self.error_outline(stated),
            }
        };
        source.error_bars.iter().map(read).collect()
    }

    /// The line stated, an axis' automatic colour and width in what it leaves out.
    fn error_outline(&self, stated: &ErrorBars) -> Option<Outline> {
        let mut line = self.axis_outline(stated.outline.as_ref())?;
        let own = self.resolve.outline(stated.outline.as_ref());
        if let Some(own) =
            own.filter(|o| o.fill.is_none() && stated.outline.as_ref().is_some_and(|s| s.width.is_some()))
        {
            line = Outline {
                fill: line.fill.or(Some(Fill::solid("#000000"))),
                ..own
            };
        }
        Some(line)
    }

    /// Each series' error bars of its values, at its points in `spots`.
    pub(super) fn draw_value_errors(
        &mut self,
        rect: Rect,
        series: &[Series],
        spots: &[Vec<ErrorSpot>],
        axis: (Along, Scale),
    ) {
        for (item, spots) in series.iter().zip(spots) {
            self.draw_errors(rect, item, false, spots, axis);
        }
    }

    /// `item`'s error bars of its x values (`of_x`) or its values, at each of `spots`, their
    /// lengths along `along` and cut at the axis' ends.
    pub(super) fn draw_errors(
        &mut self,
        rect: Rect,
        item: &Series,
        of_x: bool,
        spots: &[ErrorSpot],
        axis: (Along, Scale),
    ) {
        let (along, scale) = axis;
        for errors in item.errors.iter().filter(|e| e.of_x == of_x) {
            for spot in spots {
                let Some(reach) = errors.reaches.get(spot.point).copied() else {
                    continue;
                };
                let place = |delta: f64| spot.value + delta * spot.share;
                let held = |v: f64| py_min(py_max(v, scale.minimum), scale.maximum);
                let (from, to) = (
                    place(reach.minus.unwrap_or(reach.start)),
                    place(reach.plus.unwrap_or(reach.start)),
                );
                if from == to || held(from) == held(to) {
                    continue;
                }
                let (start, end) = (
                    self.to_position(along, rect, held(from), scale),
                    self.to_position(along, rect, held(to), scale),
                );
                self.error_line(along, spot.across, (start, end), errors.outline.as_ref());
                for value in reach.ends().map(place).filter(|v| errors.caps && held(*v) == *v) {
                    let at = self.to_position(along, rect, value, scale);
                    let (low, high) = (spot.across - ERROR_CAP_PT / 2.0, spot.across + ERROR_CAP_PT / 2.0);
                    match along {
                        Along::X => self.line(at, low, at, high, errors.outline.as_ref()),
                        Along::Y => self.line(low, at, high, at, errors.outline.as_ref()),
                    }
                }
            }
        }
    }

    fn error_line(&mut self, along: Along, across: f64, ends: (f64, f64), outline: Option<&Outline>) {
        match along {
            Along::X => self.line(ends.0, across, ends.1, across, outline),
            Along::Y => self.line(across, ends.0, across, ends.1, outline),
        }
    }
}
