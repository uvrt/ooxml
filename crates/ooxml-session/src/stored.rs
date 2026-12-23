//! Owns: a document's versions as every format keeps them (design phase 3, section 3):
//! [`Stored`], over the store of a format's model -- the head (for the thread whose step
//! group holds the document, the version its ops left), numbered states, undo and redo and a
//! caller's own undo and redo ([`crate::history`]'s rule), who made each step
//! ([`crate::owners`]), the state numbers a host goes on from, step groups -- and
//! [`StoredDoc`], the same erased, as the session reads any document's. A format supplies
//! only its model and what holds the model's store ([`Holds`]: the store itself, or Word's
//! editor), and is told as its versions are made and numbered ([`Holds::noted`],
//! [`Holds::numbered`]).
//!
//! Must not: know a format's model or state beyond [`Holds`], word a reply, or plan an undo
//! itself (the store does).

use crate::batch_run::{BatchCommitted, BatchOps, BatchRefused, OpRan};
use crate::format::AnyVersion;
use crate::history::{numbers_of, Direction, Numbers};
use crate::model::PackageDoc;
use crate::owners::{OwnUndo, Owners, StepOwner};
use crate::refs::ScopedStep;
use crate::SessionError;
use ooxml_opc::Package;
use ooxml_store::{
    AttemptState, Caller, DocModel, Error, HandedBack, HistoryOutcome, InOp, KeySet, LockTimes, OpTxn, Seq, Snapshot,
    StepInfo, Store, StoreError, StoreStats, Txn, TxnMark, TxnOwner,
};
use ooxml_tools::{Meanwhile, ToolError};
use std::marker::PhantomData;
use std::sync::Arc;

/// Who made a version, as a format is told it ([`Holds::noted`]).
#[derive(Debug, Clone, Copy)]
pub struct StepBy<'a> {
    /// The caller's key (`None`: the session's own).
    pub caller: Option<&'a str>,
    /// The tool that made it (`None`: none named).
    pub tool: Option<&'a str>,
    /// An undo, redo or a step group's revert, which brings back a state kept.
    pub history: bool,
}

/// What a run of undos or redos did ([`StoredDoc::history`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// How many were done.
    pub count: usize,
    /// The version the last one published, `(seq, state number)`; `None` where none was
    /// done.
    pub last: Option<(u64, u64)>,
    /// A run by scope: each step it took back (or brought back) in states
    /// ([`ScopedStep`]), in order; empty for any other run.
    pub scoped: Vec<ScopedStep>,
}

/// A format whose undo takes a scope (ooxml-edit's `undo_scope` and `undo_shared`: a deck's
/// slide): what a scope names, what every scope shares, and the names a reply gives keys.
pub trait UndoScopes<D: DocModel>: Send + Sync {
    /// The keys `scope` names on `at`: a scoped undo takes back the latest step that wrote
    /// one, a scoped redo brings back the latest such step a scoped undo took back.
    ///
    /// # Errors
    /// The format's refusal of the scope (no such page), at `scope`.
    fn keys(&self, at: &D, scope: &str) -> Result<KeySet<D::Key>, ToolError>;

    /// The keys every scope shares on `at` (a template every page is drawn from): a step
    /// that wrote one is no one scope's to take back.
    fn shared(&self, at: &D) -> KeySet<D::Key>;

    /// `key`'s name as a reply names it (a part's name); `None` for one it does not name.
    fn name(&self, key: &D::Key) -> Option<String>;
}

/// An undo's scope, as the format reads it ([`UndoScopes`]).
struct Scope<'s, D: DocModel> {
    /// The scope as given.
    text: &'s str,
    scopes: &'s dyn UndoScopes<D>,
    keys: KeySet<D::Key>,
    shared: KeySet<D::Key>,
}

