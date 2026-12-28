//! Owns: a value axis' scale -- its extent and major unit ([`Scale`], `nice_axis_scale`) and
//! how many intervals an axis has room for (`side_axis_intervals`, `radial_axis_intervals`,
//! `bottom_axis_intervals`) -- as `chart/layout.py` measured them, with every comparison
//! and slack the Python makes.
//!
//! Must not: know which axis it scales, or place anything.

use super::consts::{
    AXIS_EDGE_RESERVE_PT, AXIS_END_LABEL_LINES, AXIS_FAR_SPREAD, AXIS_HEADROOM, AXIS_MAX_INTERVALS,
    BOTTOM_AXIS_LABEL_GAP_EM, BOTTOM_AXIS_RESERVE_PT, BOTTOM_AXIS_RUNG_EM, DECADE_SLACK, EXTENT_SLACK,
    RADIAL_AXIS_SLACK_EM,
};
use crate::model::Axis;
use ooxml_base::pynum::{py_max, py_min};

/// A value axis' scale: its extent and major unit, and whether it runs reversed
/// (`orientation="maxMin"`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    /// The minimum.
    pub minimum: f64,
    /// The maximum.
    pub maximum: f64,
    /// The major unit.
    pub unit: f64,
    /// Whether it runs from its maximum.
    pub reversed: bool,
}

impl Scale {
    /// An unreversed scale.
    pub fn new(minimum: f64, maximum: f64, unit: f64) -> Scale {
        Scale {
            minimum,
            maximum,
            unit,
            reversed: false,
        }
    }

    /// Where a bar or area from `start` to `end` starts on the axis: `start`, or the axis' end
    /// towards it where the axis does not reach that far (one that does not hold zero); `end`
    /// where nothing of it is on the axis from there.
    pub fn foot(self, start: f64, end: f64) -> f64 {
        if end >= start {
            py_min(py_max(start, self.minimum), end)
        } else {
            py_max(py_min(start, self.maximum), end)
        }
    }

    /// The scale reversed where `axis` runs `maxMin` (and not already).
    pub fn reversed_for(self, axis: Option<&Axis>) -> Scale {
        match axis {
            Some(axis) if axis.orientation == "maxMin" => Scale { reversed: true, ..self },
            _ => self,
        }
    }
}

/// Python's `math.floor` of a finite float as an integer (saturating outside `i64`; a
/// caller keeps the value in range, or uses [`whole_rungs`]).
fn floor_int(value: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    let int = value.floor() as i64;
    int
}

/// The most whole rungs an axis can use: any more give the same intervals once the end
/// labels' lines are taken and the count is held to [`AXIS_MAX_INTERVALS`].
const MAX_WHOLE_RUNGS: i64 = AXIS_MAX_INTERVALS + AXIS_END_LABEL_LINES;

