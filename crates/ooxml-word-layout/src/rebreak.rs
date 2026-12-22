//! Owns: a paragraph broken again while its pages are laid out (docx2svg's
//! `paginate.ParaSource` and `Para.set_lines`, `fit_width`, `plain`,
//! `move_hyphenated_word`): what its lines are broken from ([`ParaSource`]), its lines as
//! the paginator last broke them and what follows from them -- heights, breaks, notes,
//! anchors ([`Rebroken`]) -- and the view the paginator reads a paragraph's lines through,
//! the flow's or broken again ([`Lines`]).
//!
//! Must not: decide where a line goes (the paginator does), or keep anything between
//! layouts.

use crate::faces::Faces;
use crate::floating::{anchors_of, AnchorRef};
use crate::flow::ParaItem;
use crate::heights::LineHeight;
use crate::notes::flowed::{line_at, line_of_sources};
use crate::notes::NoteLines;
use crate::paragraph::{derive, line_height, LinesOf, MeasureContext, MeasuredParagraph};
use crate::wrap::{break_across, segments, Column, SegmentLine, Wrap};
use ooxml_base::{Locale, Q};
use ooxml_text::{break_from, Geometry, Line, Measured};
use ooxml_word_model::model::Paragraph;
use ooxml_word_model::{ResolvedParagraph, WordDocument};
use std::sync::Arc;

/// What a paragraph's lines are broken from, kept so that the paginator can break them
/// again: beside a drawing, in a column of another width, or before a hyphenated word Word
/// moves to the next page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParaSource {
    /// The paragraph.
    pub paragraph: Arc<Paragraph>,
    /// Its resolved formats.
    pub resolved: ResolvedParagraph,
    /// Where its lines start and end in its section's first column.
    pub geometry: Geometry,
    /// Its section has several columns.
    pub columns: bool,
    /// Its section's first column's width (twips), where its columns are of unequal
    /// widths: a line broken for a column other than the first carries that column's
    /// geometry. (Not the section itself: its paragraph ranges move with every paragraph
    /// added before it, which the lines do not read.)
    pub first_column: Option<i64>,
    /// Every footnote reference: its index in the text and the note's lines.
    pub notes: Vec<(i64, NoteLines)>,
}

impl ParaSource {
    /// Whether `other` breaks its paragraph's lines as this does, its paragraph perhaps at
    /// another place or with other bookmarks ([`Paragraph::lays_out_as`]).
    pub fn lays_out_as(&self, other: &ParaSource) -> bool {
        // Every field named, so that a new one is weighed here.
        let ParaSource {
            paragraph,
            resolved,
            geometry,
            columns,
            first_column,
            notes,
        } = self;
        (Arc::ptr_eq(paragraph, &other.paragraph) || paragraph.lays_out_as(&other.paragraph))
            && *resolved == other.resolved
            && *geometry == other.geometry
            && *columns == other.columns
            && *first_column == other.first_column
            && *notes == other.notes
    }
}

/// A line broken for a column other than its paragraph's first (one of unequal columns).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnLine {
    /// The column's width, twips.
    pub width: i64,
    /// The paragraph's geometry in that column.
    pub geometry: Arc<Geometry>,
}

/// What a line broken again carries beyond its pieces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineExtra {
    /// Broken for a column other than the first.
    pub column: Option<ColumnLine>,
    /// Beside drawings: its pieces in the segments the drawings leave (`WrappedLine`).
    pub segments: Vec<SegmentLine>,
    /// Moved down to the foot of the drawings it is beside, where no segment at its first
    /// place took text: its top.
    pub drop: Option<Q>,
}

impl LineExtra {
    /// Whether it was broken beside drawings (a `WrappedLine`).
    pub fn wrapped(&self) -> bool {
        !self.segments.is_empty() || self.drop.is_some()
    }
}

/// A paragraph's lines as the paginator broke them again, and what follows from them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rebroken {
    /// Its pieces and lines, each line's height and breaks.
    pub measured: Arc<MeasuredParagraph>,
    /// Per line, what it carries beyond its pieces.
    pub extra: Vec<LineExtra>,
    /// Its footnotes by line.
    pub notes: Vec<(usize, NoteLines)>,
    /// Its floating drawings by line.
    pub anchors: Vec<AnchorRef>,
    /// The first of its lines broken as a line of the whole column is, with every line
    /// after it.
    pub plain_from: usize,
}

/// A paragraph's lines as the paginator reads them: the flow's, or as broken again.
#[derive(Debug, Clone)]
pub enum Lines<'a> {
    /// As the flow broke them.
    Flow(&'a ParaItem),
    /// As the paginator broke them again.
    Again(Arc<Rebroken>),
}