impl<D: DocModel> Scope<'_, D> {
    /// `keys`' names, sorted.
    fn names(&self, keys: &KeySet<D::Key>) -> Vec<String> {
        let mut names: Vec<String> = keys
            .keys()
            .map(|keys| keys.iter().filter_map(|key| self.scopes.name(key)).collect())
            .unwrap_or_default();
        names.sort();
        names.dedup();
        names
    }

    /// `step` cannot be taken back (`undone`: brought back) alone: `overlap` is in the way.
    fn entangled(&self, step: &StepInfo<D::Key>, overlap: &KeySet<D::Key>, by_all: bool, undone: bool) -> SessionError {
        let parts = self.names(&step.writes);
        let shared = match overlap {
            KeySet::Everything => parts.clone(),
            keys => self.names(keys),
        };
        SessionError::ScopeEntangled {
            scope: self.text.to_owned(),
            parts,
            shared,
            by_all,
            undone,
        }
    }
}

/// What holds a format's store of the model `D`, told as the store's versions are made.
pub trait Holds<D: DocModel>: Send + Sync + 'static {
    /// The store.
    fn store(&self) -> &Store<D>;

    /// The package of a version of the model.
    fn package(doc: &D) -> &Package;

    /// The version `version` was made from `previous` by `by` (another editor's version
    /// come in, an undo or redo, a step group's revert), changing the document. Nothing by
    /// default.
    ///
    /// # Errors
    /// The format's, when it cannot read the versions.
    fn noted(&self, previous: &Snapshot<D>, version: &Snapshot<D>, by: StepBy<'_>) -> Result<(), SessionError> {
        let _ = (previous, version, by);
        Ok(())
    }

    /// The version `seq` ended a step whose state is numbered `number`. Nothing by default.
    fn numbered(&self, seq: u64, number: u64) {
        let _ = (seq, number);
    }

    /// The format's undo scopes; `None` (the default) where it undoes document-wide only.
    fn undo_scopes(&self) -> Option<&dyn UndoScopes<D>> {
        None
    }
}

impl Holds<PackageDoc> for Store<PackageDoc> {
    fn store(&self) -> &Store<PackageDoc> {
        self
    }

    fn package(doc: &PackageDoc) -> &Package {
        doc.package()
    }
}

/// A document's versions, history and step owners, over the store `H` holds.
pub struct Stored<D: DocModel, H: Holds<D> = Store<D>> {
    held: H,
    owners: Owners,
    model: PhantomData<fn() -> D>,
}

impl<D: DocModel, H: Holds<D>> Stored<D, H> {
    /// The versions `held` holds, no step owned yet.
    #[must_use]
    pub fn new(held: H) -> Self {
        Self {
            held,
            owners: Owners::default(),
            model: PhantomData,
        }
    }

    /// What holds the store.
    #[must_use]
    pub fn held(&self) -> &H {
        &self.held
    }

    /// The store.
    #[must_use]
    pub fn store(&self) -> &Store<D> {
        self.held.store()
    }

    /// The head.
    #[must_use]
    pub fn head(&self) -> Snapshot<D> {
        self.store().snapshot()
    }

    /// `snapshot` erased.
    pub fn any(snapshot: Snapshot<D>) -> AnyVersion {
        AnyVersion::of(snapshot, H::package)
    }

    /// Another editor's version came in (a co-authoring refresh): `previous` the head it
    /// was published after, `version` it, made by `editor`; and the undos that took back the
    /// steps it touched first. The format told of each, and of the numbers they keep and
    /// the steps after them renumbered (their owners kept under the new numbers).
    ///
    /// # Errors
    /// The format's, when it cannot read the versions.
    pub fn arrived(
        &self,
        undos: &[HandedBack<D>],
        made: Option<(&Snapshot<D>, &Snapshot<D>)>,
        editor: &str,
    ) -> Result<(), SessionError> {
        for undo in undos {
            self.moved(&undo.previous, &undo.version, None)?;
            self.renumbered(&undo.renumbered);
        }
        if let Some((previous, version)) = made {
            let by = StepBy {
                caller: Some(editor),
                tool: Some(crate::refresh::REFRESH),
                history: false,
            };
            self.held.noted(previous, version, by)?;
        }
        Ok(())
    }

