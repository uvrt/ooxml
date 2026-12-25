//! Owns: what an SVG's `stroke-dasharray`, `stroke-dashoffset` and `pathLength` leave of an
//! outline: all of it, nothing, one line of it -- on a circle or an ellipse an arc, which its
//! value can be read from and changed --, or dashes, in the lengths PowerPoint takes and from
//! where the slide's shape begins.
//!
//! Must not: paint the outline, or place the shape.

use super::affine::Affine;
use super::Form;
use crate::freeform::{Freeform, Point, Step};
use crate::shape_props::{Dash, PRESET_DASHES};

/// The straight pieces a curve is measured in.
const PIECES: u32 = 32;
/// How far from a preset's own each length of a pattern may be for the preset to be taken.
const NEAR: f64 = 0.1;
/// The most dashes a pattern has.
const MOST: usize = 64;
/// The longest line or gap a slide has, times the width.
const LONGEST: f64 = 21_000.0;
/// A length this small (a share of the outline's) is none.
const NOTHING: f64 = 1e-4;

/// A path as the places along it, each with how far along it lies.
pub(super) struct Walk {
    places: Vec<(Point, f64)>,
    length: f64,
    /// It is a circle or an ellipse, which a slide's begins elsewhere, and whose ends meet.
    oval: bool,
}

/// What dashes leave of an outline.
#[derive(Debug, PartialEq)]
pub(super) enum Left {
    All,
    Nothing,
    /// One line, from and to this far along it.
    One(f64, f64),
    /// Several, by [`Dashes`].
    Several,
}

/// Lines and gaps in turn, and how far into them an outline begins, in its own units.
pub(super) struct Dashes {
    lengths: Vec<f64>,
    offset: f64,
}

impl Walk {
    pub(super) fn of(path: &Freeform, oval: bool) -> Walk {
        let mut places: Vec<(Point, f64)> = Vec::new();
        let (mut at, mut start, mut length) = ((0.0, 0.0), (0.0, 0.0), 0.0);
        for step in path.steps() {
            let (first, second, end) = match *step {
                Step::Move(p) => {
                    (at, start) = (p, p);
                    places.push((p, length));
                    continue;
                }
                Step::Quad(c, p) => {
                    let third = |q: Point| (q.0 + (c.0 - q.0) / 1.5, q.1 + (c.1 - q.1) / 1.5);
                    (third(at), third(p), p)
                }
                Step::Cubic(c, d, p) => (c, d, p),
                Step::Line(p) => (at, p, p),
                Step::Close => (at, start, start),
            };
            let pieces = match step {
                Step::Line(_) | Step::Close => 1,
                _ => PIECES,
            };
            for piece in 1..=pieces {
                let t = f64::from(piece) / f64::from(pieces);
                let s = 1.0 - t;
                let share = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
                let point = |a: f64, b: f64, c: f64, d: f64| share[0] * a + share[1] * b + share[2] * c + share[3] * d;
                let next = (
                    point(at.0, first.0, second.0, end.0),
                    point(at.1, first.1, second.1, end.1),
                );
                let last = places.last().map_or(next, |(p, _)| *p);
                length += (next.0 - last.0).hypot(next.1 - last.1);
                places.push((next, length));
            }
            at = end;
        }
        Walk { places, length, oval }
    }

    /// The place `along` it.
    fn at(&self, along: f64) -> Option<Point> {
        let after = self.places.partition_point(|(_, l)| *l < along);
        let (q, to) = *self.places.get(after).or(self.places.last())?;
        let (p, from) = *self.places.get(after.saturating_sub(1))?;
        let share = if to > from { (along - from) / (to - from) } else { 1.0 };
        Some((p.0 + (q.0 - p.0) * share, p.1 + (q.1 - p.1) * share))
    }

    /// How far along it lies nearest `to`, once `matrix` has placed it.
    fn nearest(&self, to: Point, matrix: &Affine) -> f64 {
        let far = |p: Point| {
            let p = matrix.at(p);
            (p.0 - to.0).hypot(p.1 - to.1)
        };
        let nearest = self.places.iter().min_by(|a, b| far(a.0).total_cmp(&far(b.0)));
        nearest.map_or(0.0, |(_, along)| *along)
    }

    /// The part of it `from` one place `to` another as `matrix` places it, past its end again
    /// from its start.
    pub(super) fn part(&self, from: f64, to: f64, matrix: &Affine) -> Vec<Point> {
        let round = |along: f64| {
            if along > self.length {
                along - self.length
            } else {
                along
            }
        };
        let ends = [from, to].into_iter().filter_map(|along| self.at(round(along)));
        let turns = [0.0, self.length].into_iter().flat_map(|turn| {
            let within = move |(_, along): &&(Point, f64)| (from..=to).contains(&(along + turn));
            self.places.iter().filter(within).map(|(p, _)| *p)
        });
        ends.chain(turns).map(|p| matrix.at(p)).collect()
    }
}

