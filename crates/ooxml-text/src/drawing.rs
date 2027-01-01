//! Owns: DrawingML's rule set for the one line-filling loop ([`crate::fill`]), in `f64`
//! pixels as PowerPoint's reference (pptx2svg 0.3.10, ooxml-common's `drawingml.wrap`)
//! computes them, and the port it measures through ([`DrawingMeasure`]):
//! - a paragraph's pieces are its break units: a run of spaces, a Latin word, each East
//!   Asian character ([`crate::script::is_cjk`]), and a line break; under
//!   [`WordBreaks::PowerPoint`] a word also ends after a dash inside it ([`DASHES`]);
//! - under [`WordBreaks::PowerPoint`] a word that changes run is one word
//!   (`powerpoint/observations/text-word-across-runs.json`, decision
//!   text-word-across-runs-2026-12-26): where a line may end is told by the characters on both
//!   sides, never by the runs. Its pieces, one or more a run, are [`Unit::joined`] and placed as
//!   one; too wide for a line of its own, they fill the line and the piece past the edge is
//!   broken by character;
//! - under [`WordBreaks::PowerPoint`] a space beside a no-break space is no place to end a line:
//!   it is of the word there, and so is the word after it; a line ends after a soft hyphen only
//!   where the hyphen drawn for it fits ([`Wrapped::hyphens`]); and a line break that ends the
//!   text opens one more line (`powerpoint/observations/text-line-count.json`, decision
//!   text-line-count-2026-12-29);
//! - a paragraph's first line may have its own width ([`LineWidths`]);
//! - a tab is its own unit; with [`TabStops`] it advances to the next left-aligned stop,
//!   else (and before a centred, right or decimal stop) it is as wide as its glyph (0.3.10's);
//! - kerning is charged across the join of two units, of one run or of two that kern over their
//!   edge ([`Setting::kern_over`]), never at a line's start;
//! - a line may end between two units kinsoku allows ([`crate::script`]) where it keeps at
//!   least two, else just before the unit past the edge;
//! - a unit past the edge (a sliver of tolerance allowed) ends the line; a run of spaces past
//!   the edge is dropped; the units carried to the next line, and the one past the edge,
//!   start it whatever their width; under [`WordBreaks::PowerPoint`] a word among them does
//!   not run past the edge but is broken by character (decision
//!   text-word-too-wide-2026-12-26);
//! - a unit that alone is too wide for its line is broken by character, with no tolerance
//!   and no kinsoku;
//! - a unit ending in a mark its run lets hang ([`DrawRun::hanging`]) fits where it would
//!   without that mark: the mark hangs past the edge;
//! - a word broken by character is told beside the lines ([`Wrapped::broken`]).
//!
//! Must not: know a paragraph's properties or styles (its input is runs and how each is
//! set, [`Setting`]), or find a face (it reads widths through [`DrawingMeasure`]).

mod at_breaks;
mod no_break;
mod places;

use crate::breaks::Line;
use crate::fill::{fill_line, LineRules, Placement};
use crate::script::{breaks_inside_words, clusters, is_cjk, kinsoku_allows, HangingMarks};
use crate::setting::{letters, whole_eighths, Setting};
pub use at_breaks::at_breaks;
use no_break::{join_spaces, NO_BREAK_SPACE};
use ooxml_base::Style;
pub use places::Places;

/// A sliver of tolerance on the available width, as a ratio of it.
pub const WRAP_TOLERANCE_RATIO: f64 = 1e-6;

/// A run's faces as the measure asks for them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Faces<'a> {
    /// The Latin face.
    pub latin: Option<&'a str>,
    /// The East Asian face.
    pub east_asian: Option<&'a str>,
    /// The complex-script face.
    pub complex: Option<&'a str>,
    /// The symbol face (`a:sym`): its private-use characters' face
    /// ([`crate::script::is_private_use`]).
    pub symbol: Option<&'a str>,
}

