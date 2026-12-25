//! Owns: a deck's side of a co-authoring refresh ([`refreshed`]): another editor's file
//! opened, taken in through the store's receive (the steps it touched handed back first,
//! [`crate::arrival::Arrival`]), and the session's records told of each version it made, in
//! the session's terms. What their version and each step taken back changed is named as the
//! changes feed names it ([`changed_blocks`]): shapes, slides, layouts and masters by their
//! addresses, never a package part (those are the reply's `parts`).
//!
//! Their save's base may be a version this deck never had (its bytes, [`AskedBase::Foreign`]):
//! their change is then planned from it and merged onto the head, the steps since the oldest
//! version kept weighed ([`ooxml_store::Store::receive_against`]). Both files enter through
//! [`incoming`], which takes their redline copies out.
//!
//! Must not: word a reply (the host does), or decide what is handed back (the store does).

use crate::arrival::{Arrival, Unlanded};
use crate::model::DeckDoc;
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_session::{store_error, AskedBase, FormatRefreshed, RefreshAsk, SessionError, Stored, TakenBack};
use ooxml_slides::redline::{without_copies, Cleaned};
use ooxml_slides::touched::{touched, Entry};
use ooxml_slides::Deck;
use ooxml_store::{Caller, Prepared, Seq, Snapshot, StoreError};
use ooxml_tools::Meanwhile;
use std::cell::{OnceCell, RefCell};
use std::sync::Arc;

/// A file as it enters a refresh (their version, and the bytes of the version it was made
/// from), or a deck opened with a redline: the one place another editor's deck bytes come
/// in. Its redline copies are taken out always ([`without_copies`], user ruling, round 68:
/// a stale copy never becomes a slide here, redline or not); the file as it came is kept
/// beside.
///
/// # Errors
/// Bytes that are not a package; a deck whose copies cannot be taken out.
pub(crate) fn incoming(data: Arc<[u8]>, limits: &Limits) -> Result<Cleaned, SessionError> {
    let package = Package::open(data, limits)?;
    without_copies(&package).map_err(SessionError::format)
}

/// What a refresh that changed the deck went from and to, for the deck's redline: the head
/// before their version came in (our steps it handed back gone), after, and what their file
/// held.
pub(crate) struct Moved {
    /// The head before.
    pub(crate) before: Package,
    /// The head after.
    pub(crate) after: Package,
    /// Their file, its copies taken out.
    pub(crate) cleaned: Cleaned,
}

/// `asked`'s file taken into the deck `stored` holds, and where it changed the deck what it
/// went from and to.
///
/// # Errors
/// A base not kept ([`SessionError::RefreshBase`]); a file that is not a package; a
/// take-back the history refuses (another editor's step in the way).
pub(crate) fn refreshed(
    stored: &Stored<DeckDoc>,
    asked: &RefreshAsk<'_>,
) -> Result<(FormatRefreshed, Option<Moved>), SessionError> {
    let cleaned = incoming(Arc::clone(&asked.file), &asked.limits)?;
    let store = stored.store();
    let failed = |error| stored.refused(error);
    let (base, on, history_from) = based_on(stored, &asked.base)?;
    let mut planned = Arrival::plan_from(&on, cleaned.package.clone(), cleaned.raw.clone());
    asked.editor.clone_into(&mut planned.editor);
    if planned.is_empty() {
        // their version is this one's base as it is: nothing comes in, nothing is handed back
        let unchanged = FormatRefreshed {
            version: Stored::<DeckDoc>::any(store.snapshot()),
            changed: false,
            parts: Vec::new(),
            blocks: Vec::new(),
            renumbered: Vec::new(),
            handed_back: Vec::new(),
            history_from,
        };
        return Ok((unchanged, None));
    }
    // what our steps changed where theirs merges, read once the receive has closed its gate
    // (no step commits beside it from then on), not before: a step committed in between
    // would be missing from it and so counted as meeting theirs
    let since = OnceCell::new();
    let arrival = RefCell::new(planned);
    let received = store
        .receive_against(
            &Caller::foreign(asked.editor),
            base,
            &on,
            &(),
            |step, conditions| {
                let arrival = arrival.borrow();
                let since = since.get_or_init(|| arrival.steps_since(store, base));
                arrival.touches(step, !conditions.is_empty(), since)
            },
            |tx, on| {
                let landed = arrival.borrow_mut().prepare(tx, on);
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
    let handed_back = received
        .handed_back
        .iter()
        .map(|h| {
            Ok(TakenBack {
                number: h.step.number,
                caller: h.step.caller.as_deref().map(str::to_owned),
                blocks: changed_blocks(&h.previous, &h.version)?,
                undo: (h.version.seq().0, h.version.number()),
            })
        })
        .collect::<Result<_, SessionError>>()?;
    let blocks = match &previous {
        Some(previous) => changed_blocks(previous, &committed.version)?,
        None => Vec::new(),
    };
    let moved = previous.as_ref().map(|previous| Moved {
        before: previous.doc().package().clone(),
        after: committed.version.doc().package().clone(),
        cleaned,
    });
    let refreshed = FormatRefreshed {
        changed: previous.is_some(),
        version: Stored::<DeckDoc>::any(committed.version),
        blocks,
        parts: arrival.parts(),
        renumbered: arrival.renumbered,
        handed_back,
        history_from,
    };
    Ok((refreshed, moved))
}

/// The version their change is planned from, the one whose later steps are weighed, and for
/// a foreign base that one's seq (the reply's `history_from`).
///
/// # Errors
/// A base version not kept ([`SessionError::RefreshBase`]).
fn based_on(stored: &Stored<DeckDoc>, asked: &AskedBase) -> Result<(Seq, DeckDoc, Option<u64>), SessionError> {
    let store = stored.store();
    Ok(match asked {
        AskedBase::Version(seq) => {
            let base = Seq(*seq);
            let on = store
                .kept(base)
                .ok_or_else(|| store_error::<DeckDoc>(StoreError::NotKept { seq: base }, Meanwhile::History))?;
            (base, on.doc().clone(), None)
        }
        AskedBase::Foreign(package) => {
            let anchor = store.receive_anchor();
            (anchor, DeckDoc::opened(package.clone()), Some(anchor.0))
        }
    })
}

/// What going from `before` to `after` changed, as blocks, named as the changes feed names
/// them (`ooxml_slides::touched`): each shape changed, made or gone by its address
/// (`<sldId>.<local>`, `L<n>.<local>`, `M<n>.<local>`); a slide, layout or master that came or
/// went, or changed outside its shapes (its background, its notes, its comments), by its own
/// (`s:<sldId>`, `L<n>`, `M<n>`). A part that is none of these (`app.xml`, a theme, the
/// presentation's settings) names no block: the reply's `parts` lists it.
///
/// # Errors
/// A version that is not a deck.
fn changed_blocks(before: &Snapshot<DeckDoc>, after: &Snapshot<DeckDoc>) -> Result<Vec<String>, SessionError> {
    let read = |at: &Snapshot<DeckDoc>| Deck::read(at.doc().package().clone()).map_err(SessionError::format);
    let mut out: Vec<String> = Vec::new();
    for entry in touched(&read(before)?, &read(after)?) {
        let Entry::Sheet {
            address,
            made,
            shapes,
            created,
            removed,
            whole,
            notes,
            comments,
            ..
        } = entry
        else {
            continue;
        };
        if made.is_some() || whole || notes || comments {
            out.push(address);
        }
        out.extend(shapes.into_iter().chain(created).chain(removed));
    }
    out.sort();
    out.dedup();
    Ok(out)
}
