//! Owns: what an axis' labels came to where they did not fit ([`Crowded`]), noted while they are
//! drawn: turned, cut, left out or over each other, and the size of the chart's frame at which
//! all stand level, whole and apart. From the choice the drawing made; nothing is laid out again.
//!
//! Must not: choose how a label stands ([`super::names`] does), or draw one.

use super::names::{lines_in, stated_skip, stated_turn, Names};
use super::Builder;
use crate::layout::consts::NAME_FIT_SLACK_PT;
use crate::layout::text::{fill_name, wrap_label, ChartFont};
use crate::layout::three_d::Rect;
use crate::model::Axis;
use ooxml_base::pynum::{py_max, py_min};
use ooxml_base::pystr::py_split;

/// How much two labels' boxes may share before they lie over each other, points.
const TOUCH_PT: f64 = 0.5;
/// The part of its ascent a figure is high.
const FIGURE_ASCENT: f64 = 0.8;
/// The halvings that find the narrowest room for wrapped names: under 0.1 pt of 1,000.
const HALVINGS: usize = 14;
/// The most times the room is widened for the outer names, and the part of the longest name each
/// time at most.
const WIDENINGS: usize = 120;
const WIDENED_BY: f64 = 100.0;

/// One axis whose labels did not all fit.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Crowded {
    /// The axis' place among the chart's axes.
    pub axis: Option<usize>,
    /// Degrees the program turned them by, 0 where they stand level or as the file states.
    pub rotated: f64,
    /// Names cut with an ellipsis, or broken inside a word.
    pub cut: usize,
    /// Names the program left out.
    pub skipped: usize,
    /// Labels that lie over another.
    pub overlap: usize,
    /// The frame's width, points, at which all stand level, whole and apart, where one does it.
    pub needs_width: Option<f64>,
    /// The frame's height, the same.
    pub needs_height: Option<f64>,
}

impl Crowded {
    fn any(&self) -> bool {
        self.rotated != 0.0 || self.cut + self.skipped + self.overlap > 0
    }
}

#[allow(clippy::cast_precision_loss)]
fn count_f(count: usize) -> f64 {
    count as f64
}

/// How many of the stretches `(from, to)`, in order of their middles, lie over another.
fn over_each_other(stretches: &[(f64, f64)]) -> usize {
    let mut over = vec![false; stretches.len()];
    let mut furthest: Option<(usize, f64)> = None;
    for (index, (from, to)) in stretches.iter().enumerate() {
        if let Some((other, reach)) = furthest {
            if *from < reach - TOUCH_PT {
                for hit in [index, other] {
                    if let Some(flag) = over.get_mut(hit) {
                        *flag = true;
                    }
                }
            }
        }
        if furthest.is_none_or(|(_, reach)| *to > reach) {
            furthest = Some((index, *to));
        }
    }
    over.iter().filter(|flag| **flag).count()
}

impl<'a> Builder<'a> {
    fn note(&mut self, axis: Option<&Axis>, found: Crowded) {
        if found.any() {
            let place = axis.and_then(|own| self.chart.axes.iter().position(|a| std::ptr::eq(a, own)));
            self.crowded.push(Crowded { axis: place, ..found });
        }
    }