/// What DrawingML's layout asks of a text measure, pixels.
pub trait DrawingMeasure: Send + Sync {
    /// The width of `text` at `size_pt` in `style`, px.
    fn width(&self, text: &str, size_pt: f64, style: Style, faces: Faces<'_>) -> f64;
    /// The width of `text` set as a slide's, px: each cluster's advance a whole number of
    /// eighths of a point ([`crate::setting::whole_eighths`]), and, where `kerned`, the kerning
    /// between them as it is.
    fn width_in_eighths(&self, text: &str, size_pt: f64, style: Style, faces: Faces<'_>, kerned: bool) -> f64 {
        let mut previous: Option<&str> = None;
        clusters(text)
            .map(|cluster| {
                let join = previous
                    .filter(|_| kerned)
                    .map_or(0.0, |p| self.kern_between(p, cluster, size_pt, style, faces));
                previous = Some(cluster);
                join + whole_eighths(self.width(cluster, size_pt, style, faces))
            })
            .sum()
    }

    /// Where each cluster of `text`, set as a slide's, starts: laid out, and flowing in a viewer;
    /// `kerned`: the layout counts the kerning between them.
    fn places(&self, text: &str, size_pt: f64, style: Style, faces: Faces<'_>, kerned: bool) -> Places {
        places::by_cluster(text, kerned, &|left, right| match left {
            Some(left) => self.kern_between(left, right, size_pt, style, faces),
            None => self.width(right, size_pt, style, faces),
        })
    }

    /// What kerning takes off the join of `left`'s last character and `right`'s first, px.
    fn kern_between(&self, left: &str, right: &str, size_pt: f64, style: Style, faces: Faces<'_>) -> f64;
    /// The face `cluster` (`crate::script::clusters`) is measured in instead of the run's, which
    /// lacks it: the face to draw it in. `None` where the run's own faces measure it.
    fn fallback_face(&self, _cluster: &str, _faces: Faces<'_>) -> Option<&'static str> {
        None
    }
    /// The line box, in ems.
    fn line_height_ratio(&self, faces: Faces<'_>) -> f64;
    /// The first baseline's depth below the line box's top, in ems.
    fn ascender_ratio(&self, faces: Faces<'_>) -> f64;
    /// The measured face's ascender and descender (positive), in ems, where it has a table
    /// (the Latin face's, else the East Asian one's).
    fn em_box(&self, _faces: Faces<'_>) -> Option<(f64, f64)> {
        None
    }
    /// How far the face's cut for `style` reaches above its baseline and below it, in ems, as
    /// Windows reads it (its `OS/2` metrics; [`Self::em_box`] where they are not known).
    fn reach(&self, faces: Faces<'_>, _style: Style) -> Option<(f64, f64)> {
        self.em_box(faces)
    }
    /// The line box of the face that sets `text` (its first character of a script with a slot
    /// of its own: the East Asian or complex-script face, else the Latin face): its `hhea`
    /// ascender, descender and line gap, in ems, where it has a table.
    fn line_box(&self, _text: &str, _faces: Faces<'_>) -> Option<f64> {
        None
    }
}

/// One run of a paragraph as the rule set reads it.
#[derive(Debug, Clone, Copy)]
pub struct DrawRun<'a> {
    /// Its text (`\n`: a line break).
    pub text: &'a str,
    /// How it is set.
    pub setting: Setting<'a>,
    /// The punctuation it lets hang past a line's edge.
    pub hanging: HangingMarks,
}

/// A run's text on one line.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawSegment {
    /// The run's index.
    pub run: usize,
    /// The text.
    pub text: String,
}

/// Where a line may end inside a Latin word, and what is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WordBreaks {
    /// Nowhere; a word ends where its run does (0.3.10's).
    #[default]
    Nowhere,
    /// After a dash ([`DASHES`]) that follows a character of the word, as PowerPoint
    /// breaks (`powerpoint/observations/line-breaks.json`: between letters, digits, or a
    /// letter and a digit alike, at both widths measured); a word goes on in the next run, and
    /// over a space beside a no-break space. Which lines there are is PowerPoint's too: one more
    /// after a line break that ends the text.
    PowerPoint,
}

/// The dashes PowerPoint ends a line after inside a word: hyphen-minus, soft hyphen, en dash
/// and em dash. (It does not after U+2010 HYPHEN or U+2011 NON-BREAKING HYPHEN.)
pub const DASHES: [char; 4] = ['-', SOFT_HYPHEN, '\u{2013}', '\u{2014}'];
/// Drawn as a hyphen where a line ends after it, and not at all elsewhere.
pub const SOFT_HYPHEN: char = '\u{ad}';

/// Where a tab on a line advances to.
pub trait TabStops {
    /// The left-aligned stop after `x` px from the line's start, px from the line's start;
    /// `first`: the paragraph's first line. `None` where the next stop aligns its text
    /// otherwise (centred, right, decimal): the tab is then as wide as its glyph.
    fn next(&self, x: f64, first: bool) -> Option<f64>;
}

/// The widths, px, a paragraph's lines fill: its first line's and the others'.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineWidths {
    /// The first line's.
    pub first: f64,
    /// Every other line's.
    pub rest: f64,
}

impl LineWidths {
    /// Every line `width` px.
    #[must_use]
    pub fn all(width: f64) -> Self {
        Self {
            first: width,
            rest: width,
        }
    }
}

fn is_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r')
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Space,
    Tab,
    Cjk,
    Latin,
}

