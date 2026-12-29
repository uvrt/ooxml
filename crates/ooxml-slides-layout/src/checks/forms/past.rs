//! Owns: a text that begins on a filled panel and runs past it ([`Forms::past`]), over what the
//! panel itself stands on.
//!
//! Told from two points past ([`PAST`]), to the baseline, so that hanging letters never count. Not
//! told: a text with a fill or an outline of its own (a badge on a border), one that begins outside,
//! one that ends on another form, a panel as large as the slide or too much like what is behind it to
//! be seen ([`PALE`]), and what runs off the slide.
//!
//! One that ends on the next card is told where the two stand apart and it is set as its own card's
//! text ([`its_own`]): a label over the panels of a matrix begins at its mark, or they touch.
//!
//! Must not: say again what [`Forms::through`] tells (the caller keeps each pair once).

use super::{around, holds, length, lines_of, meets, nearest, pieces, Forms, LINE_SEEN};
use crate::checks::CROSSING;
use crate::items::{Item, ItemKind};
use crate::resolve::geometry::Point;
use ooxml_drawingml::layout::{Anchor, LineContent};

/// How far past its panel a text is told, EMU: two points.
const PAST: f64 = 2.0 * CROSSING;
/// The least contrast (WCAG's ratio) a panel's fill has with what is behind it to be told: a card of
/// #FAFAFA on white has 1.044, one of #FCFCFC 1.026.
const PALE: f64 = 1.03;
/// How much longer one side of a panel is than the other, from the middle of a text set about its own.
const MIDDLE: f64 = 1.25;
/// The part of the slide's width and height a panel takes that is the slide's own ground.
pub(super) const GROUND: f64 = 0.9;

/// Whether a text whose first line runs from `a` to `b` is set as the own text of the panel `rings`:
/// it begins (at `start`) in the half it is set from, or about the middle where it is centred.
fn its_own(rings: &[Vec<Point>], start: Point, (a, b): (Point, Point), anchor: Anchor) -> bool {
    let (first, last) = if anchor == Anchor::End { (b, a) } else { (a, b) };
    let (mut behind, mut ahead) = (0.0_f64, 0.0_f64);
    for p in rings.iter().flatten() {
        let on = (p.0 - start.0) * (last.0 - first.0) + (p.1 - start.1) * (last.1 - first.1);
        (behind, ahead) = (behind.max(-on), ahead.max(on));
    }
    if anchor == Anchor::Middle {
        behind.max(ahead) <= MIDDLE * behind.min(ahead)
    } else {
        behind <= ahead
    }
}

impl Forms<'_> {
    /// The frontmost shape behind `before` that is filled at `p`, but for `but`.
    fn ground(&self, before: &Item, but: Option<usize>, p: Point) -> Option<usize> {
        let filled = |(at, item): &(usize, &Item)| {
            item.order < before.order
                && Some(*at) != but
                && item.opaque
                && meets(item.bounds, (p.0, p.1, p.0, p.1), 0.0)
                && (item.kind != ItemKind::Shape || self.form(*at).is_some_and(|f| holds(&f.rings, p)))
        };
        self.items.iter().enumerate().rev().find(filled).map(|(at, _)| at)
    }

    /// Whether what holds `far`, where the text `item` ends, stands on `base` as the panel at `at`
    /// does, [`PAST`] or more from it.
    fn on_next_card(&self, item: &Item, at: usize, base: Option<usize>, far: Point) -> bool {
        let below = |item: &Item| self.ground(item, Some(at), far);
        // (the card itself, not a badge or a picture on it)
        let mut card = below(item);
        while let Some(under) = card
            .and_then(|c| below(self.items.get(c)?))
            .filter(|u| Some(*u) != base)
        {
            card = Some(under);
        }
        let Some(next) = card.filter(|c| self.items.get(*c).and_then(below) == base) else {
            return false;
        };
        let Some((own, next)) = self.form(at).zip(self.form(next)) else {
            return false;
        };
        let gap = |of: &[Vec<Point>], to: &[Vec<Point>]| {
            let each = of.iter().flatten();
            let each = each.flat_map(|p| pieces(to).map(|(a, b)| length(nearest(*p, a, b), *p)));
            each.fold(f64::INFINITY, f64::min)
        };
        gap(&own.rings, &next.rings).min(gap(&next.rings, &own.rings)) >= PAST
    }

    /// The panel the text at `text` among the items begins on and runs past, and how far, EMU; the
    /// slide is `size`.
    pub fn past(&self, text: usize, size: (f64, f64)) -> Option<(usize, f64)> {
        let item = self.items.get(text)?;
        if item.kind != ItemKind::Shape || !item.text || item.opaque || item.outlined {
            return None;
        }
        let (fit, placement) = self.fit_of(item)?;
        let lines = lines_of(fit, &placement, 0.0, true);
        let &[a, b, c, d] = lines.first()?;
        // where its first line is set: its start, middle or end
        let mut laid = fit.layout.columns.iter().flat_map(|column| &column.lines);
        let anchor = laid.find_map(|l| matches!(l.content, LineContent::Text { .. }).then_some(l.anchor))?;
        let share = match anchor {
            Anchor::Start => 0.01,
            Anchor::Middle => 0.5,
            Anchor::End => 0.99,
        };
        let start = super::along(super::along(a, b, share), super::along(d, c, share), 0.5);
        let at = self.ground(item, None, start)?;
        let panel = self.items.get(at).filter(|p| p.kind == ItemKind::Shape)?;
        let (left, top, right, bottom) = panel.bounds;
        if right - left >= GROUND * size.0 && bottom - top >= GROUND * size.1 {
            return None;
        }
        let form = self.form(at)?;
        let outside = |p: &Point| {
            let edge = pieces(&form.rings).map(|(a, b)| length(nearest(*p, a, b), *p));
            (!holds(&form.rings, *p)).then(|| edge.fold(f64::INFINITY, f64::min))
        };
        let (far, past) = lines
            .iter()
            .flatten()
            .filter_map(|p| Some((*p, outside(p)?)))
            .max_by(|x, y| x.1.total_cmp(&y.1))?;
        let on_slide = meets(around([far].iter()), (0.0, 0.0, size.0, size.1), 0.0);
        let seen = self.stands_out(form.fill.as_deref(), PALE, panel, start)
            || (!form.strokes.is_empty() && self.stands_out(Some(&form.ink), LINE_SEEN, panel, start));
        if past < PAST || !past.is_finite() || !on_slide || !seen {
            return None;
        }
        let base = self.ground(panel, None, start);
        let over_the_same = self.ground(item, Some(at), far) == base;
        let on_next = || self.on_next_card(item, at, base, far) && its_own(&form.rings, start, (a, b), anchor);
        (over_the_same || on_next()).then_some((at, past))
    }
}