    /// The names of `axis` along `rect`, as they stand.
    pub(super) fn note_names_along(
        &mut self,
        axis: Option<&Axis>,
        font: &ChartFont,
        names: &[String],
        standing: &Names,
        rect: Rect,
    ) {
        if standing.plain() {
            return;
        }
        let shown = standing.shown.len();
        let step = self.name_step(names.len(), rect.width());
        let apart = step * count_f(standing.skip);
        let line = font.box_for(names.iter().map(String::as_str)).line_height();
        let overlap = if standing.turn == 0.0 {
            let stretch = |name: &super::names::Name| {
                let (middle, half) = (self.name_place(name.index, names.len()) * step, name.width() / 2.0);
                (middle - half, middle + half)
            };
            let mut stretches: Vec<(f64, f64)> =
                standing.shown.iter().filter(|n| n.width() > 0.0).map(stretch).collect();
            stretches.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
            over_each_other(&stretches)
        } else if shown > 1 && apart * standing.turn.abs().to_radians().sin() < line - TOUCH_PT {
            shown
        } else {
            0
        };
        let (turn, skip) = (stated_turn(axis), stated_skip(axis));
        let mut found = Crowded {
            rotated: if turn.is_none() { standing.turn.abs() } else { 0.0 },
            cut: standing.cut(),
            skipped: if skip.is_none() { names.len() - shown } else { 0 },
            overlap,
            ..Crowded::default()
        };
        if found.any() && turn.is_none_or(|t| t == 0.0) {
            found.needs_width = self.width_for_names(font, names, standing, skip.unwrap_or(1));
        }
        self.note(axis, found);
    }

    /// The frame's width at which the names along it, `standing` now, stand level, whole and
    /// each in its room; `None` where the frame is too low for them at any width.
    fn width_for_names(&mut self, font: &ChartFont, names: &[String], standing: &Names, skip: usize) -> Option<f64> {
        let count = names.len();
        let words = names.iter().flat_map(|n| py_split(n));
        let word = words.map(|w| font.width(w)).fold(0.0, py_max);
        let whole = names
            .iter()
            .flat_map(|n| n.split('\n'))
            .map(|n| font.width(n))
            .fold(0.0, py_max);
        let half = self.furniture_height() / 2.0;
        let stands = |room: f64| {
            let lines = names.iter().step_by(skip).map(|n| wrap_label(n, font, room).len());
            let most = lines.max().unwrap_or(1);
            most <= 1 || self.level_band(font, names, most) <= half
        };
        let (mut low, mut high) = (word, py_max(word, whole));
        if !stands(high) {
            return None;
        }
        if stands(low) {
            high = low;
        }
        for _ in 0..HALVINGS {
            let middle = (low + high) / 2.0;
            if stands(middle) {
                high = middle;
            } else {
                low = middle;
            }
        }
        // the room of a name shown, as `names_along` reckons it
        let share = count_f(count) / count_f(count.div_ceil(skip).max(1));
        let steps = self.name_step(count, 1.0).recip();
        let mut step = high / share;
        // the plot leaves room at its ends for the outer names, which draws all of them closer: the
        // first step where no two neighbours meet then (more room may make longer lines)
        let line = |name: &String, room: f64| {
            let lines = wrap_label(name, font, room);
            lines.iter().map(|l| font.width(l)).fold(0.0, py_max)
        };
        let wider = |step: f64| {
            let end = |name: Option<&String>, spare: f64| {
                let half = if self.points_on_ticks() { 0.0 } else { step / 2.0 };
                py_max(name.map_or(0.0, |n| line(n, step * share)) / 2.0 - half - spare, 0.0)
            };
            let ends = end(names.first(), standing.spare) + end(names.last(), 0.0);
            let lines: Vec<f64> = names.iter().step_by(skip).map(|n| line(n, step * share)).collect();
            let pairs = lines.windows(2).map(|pair| pair.iter().sum::<f64>() / 2.0);
            let apart = pairs.fold(0.0, py_max);
            (ends > 0.0)
                .then_some(apart / count_f(skip) + ends / steps)
                .filter(|needed| *needed > step)
        };
        for _ in 0..WIDENINGS {
            let Some(needed) = wider(step) else { break };
            step = py_min(needed, step + py_max(whole / WIDENED_BY, 0.5));
        }
        Some(self.widened((step - standing.step) * steps))
    }

