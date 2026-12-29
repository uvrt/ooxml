//! Owns: how the names along a category axis stand -- which are shown, level and wrapped, turned
//! by 45 or 90 degrees, or down the side in lines, and where they are cut -- the band they take,
//! how far the plot makes room for the outer ones, and the turned and wrapped ones drawn. One
//! choice, which the frame and the labels both read. Measured in PowerPoint and Word, which do
//! the same: `powerpoint/observations/chart-crowded-names.json` (chart-crowded-names-2026-12-27).
//!
//! Must not: divide the frame, or place an axis.

use super::Builder;
use crate::layout::consts::{
    CATEGORY_LABEL_GAP_ASCENT, CATEGORY_LABEL_GAP_EM, EDGE_INSET_PT, EMU_PER_POINT, FRAME_PADDING_PT, LOOSE_NAMES,
    NAME_FIT_SLACK_PT, NAME_REACH_PT, SIDE_NAME_INSET_PT, VALUE_LABEL_GAP_EM,
};
use crate::layout::lines::{fill_name, level_name, widest_part, NameLine, MOST_LINES};
use crate::layout::scale::Scale;
use crate::layout::sources::labels_shown;
use crate::layout::text::{ChartFont, FontBox};
use crate::layout::three_d::Rect;
use crate::model::{Axis, Crossing};
use ooxml_base::pynum::{py_max, py_min};
use ooxml_drawingml::drawable::{Element, Geometry, Shape, Transform};

/// `ST_Angle` units in a degree; past a quarter turn (`-60000000`) a rotation is automatic.
const ANGLE_UNITS: f64 = 60_000.0;
const QUARTER: f64 = 90.0;

/// One name shown: its category's index and its lines.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Name {
    pub index: usize,
    pub lines: Vec<NameLine>,
}

impl Name {
    /// Its widest line, an ellipsis left out (PowerPoint lets one hang past the others' end).
    pub fn width(&self) -> f64 {
        widest_line(&self.lines)
    }
}

fn widest_line(lines: &[NameLine]) -> f64 {
    lines.iter().map(|l| l.width).fold(0.0, py_max)
}

/// The names of one axis as they stand.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Names {
    /// Degrees, clockwise: 0, or -45 and -90 for a name read upwards.
    pub turn: f64,
    /// Every how many-th name is shown.
    pub skip: usize,
    pub shown: Vec<Name>,
    /// Level on a line each though wider than their room, so they lie over each other.
    pub loose: bool,
    /// Level with a line wider than its room, which no line may end inside of.
    pub wide: bool,
    /// The first and the last category's widest line, shown or not: PowerPoint makes room for both.
    pub ends: (f64, f64),
    /// The room of one name along the axis, shown or not, points.
    pub step: f64,
    /// How far left of the plot the first name may reach before the plot makes room, points.
    pub spare: f64,
    /// The widest word of them all, points (0 down the side, where it is not asked).
    pub word: f64,
}

impl Names {
    /// Each `skip`-th of `names`, turned by `turn`, in the lines `lines` makes of it.
    fn of(names: &[String], (turn, skip, step): Stood, lines: impl Fn(&str) -> Vec<NameLine>) -> Names {
        let width = |name: Option<&String>| name.map_or(0.0, |n| widest_line(&lines(n)));
        let shown = names.iter().enumerate().step_by(skip.max(1));
        Names {
            turn,
            skip,
            step,
            spare: 0.0,
            word: 0.0,
            loose: false,
            wide: false,
            ends: (width(names.first()), width(names.last())),
            shown: shown.map(|(index, n)| Name { index, lines: lines(n) }).collect(),
        }
    }

    /// Whether every name stands level, on one line and in its own room.
    pub fn plain(&self) -> bool {
        self.turn == 0.0 && self.skip == 1 && !self.loose && !self.wide && self.most_lines() <= 1 && self.cut() == 0
    }

    /// How many are cut, or broken inside a word.
    pub fn cut(&self) -> usize {
        let whole = |n: &&Name| n.lines.iter().any(|l| l.cut || l.broken);
        self.shown.iter().filter(whole).count()
    }

    /// The most lines one takes, 1 for none.
    pub fn most_lines(&self) -> usize {
        self.shown.iter().map(|n| n.lines.len()).max().unwrap_or(1).max(1)
    }

    /// The widest line.
    pub fn widest(&self) -> f64 {
        self.shown.iter().map(Name::width).fold(0.0, py_max)
    }
}

/// How names stand: their turn, their skip and the room of one.
type Stood = (f64, usize, f64);

