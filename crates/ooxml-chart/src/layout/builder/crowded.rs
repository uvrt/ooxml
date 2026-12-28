//! Owns: what an axis' labels came to where they did not fit ([`Crowded`]), noted while they are
//! drawn: turned, cut, left out or over each other, and the size of the chart's frame at which
//! all stand level, whole and apart. From the choice the drawing made; nothing is laid out again.
//!
//! Must not: choose how a label stands ([`super::names`] does), or draw one.

use super::names::{lines_in, stated_skip, stated_turn, Names};
use super::words::Words;
use super::Builder;
use crate::layout::consts::NAME_FIT_SLACK_PT;
use crate::layout::lines::MOST_LINES;
use crate::layout::text::ChartFont;
use crate::layout::three_d::Rect;
use crate::model::Axis;
use ooxml_base::pynum::{py_max, py_min};

/// The longest side of PowerPoint's largest slide, points (56 inches).
const LARGEST_PT: f64 = 4032.0;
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
    /// Whether that width is past PowerPoint's largest slide: it is not told then.
    pub too_wide: bool,
    /// Whether that height is.
    pub too_tall: bool,
}

impl Crowded {
    fn any(&self) -> bool {
        self.rotated != 0.0 || self.cut + self.skipped + self.overlap > 0
    }

    /// The width it needs, whole points, or that no slide is so wide.
    fn say_width(&mut self, width: f64) {
        self.too_wide = width > LARGEST_PT;
        self.needs_width = (!self.too_wide).then_some(width.ceil());
    }

    /// The height it needs, the same.
    fn say_height(&mut self, height: f64) {
        self.too_tall = height > LARGEST_PT;
        self.needs_height = (!self.too_tall).then_some(height.ceil());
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
            let place = self.axis_place(axis);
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
            if let Some(width) = self.width_for_names(font, names, standing, skip.unwrap_or(1)) {
                found.say_width(width);
            }
        }
        self.note(axis, found);
    }

    /// The frame's width at which the names along it, `standing` now, stand level, whole and
    /// each in its room (any width past [`LARGEST_PT`] for one that is past it); `None` where the
    /// frame is too low for them at any width.
    fn width_for_names(&mut self, font: &ChartFont, names: &[String], standing: &Names, skip: usize) -> Option<f64> {
        // the room of a name shown, as `names_along` reckons it
        let share = count_f(names.len()) / count_f(names.len().div_ceil(skip).max(1));
        let steps = self.name_step(names.len(), 1.0).recip();
        let largest = (standing.step + (LARGEST_PT - self.frame.width()) / steps) * share;
        let words = Words::of(font, names);
        // (a piece no line ends inside may be wider than the widest word it is turned by)
        let word = py_max(standing.word, words.widest());
        if word > largest {
            return Some(f64::INFINITY);
        }
        let whole = py_max(word, words.whole());
        let most = self.lines_in_half(font, names);
        let stands = |room: f64| words.stand_in(room, most, skip);
        if !stands(whole) {
            return None;
        }
        let (mut low, mut high) = (word, py_min(whole, largest));
        if !stands(high) {
            return Some(f64::INFINITY);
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
        let mut step = high / share;
        // the plot leaves room at its ends for the outer names, which draws all of them closer: the
        // first step where no two neighbours meet then (more room may make longer lines)
        let last = names.len().saturating_sub(1);
        let wider = |step: f64| {
            let end = |index: usize, spare: f64| {
                let half = if self.points_on_ticks() { 0.0 } else { step / 2.0 };
                py_max(words.line(index, step * share) / 2.0 - half - spare, 0.0)
            };
            let ends = end(0, standing.spare) + end(last, 0.0);
            if ends <= 0.0 {
                return None;
            }
            let lines: Vec<f64> = (0..names.len())
                .step_by(skip)
                .map(|index| words.line(index, step * share))
                .collect();
            let pairs = lines.windows(2).map(|pair| pair.iter().sum::<f64>() / 2.0);
            let apart = pairs.fold(0.0, py_max);
            Some(apart / count_f(skip) + ends / steps).filter(|needed| *needed > step)
        };
        for _ in 0..WIDENINGS {
            let Some(needed) = wider(step) else { break };
            step = py_min(needed, step + py_max(whole / WIDENED_BY, 0.5));
            if step * share > largest {
                return Some(f64::INFINITY);
            }
        }
        Some(self.widened((step - standing.step) * steps))
    }

    /// How many lines of level names half the frame's height holds, at least one.
    fn lines_in_half(&mut self, font: &ChartFont, names: &[String]) -> usize {
        let half = self.furniture_height() / 2.0;
        let mut lines = 1;
        while lines < MOST_LINES && self.level_band(font, names, lines + 1) <= half {
            lines += 1;
        }
        lines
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
            let words = Words::of(font, names);
            let (word, long) = (words.widest(), self.side_name_room());
            if word > long {
                let width = self.widened(2.0 * (word - long));
                found.say_width(width);
            }
            // the lines a row can hold in the largest frame, and one more, which is too many
            let skip = count_f(skip.unwrap_or(1));
            let largest = standing.step + (LARGEST_PT - self.frame.height()) / count_f(names.len());
            let most = lines_in(&box_, largest * skip) + 1;
            let room = py_max(long, word) + NAME_FIT_SLACK_PT;
            let row = match words.most_lines(room, most) {
                Some(lines) => box_.line_height() + count_f(lines - 1) * box_.pitch(),
                None => f64::INFINITY,
            };
            let more = row / skip - standing.step;
            if more > 0.0 {
                found.say_height(self.frame.height() + more * count_f(names.len()) + NAME_FIT_SLACK_PT);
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
            let width = self.widened(more);
            found.say_width(width);
        } else {
            found.say_height(self.frame.height() + more);
        }
        self.note(axis, found);
    }
}