    /// The frame's width with `more` for the plot, a side legend's own growth added; whole points.
    fn widened(&mut self, more: f64) -> f64 {
        let frame = self.frame;
        let mut width = frame.width() + more;
        if matches!(self.legend_position(), Some("l" | "r")) && !self.legend_overlays() {
            let font = self.legend_font();
            let now = self.legend_side_width(&font);
            for _ in 0..3 {
                self.frame = Rect::new(frame.left, frame.top, frame.left + width, frame.bottom);
                width = frame.width() + more + self.legend_side_width(&font) - now;
            }
            self.frame = frame;
        }
        (width + NAME_FIT_SLACK_PT).ceil()
    }

    /// The names of `axis` down the side, as they stand.
    pub(super) fn note_names_down(
        &mut self,
        axis: Option<&Axis>,
        font: &ChartFont,
        names: &[String],
        standing: &Names,
    ) {
        if standing.plain() {
            return;
        }
        let box_ = font.box_for(names.iter().map(String::as_str));
        let (shown, skip) = (standing.shown.len(), stated_skip(axis));
        let room = standing.step * count_f(standing.skip);
        let mut found = Crowded {
            cut: standing.cut(),
            skipped: if skip.is_none() { names.len() - shown } else { 0 },
            overlap: if shown > 1 && room < box_.line_height() - TOUCH_PT {
                shown
            } else {
                0
            },
            ..Crowded::default()
        };
        if found.any() {
            let words = names.iter().flat_map(|n| py_split(n));
            let word = words.map(|w| font.width(w)).fold(0.0, py_max);
            let long = self.side_name_room();
            if word > long {
                found.needs_width = Some(self.widened(2.0 * (word - long)));
            }
            let room = py_max(long, word) + NAME_FIT_SLACK_PT;
            let lines = names.iter().map(|n| fill_name(n, font, room, usize::MAX).len());
            let lines = lines.max().unwrap_or(1).max(1);
            let row = box_.line_height() + count_f(lines - 1) * box_.pitch();
            let more = row / count_f(skip.unwrap_or(1)) - standing.step;
            if lines > lines_in(&box_, standing.step * count_f(skip.unwrap_or(1))) || more > 0.0 {
                let height = self.frame.height() + more * count_f(names.len());
                found.needs_height = Some((height + NAME_FIT_SLACK_PT).ceil());
            }
        }
        self.note(axis, found);
    }

    /// The numbers of `axis` along the bottom, each with its place.
    pub(super) fn note_widths(&mut self, axis: Option<&Axis>, font: &ChartFont, placed: &[(f64, String)]) {
        let placed: Vec<(f64, f64)> = placed.iter().map(|(at, text)| (*at, font.width(text))).collect();
        self.note_numbers(axis, &placed, true);
    }

    /// The numbers of `axis` down the side, each with its place.
    pub(super) fn note_heights(&mut self, axis: Option<&Axis>, font: &ChartFont, placed: &[(f64, String)]) {
        // (a figure's own height, which has no descent: PowerPoint sets them this close itself)
        let high = font.box_.ascent * FIGURE_ASCENT;
        let placed: Vec<(f64, f64)> = placed.iter().map(|(at, _)| (*at, high)).collect();
        self.note_numbers(axis, &placed, false);
    }

    fn note_numbers(&mut self, axis: Option<&Axis>, placed: &[(f64, f64)], across: bool) {
        let mut stretches: Vec<(f64, f64)> = placed
            .iter()
            .map(|(at, long)| (at - long / 2.0, at + long / 2.0))
            .collect();
        stretches.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
        let overlap = over_each_other(&stretches);
        if overlap == 0 {
            return;
        }
        // evenly apart: the pair that shares most says how much further all must stand
        let shared = stretches.windows(2).map(|pair| match pair {
            [a, b] => a.1 - b.0,
            _ => 0.0,
        });
        let more = shared.fold(0.0, py_max) * count_f(stretches.len() - 1);
        let mut found = Crowded {
            overlap,
            ..Crowded::default()
        };
        if across {
            found.needs_width = Some(self.widened(more));
        } else {
            found.needs_height = Some((self.frame.height() + more).ceil());
        }
        self.note(axis, found);
    }
}