/// The whole rungs in `rungs` (Python's `math.floor`), held to `0..=MAX_WHOLE_RUNGS`, so the
/// interval counts made from it take the same value as from Python's unbounded integer and
/// never overflow; `None` where `rungs` is not finite.
fn whole_rungs(rungs: f64) -> Option<i64> {
    if !rungs.is_finite() {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let held = rungs.clamp(0.0, MAX_WHOLE_RUNGS as f64);
    Some(floor_int(held))
}

/// How many intervals a vertical value axis has room for.
pub fn side_axis_intervals(available_pt: f64, pitch_pt: f64) -> i64 {
    if !(available_pt.is_finite() && pitch_pt.is_finite()) || pitch_pt <= 0.0 {
        return AXIS_MAX_INTERVALS;
    }
    let Some(rungs) = whole_rungs((available_pt - AXIS_EDGE_RESERVE_PT) / pitch_pt) else {
        return AXIS_MAX_INTERVALS;
    };
    (rungs - AXIS_END_LABEL_LINES).clamp(1, AXIS_MAX_INTERVALS)
}

/// How many intervals a radar's radial axis has room for.
pub fn radial_axis_intervals(radial_pt: f64, pitch_pt: f64) -> i64 {
    if !(radial_pt.is_finite() && pitch_pt.is_finite()) || pitch_pt <= 0.0 {
        return AXIS_MAX_INTERVALS;
    }
    let Some(rungs) = whole_rungs(radial_pt / pitch_pt + RADIAL_AXIS_SLACK_EM) else {
        return AXIS_MAX_INTERVALS;
    };
    rungs.clamp(1, AXIS_MAX_INTERVALS)
}

/// How many intervals a horizontal value axis has room for.
pub fn bottom_axis_intervals(available_pt: f64, font_size_pt: f64, widest_label_pt: f64) -> i64 {
    if !(available_pt.is_finite() && font_size_pt.is_finite()) || font_size_pt <= 0.0 {
        return AXIS_MAX_INTERVALS;
    }
    let rung = py_max(
        BOTTOM_AXIS_RUNG_EM * font_size_pt,
        widest_label_pt + BOTTOM_AXIS_LABEL_GAP_EM * font_size_pt,
    );
    if rung <= 0.0 || !rung.is_finite() {
        return AXIS_MAX_INTERVALS;
    }
    let Some(rungs) = whole_rungs((available_pt - BOTTOM_AXIS_RESERVE_PT) / rung) else {
        return AXIS_MAX_INTERVALS;
    };
    rungs.clamp(1, AXIS_MAX_INTERVALS)
}

/// The smallest extent containing `low..high` with `clearance` of it free beyond the data.
fn clearance_extent(low: f64, high: f64, data_minimum: f64, data_maximum: f64, clearance: f64) -> (f64, f64) {
    if clearance <= 0.0 || !clearance.is_finite() {
        return (low, high);
    }
    let clearance = py_min(clearance, 0.45);
    let mut candidates = vec![(low, high)];
    if clearance < 1.0 {
        candidates.push((low, (data_maximum - clearance * low) / (1.0 - clearance)));
        candidates.push(((data_minimum - clearance * high) / (1.0 - clearance), high));
    }
    let span = (data_maximum - data_minimum) / (1.0 - 2.0 * clearance);
    candidates.push((data_minimum - clearance * span, data_maximum + clearance * span));
    let mut best: Option<(f64, f64)> = None;
    for (candidate_low, candidate_high) in candidates {
        let bottom = py_min(candidate_low, low);
        let top = py_max(candidate_high, high);
        let width = top - bottom;
        if !width.is_finite() || width <= 0.0 {
            continue;
        }
        let room = clearance * width;
        let slack = EXTENT_SLACK * py_max(width, 1.0);
        if data_minimum - room < bottom - slack || data_maximum + room > top + slack {
            continue;
        }
        if best.is_none_or(|(b, t)| width < t - b) {
            best = Some((bottom, top));
        }
    }
    best.unwrap_or((low, high))
}

/// What an axis states of its scale; the rest is automatic.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stated {
    /// The minimum.
    pub minimum: Option<f64>,
    /// The maximum.
    pub maximum: Option<f64>,
    /// The major unit, over zero.
    pub unit: Option<f64>,
}

impl Stated {
    /// What `axis` states.
    pub fn of(axis: Option<&Axis>) -> Stated {
        axis.map_or_else(Stated::default, |a| Stated {
            minimum: a.minimum,
            maximum: a.maximum,
            unit: a.major_unit.filter(|u| *u > 0.0),
        })
    }
}

/// `nice_axis_scale`'s options.
#[derive(Debug, Clone, Copy)]
pub struct NiceOptions {
    /// The most intervals.
    pub intervals: i64,
    /// Whether the extent is padded by the headroom.
    pub strict: bool,
    /// Whether data far from zero has the headroom at both ends (a scatter's, a bubble's), not half
    /// its spread at the end towards zero.
    pub even_room: bool,
    /// The fraction of the extent kept free beyond the data.
    pub clearance: f64,
    /// What the axis states.
    pub stated: Stated,
}

impl Default for NiceOptions {
    fn default() -> Self {
        NiceOptions {
            intervals: AXIS_MAX_INTERVALS,
            strict: true,
            even_room: false,
            clearance: 0.0,
            stated: Stated::default(),
        }
    }
}

