//! Owns: a no-break space with spaces beside it, as PowerPoint lays it out
//! (`powerpoint/observations/text-line-count.json`, `no_break`): no line ends at those spaces, and
//! a word too wide for its line is broken by character after them as before them. A narrow no-break
//! space (U+202F) holds nothing: the line ends at the space beside it.
//!
//! Must not: place a unit on a line (the rule set does).

use super::{in_word, Unit};

/// The no-break space.
pub(super) const NO_BREAK_SPACE: char = '\u{a0}';

/// Makes the spaces beside a no-break space, and the word after them, one word with what stands
/// before them (`nbsp-space`, `space-nbsp`, `nbsp-2-spaces`).
pub(super) fn join_spaces(pieces: &mut [Unit]) {
    let spaces = |u: &Unit| !u.tab && u.is_spaces();
    let mut at = 0;
    while let Some(found) = pieces.iter().skip(at).position(spaces) {
        let first = at + found;
        at = first + pieces.iter().skip(first).take_while(|u| spaces(u)).count();
        let before = first.checked_sub(1).and_then(|i| pieces.get(i)?.text.chars().last());
        let after = pieces.get(at).and_then(|u| u.text.chars().next());
        if before != Some(NO_BREAK_SPACE) && after != Some(NO_BREAK_SPACE) {
            continue;
        }
        // with no word before them the spaces begin it
        let from = first + usize::from(!before.is_some_and(in_word));
        let to = at + usize::from(after.is_some_and(in_word));
        for unit in pieces.iter_mut().take(to).skip(from) {
            unit.joined = true;
        }
    }
    let mut word = 0;
    for unit in pieces {
        if unit.joined {
            unit.word = word;
        }
        word = unit.word;
    }
}
