//! Owns: a text that begins on a filled panel and runs past it ([`Forms::past`]), over what the
//! panel itself stands on.
//!
//! Told from two points past ([`PAST`]), to the baseline, so that hanging letters never count. Not
//! told: a text with a fill or an outline of its own (a badge on a border), one that begins outside,
//! one that ends on another form (a label over the next panel of a matrix), a panel as large as the
//! slide or too much like what is behind it to be seen, and what runs off the slide.
//!
//! Must not: say again what [`Forms::through`] tells (the caller keeps each pair once).

use super::{around, holds, length, lines_of, meets, nearest, pieces, Forms, LINE_SEEN};
use crate::checks::CROSSING;
use crate::items::{Item, ItemKind};
use crate::resolve::geometry::Point;
use ooxml_drawingml::layout::{Anchor, LineContent};

/// How far past its panel a text is told, EMU: two points.
const PAST: f64 = 2.0 * CROSSING;
/// The part of the slide's width and height a panel takes that is the slide's own ground.
const GROUND: f64 = 0.9;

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
        let seen = self.stands_out(form.fill.as_deref(), LINE_SEEN, panel, start)
            || (!form.strokes.is_empty() && self.stands_out(Some(&form.ink), LINE_SEEN, panel, start));
        let over_the_same = self.ground(item, Some(at), far) == self.ground(panel, None, start);
        (past >= PAST && past.is_finite() && on_slide && seen && over_the_same).then_some((at, past))
    }
}
