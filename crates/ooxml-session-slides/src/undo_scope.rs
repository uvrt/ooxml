//! Owns: a deck's undo scopes ([`UndoScopes`]): a slide's parts and its layout's and
//! master's ([`ooxml_tools_slides::undo_scope::slide_scope`]), every layout and master the
//! parts every slide shares, a part's key (the part, a shape or anything in it) named by its
//! part. A scope given for a slide renumbered since is refused, both named
//! ([`crate::addresses::named`]).
//!
//! Must not: take back a step (the session does), or read a slide's content.

use crate::model::{DeckDoc, DeckKey};
use ooxml_session::UndoScopes;
use ooxml_slides::Deck;
use ooxml_store::KeySet;
use ooxml_tools::ToolError;
use ooxml_tools_slides::undo_scope::{slide_scope, template_parts};

/// A deck's undo scopes: its slides.
pub(crate) struct SlideScopes;

impl UndoScopes<DeckDoc> for SlideScopes {
    fn keys(&self, at: &DeckDoc, scope: &str) -> Result<KeySet<DeckKey>, ToolError> {
        let scope = crate::addresses::named(at.given(), scope, "scope")?;
        let deck = read(at)?;
        Ok(KeySet::of(slide_scope(&deck, &scope)?.into_iter().flat_map(whole)))
    }

    fn shared(&self, at: &DeckDoc) -> KeySet<DeckKey> {
        // (a deck whose templates cannot be read shares none: a step on them is then refused
        // as entangled with the later steps, if any, as any other)
        let parts = read(at).and_then(|deck| template_parts(&deck)).unwrap_or_default();
        KeySet::of(parts.into_iter().flat_map(whole))
    }

    fn name(&self, key: &DeckKey) -> Option<String> {
        key.part().map(str::to_owned)
    }
}

/// The keys of `part` as a whole: itself, and anything in it (a step that patched a shape of
/// it writes its content).
fn whole(part: String) -> [DeckKey; 2] {
    [DeckKey::Content(part.clone()), DeckKey::Part(part)]
}

/// The deck `at` holds.
fn read(at: &DeckDoc) -> Result<Deck, ToolError> {
    Deck::read(at.package().clone()).map_err(|e| ToolError::internal(e.to_string(), "session-slides:undo_scope"))
}