    /// The state numbers of the steps its history holds (undo's and plain redo's).
    fn held_numbers(&self) -> Vec<u64> {
        let listed = self.store().listed();
        listed.steps.iter().chain(&listed.redo).map(|s| s.number).collect()
    }

    /// An undo or redo, or a step group's revert, by `caller` brought back `version` from
    /// `previous`: the format told, and the state it brings back keeps its own number.
    fn moved(&self, previous: &Snapshot<D>, version: &Snapshot<D>, caller: Option<&str>) -> Result<(), SessionError> {
        let by = StepBy {
            caller,
            tool: None,
            history: true,
        };
        self.held.noted(previous, version, by)?;
        self.held.numbered(version.seq().0, version.number());
        Ok(())
    }

    /// The steps a take-out renumbered: each one's version told its new number, its owner
    /// kept under it.
    fn renumbered(&self, renumbered: &[ooxml_store::Renumbered]) {
        for step in renumbered {
            self.held.numbered(step.step.0, step.now);
        }
        self.owners.renumbered(renumbered);
    }

    /// `scope` as the format reads it on the head.
    ///
    /// # Errors
    /// The format's refusal of the scope; an internal error where the format has no scopes
    /// (which the session refuses before: [`StoredDoc::scoped_undo`]).
    fn scope<'s>(&'s self, scope: &'s str) -> Result<Scope<'s, D>, SessionError> {
        let scopes = self.held.undo_scopes().ok_or_else(|| {
            SessionError::Refused(ToolError::internal(
                "a scope where the format has none",
                "session:stored",
            ))
        })?;
        let head = self.store().snapshot();
        let keys = scopes.keys(head.doc(), scope).map_err(SessionError::Refused)?;
        Ok(Scope {
            text: scope,
            scopes,
            shared: scopes.shared(head.doc()),
            keys,
        })
    }

    /// Up to `steps` undos or redos as `caller` (`None`: the session's own), within `scope`
    /// where one is given (ooxml-edit's `_scoped`, or a caller's own in it); an error stops
    /// the run, and is the run's when nothing was done yet.
    fn history_run(
        &self,
        steps: usize,
        caller: Option<&str>,
        direction: Direction,
        scope: Option<&str>,
    ) -> Result<Moved, SessionError> {
        let scope = scope.map(|scope| self.scope(scope)).transpose()?;
        let (mut done, mut last, mut scoped) = (0, None, Vec::new());
        while done < steps {
            let outcome = match (direction, caller, &scope) {
                (_, None, Some(scope)) => self.scoped(scope, direction),
                (Direction::Undo, None, None) => self.plain(self.store().undo()),
                (Direction::Redo, None, None) => self.plain(self.store().redo()),
                (Direction::Undo, Some(caller), scope) => self.own_undo(caller, scope.as_ref()),
                (Direction::Redo, Some(caller), scope) => self.own_redo(caller, scope.as_ref()),
            };
            match outcome {
                Ok(Some((outcome, step))) => {
                    self.moved(&outcome.previous, &outcome.version, caller)?;
                    self.renumbered(&outcome.renumbered);
                    let version = outcome.version.number();
                    if let (Some(step), Some(_)) = (step, &scope) {
                        scoped.push(ScopedStep {
                            before: step.from_number,
                            after: step.number,
                            version,
                            renumbered: outcome.renumbered.iter().map(|r| (r.was, r.now)).collect(),
                        });
                    }
                    last = Some((outcome.version.seq().0, version));
                    done += 1;
                }
                Ok(None) => break,
                Err(error) if done == 0 => return Err(error),
                Err(_) => break,
            }
        }
        Ok(Moved {
            count: done,
            last,
            scoped,
        })
    }

