//! Owns: a deck's side of a co-authoring refresh ([`refreshed`]): another editor's file
//! opened, taken in through the store's receive (the steps it touched handed back first,
//! [`crate::arrival::Arrival`]), and the session's records told of each version it made, in
//! the session's terms.
//!
//! Must not: word a reply (the host does), or decide what is handed back (the store does).

use crate::arrival::Arrival;
use crate::model::{DeckDoc, DeckKey};
use ooxml_opc::Package;
use ooxml_session::{store_error, FormatRefreshed, RefreshAsk, SessionError, Stored, TakenBack};
use ooxml_store::{Caller, KeySet, Prepared, Seq, StoreError};
use ooxml_tools::Meanwhile;
use std::sync::Arc;

/// `asked`'s file taken into the deck `stored` holds.
///
/// # Errors
/// A base not kept ([`SessionError::RefreshBase`]); a file that is not a package; a
/// take-back the history refuses (another editor's step in the way).
pub(crate) fn refreshed(stored: &Stored<DeckDoc>, asked: &RefreshAsk<'_>) -> Result<FormatRefreshed, SessionError> {
    let from = Package::open(Arc::clone(&asked.file), &asked.limits)?;
    let store = stored.store();
    let base = Seq(asked.base);
    let failed = |error| store_error::<DeckDoc>(error, Meanwhile::History);
    let on = store
        .kept(base)
        .ok_or_else(|| failed(StoreError::NotKept { seq: base }))?;
    let arrival = Arrival::plan(on.doc(), from);
    if arrival.is_empty() {
        // their version is this one's base as it is: nothing comes in, nothing is handed back
        return Ok(FormatRefreshed {
            version: Stored::<DeckDoc>::any(store.snapshot()),
            changed: false,
            parts: Vec::new(),
            blocks: Vec::new(),
            handed_back: Vec::new(),
        });
    }
    let presentation = arrival.presentation_steps(store, base);
    let received = store
        .receive(
            &Caller::foreign(asked.editor),
            base,
            &(),
            |step, conditions| arrival.touches(step, !conditions.is_empty(), &presentation),
            |tx, on| arrival.prepare(tx, on.doc()).map(|()| Prepared::Made),
        )
        .map_err(failed)?;
    let committed = received.committed;
    let previous = committed.previous.filter(|_| committed.changed);
    let made = previous.as_ref().map(|previous| (previous, &committed.version));
    stored.arrived(&received.handed_back, made, asked.editor)?;
    let handed_back = received
        .handed_back
        .iter()
        .map(|h| TakenBack {
            number: h.step.number,
            caller: h.step.caller.as_deref().map(str::to_owned),
            blocks: parts(&h.step.writes),
            undo: (h.version.seq().0, h.version.number()),
        })
        .collect();
    let parts = arrival.parts();
    Ok(FormatRefreshed {
        changed: previous.is_some(),
        version: Stored::<DeckDoc>::any(committed.version),
        blocks: parts.clone(),
        parts,
        handed_back,
    })
}

/// The parts among `keys`: a deck's blocks, until shapes are (D2).
fn parts(keys: &KeySet<DeckKey>) -> Vec<String> {
    keys.keys().map_or_else(Vec::new, |keys| {
        keys.iter()
            .filter_map(|key| match key {
                DeckKey::Part(part) => Some(part.clone()),
                DeckKey::Seen(_) | DeckKey::SlideIds => None,
            })
            .collect()
    })
}
