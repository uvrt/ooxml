//! Owns: text that does not wrap (`bodyPr@wrap` none), broken at its line breaks and nowhere else
//! (`powerpoint/observations/windows/breaks.json`, decision text-breaks-2026-12-30).
//!
//! Must not: measure, or leave out white space: with no edge to end at, a line keeps all of it.

use super::{DrawSegment, Wrapped};

/// The lines of the texts `runs` where only their line breaks end one; a break at the end opens one
/// more ([`Wrapped::opened`]).
#[must_use]
pub fn at_breaks<'t>(runs: impl IntoIterator<Item = &'t str>) -> Wrapped {
    let mut out = Wrapped::default();
    let mut line: Vec<DrawSegment> = Vec::new();
    for (run, text) in runs.into_iter().enumerate() {
        for (part, text) in text.split('\n').enumerate() {
            if part > 0 {
                let at = out.lines.len();
                if line.is_empty() {
                    out.blank.push((at, vec![run]));
                } else {
                    out.breaks.push((at, run));
                }
                out.lines.push(std::mem::take(&mut line));
                out.opened = Some(run);
            }
            if !text.is_empty() {
                out.opened = None;
                line.push(DrawSegment {
                    run,
                    text: text.to_owned(),
                });
            }
        }
    }
    if line.is_empty() {
        out.blank.push((out.lines.len(), Vec::new()));
    }
    out.lines.push(line);
    out
}