/// Whether `ch` is of a word that no line may end inside.
fn in_word(ch: char) -> bool {
    !(is_space(ch) || is_cjk(ch) || breaks_inside_words(ch))
}

/// Whether the word that ends a run in `last` goes on with the next run's `first`: no line may
/// end between them (`text-word-across-runs.json`; after a dash one may, before it not).
fn joins(last: char, first: char) -> bool {
    in_word(last) && in_word(first) && !DASHES.contains(&last)
}

/// A run's text cut into break units; `joined`: its first goes on with the word before.
fn units(text: &str, breaks: WordBreaks, tabs: bool, joined: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut kind: Option<Kind> = None;
    for ch in text.chars() {
        if breaks == WordBreaks::PowerPoint
            && kind == Some(Kind::Latin)
            && current.chars().last().is_some_and(|last| DASHES.contains(&last))
            && (current.chars().any(|c| !DASHES.contains(&c)) || (joined && out.is_empty()))
        {
            out.push(std::mem::take(&mut current));
        }
        let next = if tabs && ch == '\t' {
            Kind::Tab
        } else if is_space(ch) {
            Kind::Space
        } else if is_cjk(ch) {
            Kind::Cjk
        } else {
            Kind::Latin
        };
        if !current.is_empty() && (matches!(next, Kind::Cjk | Kind::Tab) || kind != Some(next)) {
            out.push(std::mem::take(&mut current));
        }
        kind = Some(next);
        current.push(ch);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// A piece: a break unit, or a line break.
#[derive(Debug, Clone)]
struct Unit {
    text: String,
    run: usize,
    width: f64,
    /// A line break.
    forced: bool,
    /// One character of a unit too wide for its line: placed with no tolerance.
    strict: bool,
    /// A run of spaces past the edge: on no line.
    dropped: bool,
    /// A tab advancing to a stop (its width found where it is placed).
    tab: bool,
    /// The width of its last character where that is a mark that may hang past the edge.
    hang: f64,
    /// It goes on with the word of the unit before it: of another run, or over a no-break space.
    joined: bool,
    /// The word it is of, by its first unit's place among the paragraph's: its joined pieces and,
    /// broken by character, its characters share one.
    word: usize,
}

impl Unit {
    /// Whether it is spaces and nothing else.
    fn is_spaces(&self) -> bool {
        !self.text.is_empty() && self.text.chars().all(is_space)
    }
}

/// A word no line was wide enough for, broken by character.
#[derive(Debug, Clone, PartialEq)]
pub struct BrokenWord {
    /// The word as the runs have it, from white space to white space (or an East Asian character),
    /// a space beside a no-break space being of the word.
    pub word: String,
    /// How much wider it is, px, than the line it starts on: of a word with dashes, the widest
    /// part no line may end inside.
    pub over: f64,
    /// How many characters of its paragraph's runs stand before it.
    pub place: usize,
}

/// A paragraph's lines.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wrapped {
    /// Each line's segments.
    pub lines: Vec<Vec<DrawSegment>>,
    /// Each line that ends inside a word (its index in `lines`), and that word.
    pub broken: Vec<(usize, BrokenWord)>,
    /// Each line with nothing on it (its index in `lines`), and the runs that say how high it is:
    /// those of its white space, else that of the line break that ends it; none for the line a
    /// break at the text's end opens, which is as high as the paragraph's end, else as that break.
    pub blank: Vec<(usize, Vec<usize>)>,
    /// The run of the line break that ends the text, which opens the last line.
    pub opened: Option<usize>,
    /// Each line with something on it that a line break ends (its index in `lines`), and the run
    /// that break is of.
    pub breaks: Vec<(usize, usize)>,
    /// The lines that end after a soft hyphen, which is then drawn, by index in `lines`.
    pub hyphens: Vec<usize>,
}

/// The running state of one DrawingML line.
#[derive(Debug, Clone, Copy, Default)]
pub struct State {
    x: f64,
    /// The width this line fills.
    available: f64,
    /// The paragraph's first line.
    first: bool,
    /// The width of the characters of a unit broken by character, summed as they are placed.
    split: f64,
    /// The last unit on the line that is not dropped.
    last: Option<usize>,
}

impl State {
    /// Whether `end` lies past the line's edge.
    fn is_past(&self, end: f64) -> bool {
        end > self.available + self.available * WRAP_TOLERANCE_RATIO
    }
}

struct DrawingLines<'a> {
    runs: &'a [DrawRun<'a>],
    measure: &'a dyn DrawingMeasure,
    units: Vec<Unit>,
    available: LineWidths,
    /// The widths as asked for: `available` is at least a pixel.
    given: LineWidths,
    breaks: WordBreaks,
    tabs: Option<&'a dyn TabStops>,
    /// The units carried to this line from the last, and the one past the edge there: placed
    /// whatever their width.
    carried_until: Option<usize>,
    /// The words broken by character so far, each by its [`Unit::word`].
    broken: Vec<(usize, BrokenWord)>,
}