impl Dashes {
    /// Those `array` and `offset` say of an outline that is `walk`; `stated`: how long the SVG
    /// says it is (`pathLength`). `None` for none, or finer ones than an outline `width` wide
    /// shows.
    pub(super) fn of((array, offset): (&[f64], f64), stated: Option<f64>, walk: &Walk, width: f64) -> Option<Dashes> {
        let sum: f64 = array.iter().sum();
        let valid = array.iter().all(|v| *v >= 0.0) && sum > 0.0 && array.len() <= MOST;
        if !valid || walk.length <= 0.0 {
            return None;
        }
        let unit = stated.filter(|l| *l > 0.0).map_or(1.0, |l| walk.length / l);
        let twice = if array.len() % 2 == 1 { 2 } else { 1 };
        let lengths: Vec<f64> = (0..twice).flat_map(|_| array.iter().map(|v| v * unit)).collect();
        let offset = offset * unit;
        let finite = lengths.iter().sum::<f64>().is_finite() && offset.is_finite();
        let dashes = Dashes { lengths, offset };
        (finite && dashes.period() > 0.01 * width).then_some(dashes)
    }

    fn period(&self) -> f64 {
        self.lengths.iter().sum()
    }

    /// The pattern from `at` on, each length with whether it is a line, once round.
    fn from(&self, at: f64) -> Vec<(f64, bool)> {
        let mut into = at.rem_euclid(self.period());
        let each = self.each();
        let mut first = 0;
        for (length, _) in &each {
            if into < *length {
                break;
            }
            into -= length;
            first += 1;
        }
        let first = first % each.len();
        let mut out: Vec<(f64, bool)> = each.iter().cycle().skip(first).take(each.len()).copied().collect();
        if let Some((length, line)) = out.first_mut() {
            *length -= into;
            let rest = (into, *line);
            out.push(rest);
        }
        out.retain(|(length, _)| *length > 1e-9 * self.period());
        out
    }

    /// What they leave of `walk`; `capped`: its ends are not flat.
    pub(super) fn left(&self, walk: &Walk, capped: bool) -> Left {
        let whole = walk.length;
        let sum = |first: usize| self.lengths.iter().skip(first).step_by(2).sum::<f64>();
        if sum(1) <= 0.0 {
            return Left::All;
        }
        // (a round or square end draws a line of no length)
        if sum(0) <= 0.0 {
            return if capped { Left::Several } else { Left::Nothing };
        }
        if self.period() < NOTHING * whole {
            return Left::Several;
        }
        let mut lines: Vec<(f64, f64)> = Vec::new();
        let mut at = 0.0;
        for (length, line) in self.from(self.offset).into_iter().cycle() {
            if at >= whole * (1.0 - NOTHING) || lines.len() > 2 {
                break;
            }
            if line {
                let end = (at + length).min(whole);
                match lines.last_mut() {
                    Some(last) if at - last.1 < NOTHING * whole => last.1 = end,
                    _ => lines.push((at, end)),
                }
            }
            at += length;
        }
        lines.retain(|(from, to)| to - from > NOTHING * whole);
        match *lines.as_slice() {
            [] if capped => Left::Several,
            [] => Left::Nothing,
            [(from, to)] if to - from >= whole * (1.0 - NOTHING) => Left::All,
            [(from, to)] => Left::One(from, to),
            [(first, end), (from, to)] if walk.oval && first <= NOTHING * whole && to >= whole * (1.0 - NOTHING) => {
                Left::One(from, whole + end)
            }
            _ => Left::Several,
        }
    }

    /// They as a slide's outline `width` wide has them on `form`, which `matrix` made of `walk`,
    /// and whether they begin where the SVG's do. PowerPoint draws a line with round ends as
    /// long as it is stated, its ends in it, where SVG adds them (measured:
    /// powerpoint/observations/svg-paint.json); one can begin within a gap, but not with ends
    /// that are not flat: a line of no length would show its ends.
    pub(super) fn made(
        &self,
        (walk, matrix, form): (&Walk, &Affine, &Form),
        width: f64,
        cap: Option<&str>,
    ) -> (Dash, bool) {
        let (begin, back) = begins(walk, matrix, form);
        if let Some(once) = self.once(walk).filter(|_| begin > 0.0 || back) {
            return once.made((walk, matrix, form), width, cap);
        }
        let mut begun = true;
        let pattern = if cap.is_some() {
            let (first, off) = self.line_near(begin + self.offset);
            begun = off < 1e-3 && !back;
            let each = self.each();
            let from = each.iter().cycle().skip(first);
            from.take(each.len()).copied().collect()
        } else if back {
            // the last gap first, which a line of no length goes before
            let turned = self.lengths.iter().rev().copied();
            let lengths = std::iter::once(0.0).chain(turned).chain([0.0]).collect();
            Dashes { lengths, offset: 0.0 }.from(-(begin + self.offset))
        } else {
            self.from(begin + self.offset)
        };
        let mut pairs: Vec<(f64, f64)> = Vec::new();
        for (length, line) in pattern {
            let times = length / width;
            match pairs.last_mut() {
                Some((own, gap)) if line && *gap == 0.0 => *own += times,
                _ if line => pairs.push((times, 0.0)),
                Some((_, gap)) => *gap += times,
                None => pairs.push((0.0, times)),
            }
        }
        if cap == Some("rnd") {
            for (line, gap) in &mut pairs {
                (*line, *gap) = (*line + 1.0, (*gap - 1.0).max(0.0));
            }
        }
        for (line, gap) in &mut pairs {
            (*line, *gap) = (line.min(LONGEST), gap.min(LONGEST));
        }
        // (a preset's lines have flat ends where the outline's are square)
        let preset = preset(&pairs).filter(|_| cap != Some("sq"));
        let dash = preset.map_or(Dash::Lengths(pairs), |p| Dash::Preset(p.to_owned()));
        (dash, begun || self.offset == 0.0)
    }

