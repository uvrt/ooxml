//! Owns: [`Placer`], the port a reading tool asks where blocks are laid out through (the
//! host's layout of the version read: docx-agent's, phase PL step L4, until the session
//! holds the layout itself). The answers take their places in `word_inspect`'s reply as it is
//! written (its writer, `word_inspect::out`).
//!
//! Must not: lay out, or read the layout's internals: a placer answers in the reply's own
//! words (`placements` or `unknown`, as docx-agent's `state` writes them).

use serde_json::{Map, Value};

/// Where blocks are laid out, for the version a call reads.
pub trait Placer: Send + Sync {
    /// For each entry of `asked` -- a block's id, then the ids of the paragraphs it joins
    /// (the layout draws a joined paragraph's lines under the first one's id) -- the keys
    /// its block shows for where it is placed: `placements` (a list of pages, tops,
    /// bottoms, lines, stories and columns) or `unknown` (why, and the page it is after).
    /// `None` where the layout could not be read: the call then fails, and the host says
    /// why.
    fn place(&self, asked: &[Vec<String>]) -> Option<Vec<Map<String, Value>>>;
}
