//! Owns: what hides letters further back on the slide ([`Forms::over_letters`]), for the text of a shape
//! ([`Forms::over_texts`]) and of a table's cells ([`super::cells`]) alike.
//!
//! Judged by each line's letters, not by a box: they are hidden under a fill or the pixels of a picture at
//! least half opaque ([`VEIL`]), another table, a chart, a diagram's shapes or other letters. Each square of
//! a line counts for the parts from the back to the first that hides what is behind it wholly: what covers
//! only that hides nothing that was seen.
//!
//! Not told: what an animation brings in or takes away, in front or behind ([`Staged`]), for it is meant; a
//! text that comes in later under a shape that stays is told.
//!
//! Must not: say which pairs are told already (the caller does), or read a picture ([`Opacity`] is handed in).

use super::meet::{Counted, Squares};
use super::template::{is_over, lines, SQUARES, VEIL};
use super::{around, holds, meets, through, Form, Forms, Letters, HIDES, LINE_SEEN, REACH};
use crate::checks::{Overlap, CROSSING};
use crate::items::{shown, Item, ItemKind, Rect};
use crate::opacity::Opacity;
use crate::resolve::geometry::Point;
use crate::resolve::info_of;
use ooxml_slides::timing::staged;

/// What a shape shows beside its fill: the paths around the lines of its text, and around its picture, its
/// rows or each shape of a diagram.
#[derive(Default)]
pub(super) struct Shown {
    pub text: Vec<Vec<Vec<Point>>>,
    pub areas: Vec<Vec<Vec<Point>>>,
}

/// One of the slide's shapes in front of letters, with its place among the items and the box around all it
/// draws.
pub(super) struct Front<'f> {
    at: usize,
    item: &'f Item,
    pub reach: Rect,
}

/// A shape over letters: how, and how much of each text's, by what names the text.
pub(super) struct OverLetters<'f, K> {
    pub detail: Overlap,
    pub shape: &'f Item,
    pub hit: Vec<(K, f64)>,
}

impl<K> OverLetters<'_, K> {
    pub fn amount(&self) -> f64 {
        self.hit.iter().map(|(_, amount)| amount).sum()
    }
}

/// What one of the slide's shapes shows over letters.
pub(super) struct Over<'f> {
    forms: &'f Forms<'f>,
    at: usize,
    item: &'f Item,
    form: Option<&'f Form>,
    /// Whether its fill covers letters, and whether it hides what is behind it.
    veils: bool,
    solid: bool,
    /// Whether the fill is at every point asked about, or at none; `None`: each is looked at.
    whole: Option<bool>,
    shown: &'f Shown,
    /// Whether only its text counts.
    given: bool,
}

impl<'f> Over<'f> {
    /// The same, asked about points of `line` only.
    fn on(self, line: &Letters) -> Over<'f> {
        let whole = self.form.map_or(Some(false), |form| form.all_over(line));
        Over { whole, ..self }
    }

    fn fills(&self, p: Point) -> bool {
        self.whole
            .unwrap_or_else(|| self.form.is_some_and(|form| form.fills(p)))
    }

    /// Whether it is over a letter at `p`.
    pub fn at(&self, p: Point) -> bool {
        self.look(p).0
    }

    /// Whether it is over a letter at `p`, and whether it hides what is behind it there.
    fn look(&self, p: Point) -> (bool, bool) {
        let within = |areas: &[Vec<Vec<Point>>]| areas.iter().any(|rings| holds(rings, p));
        let fills = self.fills(p);
        let text = within(&self.shown.text);
        let drawn = !self.given && (fills && self.veils || within(&self.shown.areas));
        let over = text || drawn && self.forms.opacity(self.at, p) >= VEIL;
        // (a chart leaves its frame's edge empty, and hides there as `covers` says)
        let covers = (over || self.item.kind == ItemKind::Frame)
            && self.item.opaque
            && meets(self.item.bounds, (p.0, p.1, p.0, p.1), 0.0)
            && (self.item.kind != ItemKind::Shape || fills && self.solid);
        (over, covers && self.forms.opacity(self.at, p) >= HIDES)
    }
}

impl<'a> Forms<'a> {
    /// How opaque the picture of the shape at `at` is at `p`; 1 where it has none, or nobody can read it.
    fn opacity(&self, at: usize, p: Point) -> f64 {
        let made = self.opacities.get(at).and_then(|made| {
            made.get_or_init(|| {
                let element = shown(&self.slide.elements, &self.items.get(at)?.path)?;
                self.fitting.pictures?.opacity(self.fitting, self.sheet, element)
            })
            .as_ref()
        });
        made.map_or(1.0, |opacity: &Opacity| opacity(p))
    }

    /// Whether the shape `item`, at `at` among them, hides what is behind it at `p`, its picture where that
    /// is opaque.
    pub(super) fn hides(&self, at: usize, item: &Item, p: Point) -> bool {
        self.covers(at, item, p) && self.opacity(at, p) >= HIDES
    }

