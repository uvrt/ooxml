//! Owns: which old character's format each character of a new text takes where it is written over
//! a text of several formats ([`carried`]): line by line, by words
//! (`ooxml_base::difflib::words`, by script).
//! - A word that stays keeps its format, a new one takes that of the words it replaces. A line in
//!   one format stays in it whole.
//! - Where those words had several formats, or less than half of the line stays, a format ends
//!   where it did: at its separator ([`SEPARATORS`]: a colon, a dash, a bracket). So does a label
//!   made longer. Marked words that come again are marked again.
//! - Else each of as many words takes the format of the one in its place, or all are plain
//!   (`look::plain`). Both are guesses: [`Carried::guessed`] says of which old words.
//!
//! A format ends inside a word only where it did in a word that stays in part (the figure of
//! `CO₂`).
//!
//! Must not: read or write a paragraph, or word a reply.

use super::LINE_BREAK;
use ooxml_base::difflib::words::{by_words, tokens, whole_words, Tokenizer};
use ooxml_base::difflib::{coarse, opcodes, Opcode, Tag};
use ooxml_base::pystr::py_space;
use std::ops::Range;

/// What a format ends at, by kind: one of a kind stands for another.
const SEPARATORS: &str = ":： –—-―− ,，、 .。 ;； |｜ ·•・∙ ([（［{【「 )]）］}】」 ?？ !！ /／ →⇒> =＝";
const OPENS: usize = 7;
const CLOSES: usize = 8;
/// The kinds that separate only between white space (`a – b`, not `0–3`).
const APART: [usize; 2] = [1, 11];
/// The kinds that separate only before white space (`a: b`, not `10:30`).
const FOLLOWED: [usize; 4] = [0, 2, 3, 4];
/// Those of the scripts written without spaces, which no white space goes with.
const WIDE: &str = "：，、。；｜・（［【「）］】」？！";

fn kind_of(ch: char) -> Option<usize> {
    SEPARATORS.split(' ').position(|kind| kind.contains(ch))
}

/// How many words a label may have in place of one of `words`.
fn longest_label(words: usize) -> usize {
    2 * words + 4
}

/// The old text: its characters, the number of each one's look, and one in the plain look.
pub(super) struct Old<'a> {
    pub chars: &'a [char],
    pub looks: &'a [usize],
    pub plain: usize,
}

/// The old character a new one is, or (`kept` not) is only formatted like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Origin {
    pub at: usize,
    pub kept: bool,
}

/// A text written over another.
pub(super) struct Carried {
    /// Each new character's origin; a line break has one only where it stays.
    pub origins: Vec<Option<Origin>>,
    /// The old words whose format only a guess placed, or nothing did.
    pub guessed: Vec<Range<usize>>,
}

/// An old line: its stretches in one look, white space between them left out, and whether half of
/// its words or more stay, and so tell what the new ones replace.
struct Line {
    parts: Vec<Range<usize>>,
    stays: bool,
}

/// `new` written over `old`, line over line in their order, the lines that stay first
/// (`difflib`'s opcodes); one more is like the last.
pub(super) fn carried(old: &Old<'_>, new: &[char]) -> Carried {
    let (was, now) = (lines(old.chars), lines(new));
    let mut carry = Carry {
        old,
        new,
        origins: vec![None; new.len()],
        guessed: Vec::new(),
    };
    let texts = |all: &[char], lines: &[Range<usize>]| -> Vec<String> {
        lines.iter().map(|line| cut(all, line).iter().collect()).collect()
    };
    let mut before = None;
    for op in opcodes(&texts(old.chars, &was), &texts(new, &now)) {
        for (k, to) in now.get(op.j1..op.j2).unwrap_or_default().iter().enumerate() {
            let at = (op.i1 + k).min(op.i2.saturating_sub(1));
            let from = was.get(at).cloned().unwrap_or_default();
            if at > 0 && before == Some(at - 1) {
                // (the break between the same two lines)
                carry.give(to.start - 1..to.start, from.start - 1, true);
            }
            carry.line(from, to.clone());
            before = Some(at);
        }
    }
    Carried {
        origins: carry.origins,
        guessed: carry.guessed,
    }
}