impl Lines<'_> {
    /// The measure: pieces, lines, heights and breaks.
    pub fn measured(&self) -> &MeasuredParagraph {
        match self {
            Lines::Flow(p) => &p.measured,
            Lines::Again(r) => &r.measured,
        }
    }

    /// Each line's height.
    pub fn heights(&self) -> &[LineHeight] {
        &self.measured().heights
    }

    /// How many lines.
    pub fn count(&self) -> usize {
        self.heights().len()
    }

    /// The footnotes referenced on line `line`.
    pub fn notes_on(&self, line: usize) -> Vec<NoteLines> {
        let notes = match self {
            Lines::Flow(p) => &p.notes,
            Lines::Again(r) => &r.notes,
        };
        notes
            .iter()
            .filter(|(l, _)| *l == line)
            .map(|(_, n)| NoteLines::clone(n))
            .collect()
    }

    /// The floating drawings and their lines.
    pub fn anchors(&self) -> &[AnchorRef] {
        match self {
            Lines::Flow(p) => &p.anchors,
            Lines::Again(r) => &r.anchors,
        }
    }

    /// What line `line` carries beyond its pieces.
    pub fn extra(&self, line: usize) -> Option<&LineExtra> {
        match self {
            Lines::Flow(_) => None,
            Lines::Again(r) => r.extra.get(line),
        }
    }

    /// Where lines broken as lines of the whole column start.
    pub fn plain_from(&self) -> usize {
        match self {
            Lines::Flow(_) => 0,
            Lines::Again(r) => r.plain_from,
        }
    }
}

/// What breaking a paragraph again needs: the document and the faces.
#[derive(Clone, Copy)]
pub struct Breaker<'a> {
    /// The document.
    pub document: &'a WordDocument,
    /// The faces.
    pub faces: &'a dyn Faces,
    /// The locale.
    pub locale: &'a Locale,
    /// The decimal separator decimal stops line up.
    pub decimal: char,
}