    /// One undo or redo by `scope` (ooxml-edit's `History.undo_in` and `redo_in`): the latest
    /// step that wrote a key of it taken out from under the later ones, or the latest such
    /// step a scoped undo took back brought back; with that step. `None` when there is none.
    fn scoped(&self, scope: &Scope<'_, D>, direction: Direction) -> Taken<D> {
        let store = self.store();
        let undone = direction == Direction::Redo;
        let listed = if undone { store.taken_out() } else { store.steps() };
        let Some(step) = listed.into_iter().rev().find(|s| s.writes.intersects(&scope.keys)) else {
            return Ok(None);
        };
        if !undone {
            let common = step.writes.intersection(&scope.shared);
            if !common.is_empty() {
                return Err(scope.entangled(&step, &common, true, false));
            }
        }
        let outcome = if undone {
            store.redo_step(step.step)
        } else {
            store.undo_step(step.step, &scope.shared)
        };
        match outcome {
            Ok(outcome) => Ok(Some((outcome, Some(step)))),
            Err(StoreError::Entangled { overlap, .. }) => Err(scope.entangled(&step, &overlap, false, undone)),
            // (taken back or brought back by another call meanwhile: look again)
            Err(StoreError::UnknownStep { .. }) => self.scoped(scope, direction),
            Err(error) => Err(self.refused(error)),
        }
    }

    /// Undo `caller`'s latest step (in `scope`, where given) when it is the document's
    /// latest, or, past later steps, where only other editors' follow it or the format has
    /// undo scopes (taken out from under them, as a scoped undo: ooxml-edit's `OwnUndoing`);
    /// `None` when it has none.
    fn own_undo(&self, caller: &str, scope: Option<&Scope<'_, D>>) -> Taken<D> {
        let store = self.store();
        let scopes = self.held.undo_scopes();
        loop {
            let steps = store.steps();
            let mine = |s: &StepInfo<D::Key>| {
                s.caller.as_deref() == Some(caller) && scope.is_none_or(|scope| s.writes.intersects(&scope.keys))
            };
            let Some(index) = steps.iter().rposition(mine) else {
                return Ok(None);
            };
            let (Some(step), later) = (steps.get(index), steps.get(index + 1..).unwrap_or_default()) else {
                return Ok(None);
            };
            // past another editor's later steps (never taken back), or any later steps where
            // the format has scopes: taken out, refused where entangled with one of them
            let scoped = !later.is_empty() && (scopes.is_some() || later.iter().all(|s| s.foreign));
            if !later.is_empty() && !scoped {
                return Err(SessionError::Entangled {
                    step: step.number,
                    later: later.iter().map(|s| s.number).collect(),
                });
            }
            let undone = if scoped {
                let shared = scopes.map(|s| s.shared(store.snapshot().doc())).unwrap_or_default();
                // (refused as not next where the later steps were undone meanwhile: plain
                // undo takes it then, on the next look)
                store.undo_step_under(step.step, &shared)
            } else {
                store.undo_newest(step.step)
            };
            match undone {
                Ok(outcome) => {
                    self.owners.undone(OwnUndo {
                        caller: Arc::from(caller),
                        number: step.number,
                        seq: step.step.0,
                        at: outcome.version.seq().0,
                        scoped,
                    });
                    return Ok(Some((outcome, Some(step.clone()))));
                }
                // another commit came first (it is the later change now), the later steps were
                // undone (it is the newest now), or the step left the history meanwhile
                // (another editor's version handed it back): look again
                Err(StoreError::NotNext { .. } | StoreError::UnknownStep { .. }) => {}
                Err(error) => return Err(self.refused(error)),
            }
        }
    }

