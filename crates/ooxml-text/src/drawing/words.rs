//! Owns: a word of several units on a line (of several runs, or held together by a no-break space):
//! what of it is still to come, its kerning included, and the words broken by character.
//!
//! Must not: place a unit on a line (the rule set does).

use super::{is_space, BrokenWord, DrawingLines, Unit};
use crate::script::is_cjk;

impl DrawingLines<'_> {
    /// Whether the word of unit `j` goes on in the unit after it.
    pub(super) fn goes_on(&self, j: usize) -> bool {
        self.units.get(j + 1).is_some_and(|u| u.joined)
    }

    /// What the word starting at unit `j` takes after that unit, px, spaces at its end left out,
    /// and what of its end may hang past the edge.
    pub(super) fn rest_of_word(&self, j: usize) -> (f64, f64) {
        let (mut width, mut spaces) = (0.0, 0.0);
        let mut hang = self.units.get(j).map_or(0.0, |u| u.hang);
        let after = self.units.get(j + 1..).unwrap_or(&[]);
        for (before, unit) in (j..).zip(after.iter().take_while(|u| u.joined)) {
            let taken = self.join(Some(before), before + 1) + unit.width;
            if unit.is_spaces() {
                spaces += taken;
            } else {
                width += spaces + taken;
                (spaces, hang) = (0.0, unit.hang);
            }
        }
        (width, hang)
    }

    /// Keeps the word of unit `j`, about to be broken on the paragraph's `first` line or
    /// another, as it is before its first piece is.
    pub(super) fn note_broken(&mut self, j: usize, first: bool) {
        let Some(word) = self.units.get(j).map(|u| u.word) else {
            return;
        };
        if self.broken.iter().any(|(known, _)| *known == word) {
            return;
        }
        let pieces = || self.units.iter().filter(|u| u.word == word && !u.forced);
        let available = if first { self.given.first } else { self.given.rest };
        let hang = pieces().next_back().map_or(0.0, |u| u.hang);
        let of_word = |i: &usize| self.units.get(*i).is_some_and(|u| u.word == word && !u.forced);
        let joins = (1..self.units.len()).filter(|i| of_word(i) && of_word(&(i - 1)));
        let kerning: f64 = joins.map(|i| self.join(Some(i - 1), i)).sum();
        let over = pieces().map(|u| u.width).sum::<f64>() + kerning - hang - available;
        let inside = |u: &&Unit| !u.forced && (u.joined || !u.text.chars().any(|c| is_space(c) || is_cjk(c)));
        let (before, after) = self.units.split_at(j);
        let start = j - before.iter().rev().take_while(inside).count();
        let end = j + after.iter().take_while(inside).count();
        let whole = self.units.get(start..end).unwrap_or(&[]);
        let found = BrokenWord {
            word: whole.iter().map(|u| u.text.as_str()).collect(),
            over,
            // (a line break is one)
            place: before
                .iter()
                .take(start)
                .map(|u| u.text.chars().count() + usize::from(u.forced))
                .sum(),
        };
        self.broken.push((word, found));
    }

    /// The word a line ends inside, where its next would start at unit `next`.
    pub(super) fn broken_before(&self, next: usize) -> Option<&BrokenWord> {
        let (last, first) = (self.units.get(next.checked_sub(1)?)?, self.units.get(next)?);
        let known = self.broken.iter().find(|(word, _)| *word == first.word);
        known.filter(|_| last.word == first.word).map(|(_, found)| found)
    }
}