/// A value axis' extent and unit for data from `data_minimum` to `data_maximum`. Data far from zero
/// ([`leaves_zero`]) has half its spread free towards zero, and the headroom, measured from there,
/// beyond it (chart-far-axis-2026-12-28); other data keeps zero. An automatic end takes its room
/// from, and is a whole number of units from, the end stated opposite it (chart-ticks-2026-12-28);
/// where that lies beyond all the data, only the unit is used of it ([`apply_axis_limits`]).
pub fn nice_axis_scale(data_minimum: f64, data_maximum: f64, options: NiceOptions) -> Scale {
    let fallback = Scale::new(0.0, 1.0, 1.0);
    let mut stated = options.stated;
    let far = leaves_zero(data_minimum, data_maximum, stated);
    let (mut low, mut high) = if far {
        (data_minimum, data_maximum)
    } else {
        (py_min(0.0, data_minimum), py_max(0.0, data_maximum))
    };
    if stated.minimum.unwrap_or(low) >= stated.maximum.unwrap_or(high) {
        (stated.minimum, stated.maximum) = (None, None);
    }
    let (at_zero_below, at_zero_above) = (!far && low >= 0.0, !far && high <= 0.0);
    (low, high) = (stated.minimum.unwrap_or(low), stated.maximum.unwrap_or(high));
    let mut headroom = if options.strict { AXIS_HEADROOM } else { 0.0 };
    if low == 0.0 && high == 0.0 {
        // (nothing but zeros)
        (high, headroom) = (1.0, 0.0);
    }
    let span = high - low;
    if span <= 0.0 || !span.is_finite() {
        return fallback;
    }
    let (mut padded_low, mut padded_high) = if far && !options.even_room {
        far_room((low, high), headroom, stated, data_minimum > 0.0)
    } else {
        (low - headroom * span, high + headroom * span)
    };
    if at_zero_below {
        padded_low = low;
    }
    if at_zero_above {
        padded_high = high;
    }
    let (padded_low, padded_high) =
        clearance_extent(padded_low, padded_high, data_minimum, data_maximum, options.clearance);
    let (padded_low, padded_high) = (
        stated.minimum.unwrap_or(padded_low),
        stated.maximum.unwrap_or(padded_high),
    );
    #[allow(clippy::cast_precision_loss)]
    let intervals = options.intervals.max(1) as f64;
    let unit = stated
        .unit
        .unwrap_or_else(|| nice_unit((padded_high - padded_low) / intervals));
    if !unit.is_finite() || unit <= 0.0 {
        return fallback;
    }
    let (from, down_from) = (stated.minimum.unwrap_or(0.0), stated.maximum.unwrap_or(0.0));
    // (a whole number of units from a stated end may come to zero but for how doubles are kept)
    let at_zero = |v: f64| if v.abs() < EXTENT_SLACK * unit { 0.0 } else { v };
    let mut maximum = stated
        .maximum
        .unwrap_or_else(|| at_zero(from + ((padded_high - from) / unit - EXTENT_SLACK).ceil() * unit));
    let mut minimum = stated
        .minimum
        .unwrap_or_else(|| at_zero(down_from + ((padded_low - down_from) / unit + EXTENT_SLACK).floor() * unit));
    if !(minimum.is_finite() && maximum.is_finite() && maximum > minimum) {
        return fallback;
    }
    if options.clearance > 0.0 {
        for _ in 0..AXIS_MAX_INTERVALS {
            let extent = maximum - minimum;
            let room = py_min(options.clearance, 0.45) * extent;
            let slack = EXTENT_SLACK * py_max(extent, 1.0);
            let below = stated.minimum.is_none() && data_minimum - room < minimum - slack;
            let above = stated.maximum.is_none() && data_maximum + room > maximum + slack;
            if !(below || above) {
                break;
            }
            if below {
                minimum -= unit;
            }
            if above {
                maximum += unit;
            }
        }
    }
    Scale::new(minimum, maximum, unit)
}

/// The smallest of 1, 2 and 5 times a power of ten at least `value`.
fn nice_unit(value: f64) -> f64 {
    if !value.is_finite() || value <= 0.0 {
        return 0.0;
    }
    let decade = decade(value);
    if decade <= 0.0 || !decade.is_finite() {
        return 0.0;
    }
    for step in [1.0, 2.0, 5.0] {
        let candidate = step * decade;
        if value <= candidate * (1.0 + DECADE_SLACK) {
            return candidate;
        }
    }
    10.0 * decade
}