fn cut<'t>(text: &'t [char], at: &Range<usize>) -> &'t [char] {
    text.get(at.clone()).unwrap_or_default()
}

fn letters(text: &[char]) -> usize {
    text.iter().filter(|c| c.is_alphanumeric()).count()
}

fn lines(text: &[char]) -> Vec<Range<usize>> {
    let breaks = text.iter().enumerate().filter(|(_, c)| **c == LINE_BREAK);
    let ends = breaks.map(|(at, _)| at).chain([text.len()]);
    let mut start = 0;
    ends.map(|end| std::mem::replace(&mut start, end + 1)..end).collect()
}

struct Carry<'a> {
    old: &'a Old<'a>,
    new: &'a [char],
    origins: Vec<Option<Origin>>,
    guessed: Vec<Range<usize>>,
}

impl Carry<'_> {
    fn shows(&self, at: usize) -> bool {
        self.old.chars.get(at).is_some_and(|c| !py_space(*c))
    }

    fn alike(&self, a: usize, b: usize) -> bool {
        self.old.looks.get(a) == self.old.looks.get(b)
    }

    fn was(&self, at: &Range<usize>) -> &[char] {
        cut(self.old.chars, at)
    }

    fn now(&self, at: &Range<usize>) -> &[char] {
        cut(self.new, at)
    }

    /// The new characters `to` formatted like the old one `at`; `kept`: they are those from there
    /// on.
    fn give(&mut self, to: Range<usize>, at: usize, kept: bool) {
        for (k, origin) in self.origins.get_mut(to).unwrap_or_default().iter_mut().enumerate() {
            let at = if kept { at + k } else { at };
            *origin = Some(Origin { at, kept });
        }
    }

    /// The new line `to` written over the old one `from`.
    fn line(&mut self, from: Range<usize>, to: Range<usize>) {
        let mut parts: Vec<Range<usize>> = Vec::new();
        for at in from.clone().filter(|at| self.shows(*at)) {
            match parts.last_mut().filter(|part| self.alike(part.start, at)) {
                Some(part) => part.end = at + 1,
                None => parts.push(at..at + 1),
            }
        }
        if parts.is_empty() {
            // (over no words: like the nearest)
            let mut others = (0..from.start).rev().chain(from.end..self.old.chars.len());
            let near = others.find(|at| self.shows(*at)).unwrap_or(self.old.plain);
            self.give(to, near, false);
            return;
        }
        let (was, now) = (self.was(&from), self.now(&to));
        let mut ops = by_words(was, now, Tokenizer::ByScript);
        let kept = ops.iter().filter(|op| op.tag == Tag::Equal);
        let kept: usize = kept.map(|op| letters(cut(now, &(op.j1..op.j2)))).sum();
        let stays = kept * 2 >= letters(was).min(letters(now));
        if parts.len() > 1 && !stays {
            ops = vec![Opcode {
                tag: Tag::Change,
                i1: 0,
                i2: was.len(),
                j1: 0,
                j2: now.len(),
            }];
        }
        let line = Line { parts, stays };
        for op in ops {
            let was = from.start + op.i1..from.start + op.i2;
            let now = to.start + op.j1..to.start + op.j2;
            if op.tag == Tag::Equal {
                self.give(now, was.start, true);
            } else {
                self.changed(&line, was, now);
            }
        }
    }

    /// The new words `to` in place of the old ones `from`.
    fn changed(&mut self, line: &Line, from: Range<usize>, to: Range<usize>) {
        let within = |p: &Range<usize>| p.start.max(from.start)..p.end.min(from.end);
        let inside: Vec<Range<usize>> = line.parts.iter().map(within).filter(|p| !p.is_empty()).collect();
        let Some(first) = inside.first().map(|p| p.start) else {
            let at = self.put_in(&line.parts, from.start);
            self.give(to, at, false);
            return;
        };
        if inside.iter().all(|p| self.alike(first, p.start)) {
            self.give(to, first, false);
        } else {
            self.several(line, &inside, from, to);
        }
    }

    /// What words put in before the old character `at` are like: the part they are in, which ends
    /// at its separator (a label's to its right, a value's to its left), else the plain text.
    fn put_in(&self, parts: &[Range<usize>], at: usize) -> usize {
        let n = parts.iter().filter(|p| p.start < at).count();
        let part = |k: Option<usize>| k.and_then(|k| parts.get(k));
        let ends_after = |a: Option<&Range<usize>>, b: Option<&Range<usize>>| Some(self.edge(a?, b?)?.0);
        let like = match (part(n.checked_sub(1)), part(Some(n))) {
            (Some(a), _) if a.end > at || parts.len() == 1 => (a.start..at.min(a.end)).rev().find(|k| self.shows(*k)),
            (Some(a), Some(b)) => ends_after(Some(a), Some(b)).map(|after| if after { b.start } else { a.start }),
            (Some(a), None) => ends_after(part(n.checked_sub(2)), Some(a)).map(|_| a.start),
            (None, Some(b)) if parts.len() == 1 => Some(b.start),
            (None, Some(b)) => ends_after(Some(b), part(Some(n + 1))).map(|_| b.start),
            (None, None) => None,
        };
        like.unwrap_or(self.old.plain)
    }

    /// The separator the format of the part `a` ends at beside `b`: whether it ends after it, and
    /// its kind.
    fn edge(&self, a: &Range<usize>, b: &Range<usize>) -> Option<(bool, usize)> {
        let kind = |at: usize| self.old.chars.get(at).and_then(|c| kind_of(*c));
        let first = kind(b.start).filter(|kind| *kind != CLOSES).map(|kind| (false, kind));
        let last = kind(a.end - 1).filter(|kind| *kind != OPENS).map(|kind| (true, kind));
        match last {
            Some((_, CLOSES)) => first.or(last),
            _ => last.or(first),
        }
    }

    /// Where in the new words `to` a format ends at a separator of `kind`: `after` it, or before it
    /// and its white space; `spaced`: white space followed the old one.
    fn end_at(&self, to: &Range<usize>, (after, kind): (bool, usize), spaced: bool) -> Option<usize> {
        let space = |at: Option<usize>| at.and_then(|k| self.new.get(k)).is_none_or(|c| py_space(*c));
        let separates = |k: usize, ch: char| {
            let (before, behind) = (space(k.checked_sub(1)), space(Some(k + 1)));
            match after {
                _ if WIDE.contains(ch) => true,
                true => behind || !spaced,
                false if APART.contains(&kind) => before && behind,
                false => behind || !FOLLOWED.contains(&kind),
            }
        };
        let at = to.clone().find(|k| {
            let ch = self.new.get(*k).filter(|c| kind_of(**c) == Some(kind));
            ch.is_some_and(|c| separates(*k, *c)) && letters(self.now(&(to.start..*k))) > 0
        })?;
        if after {
            return Some(at + 1);
        }
        let last = (to.start..at).rev().find(|k| !space(Some(*k)));
        Some(last.map_or(at, |k| k + 1))
    }

    /// The new words `to` in place of the old ones `from`, which have several formats: the parts
    /// `inside`.
    fn several(&mut self, line: &Line, inside: &[Range<usize>], from: Range<usize>, to: Range<usize>) {
        let old = self.old;
        let of_word = |at: usize| old.chars.get(at).is_some_and(|c| kind_of(*c).is_none());
        let joined = |a: &Range<usize>, b: &Range<usize>| a.end == b.start && of_word(a.end - 1) && of_word(b.start);
        if inside.iter().zip(inside.iter().skip(1)).all(|(a, b)| joined(a, b)) {
            self.by_character(&from, &to);
            return;
        }
        let (ended, to) = self.until_separators(inside, to);
        let rest = inside.get(ended..).unwrap_or_default();
        let (Some(first), true) = (rest.first(), letters(self.now(&to)) > 0) else {
            // (white space, a mark)
            self.give(to, rest.first().map_or(old.plain, |p| p.start), false);
            return;
        };
        if rest.iter().all(|p| self.alike(first.start, p.start)) {
            self.give(to, first.start, false);
            return;
        }
        let is_plain = |p: &Range<usize>| old.looks.get(p.start) == old.looks.get(old.plain);
        let marked: Vec<Range<usize>> = rest.iter().filter(|p| !is_plain(p)).cloned().collect();
        self.give(to.clone(), old.plain, false);
        if ended > 0 && !line.stays && is_plain(first) {
            // what follows the last separator found; the parts after it are gone with their words
            let words = whole_words(self.now(&to)).len();
            if words > longest_label(whole_words(self.was(first)).len()) {
                self.guess(&marked);
            }
            return;
        }
        let again = self.again(&marked, &to);
        if again == marked.len() {
            return;
        }
        let ends = |p: &Range<usize>| {
            line.parts.first().is_some_and(|first| p.start <= first.start)
                || line.parts.last().is_some_and(|last| p.end >= last.end)
        };
        let in_their_places = again == 0
            && (line.stays || marked.iter().all(ends))
            && marked.iter().all(|p| letters(self.was(p)) > 0)
            && rest
                .iter()
                .zip(rest.iter().skip(1))
                .all(|(a, b)| self.edge(a, b).is_none());
        if in_their_places {
            self.word_by_word(&(first.start..from.end), &to);
        }
        self.guess(&marked);
    }

    /// Words a format ends inside of, by character: what stays keeps its own.
    fn by_character(&mut self, from: &Range<usize>, to: &Range<usize>) {
        for op in coarse(self.was(from), self.now(to)) {
            let at = if op.i1 < op.i2 { op.i1 } else { op.i1.saturating_sub(1) };
            let now = to.start + op.j1..to.start + op.j2;
            self.give(now, from.start + at, op.tag == Tag::Equal);
        }
    }

    /// Each part of `inside` that ends at a separator given the new words up to it, and the white
    /// space there unless plain text follows: how many did, and what is left of `to`.
    fn until_separators(&mut self, inside: &[Range<usize>], mut to: Range<usize>) -> (usize, Range<usize>) {
        let mut ended = 0;
        while let (Some(a), Some(b)) = (inside.get(ended), inside.get(ended + 1)) {
            let edge = self.edge(a, b);
            let end = edge.and_then(|edge| self.end_at(&to, edge, a.end < b.start));
            let longest = longest_label(whole_words(self.was(a)).len());
            let Some(end) = end.filter(|end| whole_words(self.now(&(to.start..*end))).len() <= longest) else {
                break;
            };
            let shows = |k: &usize| self.new.get(*k).is_some_and(|c| !py_space(*c));
            let next = (end..to.end).find(shows).unwrap_or(to.end);
            let next = if self.alike(self.old.plain, b.start) { end } else { next };
            self.give(to.start..next, a.start, false);
            to.start = next;
            ended += 1;
        }
        (ended, to)
    }

    /// The words of `marked` that come again in `to`, whole and in order, marked again; how many.
    fn again(&mut self, marked: &[Range<usize>], to: &Range<usize>) -> usize {
        let words = tokens(self.now(to), Tokenizer::ByScript);
        let edges: Vec<usize> = words.iter().map(|w| w.start + to.start).chain([to.end]).collect();
        let mut from = to.start;
        let mut count = 0;
        for part in marked {
            let found = edges.iter().copied().filter(|at| *at >= from).find(|at| {
                let end = at + part.len();
                edges.contains(&end) && self.now(&(*at..end)) == self.was(part)
            });
            if let Some(at) = found {
                from = at + part.len();
                self.give(at..from, part.start, false);
                count += 1;
            }
        }
        count
    }

    /// Each of the new words `to` formatted like the old one of `from` in its place, where there are
    /// as many; the white space between two alike too.
    fn word_by_word(&mut self, from: &Range<usize>, to: &Range<usize>) {
        let (was, now) = (whole_words(self.was(from)), whole_words(self.now(to)));
        let mut before: Option<(usize, usize)> = None;
        for (was, now) in was.iter().zip(&now).filter(|_| was.len() == now.len()) {
            let at = from.start + was.start;
            let start = before
                .filter(|(like, _)| self.alike(*like, at))
                .map_or(now.start, |(_, end)| end);
            self.give(to.start + start..to.start + now.end, at, false);
            before = Some((at, now.end));
        }
    }

    /// Only a guess placed the format of `marked`: of those of them with letters.
    fn guess(&mut self, marked: &[Range<usize>]) {
        let with_letters = marked.iter().filter(|p| letters(self.was(p)) > 0).cloned();
        let told: Vec<Range<usize>> = with_letters.collect();
        self.guessed.extend(told);
    }
}