/// Where an axis' names stand against the axis they cross.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NamesStand {
    /// The value they stand at.
    pub at: f64,
    /// Over it (at its right on lying bars), not under it (at its left).
    pub forward: bool,
    /// How much of the plot lies past it on their side, 0 to 1: room they need no band for.
    pub inside: f64,
}

impl NamesStand {
    /// Whether they stand outside the plot.
    pub fn outside(self) -> bool {
        self.inside <= 0.0
    }

    /// The plot's edge on the names' side that leaves their line at `line`, the plot's `other`
    /// edge given; `None` where the whole plot is room for them.
    pub fn edge(self, line: f64, other: f64) -> Option<f64> {
        (self.inside < 1.0).then_some((line - self.inside * other) / (1.0 - self.inside))
    }
}

/// The plot's left and right edges, and the bounds of its names.
type Spans = ((f64, f64), (f64, f64));

/// Where a run of names stands: the font, the axis line's position, and whether they stand over it.
pub(crate) struct NameRun<'t> {
    pub font: &'t ChartFont,
    pub axis_y: f64,
    pub over: bool,
}

#[allow(clippy::cast_precision_loss)]
fn count_f(count: usize) -> f64 {
    count as f64
}

/// The rotation an axis' text states, degrees; `None` where it is automatic.
pub(super) fn stated_turn(axis: Option<&Axis>) -> Option<f64> {
    let body = axis?.text_properties.as_ref()?.properties.as_ref()?;
    let turn = body.rotation? / ANGLE_UNITS;
    (turn.abs() <= QUARTER).then_some(turn)
}

/// The skip an axis states, at least 1.
pub(super) fn stated_skip(axis: Option<&Axis>) -> Option<usize> {
    let skip = usize::try_from(axis?.tick_label_skip?).ok()?;
    (skip > 0).then_some(skip)
}

/// The widest word of `names`.
fn widest_word(font: &ChartFont, names: &[String]) -> f64 {
    let ruler = font.ruler();
    names.iter().map(|name| widest_part(&ruler, name)).fold(0.0, py_max)
}

/// The sine and cosine of a turn, whichever way it goes.
fn across(turn: f64) -> (f64, f64) {
    let (sin, cos) = turn.abs().to_radians().sin_cos();
    (sin, if turn.abs() >= QUARTER { 0.0 } else { cos })
}

/// The room between an axis line and the middle of the end of names turned by `turn`.
fn turned_gap(box_: &FontBox, turn: f64) -> f64 {
    if turn.abs() >= QUARTER {
        return CATEGORY_LABEL_GAP_ASCENT * box_.ascent;
    }
    box_.line_height() / 2.0 * across(turn).1 + CATEGORY_LABEL_GAP_EM * box_.size
}

/// How many lines of `box_` stand in `room`, at least one.
pub(super) fn lines_in(box_: &FontBox, room: f64) -> usize {
    let mut lines = 1;
    while lines < MOST_LINES && box_.line_height() + count_f(lines) * box_.pitch() <= room + NAME_FIT_SLACK_PT {
        lines += 1;
    }
    lines
}

impl<'a> Builder<'a> {
    /// The room of one name along an axis `length` long.
    pub(super) fn name_step(&self, count: usize, length: f64) -> f64 {
        if self.points_on_ticks() {
            length / count_f(count.saturating_sub(1).max(1))
        } else {
            length / count_f(count.max(1))
        }
    }

    /// Where the middle of name `index` stands, in steps from the axis' start.
    pub(super) fn name_place(&self, index: usize, count: usize) -> f64 {
        let slot = count_f(self.category_slot(index, count));
        if self.points_on_ticks() {
            slot
        } else {
            slot + 0.5
        }
    }