/// The extent of data far from zero with its room: half its spread towards zero, and `headroom`
/// beyond it of the way from there.
fn far_room((low, high): (f64, f64), headroom: f64, stated: Stated, above_zero: bool) -> (f64, f64) {
    let half = (high - low) / 2.0;
    if above_zero {
        let start = stated.minimum.unwrap_or(low - half);
        (start, high + headroom * (high - start))
    } else {
        let start = stated.maximum.unwrap_or(high + half);
        (low - headroom * (start - low), start)
    }
}

/// Whether an automatic axis leaves zero: data all on one side of it, whose spread is at most a
/// sixth of its farther end; an end stated on that side stands for the data's. The comparison has
/// no slack and is made of these very doubles, as PowerPoint's was measured to be: 50 to 60 leaves
/// zero, 3.5 to 4.2 does not (chart-far-axis-2026-12-28). Data without a spread keeps zero.
fn leaves_zero(data_minimum: f64, data_maximum: f64, stated: Stated) -> bool {
    let (near, far) = if data_minimum > 0.0 {
        (data_minimum, stated.maximum.unwrap_or(data_maximum))
    } else if data_maximum < 0.0 {
        (-data_maximum, -stated.minimum.unwrap_or(data_minimum))
    } else {
        return false;
    };
    let spread = far - near;
    spread > 0.0 && spread <= far / AXIS_FAR_SPREAD
}

/// `float(f"1e{exponent}")`: the power of ten, correctly rounded.
fn power_of_ten(exponent: i64) -> f64 {
    format!("1e{exponent}").parse().unwrap_or(f64::INFINITY)
}

/// The power of ten `value` reaches; 0 where `value` is not finite and positive (its
/// `log10` would not be a finite exponent to step from).
fn decade(value: f64) -> f64 {
    if !(value.is_finite() && value > 0.0) {
        return 0.0;
    }
    let mut exponent = floor_int(value.log10());
    while !reaches_decade(value, exponent) {
        exponent -= 1;
    }
    while reaches_decade(value, exponent + 1) {
        exponent += 1;
    }
    power_of_ten(exponent)
}

fn reaches_decade(value: f64, exponent: i64) -> bool {
    value >= power_of_ten(exponent) * (1.0 - DECADE_SLACK)
}

/// A scale with an axis' stated limits applied (unreversed).
pub fn apply_axis_limits(scale: Scale, axis: Option<&Axis>) -> Scale {
    let (mut minimum, mut maximum, mut unit) = (scale.minimum, scale.maximum, scale.unit);
    if let Some(axis) = axis {
        if let Some(m) = axis.minimum {
            minimum = m;
        }
        if let Some(m) = axis.maximum {
            maximum = m;
        }
        if let Some(u) = axis.major_unit.filter(|u| *u > 0.0) {
            unit = u;
        }
    }
    if maximum <= minimum {
        maximum = minimum + if unit != 0.0 { unit } else { 1.0 };
    }
    Scale::new(minimum, maximum, unit)
}

#[cfg(test)]
mod tests {
    use super::{
        bottom_axis_intervals, decade, nice_axis_scale, radial_axis_intervals, side_axis_intervals, NiceOptions, Scale,
        Stated, AXIS_MAX_INTERVALS,
    };

    #[test]
    fn scales_are_nice() {
        assert_eq!(
            nice_axis_scale(0.0, 87.0, NiceOptions::default()),
            Scale::new(0.0, 100.0, 10.0)
        );
        assert_eq!(
            nice_axis_scale(3.0, 3.0, NiceOptions::default()),
            Scale::new(0.0, 3.5, 0.5)
        );
    }

    fn ends(low: f64, high: f64, options: NiceOptions) -> (f64, f64, f64) {
        let scale = nice_axis_scale(low, high, options);
        (scale.minimum, scale.maximum, scale.unit)
    }

