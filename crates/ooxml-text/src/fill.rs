//! Owns: the one line-filling loop -- greedy first fit over a paragraph's pieces: at each
//! piece, note the place a line may end before it, end the line at a forced break, place the
//! piece, and where it runs past the edge end the line at the last place noted the rule set
//! allows, else just before the piece (an emergency break). What a piece is, how wide, where
//! a line may end, what counts as past the edge, and the arithmetic lengths are measured in
//! (Word's exact [`crate::Units`], DrawingML's `f64` pixels) are the rule set's
//! ([`LineRules`]): Word's compatibility rules ([`crate::breaks`]) and DrawingML's
//! ([`crate::drawing`]) are the two.
//!
//! Must not: measure, or know a rule set's pieces.

use crate::breaks::Line;

/// What placing a piece did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// It is on the line.
    Fits,
    /// It runs past the edge: the line ends before it (at a place noted, or just before it).
    Over,
    /// It runs past the edge and may not end the line anywhere but just before it.
    OverHere,
    /// The rule set replaced it by smaller pieces (DrawingML's word too long for a line, by
    /// character): place again at the same index.
    Split,
}

/// A rule set the loop fills lines under.
pub trait LineRules {
    /// What the rule set remembers of a place a line may end.
    type Candidate: Copy;
    /// The running state of one line (its pen position in the rule set's arithmetic).
    type State;

    /// How many pieces there are (a [`Placement::Split`] may add some).
    fn len(&self) -> usize;
    /// Whether there are none.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The state of a line starting at piece `start`, the paragraph's first where `first`.
    fn begin(&self, start: usize, first: bool) -> Self::State;
    /// Whether piece `j` is a break that ends its line.
    fn forced(&self, j: usize) -> bool;
    /// Whether a line starting at `start` may end between pieces `before` and `before + 1`.
    fn may_break(&self, state: &Self::State, start: usize, before: usize) -> bool;
    /// That place, noted with the line as it stands; `None` where it may not end there after
    /// all (Word: a soft hyphen whose hyphen does not fit).
    fn candidate(&self, state: &mut Self::State, before: usize) -> Option<Self::Candidate>;
    /// Place piece `j` of a line starting at `start`.
    fn place(&mut self, state: &mut Self::State, j: usize, start: usize) -> Placement;
    /// Where a line ending at `candidate` ends (one past its last piece), and whether at a
    /// hyphen; `None` where the rule set does not take it (Word: an automatic hyphen it
    /// does not allow). Piece `over` is the one past the edge.
    fn take(
        &self,
        state: &Self::State,
        candidate: &Self::Candidate,
        over: usize,
        hyphens: u32,
    ) -> Option<(usize, bool)>;
    /// The line `line` was ended at piece `over`, past the edge.
    fn ended(&mut self, _line: &Line, _over: usize) {}
}

/// One line from piece `start`, the paragraph's first where `first`; `hyphens`: how many
/// lines in a row before it end in an automatic hyphen.
pub fn fill_line<R: LineRules>(rules: &mut R, start: usize, first: bool, hyphens: u32) -> Line {
    let mut state = rules.begin(start, first);
    let mut candidates: Vec<R::Candidate> = Vec::new();
    let mut j = start;
    while j < rules.len() {
        if j > start && rules.may_break(&state, start, j - 1) {
            if let Some(candidate) = rules.candidate(&mut state, j - 1) {
                candidates.push(candidate);
            }
        }
        if rules.forced(j) {
            return Line {
                forced: true,
                ..Line::new(start, j + 1)
            };
        }
        let placement = rules.place(&mut state, j, start);
        let line = match placement {
            Placement::Fits => {
                j += 1;
                continue;
            }
            Placement::Split => continue,
            Placement::Over => candidates
                .iter()
                .rev()
                .find_map(|c| rules.take(&state, c, j, hyphens))
                .map(|(end, hyphenated)| Line {
                    hyphenated,
                    ..Line::new(start, end)
                }),
            Placement::OverHere => None,
        };
        let line = line.unwrap_or(Line {
            emergency: true,
            ..Line::new(start, j)
        });
        rules.ended(&line, j);
        return line;
    }
    Line::new(start, rules.len())
}