    /// Why the store took no step back, or brought none back, as the session says it: the one
    /// mapping for undo, redo, a caller's own and what a refresh takes back first (a scope's
    /// names its scope besides). A step later changes are tied to is
    /// [`SessionError::Entangled`], naming the later steps as they are now; an undone one that
    /// cannot come back [`SessionError::RedoEntangled`]; any other refusal [`crate::store_error`]'s.
    pub fn refused(&self, error: Error<D>) -> SessionError {
        if let StoreError::Entangled { step, overlap } = &error {
            let store = self.store();
            let steps = store.steps();
            if let Some(at) = steps.iter().position(|s| s.step == *step) {
                let mut numbers = steps.iter().skip(at).map(|s| s.number);
                return SessionError::Entangled {
                    step: numbers.next().unwrap_or_default(),
                    later: numbers.collect(),
                };
            }
            let undone = store.taken_out().into_iter().chain(store.redoable());
            if let Some(undone) = undone.into_iter().find(|s| s.step == *step) {
                return self.redo_entangled(&undone, overlap);
            }
        }
        crate::store_error::<D>(error, Meanwhile::History)
    }

    /// `undone` cannot come back: `overlap` changed since (named by the format's scopes, or
    /// where it has none as its keys are named to a caller).
    fn redo_entangled(&self, undone: &StepInfo<D::Key>, overlap: &KeySet<D::Key>) -> SessionError {
        let name = |key: &D::Key| match self.held.undo_scopes() {
            Some(scopes) => scopes.name(key),
            None => D::key_name(key),
        };
        let names = |keys: &KeySet<D::Key>| {
            let keys = keys.keys().into_iter().flatten();
            let names: std::collections::BTreeSet<String> = keys.filter_map(name).collect();
            names.into_iter().collect::<Vec<_>>()
        };
        let parts = names(&undone.writes);
        let shared = match overlap {
            KeySet::Everything => parts.clone(),
            keys => names(keys),
        };
        SessionError::RedoEntangled {
            step: undone.number,
            parts,
            shared,
        }
    }

    /// Redo `caller`'s latest own undo (of a step in `scope`, where given) when it is the
    /// next redo brings back; `None` when it has none (an own undo whose redo went is let go).
    fn own_redo(&self, caller: &str, scope: Option<&Scope<'_, D>>) -> Taken<D> {
        let store = self.store();
        loop {
            let in_scope = |undo: &OwnUndo| {
                scope.is_none_or(|scope| {
                    let listed = store.taken_out().into_iter().chain(store.redoable());
                    listed
                        .filter(|s| s.step.0 == undo.seq)
                        .any(|s| s.writes.intersects(&scope.keys))
                })
            };
            let Some(undo) = self.owners.latest_undo_where(caller, in_scope) else {
                return Ok(None);
            };
            if undo.scoped {
                // taken back past another editor's step: brought back by its step, refused
                // where entangled with what came since
                return match store.redo_step(Seq(undo.seq)) {
                    Ok(outcome) => {
                        self.owners.forget(&undo);
                        Ok(Some((outcome, None)))
                    }
                    Err(StoreError::UnknownStep { .. }) => {
                        self.owners.forget(&undo);
                        continue;
                    }
                    // (entangled where what it read or wrote changed since, as ooxml-edit's)
                    Err(error) => Err(self.refused(error)),
                };
            }
            let Some(next) = store.redoable().pop() else {
                // nothing of it comes back: the redo went
                self.owners.forget(&undo);
                continue;
            };
            if next.number != undo.number {
                return Err(SessionError::RedoNotNext { step: undo.number });
            }
            match store.redo_next(Seq(undo.seq)) {
                Ok(outcome) => {
                    self.owners.forget(&undo);
                    return Ok(Some((outcome, None)));
                }
                // another undo or redo came first: look again
                Err(StoreError::NotNext { .. }) => {}
                Err(error) => return Err(self.refused(error)),
            }
        }
    }

    /// A plain undo's or redo's outcome; `None` when there was none to take.
    fn plain(&self, outcome: Result<HistoryOutcome<D>, Error<D>>) -> Taken<D> {
        match outcome {
            Ok(outcome) => Ok(Some((outcome, None))),
            Err(StoreError::NothingToUndo | StoreError::NothingToRedo) => Ok(None),
            Err(error) => Err(self.refused(error)),
        }
    }
}