    /// The border is exact in doubles: a sixth of the farther end itself, and a double on each side
    /// (`chart-far-axis.json`: border-on, the edge-* cases), above zero and below.
    #[test]
    fn an_axis_leaves_zero_where_its_data_spreads_a_sixth() {
        let plain = NiceOptions::default();
        assert_eq!(ends(50.0, 60.0, plain), (44.0, 62.0, 2.0));
        assert_eq!(ends(50f64.next_up(), 60.0, plain), (44.0, 62.0, 2.0));
        assert_eq!(ends(50f64.next_down(), 60.0, plain), (0.0, 70.0, 10.0));
        assert_eq!(ends(-60.0, -50.0, plain), (-62.0, -44.0, 2.0));
        assert_eq!(ends(-60.0, -(50f64.next_up()), plain), (-62.0, -44.0, 2.0));
        assert_eq!(ends(-60.0, -(50f64.next_down()), plain), (-70.0, 0.0, 10.0));
        // a sixth in decimals, not in doubles
        assert_eq!(ends(7.0, 8.4, plain), (0.0, 9.0, 1.0));
        assert_eq!(ends(90.0, 90.0, plain), (0.0, 100.0, 10.0));
        assert_eq!(ends(-90.0, -90.0, plain), (-100.0, 0.0, 10.0));
    }

    #[test]
    fn a_maximum_alone_is_counted_down_from_and_zeros_have_an_axis_to_one() {
        let maximum = |m: f64| NiceOptions {
            stated: Stated {
                maximum: Some(m),
                ..Stated::default()
            },
            ..NiceOptions::default()
        };
        assert_eq!(ends(12.0, 30.0, maximum(37.0)), (-3.0, 37.0, 5.0));
        assert_eq!(ends(12.0, 30.0, maximum(100.0)), (0.0, 100.0, 10.0));
        // whole steps that miss zero in doubles start at zero
        assert_eq!(ends(0.05, 0.2, maximum(0.3)).0, 0.0);
        assert_eq!(ends(0.0, 0.0, NiceOptions::default()), (0.0, 1.0, 0.1));
    }

    /// The `chart_layout` fuzz find: a finite rung count past `i64` (a vast negative band over a
    /// tiny pitch) floored to `i64::MIN` and overflowed taking the end labels' lines.
    #[test]
    fn rung_counts_out_of_range_are_held() {
        assert_eq!(side_axis_intervals(-1e30, 1e-10), 1);
        assert_eq!(side_axis_intervals(1e30, 1e-10), AXIS_MAX_INTERVALS);
        assert_eq!(side_axis_intervals(-1e20, 1.0), 1);
        assert_eq!(radial_axis_intervals(-1e30, 1e-10), 1);
        assert_eq!(radial_axis_intervals(1e30, 1e-10), AXIS_MAX_INTERVALS);
        assert_eq!(bottom_axis_intervals(-1e30, 1e-10, 0.0), 1);
        assert_eq!(bottom_axis_intervals(1e30, 1e-10, 0.0), AXIS_MAX_INTERVALS);
        // A label width past the band: no room, one interval.
        assert_eq!(bottom_axis_intervals(100.0, 10.0, 1e308), 1);
    }

    /// In range, the counts are Python's `math.floor` arithmetic unchanged.
    #[test]
    fn rung_counts_in_range_are_floored() {
        for (available, pitch) in [(100.0, 12.0), (40.0, 12.0), (12.0, 12.0), (0.0, 12.0), (500.0, 7.5)] {
            let python = (((available - super::AXIS_EDGE_RESERVE_PT) / pitch).floor() as i64
                - super::AXIS_END_LABEL_LINES)
                .clamp(1, AXIS_MAX_INTERVALS);
            assert_eq!(
                side_axis_intervals(available, pitch),
                python,
                "{available} over {pitch}"
            );
            let radial =
                ((available / pitch + super::RADIAL_AXIS_SLACK_EM).floor() as i64).clamp(1, AXIS_MAX_INTERVALS);
            assert_eq!(
                radial_axis_intervals(available, pitch),
                radial,
                "{available} over {pitch}"
            );
        }
    }

    #[test]
    fn decade_of_no_positive_value_is_zero() {
        assert_eq!(decade(0.0), 0.0);
        assert_eq!(decade(-5.0), 0.0);
        assert_eq!(decade(f64::NAN), 0.0);
        assert_eq!(decade(f64::INFINITY), 0.0);
        assert_eq!(decade(870.0), 100.0);
    }
}
