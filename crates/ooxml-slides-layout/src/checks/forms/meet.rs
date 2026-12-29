//! Owns: where two shapes whose boxes overlap meet as they are drawn, for the ones a box says little
//! of: a turned shape, and one whose form leaves its box's corners empty (a chevron, a circle). Two
//! texts meet where the letters of the one behind are under the other's letters or fill
//! ([`Forms::texts_meet`]); a placeholder and a turned shape where what they show does
//! ([`Forms::shown_meet`]); a line and a turned text along the line's length in the letters
//! ([`Forms::in_turned`]).
//!
//! Must not: judge two upright shapes drawn as boxes (the caller's boxes do).

use super::{along, around, holds, length, lines_of, meets, through, Forms, Letters};
use crate::checks::{CROSSING, TOLERANCE};
use crate::items::{Item, ItemKind, Rect};
use crate::resolve::geometry::Point;

/// How far under the baseline letters hang, in ems.
const HANGING: f64 = 0.2;
/// The least part of its box a form fills to be judged as one: a rounded card does.
const BOXY: f64 = 0.93;
/// The side of the squares an area is counted in, EMU (half a point).
const SQUARE: f64 = CROSSING / 2.0;
/// The most squares along a side.
const SQUARES: f64 = 400.0;
/// The same where only how much of its box a form fills is asked.
const FEW: f64 = 40.0;

fn corners_of((left, top, right, bottom): Rect) -> Letters {
    [(left, top), (right, top), (right, bottom), (left, bottom)]
}

/// The area of `on` inside `quad`, EMU², counted in squares; none where it is no wider than a
/// point along either side.
pub(super) fn area_in(quad: &Letters, most: f64, on: &dyn Fn(Point) -> bool) -> f64 {
    let &[a, b, c, d] = quad;
    let (width, height) = (length(a, b), length(a, d));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "400 at most")]
    let count = |side: f64| (side / SQUARE).ceil().clamp(1.0, most) as u32;
    let (across, down) = (count(width), count(height));
    let (wide, high) = (width / f64::from(across), height / f64::from(down));
    let mut found = 0_u32;
    let (mut columns, mut rows) = ((u32::MAX, 0), (u32::MAX, 0));
    for column in 0..across {
        let u = (f64::from(column) + 0.5) / f64::from(across);
        let (top, bottom) = (along(a, b, u), along(d, c, u));
        for row in 0..down {
            if on(along(top, bottom, (f64::from(row) + 0.5) / f64::from(down))) {
                found += 1;
                columns = (columns.0.min(column), columns.1.max(column + 1));
                rows = (rows.0.min(row), rows.1.max(row + 1));
            }
        }
    }
    let extent = |(from, to): (u32, u32), side: f64| f64::from(to.saturating_sub(from)) * side;
    if extent(columns, wide) > CROSSING && extent(rows, high) > CROSSING {
        f64::from(found) * wide * high
    } else {
        0.0
    }
}

fn within(quads: &[Letters], p: Point) -> bool {
    quads.iter().any(|quad| holds(&[quad.to_vec()], p))
}

