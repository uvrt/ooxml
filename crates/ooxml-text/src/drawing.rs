//! Owns: DrawingML's rule set for the one line-filling loop ([`crate::fill`]), in `f64`
//! pixels as PowerPoint's reference (pptx2svg 0.3.10, ooxml-common's `drawingml.wrap`)
//! computes them, and the port it measures through ([`DrawingMeasure`]):
//! - a paragraph's pieces are its break units: a run of spaces, a Latin word, each East
//!   Asian character ([`crate::script::is_cjk`]), and a line break;
//! - kerning is charged across the join of two units of one run, never at a line's start;
//! - a line may end between two units kinsoku allows ([`crate::script`]) where it keeps at
//!   least two, else just before the unit past the edge;
//! - a unit past the edge (a sliver of tolerance allowed) ends the line; a run of spaces past
//!   the edge is dropped; the units carried to the next line, and the one past the edge,
//!   start it whatever their width;
//! - a unit that alone is too wide for its line is broken by character, with no tolerance
//!   and no kinsoku.
//!
//! Must not: know a paragraph's properties or styles (its input is runs with a size, a weight
//! and faces), or find a face (it reads widths through [`DrawingMeasure`]).

use crate::breaks::Line;
use crate::fill::{fill_line, LineRules, Placement};
use crate::script::{is_cjk, kinsoku_allows};

/// A sliver of tolerance on the available width, as a ratio of it.
pub const WRAP_TOLERANCE_RATIO: f64 = 1e-6;

/// A run's faces as the measure asks for them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Faces<'a> {
    /// The Latin face.
    pub latin: Option<&'a str>,
    /// The East Asian face.
    pub east_asian: Option<&'a str>,
}

/// What DrawingML's layout asks of a text measure, pixels.
pub trait DrawingMeasure: Send + Sync {
    /// The width of `text` at `size_pt`, px.
    fn width(&self, text: &str, size_pt: f64, bold: bool, faces: Faces<'_>) -> f64;
    /// What kerning takes off the join of `left`'s last character and `right`'s first, px.
    fn kern_between(&self, left: &str, right: &str, size_pt: f64, bold: bool, faces: Faces<'_>) -> f64;
    /// The line box, in ems.
    fn line_height_ratio(&self, faces: Faces<'_>) -> f64;
    /// The first baseline's depth below the line box's top, in ems.
    fn ascender_ratio(&self, faces: Faces<'_>) -> f64;
    /// The measured face's ascender and descender (positive), in ems, where it has a table
    /// (the Latin face's, else the East Asian one's).
    fn em_box(&self, _faces: Faces<'_>) -> Option<(f64, f64)> {
        None
    }
}

/// One run of a paragraph as the rule set reads it.
#[derive(Debug, Clone, Copy)]
pub struct DrawRun<'a> {
    /// Its text (`\n`: a line break).
    pub text: &'a str,
    /// The size it is measured at, points.
    pub size: f64,
    /// Bold.
    pub bold: bool,
    /// Its faces.
    pub faces: Faces<'a>,
}

/// A run's text on one line.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawSegment {
    /// The run's index.
    pub run: usize,
    /// The text.
    pub text: String,
}

fn is_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r')
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Space,
    Cjk,
    Latin,
}

/// A run's text cut into break units.
fn units(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut kind: Option<Kind> = None;
    for ch in text.chars() {
        let next = if is_space(ch) {
            Kind::Space
        } else if is_cjk(ch) {
            Kind::Cjk
        } else {
            Kind::Latin
        };
        if !current.is_empty() && (next == Kind::Cjk || kind != Some(next)) {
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
}

/// The running state of one DrawingML line.
#[derive(Debug, Clone, Copy, Default)]
pub struct State {
    x: f64,
    /// The width of the characters of a unit broken by character, summed as they are placed.
    split: f64,
    /// The last unit on the line that is not dropped.
    last: Option<usize>,
}

struct DrawingLines<'a> {
    runs: &'a [DrawRun<'a>],
    measure: &'a dyn DrawingMeasure,
    units: Vec<Unit>,
    available: f64,
    tolerance: f64,
    /// The units carried to this line from the last, and the one past the edge there: placed
    /// whatever their width.
    carried_until: Option<usize>,
}

impl DrawingLines<'_> {
    fn join(&self, previous: Option<usize>, j: usize) -> f64 {
        let (Some(p), Some(u)) = (previous.and_then(|p| self.units.get(p)), self.units.get(j)) else {
            return 0.0;
        };
        if p.run != u.run || p.text.is_empty() || u.text.is_empty() {
            return 0.0;
        }
        let Some(run) = self.runs.get(u.run) else {
            return 0.0;
        };
        self.measure
            .kern_between(&p.text, &u.text, run.size, run.bold, run.faces)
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
                    width: self.measure.width(&text, run.size, run.bold, run.faces),
                    text,
                    run: unit.run,
                    forced: false,
                    strict: true,
                    dropped: false,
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

    fn begin(&self, _start: usize, _first: bool) -> State {
        State::default()
    }

    fn forced(&self, j: usize) -> bool {
        self.units.get(j).is_some_and(|u| u.forced)
    }

    fn may_break(&self, _state: &State, start: usize, before: usize) -> bool {
        let Some(after) = self.units.get(before + 1).filter(|u| !u.dropped) else {
            return false;
        };
        // A line keeps at least two units where it ends anywhere but just before the unit
        // past the edge (which ends it when nothing else may).
        let mut kept = (start..=before)
            .rev()
            .filter(|&k| self.units.get(k).is_some_and(|u| !u.dropped));
        let (Some(previous), Some(_)) = (kept.next().and_then(|p| self.units.get(p)), kept.next()) else {
            return false;
        };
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
        let (width, strict, spaces) = (unit.width, unit.strict, unit.text.chars().all(is_space));
        let join = self.join(s.last, j);
        let carried = self.carried_until.is_some_and(|until| j <= until);
        if strict && !carried {
            if s.last.is_some() && s.split + join + width > self.available {
                return Placement::OverHere;
            }
            s.split += join + width;
        } else if !carried && s.x + join + width > self.available + self.tolerance {
            if s.last.is_none() {
                if spaces {
                    if let Some(u) = self.units.get_mut(j) {
                        u.dropped = true;
                    }
                    return Placement::Fits;
                }
                self.split(j);
                return Placement::Split;
            }
            if spaces {
                if let Some(u) = self.units.get_mut(j) {
                    u.dropped = true;
                }
            }
            return Placement::Over;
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
    let mut pieces = Vec::new();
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
                });
            }
            for unit in units(text) {
                pieces.push(Unit {
                    width: measure.width(&unit, run.size, run.bold, run.faces),
                    text: unit,
                    run: index,
                    forced: false,
                    strict: false,
                    dropped: false,
                });
            }
        }
    }
    if pieces.is_empty() {
        return vec![Vec::new()];
    }
    let available = available.max(1.0);
    let mut rules = DrawingLines {
        runs,
        measure,
        units: pieces,
        available,
        tolerance: available * WRAP_TOLERANCE_RATIO,
        carried_until: None,
    };
    let mut lines = Vec::new();
    let mut i = 0;
    while i < rules.len() {
        let line = fill_line(&mut rules, i, i == 0, 0);
        let on_line = segments(rules.units.get(line.start..line.end).unwrap_or(&[]));
        if line.forced || !on_line.is_empty() {
            lines.push(on_line);
        }
        i = line.end;
    }
    if lines.is_empty() {
        lines.push(Vec::new());
    }
    lines
}
