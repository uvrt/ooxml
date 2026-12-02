//! Owns: what a deck's tool is handed ([`DeckCall`]: the deck at the version the call reads,
//! the name the call gives it, the tool and its arguments as the host took them), the
//! format's types ([`Slides`]), and the refusal of a tool or form not ported yet
//! ([`not_supported`], decision D1's shape).
//!
//! Must not: change the deck.

use ooxml_slides::Deck;
use ooxml_tools::problems::Problem;
use ooxml_tools::{FormatTypes, ToolError, WayOut};
use serde_json::{Map, Value};

/// The tools a deck is served by today, besides the session's history (`undo`): what a
/// not-supported refusal names as the way out.
pub const SERVED: [&str; 7] = [
    "open_document",
    "close_document",
    "read_blob",
    "undo",
    "find_text",
    "describe",
    "ppt_read_slides",
];

/// The deck format's types: a tool reads, and edits through, one [`DeckCall`].
#[derive(Debug, Clone, Copy)]
pub struct Slides;

impl FormatTypes for Slides {
    type Version<'a> = DeckCall<'a>;
    type Editing<'a> = DeckCall<'a>;
    type Tracked = ();
}

/// One call on a deck, as its handler is handed it.
#[derive(Debug, Clone, Copy)]
pub struct DeckCall<'a> {
    /// The deck at the version the call reads.
    pub deck: &'a Deck,
    /// The name the call gives the deck (its reply names it so).
    pub doc: &'a str,
    /// The tool called.
    pub tool: &'a str,
    /// Its arguments, as the host took them.
    pub arguments: &'a Map<String, Value>,
    /// The problems the deck opened with (`describe` lists them).
    pub baseline: &'a [Problem],
    /// The language new text takes where the deck states none: the call's locale's.
    pub language: &'a str,
    /// The host's limits on the reply.
    pub limits: &'a ooxml_tools::Limits,
}

/// The refusal of `call` as not supported yet: the tool, with its action where it has one
/// (`ppt_manage_slides move`), as the form; the tools a deck is served by as the way out.
/// Nothing was changed.
#[must_use]
pub fn not_supported(call: &DeckCall<'_>) -> ToolError {
    let form = match call.arguments.get("action").and_then(Value::as_str) {
        Some(action) => format!("{} {action}", call.tool),
        None => call.tool.to_owned(),
    };
    let way_out = WayOut::names(SERVED).unwrap_or_else(|| WayOut::one(Value::from(SERVED[0])));
    ToolError::not_supported(&format!("{form} on a deck"), way_out)
}

#[cfg(test)]
mod tests;
