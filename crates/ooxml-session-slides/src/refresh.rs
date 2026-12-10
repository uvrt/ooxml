//! Owns: a deck's side of a co-authoring refresh ([`refreshed`]): another editor's file
//! opened, taken in through the store's receive (the steps it touched handed back first,
//! [`crate::arrival::Arrival`]), and the session's records told of each version it made, in
//! the session's terms.
//!
//! Must not: word a reply (the host does), or decide what is handed back (the store does).

use crate::arrival::{Arrival, Unlanded};
use crate::model::{DeckDoc, DeckKey};
use ooxml_opc::Package;
use ooxml_session::{store_error, FormatRefreshed, RefreshAsk, SessionError, Stored, TakenBack};
use ooxml_slides::Deck;
use ooxml_store::{Caller, KeySet, Prepared, Seq, StoreError};
use ooxml_tools::Meanwhile;
use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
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
    let planned = Arrival::plan(on.doc(), from);
    if planned.is_empty() {
        // their version is this one's base as it is: nothing comes in, nothing is handed back
        return Ok(FormatRefreshed {
            version: Stored::<DeckDoc>::any(store.snapshot()),
            changed: false,
            parts: Vec::new(),
            blocks: Vec::new(),
            handed_back: Vec::new(),
        });
    }
    // what our steps changed where theirs merges, read once the receive has closed its gate
    // (no step commits beside it from then on), not before: a step committed in between
    // would be missing from it and so counted as meeting theirs
    let since = OnceCell::new();
    let arrival = RefCell::new(planned);
    let received = store
        .receive(
            &Caller::foreign(asked.editor),
            base,
            &(),
            |step, conditions| {
                let arrival = arrival.borrow();
                let since = since.get_or_init(|| arrival.steps_since(store, base));
                arrival.touches(step, !conditions.is_empty(), since)
            },
            |tx, on| {
                let landed = arrival.borrow_mut().prepare(tx, on.doc());
                match landed {
                    Ok(()) => Ok(Prepared::Made),
                    // a slide whose shapes could not be placed: taken whole, and received again
                    Err(Unlanded::Unplaced(part)) => {
                        arrival.borrow_mut().widen(&part);
                        Ok(Prepared::Widened)
                    }
                    Err(Unlanded::Store(error)) => Err(error),
                }
            },
        )
        .map_err(failed)?;
    let arrival = arrival.into_inner();
    let committed = received.committed;
    let previous = committed.previous.filter(|_| committed.changed);
    let made = previous.as_ref().map(|previous| (previous, &committed.version));
    stored.arrived(&received.handed_back, made, asked.editor)?;
    let slides = slide_ids(&on.doc().package().clone(), &committed.version.doc().package().clone());
    let handed_back = received
        .handed_back
        .iter()
        .map(|h| TakenBack {
            number: h.step.number,
            caller: h.step.caller.as_deref().map(str::to_owned),
            blocks: blocks(&h.step.writes, &slides),
            undo: (h.version.seq().0, h.version.number()),
        })
        .collect();
    Ok(FormatRefreshed {
        changed: previous.is_some(),
        version: Stored::<DeckDoc>::any(committed.version),
        blocks: arrival.blocks(),
        parts: arrival.parts(),
        handed_back,
    })
}

/// Each slide part's `sldId` in either package.
fn slide_ids(a: &Package, b: &Package) -> BTreeMap<String, u32> {
    [a, b]
        .into_iter()
        .filter_map(|package| Deck::read(package.clone()).ok())
        .flat_map(|deck| {
            deck.slides()
                .iter()
                .map(|s| (ooxml_opc::name::normalize(&s.part), s.id))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The blocks among `keys`, a deck's as the tools address them: a shape of a slide by its
/// address (`<sldId>.<local>`), anything else of a part by the part's name.
fn blocks(keys: &KeySet<DeckKey>, slides: &BTreeMap<String, u32>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in keys.keys().into_iter().flatten() {
        let block = match key {
            DeckKey::Shape { part, local } => match slides.get(part) {
                Some(id) => format!("{id}.{local}"),
                None => part.clone(),
            },
            // (a writer of a shape writes its part's content too: named by the shape)
            DeckKey::Content(_) => continue,
            other => match other.part() {
                Some(part) => part.to_owned(),
                None => continue,
            },
        };
        if !out.contains(&block) {
            out.push(block);
        }
    }
    out.sort();
    out
}
