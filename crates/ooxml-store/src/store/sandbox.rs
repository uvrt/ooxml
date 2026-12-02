//! Owns: a receive's working copy of the store's books ([`Sandbox`]): the history, the
//! journal, the numbers and a head of its own, on which [`crate::Store::receive`] works out
//! its take-backs and prepares the other editor's change before any of it is published; and
//! swapping the copy in, under one hold of the commit lock, once it is right.
//!
//! Must not: publish a version before the swap, or swap in a copy made from a state that
//! moved since (refused as [`StoreError::ReceiveMoved`]).

use super::{Books, Gate, Store};
use crate::history::{History, Planned};
use crate::journal::Journal;
use crate::sync::current;
use crate::{DocModel, Error, HistoryOutcome, Snapshot, StepInfo, StoreError};
use std::sync::Arc;
use std::time::Duration;

/// The store's books as a receive works on them: copied from the store (steps, versions and
/// change sets shared), changed by its take-backs, published only by [`Store::swap_in`].
pub(crate) struct Sandbox<D: DocModel> {
    history: History<D>,
    journal: Journal<D>,
    numbered: u64,
    /// The head as the take-backs left it.
    head: Snapshot<D>,
    /// The store's head when the copy was made: the swap checks it is still the head.
    start: Snapshot<D>,
    /// How many versions the take-backs made.
    made: u32,
}

impl<D: DocModel> Sandbox<D> {
    /// The head as the take-backs left it.
    pub(crate) fn head(&self) -> &Snapshot<D> {
        &self.head
    }

    /// The steps undo can reach, as the take-backs left them.
    pub(crate) fn steps(&self) -> Vec<StepInfo<D::Key>> {
        self.history.steps()
    }

    /// [`Sandbox::steps`] with the conditions each read by.
    pub(crate) fn steps_with_conditions(&self) -> Vec<crate::history::Conditioned<D>> {
        self.history.steps_with_conditions()
    }
}

impl<D: DocModel> Store<D> {
    /// Close the gate for a receive: no commit publishes, and no undo or redo runs, until
    /// the returned guard is dropped (each waits for it); readers go on.
    pub(super) fn enter_receive(&self) -> Gate<'_, D> {
        let mut state = self.close_gate();
        state.receiving = Some(current().id());
        drop(state);
        Gate { store: self }
    }

    /// A copy of the books to work on, with the head.
    pub(super) fn sandbox(&self) -> Sandbox<D> {
        let state = self.lock_state();
        let head = self.head.load();
        Sandbox {
            history: state.history.clone(),
            journal: state.journal.clone(),
            numbered: state.numbered,
            head: Arc::clone(&head),
            start: head,
            made: 0,
        }
    }

    /// An undo worked out by `plan` on the copy, and recorded there as
    /// [`Store::history_op`] records one in the store.
    pub(super) fn sandbox_op(
        &self,
        sandbox: &mut Sandbox<D>,
        plan: impl FnOnce(&History<D>, &Snapshot<D>, &Journal<D>) -> Result<Planned<D>, Error<D>>,
    ) -> Result<HistoryOutcome<D>, Error<D>> {
        let planned = plan(&sandbox.history, &sandbox.head, &sandbox.journal)?;
        let head = Arc::clone(&sandbox.head);
        let mut books = Books {
            history: &mut sandbox.history,
            journal: &mut sandbox.journal,
            numbered: &mut sandbox.numbered,
        };
        let (outcome, garbage) = self.publish_planned(&mut books, &head, planned);
        drop(garbage);
        sandbox.head = Arc::clone(&outcome.version);
        sandbox.made += 1;
        Ok(outcome)
    }

    /// Publish the copy: its books become the store's and its head the head, under one hold
    /// of the commit lock.
    ///
    /// # Errors
    /// [`StoreError::ReceiveMoved`] when the head is no longer the one the copy was made
    /// from (nothing changed).
    pub(super) fn swap_in(&self, sandbox: Sandbox<D>) -> Result<(), Error<D>> {
        let Sandbox {
            history,
            journal,
            numbered,
            head,
            start,
            made,
        } = sandbox;
        let mut state = self.lock_state();
        if !Arc::ptr_eq(&self.head.load(), &start) {
            return Err(StoreError::ReceiveMoved);
        }
        let history = std::mem::replace(&mut state.history, history);
        let journal = std::mem::replace(&mut state.journal, journal);
        state.numbered = numbered;
        self.head.store(head);
        drop(state);
        // the store's books as they were, freed outside the lock
        drop((history, journal));
        for _ in 0..made {
            self.counts.committed(Duration::ZERO);
        }
        Ok(())
    }
}