    /// What the shape `item`, at `at` among them, shows; only its text where the template itself puts it
    /// there (`given`).
    pub(super) fn over(&'a self, at: usize, item: &'a Item, given: bool) -> Option<Over<'a>> {
        let shown = self.shown.get(at)?.get_or_init(|| self.shows(item));
        let form = self.form(at);
        Some(Over {
            forms: self,
            at,
            item,
            form,
            veils: form.is_some_and(|form| is_over(form.fill.as_deref())),
            solid: form.is_some_and(Form::is_solid),
            whole: None,
            shown,
            given,
        })
    }

    /// Whether an animation brings the member at `path`, or a group it is in, onto the slide or takes it off
    /// (`both`), or takes it off.
    fn is_staged(&self, path: &[usize], both: bool) -> bool {
        let staged = self.staged.get_or_init(|| {
            let part = self.fitting.parts.slide.unwrap_or_default();
            let tree = self.fitting.deck.package().tree(part).ok().flatten();
            tree.map(|tree| staged(tree.root())).unwrap_or_default()
        });
        !staged.is_empty()
            && (1..=path.len()).any(|depth| {
                let id = path
                    .get(..depth)
                    .and_then(|path| info_of(self.sheet.node(path)?)?.id.as_deref());
                id.is_some_and(|id| staged.leaves(id) || both && staged.enters(id))
            })
    }

    /// The shapes in front of `behind` that reach into `place` and hide or cross what is there, back to
    /// front; none of a text an animation takes away.
    pub(super) fn in_front(&self, behind: &Item, place: Rect) -> Vec<Front<'_>> {
        let near = self.near(place, |item| {
            item.order > behind.order && (behind.has_cells() || item.opaque || item.text)
        });
        if near.is_empty() || self.is_staged(&behind.path, false) {
            return Vec::new();
        }
        let meant = |item: &Item| self.is_staged(&item.path, true);
        let front = near.into_iter().filter(|(_, item, _)| !meant(item));
        let front = front.map(|(at, item, _)| Front {
            at,
            item,
            reach: self.reach(at, item),
        });
        front.collect()
    }

    /// The box around all that the shape `item`, at `at` among them, draws.
    fn reach(&self, at: usize, item: &Item) -> Rect {
        let form = self.form(at).map(|form| form.around);
        let rects = [Some(item.bounds), item.ink, form];
        let corners: Vec<Point> = rects.iter().flatten().flat_map(|r| [(r.0, r.1), (r.2, r.3)]).collect();
        around(corners.iter())
    }

    /// Which of `front`, back to front, lie over the letters of `texts`, each once; where `outlines`, one
    /// that hides none by its outline or line through them.
    pub(super) fn over_letters<'f, K: Copy>(
        &'f self,
        front: &[Front<'f>],
        texts: &[(K, Vec<Letters>)],
        outlines: bool,
    ) -> Vec<OverLetters<'f, K>>
    where
        'a: 'f,
    {
        let mut hidden = vec![vec![0.0; texts.len()]; front.len()];
        for (text, (_, lines)) in texts.iter().enumerate() {
            for line in lines {
                let place = around(line.iter());
                let near = front
                    .iter()
                    .zip(&mut hidden)
                    .filter(|(front, _)| meets(place, front.reach, 0.0));
                let near = near.filter_map(|(front, hidden)| {
                    let over = self.over(front.at, front.item, false)?.on(line);
                    Some((over, hidden, Counted::default()))
                });
                let mut near: Vec<_> = near.collect();
                if near.is_empty() {
                    continue;
                }
                let squares = Squares::of(line, SQUARES);
                for (column, row, p) in squares.each() {
                    for (over, _, counted) in &mut near {
                        let (over, hides) = over.look(p);
                        if over {
                            counted.add(column, row);
                        }
                        if hides {
                            break;
                        }
                    }
                }
                for (_, hidden, counted) in near {
                    if let Some(hidden) = hidden.get_mut(text) {
                        *hidden += counted.area(&squares);
                    }
                }
            }
        }
        let mut out = Vec::new();
        for (n, (Front { at, item, reach }, hidden)) in front.iter().zip(hidden).enumerate() {
            let told = |detail: Overlap, least: f64, amounts: Vec<f64>| {
                let hit = texts.iter().zip(amounts).filter(|(_, amount)| *amount > least);
                let hit: Vec<(K, f64)> = hit.map(|((text, _), amount)| (*text, amount)).collect();
                let shape: &'f Item = item;
                (!hit.is_empty()).then_some(OverLetters { detail, shape, hit })
            };
            let outline = || {
                let form = self.form(*at).filter(|form| outlines && !form.strokes.is_empty())?;
                let grown = (form.width / 2.0 - CROSSING).max(0.0);
                let seen = |p: Point| !front.iter().take(n).any(|front| self.hides(front.at, front.item, p));
                let shows = |p: Point, on: Point| seen(on) && self.stands_out(Some(&form.ink), LINE_SEEN, item, p);
                let length = |lines: &Vec<Letters>| {
                    let near = lines.iter().filter(|line| meets(around(line.iter()), *reach, 0.0));
                    near.map(|line| through(&form.strokes, &[*line], grown, &shows)).sum()
                };
                told(
                    Overlap::Line,
                    CROSSING,
                    texts.iter().map(|(_, lines)| length(lines)).collect(),
                )
            };
            out.extend(told(Overlap::Text, 0.0, hidden).or_else(outline));
        }
        out
    }

    /// The shapes over the letters of a shape further back: the one in front, the one behind, and the area
    /// hidden.
    pub fn over_texts(&self) -> Vec<(&Item, &Item, f64)> {
        let mut out = Vec::new();
        for text in self.items.iter().filter(|i| i.kind == ItemKind::Shape && i.text) {
            let place = text.ink.unwrap_or(text.bounds);
            let after = |item: &Item| item.order > text.order && (item.opaque || item.text);
            if !self
                .items
                .iter()
                .any(|item| after(item) && meets(item.bounds, place, REACH))
            {
                continue;
            }
            let Some((fit, placement)) = self.fit_of(text) else {
                continue;
            };
            let letters: Vec<Letters> = lines(fit, &placement, self.fitting).iter().map(|l| l.letters).collect();
            let front = self.in_front(text, around(letters.iter().flatten()));
            let over = self.over_letters(&front, &[((), letters)], false);
            out.extend(over.into_iter().map(|over| (over.shape, text, over.amount())));
        }
        out
    }
}