/// Why an attempt of a batch published nothing: an atomic batch's op failed, or the store
/// refused.
enum Refused<D: DocModel> {
    Op(usize),
    Store(Error<D>),
}

impl<D: DocModel> From<Error<D>> for Refused<D> {
    fn from(error: Error<D>) -> Self {
        Refused::Store(error)
    }
}

/// One attempt of a batch in `tx`: its ops in order, each at a savepoint of its own on the
/// version the ops before it left (a failed op taken back alone, the transaction depending on
/// what its failure rests on -- [`Txn::take_back`] --, or the attempt refused where the batch
/// is atomic).
fn prepare_batch<D: DocModel>(tx: &mut Txn<'static, D>, ops: &dyn BatchOps) -> Result<(), Refused<D>> {
    ops.attempt();
    let attempt = AttemptState::default();
    let mut current = Arc::clone(tx.base());
    for index in 0..ops.count() {
        let point = tx.savepoint();
        let lent = InOp::new(tx, Arc::clone(&current), &attempt);
        let ran = ops.run(index, &lent);
        let left = lent.into_current::<D>();
        match ran {
            OpRan::Applied => current = left.unwrap_or(current),
            OpRan::NotRun => {}
            OpRan::Failed if ops.atomic() => return Err(Refused::Op(index)),
            OpRan::Failed => tx.take_back(point),
        }
    }
    Ok(())
}

/// What one undo or redo of a run did, with the step it took back where it names one;
/// `None` when there was none to take.
type Taken<D> = Result<Option<(HistoryOutcome<D>, Option<StepInfo<<D as DocModel>::Key>>)>, SessionError>;

/// A document's versions and history as the session reads any document's: [`Stored`]
/// erased.
pub trait StoredDoc: Send + Sync {
    /// The head version.
    fn head(&self) -> AnyVersion;

    /// Whether the version `seq` is the head or one the history keeps with every step after
    /// it ([`ooxml_store::Store::kept`]).
    fn kept(&self, seq: u64) -> bool;

    /// Every version [`StoredDoc::kept`] finds, newest first
    /// ([`ooxml_store::Store::kept_versions`]).
    fn kept_versions(&self) -> Vec<AnyVersion>;

    /// The state numbered `number` the head reaches: the head, else the newest such state undo
    /// or redo can bring back; `None` when none is kept.
    fn numbered(&self, number: u64) -> Option<AnyVersion>;

    /// The history in state numbers: the highest given, the steps undo can reach and those
    /// redo can bring back.
    fn numbers(&self) -> Numbers;

    /// The highest state number given: the next step's is one more.
    fn highest(&self) -> u64;

    /// Go on with the state numbers a host gave the document before it was opened again
    /// ([`crate::Session::continue_numbers`]).
    ///
    /// # Errors
    /// [`SessionError::Store`] when the numbers are refused.
    fn continue_numbers(&self, state: u64, highest: u64) -> Result<(), SessionError>;

    /// Who made each step, and its callers' own undos.
    fn owners(&self) -> &Owners;

    /// A step numbered `number`, ended by the version `seq`, was made by `owner` (`None`:
    /// none, a change from outside the tools): kept as its owner, the format told its number.
    fn stepped(&self, seq: u64, number: u64, owner: Option<StepOwner>);

    /// Another editor's version `seq`, numbered `number`, came in, made by `owner`: noted
    /// as [`StoredDoc::stepped`] notes a step, but no caller's own undo is let go (it drops
    /// no redo).
    fn arrived_step(&self, seq: u64, number: u64, owner: StepOwner);

    /// Whether the format undoes by scope ([`Holds::undo_scopes`]).
    fn scoped_undo(&self) -> bool;