    /// Each length in turn, with whether it is a line.
    fn each(&self) -> Vec<(f64, bool)> {
        self.lengths.iter().enumerate().map(|(n, l)| (*l, n % 2 == 0)).collect()
    }

    /// Which length is the line that begins nearest `at`, and how far off, in patterns.
    fn line_near(&self, at: f64) -> (usize, f64) {
        let (at, period) = (at.rem_euclid(self.period()), self.period());
        let (mut sum, mut nearest) = (0.0, (0, f64::INFINITY));
        for (n, length) in self.lengths.iter().enumerate() {
            let off = (sum - at).abs() / period;
            let off = off.min(1.0 - off);
            if n % 2 == 0 && off < nearest.1 {
                nearest = (n, off);
            }
            sum += length;
        }
        nearest
    }

    /// The lines and gaps all along `walk`, where the pattern is cut off at its end: one begun
    /// elsewhere on it has the cut there too. `None` where it is not, or for too many.
    fn once(&self, walk: &Walk) -> Option<Dashes> {
        let times = walk.length / self.period();
        #[allow(clippy::cast_precision_loss, reason = "a few lengths")]
        let many = times.ceil() * self.lengths.len() as f64 > 2.0 * MOST as f64;
        if many || (times - times.round()).abs() < 1e-3 {
            return None;
        }
        let mut lengths = Vec::new();
        let (mut at, mut first) = (0.0, 0.0);
        for (length, line) in self.from(self.offset).into_iter().cycle() {
            let length = length.min(walk.length - at);
            if length <= 1e-9 * walk.length {
                break;
            }
            at += length;
            let last_line = lengths.len() % 2 == 1;
            match lengths.last_mut() {
                None if !line => first = length,
                // (the pattern's own cut)
                Some(last) if last_line == line => *last += length,
                _ => lengths.push(length),
            }
        }
        // the gap it begins with comes last
        let last_gap = lengths.len() % 2 == 0;
        match lengths.last_mut() {
            Some(gap) if last_gap => *gap += first,
            _ => lengths.push(first),
        }
        Some(Dashes {
            lengths,
            offset: -first,
        })
    }
}

/// How far along `walk` the slide's `form` begins, and whether it goes the other way round.
fn begins(walk: &Walk, matrix: &Affine, form: &Form) -> (f64, bool) {
    if let (Form::Path(path), true) = (form, walk.oval) {
        let first = path.steps().first().and_then(|s| match s {
            Step::Move(p) => Some(*p),
            _ => None,
        });
        return (first.map_or(0.0, |p| walk.nearest(p, matrix)), false);
    }
    let Form::Preset {
        name,
        frame: [x, y, w, h],
        degrees,
        corner,
        ..
    } = form
    else {
        return (0.0, false);
    };
    #[allow(clippy::cast_precision_loss, reason = "at most 100,000")]
    let down = match (*name, corner) {
        ("ellipse" | "diamond", _) => h / 2.0,
        (_, corner) => corner.unwrap_or(0) as f64 / 100_000.0 * w.min(*h),
    };
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (across, down) = (-w / 2.0, down - h / 2.0);
    let first = (
        x + w / 2.0 + across * cos - down * sin,
        y + h / 2.0 + across * sin + down * cos,
    );
    (walk.nearest(first, matrix), matrix.mirrors())
}

/// The preset whose lines and gaps are `pairs`, each length within [`NEAR`].
fn preset(pairs: &[(f64, f64)]) -> Option<&'static str> {
    let own: Vec<f64> = pairs.iter().flat_map(|(line, gap)| [*line, *gap]).collect();
    let same = |preset: &[f64]| {
        let near = |(a, b): (&f64, &f64)| (a / b - 1.0).abs() <= NEAR;
        own.len().is_multiple_of(preset.len()) && own.iter().zip(preset.iter().cycle()).all(near)
    };
    PRESET_DASHES
        .iter()
        .find(|(_, preset)| same(preset))
        .map(|(name, _)| *name)
}