impl Breaker<'_> {
    /// The lines the paragraph's rest from piece `start` breaks into -- in a column
    /// `width` twips wide where given (one of unequal columns), each carrying that
    /// column's geometry (`ParaSource.rest`).
    pub fn rest(
        &self,
        source: &ParaSource,
        pieces: &[ooxml_text::Piece],
        start: usize,
        first: bool,
        width: Option<i64>,
    ) -> Vec<(Line, LineExtra)> {
        match (width, source.first_column) {
            (Some(width), Some(_)) => {
                let geometry = Arc::new(crate::input::geometry(
                    self.document,
                    &source.resolved.paragraph,
                    width,
                    self.decimal,
                ));
                break_from(pieces, start, &geometry, first, source.columns, None)
                    .into_iter()
                    .map(|line| {
                        let column = Some(ColumnLine {
                            width,
                            geometry: Arc::clone(&geometry),
                        });
                        (
                            line,
                            LineExtra {
                                column,
                                ..LineExtra::default()
                            },
                        )
                    })
                    .collect()
            }
            _ => break_from(pieces, start, &source.geometry, first, source.columns, None)
                .into_iter()
                .map(|line| (line, LineExtra::default()))
                .collect(),
        }
    }

    /// The width (twips) of the column a line was broken for (`width_of`).
    pub fn width_of(source: &ParaSource, extra: Option<&LineExtra>) -> i64 {
        match (extra.and_then(|e| e.column.as_ref()), source.first_column) {
            (Some(column), _) => column.width,
            (None, Some(width)) => width,
            (None, None) => 0,
        }
    }

    /// `lines` taken as the paragraph's, everything that follows from them derived again
    /// (`set_lines`); `None` where a line's height cannot be measured.
    pub fn set_lines(
        &self,
        source: &ParaSource,
        current: &Lines<'_>,
        lines: Vec<(Line, LineExtra)>,
        plain_from: usize,
    ) -> Option<Rebroken> {
        let (text, extra): (Vec<Line>, Vec<LineExtra>) = lines.into_iter().unzip();
        let measured = Arc::new(Measured {
            pieces: current.measured().measured.pieces.clone(),
            lines: text,
        });
        let cx = MeasureContext {
            document: self.document,
            faces: self.faces,
            locale: self.locale,
        };
        let of = LinesOf {
            paragraph: &source.paragraph,
            resolved: &source.resolved,
            columns: source.columns,
        };
        let derived = derive(&cx, &of, measured, Arc::clone(&current.measured().geometry)).ok()?;
        let line_of = line_of_sources(&derived.measured.pieces, &derived.measured.lines);
        let count = derived.measured.lines.len();
        let mut notes: Vec<(usize, NoteLines)> = source
            .notes
            .iter()
            .map(|(at, laid)| (line_at(&line_of, *at, count), NoteLines::clone(laid)))
            .collect();
        notes.sort_by_key(|(line, _)| *line);
        let anchors = anchors_of(&source.paragraph, &derived);
        Some(Rebroken {
            measured: Arc::new(derived),
            extra,
            notes,
            anchors,
            plain_from,
        })
    }

    /// The paragraph's lines as they stand, each with what it carries.
    fn current(current: &Lines<'_>) -> Vec<(Line, LineExtra)> {
        let lines = &current.measured().measured.lines;
        lines
            .iter()
            .enumerate()
            .map(|(k, l)| (*l, current.extra(k).cloned().unwrap_or_default()))
            .collect()
    }

    /// The paragraph broken again from line `line` on for a column `width` twips wide,
    /// where its lines were broken for another (`fit_width`); `None` where nothing changes.
    pub fn fit_width(&self, source: &ParaSource, current: &Lines<'_>, line: usize, width: i64) -> Option<Rebroken> {
        source.first_column?;
        let lines = Breaker::current(current);
        let (at, extra) = lines.get(line)?;
        if Breaker::width_of(source, Some(extra)) == width {
            return None;
        }
        let pieces = &current.measured().measured.pieces;
        let mut out: Vec<(Line, LineExtra)> = lines.get(..line).unwrap_or_default().to_vec();
        out.extend(self.rest(source, pieces, at.start, line == 0, Some(width)));
        self.set_lines(source, current, out, current.plain_from())
    }

    /// The paragraph broken again from line `line` on as lines of the whole column, where
    /// an earlier placement broke them beside a drawing (`plain`).
    pub fn plain(&self, source: &ParaSource, current: &Lines<'_>, line: usize) -> Option<Rebroken> {
        if current.plain_from() <= line {
            return None;
        }
        let lines = Breaker::current(current);
        let pieces = &current.measured().measured.pieces;
        let start = lines.get(line).map_or(pieces.len(), |(l, _)| l.start);
        let mut out: Vec<(Line, LineExtra)> = lines.get(..line).unwrap_or_default().to_vec();
        out.extend(self.rest(source, pieces, start, line == 0, None));
        self.set_lines(source, current, out, line)
    }

    /// Line `line` ends a page in an automatic hyphen and Word moves only the word: the
    /// line ends before the word, and the paragraph is broken again from it
    /// (`move_hyphenated_word`); `None` where the word is the whole line.
    pub fn move_hyphenated_word(&self, source: &ParaSource, current: &Lines<'_>, line: usize) -> Option<Rebroken> {
        let lines = Breaker::current(current);
        let (broken, _) = lines.get(line)?;
        let pieces = &current.measured().measured.pieces;
        let mut k = broken.end.checked_sub(1)?;
        while k > broken.start && !pieces.get(k - 1).is_some_and(|p| p.ch.is_whitespace()) {
            k -= 1;
        }
        if k <= broken.start {
            return None;
        }
        let kept = Line {
            start: broken.start,
            end: k,
            forced: false,
            emergency: false,
            hyphenated: false,
        };
        let mut out: Vec<(Line, LineExtra)> = lines.get(..line).unwrap_or_default().to_vec();
        out.push((kept, LineExtra::default()));
        out.extend(self.rest(source, pieces, k, false, None));
        self.set_lines(source, current, out, current.plain_from().max(line + 1))
    }

    /// One line's height on its own, the paragraph's first where `first`.
    pub fn height(
        &self,
        source: &ParaSource,
        pieces: &[ooxml_text::Piece],
        line: &Line,
        first: bool,
    ) -> Option<LineHeight> {
        let cx = MeasureContext {
            document: self.document,
            faces: self.faces,
            locale: self.locale,
        };
        let of = LinesOf {
            paragraph: &source.paragraph,
            resolved: &source.resolved,
            columns: source.columns,
        };
        line_height(&cx, &of, pieces, line, first)
    }

    /// Line `beside.number` broken beside the drawings `wraps` it reaches into, taken
    /// with the lines after it as the paragraph's, and where its top is -- lower than `y`
    /// where no segment at `y` took text and it went down to the foot of the drawings it
    /// is beside (`fit_beside`).
    pub fn fit_beside(
        &self,
        source: &ParaSource,
        current: &Lines<'_>,
        beside: &Beside<'_>,
        y: Q,
    ) -> (Q, Option<Rebroken>) {
        let number = beside.number;
        let lines = Breaker::current(current);
        let pieces = &current.measured().measured.pieces;
        let n = pieces.len();
        let Some((old, old_extra)) = lines.get(number) else {
            return (y, None);
        };
        let start = old.start;
        let first = number == 0;
        let plain = if start >= n {
            Line {
                start: n,
                end: n,
                forced: false,
                emergency: false,
                hyphenated: false,
            }
        } else {
            let hyphens = u32::from(start > 0 && pieces.get(start - 1).is_some_and(|p| p.auto));
            ooxml_text::break_line(pieces, start, &source.geometry, first, hyphens)
        };
        let Some((y, moved, mut found_line)) = self.line_beside(source, pieces, (start, first), plain, beside, y)
        else {
            return (y, None);
        };
        found_line.1.drop = moved;
        let (line, extra) = found_line;
        if !extra.wrapped()
            && !old_extra.wrapped()
            && (old.start, old.end) == (line.start, line.end)
            && current.plain_from() <= number
        {
            return (y, None);
        }
        let ends_newline = line.forced && pieces.last().is_some_and(|p| p.ch == '\n');
        let tail = if line.end < n || ends_newline {
            self.rest(source, pieces, line.end, false, None)
        } else {
            Vec::new()
        };
        let plain_from = if extra.wrapped() { number + 1 } else { number };
        let mut out: Vec<(Line, LineExtra)> = lines.get(..number).unwrap_or_default().to_vec();
        out.push((line, extra));
        out.extend(tail);
        (y, self.set_lines(source, current, out, plain_from))
    }

    /// Where line `at.0` (the paragraph's first where `at.1`) goes beside the drawings:
    /// its top, how far it went down, and the line broken across the segments (`plain`
    /// where it is beside none); `None` where its height cannot be measured.
    fn line_beside(
        &self,
        source: &ParaSource,
        pieces: &[ooxml_text::Piece],
        at: (usize, bool),
        plain: Line,
        beside: &Beside<'_>,
        y: Q,
    ) -> Option<(Q, Option<Q>, (Line, LineExtra))> {
        let (start, first) = at;
        let wrapped = |line: Line, parts: Vec<SegmentLine>| {
            (
                line,
                LineExtra {
                    segments: parts,
                    ..LineExtra::default()
                },
            )
        };
        let reach = |h: &LineHeight| -> Q {
            if beside.column.mode15 {
                (h.pitch() - h.multiple_extra()).value()
            } else {
                h.pitch().value() + if beside.last { beside.after } else { Q::from_integer(0) }
            }
        };
        let (mut y, mut moved) = (y, None);
        let mut found_line: (Line, LineExtra) = (plain, LineExtra::default());
        for _ in 0..64 {
            let height = self.height(source, pieces, &plain, first)?;
            let top = y + beside.above;
            let text = top + (height.pitch() - height.multiple_extra()).value();
            let (segs, by) = segments(beside.wraps, (y, top + reach(&height), Some(text)), &beside.column);
            let Some(segs) = segs else { break };
            if let Some((line, parts)) = break_across(pieces, start, &segs, &source.geometry, first) {
                found_line = wrapped(line, parts);
                let again = self.height(source, pieces, &line, first);
                if let Some(again) = again.filter(|a| a.pitch() != height.pitch()) {
                    // The line's own height, not the whole column's, says what it is beside.
                    let text = top + (again.pitch() - again.multiple_extra()).value();
                    let (others, _) = segments(beside.wraps, (y, top + reach(&again), Some(text)), &beside.column);
                    match others {
                        None => found_line = (plain, LineExtra::default()),
                        Some(others) if others != segs => {
                            if let Some((line, parts)) = break_across(pieces, start, &others, &source.geometry, first) {
                                found_line = wrapped(line, parts);
                            }
                        }
                        Some(_) => {}
                    }
                }
                break;
            }
            let below = by.iter().map(|w| w.bottom).min();
            match below {
                Some(below) if below > y => {
                    y = below;
                    moved = Some(below);
                }
                _ => break,
            }
        }
        Some((y, moved, found_line))
    }
}

/// A line to break beside drawings: its number, whether it is its paragraph's last and
/// its space after (exact px), the drawings and the text column.
pub struct Beside<'w> {
    /// The line.
    pub number: usize,
    /// It is its paragraph's last.
    pub last: bool,
    /// Its paragraph's space after, px.
    pub after: Q,
    /// What of the space over it goes beside the drawings with it, px (its top is this far
    /// below where it is broken).
    pub above: Q,
    /// The drawings text wraps beside on its page.
    pub wraps: &'w [Wrap],
    /// The text column.
    pub column: Column,
}