    /// How `names` stand under (or over) a plot `width` wide: for each skip in turn level where
    /// the widest word fits the room of a name shown, else at 45 degrees where the lines do, else
    /// at 90 where they do. An axis' own rotation and skip stand.
    pub(super) fn names_along(&mut self, font: &ChartFont, names: &[String], width: f64, axis: Option<&Axis>) -> Names {
        let box_ = font.box_for(names.iter().map(String::as_str));
        let count = names.len();
        let step = self.name_step(count, width);
        let (stated, asked) = (stated_turn(axis), stated_skip(axis));
        let word = widest_word(font, names);
        let room = |skip: usize| step * count_f(count) / count_f(count.div_ceil(skip).max(1));
        let stands = |turn: f64, skip: usize| {
            if turn == 0.0 {
                return word <= room(skip) + NAME_FIT_SLACK_PT;
            }
            if turn.abs() >= QUARTER {
                return box_.line_height() <= room(skip) + NAME_FIT_SLACK_PT;
            }
            // (PowerPoint slants no names of its own accord where it skips two and more between
            // them and the last is shown)
            if stated.is_none() && skip > 2 && count % skip == 1 {
                return false;
            }
            let (sin, cos) = across(turn);
            let need = py_min(box_.line_height() / sin, word * cos + box_.line_height() * sin);
            need <= step * count_f(skip) + NAME_FIT_SLACK_PT
        };
        let turns = stated.map_or(vec![0.0, -QUARTER / 2.0, -QUARTER], |turn| vec![turn]);
        let last = count.max(1);
        let mut skips = asked.unwrap_or(1)..=asked.unwrap_or(last);
        let found = skips.find_map(|skip| {
            let turn = turns.iter().find(|turn| stands(**turn, skip))?;
            Some((*turn, skip))
        });
        let fits = found.is_some();
        let (turn, skip) = found.unwrap_or((stated.unwrap_or(-QUARTER), asked.unwrap_or(last)));
        let half = self.furniture_height() / 2.0;
        if turn != 0.0 {
            let (sin, cos) = across(turn);
            let mut long = (half - EDGE_INSET_PT - box_.line_height() * cos) / sin;
            let most = if cos > 0.0 {
                long = py_min(long, (width - box_.line_height() * sin) / cos);
                1
            } else {
                lines_in(&box_, room(skip))
            };
            let long = py_max(long, 0.0);
            let turned = Names::of(names, (turn, skip, step), |text| fill_name(text, font, long, most));
            return Names { word, ..turned };
        }
        let whole = |text: &str| level_name(text, font, room(skip));
        if fits {
            let standing = Names::of(names, (turn, skip, step), whole);
            let wide = standing.widest() > room(skip) + NAME_FIT_SLACK_PT;
            let standing = Names { word, wide, ..standing };
            if standing.most_lines() <= 1 || self.names_band(font, names, &standing) <= half {
                return standing;
            }
        }
        // over each other, in lines of five names' room, as many as half the height holds
        let above = half - self.numbers_band(font) + box_.line_height();
        let most = lines_in(&box_, above);
        let mut loose = Names::of(names, (turn, skip, step), |text| {
            fill_name(text, font, LOOSE_NAMES * room(skip), most)
        });
        loose.loose = true;
        loose.word = word;
        loose
    }

    /// How `names` stand down the side of a plot `height` high: the first skip whose lines fit,
    /// each name wrapped to half the chart's width in the lines its room holds.
    pub(super) fn names_down(&mut self, font: &ChartFont, names: &[String], height: f64, axis: Option<&Axis>) -> Names {
        let box_ = font.box_for(names.iter().map(String::as_str));
        let count = names.len().max(1);
        let room = |skip: usize| height / count_f(count.div_ceil(skip));
        let fits = |skip: &usize| box_.line_height() <= room(*skip) + NAME_FIT_SLACK_PT;
        let skip = stated_skip(axis).unwrap_or_else(|| (1..=count).find(fits).unwrap_or(count));
        let most = lines_in(&box_, height / count_f(count) * count_f(skip));
        let long = self.side_name_room();
        Names::of(names, (0.0, skip, height / count_f(count)), |text| {
            fill_name(text, font, long, most)
        })
    }

    /// How wide a line of a name down the side may be.
    pub(super) fn side_name_room(&mut self) -> f64 {
        let mut width = self.frame.width() - self.axis_title_band("l");
        if matches!(self.legend_position(), Some("l" | "r")) && !self.legend_overlays() {
            let legend = self.legend_font();
            width -= self.legend_side_width(&legend);
        }
        width / 2.0 - SIDE_NAME_INSET_PT
    }

    /// The rotation lying bars' numbers state, where it is not level.
    pub(super) fn numbers_turn(&self, axis: Option<&Axis>) -> Option<f64> {
        stated_turn(axis).filter(|turn| *turn != 0.0 && self.horizontal() && !self.is_three_d())
    }

    /// The numbers of a value axis turned by `turn`: all of them, whole.
    pub(super) fn turned_numbers(font: &ChartFont, texts: &[&str], turn: f64) -> Names {
        let texts: Vec<String> = texts.iter().map(|t| (*t).to_owned()).collect();
        Names::of(&texts, (turn, 1, 0.0), |text| {
            vec![NameLine::whole(text.to_owned(), font)]
        })
    }