    /// Up to `steps` undos or redos as `caller` (`None`: the session's own; a named caller,
    /// its own), within `scope` where one is given (the format's [`UndoScopes`]): how many
    /// were done, and the version the last one published.
    ///
    /// # Errors
    /// [`SessionError::Entangled`], [`SessionError::RedoNotNext`] or
    /// [`SessionError::ScopeEntangled`] when nothing was done yet; the format's refusal of
    /// the scope (one where the format has none: the session asks [`StoredDoc::scoped_undo`]
    /// first); the store's.
    fn history(
        &self,
        steps: usize,
        caller: Option<&str>,
        direction: Direction,
        scope: Option<&str>,
    ) -> Result<Moved, SessionError>;

    /// Open `owner`'s step group: the mark it opened at.
    ///
    /// # Errors
    /// The store's when `owner`'s group is open already.
    fn open_group(&self, owner: TxnOwner) -> Result<TxnMark, SessionError>;

    /// Where `owner`'s open group is now.
    ///
    /// # Errors
    /// The store's without an open group.
    fn group_mark(&self, owner: TxnOwner) -> Result<TxnMark, SessionError>;

    /// Take back what `owner`'s open group did after `mark`, by `caller`, as a new version
    /// (its number; `None` when nothing was done since).
    ///
    /// # Errors
    /// The store's without an open group; the format's.
    fn revert_group(&self, owner: TxnOwner, mark: TxnMark, caller: Option<&str>) -> Result<Option<u64>, SessionError>;

    /// Commit `owner`'s open group as `caller`: the version it published and its state
    /// number, `None` when it changed nothing.
    ///
    /// # Errors
    /// The store's without an open group.
    fn commit_group(&self, owner: TxnOwner, caller: &Caller) -> Result<Option<(u64, u64)>, SessionError>;

    /// Let `owner`'s open group go, what it did taken back; whether it was open.
    fn drop_group(&self, owner: TxnOwner) -> bool;

    /// The version an op of a host's batch reads in `txn` (the one the ops before it left),
    /// where `txn` is a transaction of this document's model.
    fn version_in(&self, txn: &dyn OpTxn) -> Option<AnyVersion>;

    /// Run a host's batch of one document as `caller` ([`crate::batch_run`]): its ops in one
    /// transaction, prepared again on a conflict, committed once; what it published.
    ///
    /// # Errors
    /// [`BatchRefused::Op`] when an atomic batch's op failed; the store's.
    fn run_batch(&self, caller: &Caller, ops: &dyn BatchOps) -> Result<BatchCommitted, BatchRefused>;

    /// Run one op of a host's batch over several documents (`run`) in the transaction
    /// `owner` holds open on this one (its group), on the version its ops so far left; a
    /// failed op's changes taken back alone; `attempt` what the format keeps across the
    /// batch's ops on this document. How it ran.
    ///
    /// # Errors
    /// The store's without an open group.
    fn in_group(
        &self,
        owner: TxnOwner,
        attempt: &AttemptState,
        run: &mut dyn FnMut(&dyn OpTxn) -> OpRan,
    ) -> Result<OpRan, SessionError>;

    /// The store's counters.
    fn stats(&self) -> StoreStats;

    /// How long the store's commit lock was held and waited for.
    fn lock_times(&self) -> LockTimes;
}

impl<D: DocModel, H: Holds<D>> StoredDoc for Stored<D, H> {
    fn head(&self) -> AnyVersion {
        Self::any(Stored::head(self))
    }

    fn kept(&self, seq: u64) -> bool {
        self.store().kept(ooxml_store::Seq(seq)).is_some()
    }

    fn kept_versions(&self) -> Vec<AnyVersion> {
        self.store().kept_versions().into_iter().map(Self::any).collect()
    }

    fn numbered(&self, number: u64) -> Option<AnyVersion> {
        let head = Stored::head(self);
        let found = if head.number() == number {
            Some(head)
        } else {
            self.store().numbered(number)
        };
        found.map(Self::any)
    }

    fn numbers(&self) -> Numbers {
        numbers_of(self.store().listed())
    }

    fn highest(&self) -> u64 {
        self.store().highest()
    }