impl DrawingLines<'_> {
    fn join(&self, previous: Option<usize>, j: usize) -> f64 {
        let (Some(p), Some(u)) = (previous.and_then(|p| self.units.get(p)), self.units.get(j)) else {
            return 0.0;
        };
        if p.text.is_empty() || u.text.is_empty() {
            return 0.0;
        }
        let (Some(left), Some(right)) = (self.runs.get(p.run), self.runs.get(u.run)) else {
            return 0.0;
        };
        if p.run == u.run {
            left.setting.kern(&p.text, &u.text, self.measure)
        } else {
            left.setting.kern_over(&p.text, &right.setting, &u.text, self.measure)
        }
    }

    /// Whether the word of unit `j` goes on in the unit after it.
    fn goes_on(&self, j: usize) -> bool {
        self.units.get(j + 1).is_some_and(|u| u.joined)
    }

    /// What the word starting at unit `j` takes after that unit, px, spaces at its end left out,
    /// and what of its end may hang past the edge.
    fn rest_of_word(&self, j: usize) -> (f64, f64) {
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

    /// What the hyphen drawn for the soft hyphen unit `j` ends in takes more than the soft hyphen
    /// was measured at, px; `None` where the unit ends in none.
    fn hyphen(&self, j: usize) -> Option<f64> {
        let ends = |u: &&Unit| self.breaks == WordBreaks::PowerPoint && u.text.ends_with(SOFT_HYPHEN);
        let run = self.runs.get(self.units.get(j).filter(ends)?.run)?;
        let width = |ch: char| run.setting.width(ch.encode_utf8(&mut [0; 4]), self.measure);
        Some((width('-') - width(SOFT_HYPHEN)).max(0.0))
    }

    /// The runs that say how high a line of the units `on` is, which has nothing on it
    /// ([`Wrapped::blank`]).
    fn blank_runs(&self, on: std::ops::Range<usize>) -> Vec<usize> {
        let units = self.units.get(on).unwrap_or(&[]);
        let mut runs: Vec<usize> = units.iter().filter(|u| !u.forced).map(|u| u.run).collect();
        if runs.is_empty() {
            runs.extend(units.last().map(|u| u.run));
        }
        runs.dedup();
        runs
    }

    /// Whether unit `j`, carried to a line it is too wide for, is broken by character there (a
    /// word of one run; `text-word-across-runs.json`: `one-after`), not left to run past the
    /// edge, as 0.3.10 leaves it.
    fn is_cut(&self, j: usize) -> bool {
        self.breaks == WordBreaks::PowerPoint
            && self
                .units
                .get(j)
                .is_some_and(|u| !u.text.chars().all(is_space) && letters(&u.text).nth(1).is_some())
    }

    /// Unit `j`, past the edge of a line at `s`, replaced by its characters, which fill the
    /// line from there.
    fn cut(&mut self, s: &mut State, j: usize) -> Placement {
        s.split = s.x;
        self.carried_until = None;
        self.note_broken(j, s.first);
        self.split(j);
        Placement::Split
    }

    /// Keeps the word of unit `j`, about to be broken on the paragraph's `first` line or
    /// another, as it is before its first piece is.
    fn note_broken(&mut self, j: usize, first: bool) {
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
    fn broken_before(&self, next: usize) -> Option<&BrokenWord> {
        let (last, first) = (self.units.get(next.checked_sub(1)?)?, self.units.get(next)?);
        let known = self.broken.iter().find(|(word, _)| *word == first.word);
        known.filter(|_| last.word == first.word).map(|(_, found)| found)
    }

    /// Unit `j` replaced by its characters.
    fn split(&mut self, j: usize) {
        let Some(unit) = self.units.get(j).cloned() else {
            return;
        };
        let Some(run) = self.runs.get(unit.run).copied() else {
            return;
        };
        let characters: Vec<Unit> = unit
            .text
            .chars()
            .map(|ch| {
                let text = ch.to_string();
                Unit {
                    width: run.setting.width(&text, self.measure),
                    text,
                    run: unit.run,
                    forced: false,
                    strict: true,
                    dropped: false,
                    tab: false,
                    hang: 0.0,
                    joined: false,
                    word: unit.word,
                }
            })
            .collect();
        self.units.splice(j..=j, characters);
    }
}

impl LineRules for DrawingLines<'_> {
    type Candidate = usize;
    type State = State;

    fn len(&self) -> usize {
        self.units.len()
    }

    fn begin(&self, _start: usize, first: bool) -> State {
        State {
            available: if first {
                self.available.first
            } else {
                self.available.rest
            },
            first,
            ..State::default()
        }
    }

    fn forced(&self, j: usize) -> bool {
        self.units.get(j).is_some_and(|u| u.forced)
    }

    fn may_break(&self, state: &State, start: usize, before: usize) -> bool {
        let Some(after) = self.units.get(before + 1).filter(|u| !u.dropped && !u.joined) else {
            return false;
        };
        let hyphen = self.hyphen(before);
        if hyphen.is_some_and(|hyphen| state.is_past(state.x + hyphen)) {
            return false;
        }
        // A line keeps at least two units where it ends anywhere but just before the unit
        // past the edge (which ends it when nothing else may) or after a soft hyphen (which may
        // be the only one whose hyphen fits); a word's pieces are one.
        let on_line = |k: usize| self.units.get(k).filter(|u| !u.dropped);
        let Some(previous) = (start..=before).rev().find_map(on_line) else {
            return false;
        };
        let begins = |&k: &usize| on_line(k).is_some_and(|u| k == start || !u.joined || u.strict);
        if hyphen.is_none() && (start..=before).rev().filter(begins).nth(1).is_none() {
            return false;
        }
        kinsoku_allows(previous.text.chars().last(), after.text.chars().next())
    }

    fn candidate(&self, _state: &mut State, before: usize) -> Option<usize> {
        Some(before + 1)
    }

    fn place(&mut self, s: &mut State, j: usize, _start: usize) -> Placement {
        let Some(unit) = self.units.get(j) else {
            return Placement::Fits;
        };
        if unit.dropped {
            return Placement::Fits;
        }
        let (strict, spaces, hang) = (unit.strict, unit.is_spaces(), unit.hang);
        let (width, join) = match self.tabs.filter(|_| unit.tab) {
            Some(tabs) => match tabs.next(s.x, s.first) {
                Some(stop) => (stop - s.x, 0.0),
                None => (unit.width, self.join(s.last, j)),
            },
            None => (unit.width, self.join(s.last, j)),
        };
        let carried = self.carried_until.is_some_and(|until| j <= until);
        let (joined, goes_on) = (unit.joined, self.goes_on(j));
        let (rest, hang) = if goes_on && !joined {
            self.rest_of_word(j)
        } else {
            (0.0, hang)
        };
        let line = *s;
        let past = |end: f64| line.is_past(end);
        if strict && !carried {
            if s.last.is_some() && s.split + join + width > s.available {
                return Placement::OverHere;
            }
            s.split += join + width;
        } else if past(s.x + join + width + rest - hang) && (!carried || joined || goes_on || self.is_cut(j)) {
            if joined && !spaces {
                // Its word is too wide for a line of its own.
                return self.cut(s, j);
            }
            // (units carried here past a soft hyphen whose hyphen did not fit: it may fit here)
            let hyphened = s.last.is_some_and(|last| self.hyphen(last).is_some());
            if joined || s.last.is_none() || (carried && !hyphened) {
                if spaces && (joined || !goes_on || past(s.x + join + width)) {
                    if let Some(u) = self.units.get_mut(j) {
                        u.dropped = true;
                    }
                    return Placement::Fits;
                }
                if !goes_on || past(s.x + join + width) {
                    return self.cut(s, j);
                }
            } else {
                if spaces {
                    if let Some(u) = self.units.get_mut(j) {
                        u.dropped = true;
                    }
                }
                return Placement::Over;
            }
        }
        // As the reference sums: a unit added to a line as x + (join + width); a line's
        // units summed afresh, in order, where a line starts with units carried to it or
        // with the characters of a unit broken by character.
        s.x = if carried || strict {
            s.x + join + width
        } else {
            s.x + (join + width)
        };
        s.last = Some(j);
        Placement::Fits
    }

    fn take(&self, _state: &State, candidate: &usize, _over: usize, _hyphens: u32) -> Option<(usize, bool)> {
        Some((*candidate, false))
    }

    fn ended(&mut self, _line: &Line, over: usize) {
        if let Some(unit) = self.units.get(over).filter(|u| !u.strict) {
            self.carried_until = Some(if unit.dropped { over.saturating_sub(1) } else { over });
        }
    }
}

