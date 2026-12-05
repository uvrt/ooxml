//! Owns: what a deck's tool is handed ([`DeckCall`]: the deck at the version the call reads,
//! the name the call gives it, the tool and its arguments as the host took them, the call's
//! date and the clock its fields read from it ([`DeckCall::clock`]), for an editing
//! call the deck's editor its edits run through ([`DeckCall::editor`]), and the session's
//! blobs and what a picture is placed with), the
//! format's types ([`Slides`]), and the refusal of a tool or form not ported yet
//! ([`not_supported`], decision D1's shape).
//!
//! Must not: change the deck but through its editor.

use crate::edit::DeckEditor;
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::Clock;
use ooxml_tools::problems::Problem;
use ooxml_tools::written::Written;
use ooxml_tools::{FormatTypes, ToolError, WayOut};
use serde_json::{Map, Value};
use std::fmt;

/// The tools a deck is served by today, besides the session's history (`undo`): what a
/// not-supported refusal names as the way out.
pub const SERVED: [&str; 18] = [
    "open_document",
    "close_document",
    "read_blob",
    "undo",
    "find_text",
    "replace_text",
    "describe",
    "ppt_read_slides",
    "ppt_design_facts",
    "ppt_set_text",
    "ppt_format_text",
    "ppt_add_shape",
    "ppt_add_connector",
    "ppt_set_shape",
    "ppt_arrange",
    "ppt_add_picture",
    "ppt_add_table",
    "ppt_edit_table",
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
#[derive(Clone, Copy)]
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
    /// The call's date (`2026-01-05T09:00:00Z`): the host's, else the session's clock, as a
    /// Word call's. A replay fixes it from its stream.
    pub date: &'a str,
    /// What its edits run through: the deck's store, or the host's batch's transaction
    /// (`None`: a reading call's, or a call made outside a session).
    pub editor: Option<&'a dyn DeckEditor>,
    /// Whether it runs as an op of a host's batch (whose checks say what each op would).
    pub batch: bool,
    /// The values the host wrote into its arguments for references (`{{d:...}}`).
    pub written: &'a [Written],
    /// The session's blobs, where the host hands them over (`ppt_add_picture`'s `image`).
    pub blobs: Option<&'a dyn ooxml_tools::blobs::Blobs>,
    /// What a call placing a picture reads beside the blobs: the application's asset
    /// catalogue, the bytes the session keeps, the faces an SVG's fallback is drawn with.
    pub pictures: ooxml_tools_pictures::PictureInputs<'a>,
}

impl fmt::Debug for DeckCall<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeckCall")
            .field("doc", &self.doc)
            .field("tool", &self.tool)
            .field("date", &self.date)
            .field("editing", &self.editor.is_some())
            .field("batch", &self.batch)
            .finish_non_exhaustive()
    }
}

impl DeckCall<'_> {
    /// The deck's editor, which an editing handler runs its edits through.
    ///
    /// # Errors
    /// An internal error for a call handed none (a reading call's).
    pub fn editor(&self) -> Result<&dyn DeckEditor, ToolError> {
        self.editor
            .ok_or_else(|| ToolError::internal(format!("{} was handed no editor", self.tool), "tools-slides:call"))
    }

    /// The moment the call's date names, which a slide's date and time fields show; the
    /// epoch where it names none (as a Word call's day).
    #[must_use]
    pub fn clock(&self) -> Clock {
        clock_at(self.date)
    }
}

/// The moment a call's date names (`2026-01-05T09:00:00Z`), which a slide's date and time
/// fields show; the epoch where it names none.
#[must_use]
pub fn clock_at(date: &str) -> Clock {
    clock_of(date).unwrap_or_else(|| Clock::from_unix(0))
}

/// `YYYY-MM-DDTHH:MM:SS`, the rest (a zone, a fraction) ignored.
fn clock_of(date: &str) -> Option<Clock> {
    let number = |from: usize, to: usize| -> Option<u32> {
        let digits = date.get(from..to)?;
        digits
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| digits.parse().ok())?
    };
    let separated = date.as_bytes().get(4..17).is_some_and(|b| {
        b.first() == Some(&b'-')
            && b.get(3) == Some(&b'-')
            && b.get(6) == Some(&b'T')
            && b.get(9) == Some(&b':')
            && b.get(12) == Some(&b':')
    });
    if !separated {
        return None;
    }
    let clock = Clock {
        year: i64::from(number(0, 4)?),
        month: number(5, 7)?,
        day: number(8, 10)?,
        hour: number(11, 13)?,
        minute: number(14, 16)?,
        second: number(17, 19)?,
    };
    let valid = (1..=12).contains(&clock.month)
        && (1..=31).contains(&clock.day)
        && clock.hour < 24
        && clock.minute < 60
        && clock.second < 60;
    valid.then_some(clock)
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
