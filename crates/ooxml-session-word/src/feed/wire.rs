//! Owns: the changes feed as the host hands it on ([`hosted`], `FormatDoc::changes`): asked
//! of the document's own page engine, and written in the design's wire shape (section 2,
//! with the rulings' `moved`) -- `{version, state, session, token, since, full, behind?,
//! parts, blocks: {changed, came, gone}, pages?: {list?, changed: [{page, order?, groups:
//! {id: {dy, svg}}, moved: {id: dy}, removed, defs: {id: markup}, pictures}]}}` -- each
//! picture by its content address, its bytes beside the changes, once.
//!
//! Must not: lay out or paint but through the feed, or put a picture's bytes in the changes.

use super::{asked, Ask};
use crate::live_view::ViewError;
use crate::word::Word;
use ooxml_session::{FeedAnswer, FeedAsk};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::Value;

/// What changed in `word` after `ask`'s `since`, laid out by the document's own page engine.
///
/// # Errors
/// A refusal where the session lays the document out with no engine of its own; the feed's
/// (a version it does not lay out, past the limit on laying out).
pub(crate) fn hosted(word: &Word, ask: &FeedAsk<'_>) -> Result<FeedAnswer, ToolError> {
    let layout = word.own_pages().ok_or_else(|| {
        ToolError::refusal(
            Refusal::Refused,
            "the session lays out no pages: open the document in a session with page setup to read its changes \
             feed with pages, or ask without them (pages=false)",
            WayOut::one(Value::from(false)),
        )
        .at("pages")
    });
    let layout = match (layout, ask.pages) {
        (Ok(layout), _) => Some(layout),
        (Err(_), false) => None,
        (Err(refused), true) => return Err(refused),
    };
    let found = asked(
        &Ask {
            word,
            doc: ask.doc,
            layout: layout.as_deref(),
            nonce: ask.nonce,
            ports: ask.context,
            context: ask.call,
        },
        ask.since,
        ask.pages,
    )
    .map_err(|error| match error {
        ViewError::NotDrawn(tool) => tool,
        other => ToolError::internal(other.to_string(), "changes"),
    })?;
    Ok(ooxml_session::feed::wire(&found))
}