/// Python's `str.rstrip()`.
pub fn rstrip(text: &str) -> &str {
    text.trim_end_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}

/// A line's units as segments, one per run, trailing white space trimmed.
fn segments(units: &[Unit]) -> Vec<DrawSegment> {
    let mut out: Vec<DrawSegment> = Vec::new();
    for unit in units.iter().filter(|u| !u.dropped && !u.forced) {
        match out.last_mut() {
            Some(last) if last.run == unit.run => last.text.push_str(&unit.text),
            _ => out.push(DrawSegment {
                run: unit.run,
                text: unit.text.clone(),
            }),
        }
    }
    while let Some(last) = out.last_mut() {
        let trimmed = rstrip(&last.text);
        if !trimmed.is_empty() {
            last.text = trimmed.to_owned();
            break;
        }
        out.pop();
    }
    out
}

/// `runs` broken into lines that fit `available` px (at least 1), each a line's segments: a
/// line break ends a line even an empty one; any other line with nothing on it is left out;
/// at least one line.
pub fn wrap(runs: &[DrawRun<'_>], available: f64, measure: &dyn DrawingMeasure) -> Vec<Vec<DrawSegment>> {
    wrap_lines(runs, LineWidths::all(available), WordBreaks::Nowhere, None, measure).lines
}

/// `runs` cut into their pieces, each measured; `tabs`: a tab is a piece of its own.
fn pieces(runs: &[DrawRun<'_>], breaks: WordBreaks, tabs: bool, measure: &dyn DrawingMeasure) -> Vec<Unit> {
    let mut pieces: Vec<Unit> = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        if run.text.is_empty() {
            continue;
        }
        for (part, text) in run.text.split('\n').enumerate() {
            if part > 0 {
                pieces.push(Unit {
                    text: String::new(),
                    run: index,
                    width: 0.0,
                    forced: true,
                    strict: false,
                    dropped: false,
                    tab: false,
                    hang: 0.0,
                    joined: false,
                    word: pieces.len(),
                });
            }
            let last = pieces.last().and_then(|u| u.text.chars().last());
            let joined = part == 0
                && breaks == WordBreaks::PowerPoint
                && last
                    .zip(text.chars().next())
                    .is_some_and(|(last, first)| joins(last, first));
            for (at, unit) in units(text, breaks, tabs, joined).into_iter().enumerate() {
                let hang = unit
                    .chars()
                    .last()
                    .filter(|&ch| run.hanging.hangs(ch))
                    .map_or(0.0, |ch| run.setting.width(ch.encode_utf8(&mut [0; 4]), measure));
                let joined = joined && at == 0;
                let before = pieces.last().filter(|_| joined).map(|u| u.word);
                pieces.push(Unit {
                    word: before.unwrap_or(pieces.len()),
                    hang,
                    width: run.setting.width(&unit, measure),
                    tab: tabs && unit == "\t",
                    text: unit,
                    run: index,
                    forced: false,
                    strict: false,
                    dropped: false,
                    joined,
                });
            }
        }
    }
    if breaks == WordBreaks::PowerPoint && runs.iter().any(|run| run.text.contains(NO_BREAK_SPACE)) {
        join_spaces(&mut pieces);
    }
    pieces
}

/// [`wrap`] with the first line's width its own, words broken where `breaks` allows, and
/// tabs advancing to `tabs`' stops (`None`: as wide as their glyph); with them the words broken
/// by character.
pub fn wrap_lines(
    runs: &[DrawRun<'_>],
    widths: LineWidths,
    breaks: WordBreaks,
    tabs: Option<&dyn TabStops>,
    measure: &dyn DrawingMeasure,
) -> Wrapped {
    let pieces = pieces(runs, breaks, tabs.is_some(), measure);
    if pieces.is_empty() {
        return Wrapped {
            lines: vec![Vec::new()],
            blank: vec![(0, Vec::new())],
            ..Wrapped::default()
        };
    }
    let mut rules = DrawingLines {
        runs,
        measure,
        units: pieces,
        available: LineWidths {
            first: widths.first.max(1.0),
            rest: widths.rest.max(1.0),
        },
        given: widths,
        breaks,
        tabs,
        carried_until: None,
        broken: Vec::new(),
    };
    let mut out = Wrapped::default();
    let mut i = 0;
    // whether a line opened by a line break is one with nothing on it too
    let opens = breaks == WordBreaks::PowerPoint;
    let mut opened = None;
    while i < rules.len() {
        let mut line = fill_line(&mut rules, i, i == 0, 0);
        let on_line = segments(rules.units.get(line.start..line.end).unwrap_or(&[]));
        // spaces past the edge take no line of their own: the line break after them ends this one
        // (powerpoint/observations/windows/bullets.json, `sp ... many break`)
        if opens && !line.forced && !on_line.is_empty() {
            let past = rules.units.get(line.end..).unwrap_or(&[]);
            let spaces = past.iter().take_while(|unit| unit.is_spaces() && !unit.tab).count();
            if past.get(spaces).is_some_and(|unit| unit.forced) {
                (line.end, line.forced) = (line.end + spaces + 1, true);
            }
        }
        if line.forced || !on_line.is_empty() || opened.is_some() {
            let index = out.lines.len();
            if let Some(word) = rules.broken_before(line.end) {
                out.broken.push((index, word.clone()));
            }
            if on_line.is_empty() {
                out.blank.push((index, rules.blank_runs(line.start..line.end)));
            } else if line.forced {
                let ended = rules.units.get(line.start..line.end).and_then(<[Unit]>::last);
                out.breaks.extend(ended.map(|unit| (index, unit.run)));
            }
            if !line.forced && line.end < rules.len() && rules.hyphen(line.end - 1).is_some() {
                out.hyphens.push(index);
            }
            out.lines.push(on_line);
        }
        opened = rules
            .units
            .get(line.end - 1)
            .filter(|_| opens && line.forced)
            .map(|u| u.run);
        i = line.end;
    }
    out.opened = opened;
    if opened.is_some() {
        out.blank.push((out.lines.len(), Vec::new()));
        out.lines.push(Vec::new());
    }
    if out.lines.is_empty() {
        out.blank.push((0, rules.blank_runs(0..rules.len())));
        out.lines.push(Vec::new());
    }
    out
}