    /// The band one line of numbers takes beside its axis line, to the frame's edge.
    pub(super) fn numbers_band(&self, font: &ChartFont) -> f64 {
        FRAME_PADDING_PT + font.box_.line_height() + CATEGORY_LABEL_GAP_ASCENT * font.box_.ascent
    }

    /// The band `standing` takes beside its axis line, to the frame's edge.
    pub(super) fn names_band(&self, font: &ChartFont, names: &[String], standing: &Names) -> f64 {
        let box_ = font.box_for(names.iter().map(String::as_str));
        if standing.turn != 0.0 {
            let (sin, cos) = across(standing.turn);
            let gap = turned_gap(&box_, standing.turn) - box_.line_height() / 2.0 * cos;
            return FRAME_PADDING_PT + box_.line_height() * cos + standing.widest() * sin + gap;
        }
        self.level_band(font, names, standing.most_lines())
    }

    /// The band `lines` lines of level names take.
    pub(super) fn level_band(&self, font: &ChartFont, names: &[String], lines: usize) -> f64 {
        let box_ = font.box_for(names.iter().map(String::as_str));
        let extra = count_f(lines - 1);
        FRAME_PADDING_PT + box_.line_height() + box_.pitch() * extra + CATEGORY_LABEL_GAP_ASCENT * box_.ascent
    }

    /// The plot's edges moved in where the first or the last name, shown or not, would pass the
    /// bounds (`bounds`: how far left and right a name may reach beside a plot between `edges`).
    pub(super) fn names_reach(
        &self,
        standing: &Names,
        names: usize,
        font: &ChartFont,
        (edges, bounds): Spans,
    ) -> (f64, f64) {
        let half = if self.points_on_ticks() {
            0.0
        } else {
            self.name_step(names, bounds.1 - bounds.0 + NAME_REACH_PT) / 2.0
        };
        let (first, last) = standing.ends;
        let (left, right) = if self.categories_reversed() {
            (last, first)
        } else {
            (first, last)
        };
        let (_, cos) = across(standing.turn);
        let line = font.box_.line_height() * cos;
        let (before, after) = match standing.turn {
            t if t < 0.0 => (left * cos, line),
            t if t > 0.0 => (line, right * cos),
            _ => (left / 2.0, right / 2.0),
        };
        (
            py_max(edges.0, bounds.0 + before - half),
            py_min(edges.1, bounds.1 - after + half),
        )
    }

    /// How the first pair's names stand across `rect`: as the frame chose, or (a scene's, which is
    /// narrower than its frame) for this width.
    pub(super) fn standing_names(&mut self, font: &ChartFont, names: &[String], width: f64) -> Names {
        match self.names.take().filter(|_| !self.is_three_d()) {
            Some(standing) => standing,
            None => self.names_along(font, names, width, self.category_axis()),
        }
    }

    /// Where the names along the category axis stand: beside its line, on the side of the lower
    /// values, unless they are asked at an end (chart-negative-2026-12-28).
    pub(super) fn names_stand(&self, scale: Scale) -> NamesStand {
        let axis = self.category_axis();
        let (low, high) = ((scale.minimum, false), (scale.maximum, true));
        let inside = |at: f64| (py_min(py_max(at, scale.minimum), scale.maximum), false);
        let position = axis.and_then(|a| a.tick_label_position.as_deref());
        let (at, upward) = match (position, axis.map_or(Crossing::Zero, Axis::crossing)) {
            (Some("low"), _) => low,
            (Some("high"), _) | (_, Crossing::Maximum) => high,
            (_, Crossing::Minimum) => low,
            // (so Office does where a reversed axis is crossed at its end, or past it)
            (_, Crossing::At(at)) if scale.reversed && at >= scale.maximum => low,
            (_, Crossing::At(at)) => inside(at),
            (_, Crossing::Zero) => inside(0.0),
        };
        let span = scale.maximum - scale.minimum;
        let further = if upward { scale.maximum - at } else { at - scale.minimum };
        NamesStand {
            at,
            forward: upward != scale.reversed,
            inside: if span > 0.0 { further / span } else { 0.0 },
        }
    }

    /// Whether the names stand over the plot, or over the axis line in it, rather than under.
    pub(super) fn names_over(&self, scale: Scale) -> bool {
        !self.horizontal()
            && !self.is_three_d()
            && labels_shown(self.category_axis())
            && self.names_stand(scale).forward
    }