impl Forms<'_> {
    /// The corners of the frame of `item`, where it is turned by other than quarters.
    fn turned(&self, item: &Item) -> Option<Letters> {
        let corners = self.sheet.placement(&item.path)?.corners()?;
        let &[a, b, c, d] = corners.as_slice() else {
            return None;
        };
        ((b.0 - a.0).abs().min((b.1 - a.1).abs()) > TOLERANCE).then_some([a, b, c, d])
    }

    /// Whether the shape at `at` is drawn, with a form that is not its box.
    fn shaped(&self, at: usize, item: &Item) -> bool {
        let (left, top, right, bottom) = item.bounds;
        let whole = (right - left) * (bottom - top);
        (item.opaque || item.outlined)
            && self.form(at).is_some_and(|form| {
                let quad = corners_of(item.bounds);
                area_in(&quad, FEW, &|p| holds(form.filled(), p)) < BOXY * whole
            })
    }

    /// Each line of the text of `item`, `below` ems under its baseline; a text whose lines are not
    /// known (vertical) is its frame.
    fn lines(&self, item: &Item, below: f64) -> Vec<Letters> {
        let Some((fit, placement)) = self.fit_of(item) else {
            return Vec::new();
        };
        let lines = lines_of(fit, &placement, below, true);
        if !lines.is_empty() {
            return lines;
        }
        let frame = placement.corners();
        match frame.as_deref() {
            Some(&[a, b, c, d]) => vec![[a, b, c, d]],
            _ => Vec::new(),
        }
    }

    /// Of two texts whose boxes overlap by `area`, how much meets as they are drawn; `area` for two
    /// upright ones drawn as boxes, and for upright ones that do meet.
    pub fn texts_meet(&self, first: &Item, second: &Item, area: f64) -> f64 {
        let (rear, front) = if first.order < second.order {
            (first, second)
        } else {
            (second, first)
        };
        let Some((rear_at, front_at)) = self.place(rear).zip(self.place(front)) else {
            return area;
        };
        let turned = self.turned(rear).is_some() || self.turned(front).is_some();
        if !turned && !self.shaped(rear_at, rear) && !self.shaped(front_at, front) {
            return area;
        }
        let over = self.lines(front, HANGING);
        let fill = self.form(front_at).filter(|_| front.opaque);
        let covered = |p: Point| within(&over, p) || fill.is_some_and(|f| holds(&f.rings, p));
        let met: f64 = self
            .lines(rear, HANGING)
            .iter()
            .map(|l| area_in(l, SQUARES, &covered))
            .sum();
        if turned || met == 0.0 {
            met
        } else {
            area
        }
    }

    /// What `item`, turned to `frame`, shows: its fill or what its outline is around, else a text's
    /// lines, else (a picture, a table) its frame.
    fn shown_by(&self, at: usize, item: &Item, frame: Letters) -> Vec<Vec<Point>> {
        if item.kind == ItemKind::Shape && (item.opaque || item.outlined) {
            if let Some(form) = self.form(at) {
                return form.filled().to_vec();
            }
        }
        if item.kind == ItemKind::Shape && item.text {
            return self.lines(item, HANGING).iter().map(|l| l.to_vec()).collect();
        }
        vec![frame.to_vec()]
    }

    /// Of a placeholder and a shape over it whose boxes meet in `common`, how much of what they show
    /// does: the box's area where neither is turned.
    pub fn shown_meet(&self, held: &Item, over: &Item, common: Rect) -> f64 {
        let shown = [held, over].map(|item| {
            let (at, frame) = self.place(item).zip(self.turned(item))?;
            Some(self.shown_by(at, item, frame))
        });
        if shown.iter().all(Option::is_none) {
            return (common.2 - common.0) * (common.3 - common.1);
        }
        // (an upright one is all over `common`, which is of its box, but a bare text only at its letters)
        let bare = shown[0].is_none() && held.kind == ItemKind::Shape && held.text && !held.opaque && !held.outlined;
        let letters = bare
            .then(|| self.lines(held, HANGING))
            .filter(|lines| !lines.is_empty());
        area_in(&corners_of(common), SQUARES, &|p| {
            shown.iter().flatten().all(|paths| holds(paths, p)) && letters.as_ref().is_none_or(|lines| within(lines, p))
        })
    }

    /// How much of the line `line`'s `route` shows in the letters of `text`, where that is turned.
    pub fn in_turned(&self, line: &Item, route: &[Point], text: &Item) -> Option<f64> {
        self.turned(text)?;
        let lines = self.lines(text, 0.0);
        let near = meets(around(route.iter()), around(lines.iter().flatten()), 0.0);
        let seen = |p: Point, _: Point| !self.hidden(line, text, p);
        Some(if near {
            through(&[route.to_vec()], &lines, 0.0, &seen)
        } else {
            0.0
        })
    }
}
