//! Owns: [`Store::receive`], another editor's commit coming in (co-authoring refresh): made on
//! a version this store published (the one the other editor's save was made from), it is the
//! server's accepted version, so it always lands. The steps this store made since that
//! version which touch what it changed are taken back first (scoped undos, each a step of its
//! own that can be redone by hand) and named ([`HandedBack`]); the others stay, and the
//! commit is prepared on the head they leave and published as one step by a foreign caller
//! ([`Caller::foreign`]). It runs behind the gate, which keeps commits out and makes undo and
//! redo wait, so nothing but it changes the store until it has published; a transaction
//! prepared before it that read what it changed is refused at its commit
//! ([`crate::StoreError::ForeignChange`]).
//!
//! The take-backs are worked out on a copy of the store's books ([`super::sandbox`]) and
//! published with the commit, so that each is a version of its own whose change set is what
//! it changed. Strictly newest first: a step whose undo cannot be moved past what followed it
//! is taken back exactly (its "before") only once every step after it is taken back and no
//! older one; where an older one was taken back first, the work starts again with the step
//! that needed the tail taken back, from the start, with every step after it.
//!
//! Their save's base may be a version this store never published (its bytes are all the other
//! editor has, [`Store::receive_against`]): the steps weighed are then those since an anchor
//! the store keeps ([`Store::receive_anchor`]), and none older is ever taken back.
//!
//! Must not: decide what the other editor changed (the format does, in `touches` and
//! `prepare`), or refuse a commit that conflicts with this store's steps: those are handed
//! back instead (main's ruling for CF2: the server's version is the truth).

use super::sandbox::Sandbox;
use super::Store;
use crate::history::met;
use crate::txn::Ids;
use crate::{Caller, Committed, DocModel, Error, KeySet, ReadPredicate, Seq, Snapshot, StepInfo, StoreError, Txn};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A step of this store's taken back because another editor's commit changed what it
/// touched (or because it was entangled with one that did): the step as it was, and the
/// undo that took it back (redo it by hand with [`Store::redo_step`] of `step.step`).
#[derive(Debug)]
pub struct HandedBack<D: DocModel> {
    /// The step taken back.
    pub step: StepInfo<D::Key>,
    /// The head the undo was made on.
    pub previous: Snapshot<D>,
    /// The version the undo made.
    pub version: Snapshot<D>,
    /// The steps after it the undo renumbered, taking it from under them
    /// ([`crate::HistoryOutcome::renumbered`]); the step's own number is the one it had.
    pub renumbered: Vec<crate::Renumbered>,
}

/// What a preparation of another editor's commit made ([`Store::receive`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prepared {
    /// The change, ready to commit.
    Made,
    /// Nothing yet: what the change touches grew (a part it now takes whole), so the steps
    /// that touch it are taken back again before it is prepared again.
    Widened,
}

/// What another editor's commit did ([`Store::receive`]).
#[derive(Debug)]
pub struct Received<D: DocModel> {
    /// The commit: its version, the head it was published after, the keys it wrote.
    pub committed: Committed<D, ()>,
    /// This store's steps taken back first, newest first, as they were taken back.
    pub handed_back: Vec<HandedBack<D>>,
}

impl<D: DocModel> Store<D> {
    /// The version `seq`: the head, or one the history keeps with every step after it (its
    /// undo list's oldest step made on it or later); `None` otherwise.
    pub fn kept(&self, seq: Seq) -> Option<Snapshot<D>> {
        let head = self.snapshot();
        if head.seq() == seq {
            return Some(head);
        }
        self.lock_state().history.kept(seq)
    }

    /// Every version [`Store::kept`] finds, newest first: the head, then the versions the
    /// history keeps with every step after them.
    pub fn kept_versions(&self) -> Vec<Snapshot<D>> {
        let (head, kept) = {
            let state = self.lock_state();
            (self.snapshot(), state.history.kept_versions())
        };
        let newest = head.seq();
        std::iter::once(head)
            .chain(kept.into_iter().filter(|version| version.seq() < newest))
            .collect()
    }

    /// The oldest version [`Store::kept`] finds; the head where the history keeps no step.
    pub fn oldest_kept(&self) -> Seq {
        let state = self.lock_state();
        state.history.oldest_kept().unwrap_or_else(|| self.snapshot().seq())
    }