    /// Names that are not turned, drawn along `run`.
    fn level_names(&mut self, rect: Rect, count: usize, standing: &Names, run: &NameRun<'_>, band: f64) {
        let font = run.font;
        let box_ = font.box_;
        let axis_y = if run.over {
            // the first line's place in the band over the plot, as if a line stood over it
            run.axis_y - band + FRAME_PADDING_PT - self.label_drop(font)
        } else {
            run.axis_y
        };
        let baseline = axis_y + box_.ascent + self.label_drop(font);
        let step = self.name_step(count, rect.width());
        let own = !self.points_on_ticks() && !standing.loose;
        for name in &standing.shown {
            self.nth_label(name.index);
            let middle = self.name_place(name.index, count);
            // (over the line a name of fewer lines ends where the others do)
            let above = if run.over {
                standing.most_lines() - name.lines.len()
            } else {
                0
            };
            for (index, line) in (above..).zip(&name.lines) {
                let (left, width) = if own {
                    let room = count_f(standing.skip);
                    (rect.left + (middle - room / 2.0) * step, room * step)
                } else {
                    let span = line.width + box_.size;
                    (rect.left + middle * step - span / 2.0, span)
                };
                let body = self.label_body(&line.text, font, "ctr", None);
                self.text(body, left, width, baseline + count_f(index) * box_.pitch(), &box_);
            }
        }
    }

    /// The names of `count` categories across `rect`, drawn.
    pub(super) fn draw_names(&mut self, rect: Rect, names: &[String], standing: &Names, run: &NameRun<'_>) {
        if standing.turn == 0.0 {
            let band = self.names_band(run.font, names, standing);
            self.level_names(rect, names.len(), standing, run, band);
            return;
        }
        let step = self.name_step(names.len(), rect.width());
        for name in &standing.shown {
            self.nth_label(name.index);
            let middle = rect.left + self.name_place(name.index, names.len()) * step;
            self.turned_name(name, middle, standing.turn, run);
        }
    }

    /// One turned name: the middle of its end (or its start) stands off the axis at `x`, its
    /// lines centred on each other, an ellipsis past the end.
    pub(super) fn turned_name(&mut self, name: &Name, x: f64, turn: f64, run: &NameRun<'_>) {
        let box_ = run.font.box_for(name.lines.iter().map(|l| l.text.as_str()));
        let gap = turned_gap(&box_, turn);
        let y = if run.over { run.axis_y - gap } else { run.axis_y + gap };
        let ends = (turn < 0.0) != run.over;
        let (sin, cos) = turn.to_radians().sin_cos();
        let height = box_.line_height() * 1.5;
        let middle = self.first_baseline(&box_) - (box_.ascent - box_.descent) / 2.0 - height / 2.0;
        let widest = name.width();
        for (index, line) in name.lines.iter().enumerate() {
            let width = run.font.width(&line.text);
            let aside = (widest - line.width) / 2.0;
            let along = if ends {
                line.width - width / 2.0 + aside
            } else {
                -width / 2.0 - aside
            };
            let down = middle - (count_f(index) - count_f(name.lines.len() - 1) / 2.0) * box_.pitch();
            let centre_x = x - (along * cos - down * sin);
            let centre_y = y - (along * sin + down * cos);
            let body = self.label_body(&line.text, run.font, if ends { "r" } else { "l" }, None);
            self.note_text();
            self.elements.push(Element::Shape(Box::new(Shape {
                transform: Transform {
                    rotation: turn,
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
                text: Some(body),
                ..Shape::default()
            })));
        }
    }

    /// A name of several lines down the side, its block ending off the axis at `edge` (or, `right`
    /// of it, starting there), its lines centred on each other and the block on `y`.
    pub(super) fn wrapped_name(&mut self, name: &Name, y: f64, (edge, right): (f64, bool), font: &ChartFont) {
        let box_ = font.box_;
        let widest = name.width();
        let gap = box_.descent + VALUE_LABEL_GAP_EM * box_.size;
        let left = if right { edge + gap } else { edge - gap - widest };
        let first = y + box_.ink_centre() - count_f(name.lines.len() - 1) / 2.0 * box_.pitch();
        for (index, line) in name.lines.iter().enumerate() {
            let baseline = first + count_f(index) * box_.pitch();
            let (left, width, align) = if line.cut {
                (left + (widest - line.width) / 2.0, font.width(&line.text), "l")
            } else {
                (left, widest, "ctr")
            };
            let body = self.label_body(&line.text, font, align, None);
            self.text(body, left, width, baseline, &box_);
        }
    }
}