    fn continue_numbers(&self, state: u64, highest: u64) -> Result<(), SessionError> {
        self.store()
            .continue_numbers(state, highest)
            .map_err(|e| StoreError::<String, crate::ModelError>::Counters(e).into())
    }

    fn owners(&self) -> &Owners {
        &self.owners
    }

    fn stepped(&self, seq: u64, number: u64, owner: Option<StepOwner>) {
        self.held.numbered(seq, number);
        self.owners.stepped(seq, number, owner, || self.held_numbers());
    }

    fn arrived_step(&self, seq: u64, number: u64, owner: StepOwner) {
        self.held.numbered(seq, number);
        self.owners.arrived(number, owner);
    }

    fn scoped_undo(&self) -> bool {
        self.held.undo_scopes().is_some()
    }

    fn history(
        &self,
        steps: usize,
        caller: Option<&str>,
        direction: Direction,
        scope: Option<&str>,
    ) -> Result<Moved, SessionError> {
        self.history_run(steps, caller, direction, scope)
    }

    fn open_group(&self, owner: TxnOwner) -> Result<TxnMark, SessionError> {
        let store = self.store();
        store.open_txn(owner, &D::Setup::default())?;
        Ok(store.txn_start())
    }

    fn group_mark(&self, owner: TxnOwner) -> Result<TxnMark, SessionError> {
        Ok(self.store().txn_mark(owner)?)
    }

    fn revert_group(&self, owner: TxnOwner, mark: TxnMark, caller: Option<&str>) -> Result<Option<u64>, SessionError> {
        let found = self.store().txn_revert(owner, mark)?;
        if let Some((previous, version)) = &found {
            // what the revert removed and brought back, as an undo notes it
            self.moved(previous, version, caller)?;
        }
        Ok(found.map(|(_, version)| version.seq().0))
    }

    fn commit_group(&self, owner: TxnOwner, caller: &Caller) -> Result<Option<(u64, u64)>, SessionError> {
        let done = self.store().commit_txn(owner, caller)?;
        Ok(done.changed.then(|| (done.version.seq().0, done.version.number())))
    }

    fn drop_group(&self, owner: TxnOwner) -> bool {
        self.store().drop_txn(owner)
    }

    fn version_in(&self, txn: &dyn OpTxn) -> Option<AnyVersion> {
        txn.current::<D>().map(Self::any)
    }

    fn run_batch(&self, caller: &Caller, ops: &dyn BatchOps) -> Result<BatchCommitted, BatchRefused> {
        let committed = self
            .store()
            .run_txn(caller, &D::Setup::default(), |tx| prepare_batch(tx, ops));
        match committed {
            Ok(done) => Ok(BatchCommitted {
                previous: done.previous.filter(|_| done.changed).map(Self::any),
                version: Self::any(done.version),
                attempts: done.attempts,
                exclusive: done.exclusive,
                timing: done.timing,
            }),
            Err(Refused::Op(index)) => Err(BatchRefused::Op(index)),
            Err(Refused::Store(error)) => Err(BatchRefused::Store(crate::store_error::<D>(error, Meanwhile::Edit))),
        }
    }

    fn in_group(
        &self,
        owner: TxnOwner,
        attempt: &AttemptState,
        run: &mut dyn FnMut(&dyn OpTxn) -> OpRan,
    ) -> Result<OpRan, SessionError> {
        let store = self.store();
        let current = store
            .txn_current(owner)
            .ok_or(StoreError::<D::Key, D::Error>::NotHeld)?;
        let ran = store.in_txn(owner, |tx| {
            let point = tx.savepoint();
            let ran = run(&InOp::new(tx, current, attempt));
            if ran == OpRan::Failed {
                tx.take_back(point);
            }
            ran
        })?;
        Ok(ran.out)
    }

    fn stats(&self) -> StoreStats {
        self.store().stats()
    }

    fn lock_times(&self) -> LockTimes {
        self.store().lock_times()
    }
}