    /// The anchor of another editor's commit made on a version this store never published
    /// ([`Store::receive_against`]): the version the newest foreign commit undo can reach made
    /// (what came before it was weighed against the server's version then, and undo cannot
    /// take a step back past it), else the oldest kept ([`Store::oldest_kept`]).
    pub fn receive_anchor(&self) -> Seq {
        let foreign = {
            let state = self.lock_state();
            state.history.steps().iter().filter(|s| s.foreign).map(|s| s.step).max()
        };
        foreign.unwrap_or_else(|| self.oldest_kept())
    }

    /// Commit another editor's change, made on version `base`, as `editor` (a foreign
    /// caller). `touches` says whether one of this store's steps since `base` (with the
    /// conditions it read by that name no keys) touched what the change changes; `prepare`
    /// makes the change on the transaction's head, given `base`, or says that what it touches
    /// grew ([`Prepared::Widened`]). Neither may undo or redo on this store
    /// ([`StoreError::InReceive`]). [`Store::receive_against`] with `base` its own anchor.
    ///
    /// Each step since `base` that `touches`, and each later step entangled with one of
    /// those (it read or wrote what one wrote), is taken back by a scoped undo, newest first;
    /// then `prepare` runs on the head they leave, and the take-backs and the change are
    /// published. Commits wait for it behind the gate, undo and redo wait for it too.
    ///
    /// # Errors
    /// [`StoreError::NotKept`] when `base` is not kept with the steps after it; a take-back
    /// the history refuses (another editor's step in the way); what `prepare` returned;
    /// [`StoreError::ReceiveMoved`] (a bug).
    pub fn receive<E: From<Error<D>>>(
        &self,
        editor: &Caller,
        base: Seq,
        setup: &D::Setup,
        touches: impl Fn(&StepInfo<D::Key>, &[Arc<dyn ReadPredicate<D>>]) -> bool,
        prepare: impl Fn(&mut Txn<'_, D>, &Snapshot<D>) -> Result<Prepared, E>,
    ) -> Result<Received<D>, E> {
        let on = self.kept(base).ok_or(StoreError::NotKept { seq: base })?;
        self.receive_against(editor, base, on.doc(), setup, touches, |tx, _| prepare(tx, &on))
    }

    /// Commit another editor's change, made on `base` -- a version this store may never have
    /// published (their file's base as bytes) -- as `editor` (a foreign caller), weighing
    /// this store's steps since `anchor`, a version it keeps with every step after it
    /// ([`Store::receive_anchor`] where `base` is none of its own): steps older
    /// than `anchor` are never taken back. `touches` and `prepare` as [`Store::receive`]'s,
    /// `prepare` given `base`.
    ///
    /// # Errors
    /// [`StoreError::NotKept`] when `anchor` is not kept with the steps after it (checked
    /// behind the gate); as [`Store::receive`].
    pub fn receive_against<E: From<Error<D>>>(
        &self,
        editor: &Caller,
        anchor: Seq,
        base: &D,
        setup: &D::Setup,
        touches: impl Fn(&StepInfo<D::Key>, &[Arc<dyn ReadPredicate<D>>]) -> bool,
        prepare: impl Fn(&mut Txn<'_, D>, &D) -> Result<Prepared, E>,
    ) -> Result<Received<D>, E> {
        let start = self.clock.monotonic();
        let _gate = self.enter_receive();
        if self.kept(anchor).is_none() {
            return Err(StoreError::NotKept { seq: anchor }.into());
        }
        // the steps taken back from the start with every step after them, newest first
        let mut tails = BTreeSet::new();
        // Each plan but the last adds a step since `anchor` to `tails`, one not there before
        // (a step of it or after it is taken back strictly in order): the plans end, at most
        // one more than there are steps since `anchor`.
        let bound = self.steps().iter().filter(|s| s.step > anchor).count() + 1;
        let mut plans = 0;
        'plan: loop {
            plans += 1;
            debug_assert!(plans <= bound, "a receive planned its take-backs {plans} times");
            let mut sandbox = self.sandbox();
            let mut handed_back = Vec::new();
            let mut attempts = 0;
            loop {
                attempts += 1;
                match self.take_back_since(&mut sandbox, (anchor, base), &touches, &tails, &mut handed_back) {
                    Ok(()) => {}
                    Err(TakeBack::Tail(step)) => {
                        let new = tails.insert(step);
                        debug_assert!(new, "the tail of {step:?} was taken back from the start already");
                        continue 'plan;
                    }
                    Err(TakeBack::Refused(error)) => return Err(error.into()),
                }
                let mut tx = Txn::new(Arc::clone(sandbox.head()), Ids::Borrowed(&self.ids), setup).behind_gate();
                if prepare(&mut tx, base)? == Prepared::Widened {
                    continue;
                }
                self.swap_in(sandbox)?;
                // the head is the one it was prepared on, and nothing publishes beside it
                let done = self
                    .try_commit(editor, tx.into_parts(), true, None)
                    .map_err(|_| StoreError::ReceiveMoved)?;
                let committed = self.committed(done, (), attempts, true, start);
                return Ok(Received { committed, handed_back });
            }
        }
    }

    /// Take back on `sandbox`, newest first, the steps since `base` that `touches` (`on`: the
    /// version their change was made on), with
    /// every later step entangled with one of them and every step of `tails` with the steps
    /// after it, onto `handed_back` (what this plan took back in a round before, which a
    /// step's exact take-back counts as its own).
    fn take_back_since(
        &self,
        sandbox: &mut Sandbox<D>,
        (base, on): (Seq, &D),
        touches: &impl Fn(&StepInfo<D::Key>, &[Arc<dyn ReadPredicate<D>>]) -> bool,
        tails: &BTreeSet<Seq>,
        handed_back: &mut Vec<HandedBack<D>>,
    ) -> Result<(), TakeBack<D>> {
        let listed = sandbox.steps_with_conditions();
        let steps: Vec<_> = listed.into_iter().filter(|(s, _)| s.step > base).collect();
        let head = Arc::clone(sandbox.head());
        let mut taken: Vec<&StepInfo<D::Key>> = Vec::new();
        for (step, conditions) in steps.iter().filter(|(s, _)| !s.foreign) {
            // as the history finds a step entangled with a later one (`History::plan_undo`)
            let entangled = taken.iter().any(|t| {
                let written = t.writes.without(&t.merges);
                let mut with = written.intersection(&step.reads);
                let both = t.merges.intersection(&step.merges);
                with.extend(
                    &t.writes
                        .intersection(&step.writes)
                        .without_where(D::derived)
                        .without(&both),
                );
                with.extend(&met(conditions, &written, &[head.doc(), on]));
                !with.without_where(D::kept).is_empty()
            });
            let in_tail = tails.iter().any(|tail| *tail <= step.step);
            if in_tail || entangled || touches(step, conditions) {
                taken.push(step);
            }
        }
        // newest first; a step whose undo cannot be moved past a later one (keys apart, places
        // not) takes back every later step of this store's first, then is taken back again;
        // each with the step whose tail it went with
        let mut pending: Vec<(StepInfo<D::Key>, Option<Seq>)> = taken.into_iter().map(|s| (s.clone(), None)).collect();
        while let Some((step, tail_of)) = pending.pop() {
            let undone = match self.sandbox_op(sandbox, |history, head, journal| {
                history.plan_undo(Some(step.step), &KeySet::new(), head, journal)
            }) {
                Err(StoreError::Entangled { .. }) => {
                    let later: Vec<StepInfo<D::Key>> = sandbox
                        .steps()
                        .into_iter()
                        .filter(|s| s.step > step.step && !s.foreign)
                        .collect();
                    let cause = tail_of.unwrap_or(step.step);
                    if !later.is_empty() {
                        pending.push((step, tail_of));
                        pending.extend(later.into_iter().map(|s| (s, Some(cause))));
                        continue;
                    }
                    // its "before" holds every older step: exact only where none of those was
                    // taken back after it, else the tail goes from the start
                    if handed_back.iter().any(|h| h.step.step < step.step) {
                        return Err(TakeBack::Tail(cause));
                    }
                    let ours = taken_out(handed_back);
                    self.sandbox_op(sandbox, |history, _, journal| {
                        history.plan_undo_exact(step.step, &ours, journal)
                    })
                }
                other => other,
            }
            .map_err(TakeBack::Refused)?;
            handed_back.push(HandedBack {
                step,
                previous: undone.previous,
                version: undone.version,
                renumbered: undone.renumbered,
            });
        }
        Ok(())
    }
}

/// Why a round of take-backs stopped.
enum TakeBack<D: DocModel> {
    /// The history refused one.
    Refused(Error<D>),
    /// A step's exact take-back would follow an older one's: the step whose tail it went with
    /// (or the step itself), to take back from the start with every step after it.
    Tail(Seq),
}

/// The versions this plan took out or made: each step it took back and its undo's version,
/// from every round of it (a round before what the change touches grew included,
/// [`Prepared::Widened`]). Once only those follow a step, and no older step was taken back,
/// the head holds its "after"'s content and the step is taken back exactly.
fn taken_out<D: DocModel>(handed_back: &[HandedBack<D>]) -> BTreeSet<Seq> {
    handed_back
        .iter()
        .flat_map(|h| [h.step.step, h.version.seq()])
        .collect()
}
