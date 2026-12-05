//! Owns: a format's edits as one call commits them, whatever its document model
//! ([`commit_call`]): the edit, a store [`Command`], committed through the document's store
//! as one step -- or, in a host's batch, run as one op of the batch's transaction on the
//! version the ops before it left -- and the versions the call made ([`Made`]), kept for the
//! call as soon as each is made, which the format's `finish` hands the session
//! ([`Made::finished`]).
//!
//! Its first user is session-sheets (E5). session-slides' `editor.rs` holds the copy this
//! was taken from; moving it onto this seam is the deck lane's follow-up after T5a
//! (phase4-status, 2026-12-05).
//!
//! Must not: work an edit out (the command does), or outlive the call.

use crate::error::store_error;
use crate::format::{AnyVersion, Finished, LockSpent};
use ooxml_opc::Package;
use ooxml_store::{Caller, Command, DocModel, Error, OpTxn, Snapshot, Store};
use ooxml_tools::{Meanwhile, ToolError};
use std::any::Any;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The versions one call's edits made.
#[derive(Debug)]
pub struct Made<D: DocModel> {
    /// The version its first changing edit was applied to: where the call's step begins.
    pub before: Snapshot<D>,
    /// The version its first changing edit made.
    pub first: Snapshot<D>,
    /// The version its last changing edit made.
    pub last: Snapshot<D>,
    /// Whether its edits ran in a host's batch (whose commit makes the step).
    pub batch: bool,
    /// How long its commits held the document's commit lock, all together.
    pub held: Duration,
    /// How long they waited for it and the document's gate.
    pub waited: Duration,
}

impl<D: DocModel> Clone for Made<D> {
    fn clone(&self) -> Self {
        Made {
            before: Arc::clone(&self.before),
            first: Arc::clone(&self.first),
            last: Arc::clone(&self.last),
            batch: self.batch,
            held: self.held,
            waited: self.waited,
        }
    }
}

impl<D: DocModel> Made<D> {
    /// What the session is told of the call (`FormatDoc::finish`), `package` the model's
    /// package (`Holds::package`).
    #[must_use]
    pub fn finished(self, package: fn(&D) -> &Package) -> Finished {
        Finished {
            first: self.first.seq().0,
            before: AnyVersion::of(self.before, package),
            last: AnyVersion::of(self.last, package),
            batch: self.batch,
            format: None,
            lock: LockSpent {
                held: self.held,
                waited: self.waited,
            },
        }
    }

    /// The call's `made` (the run's slot) read back, if its edits changed anything.
    #[must_use]
    pub fn taken(made: Mutex<Option<Box<dyn Any + Send>>>) -> Option<Made<D>> {
        made.into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .and_then(|m| m.downcast::<Made<D>>().ok())
            .map(|m| *m)
    }
}

/// Why a commit refused: the command's own refusal, or the store's.
#[derive(Debug)]
pub enum CommitRefused<D: DocModel> {
    /// The edit's own refusal.
    Tool(ToolError),
    /// The store's.
    Store(Error<D>),
}

impl<D: DocModel> From<Error<D>> for CommitRefused<D> {
    fn from(error: Error<D>) -> Self {
        CommitRefused::Store(error)
    }
}

impl<D: DocModel> CommitRefused<D> {
    /// As a tool's error (the store's as an edit's meanwhile).
    #[must_use]
    pub fn into_tool(self) -> ToolError {
        match self {
            CommitRefused::Tool(error) => error,
            CommitRefused::Store(error) => store_error::<D>(error, Meanwhile::Edit).to_tool_error(),
        }
    }
}

/// Where one call's edits commit.
pub struct CallCommit<'a, D: DocModel> {
    /// The document's store.
    pub store: &'a Store<D>,
    /// Who calls.
    pub caller: &'a Caller,
    /// The host's batch's transaction the call's edits run in; `None`: each commits.
    pub txn: Option<&'a dyn OpTxn>,
    /// The call's `made` (the run's): the versions its edits made, set as each is made.
    pub made: &'a Mutex<Option<Box<dyn Any + Send>>>,
}

impl<D: DocModel> Clone for CallCommit<'_, D> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<D: DocModel> Copy for CallCommit<'_, D> {}

/// `command` committed for the call `at` describes: its output and whether it changed the
/// document, the versions it made added to the call's `made`.
///
/// # Errors
/// The command's refusal, nothing changed; the store's, as a tool's error.
pub fn commit_call<D, C>(at: CallCommit<'_, D>, command: &C) -> Result<(C::Out, bool), ToolError>
where
    D: DocModel,
    C: Command<D, Error = CommitRefused<D>>,
{
    let (out, made) = match at.txn {
        Some(txn) => txn
            .with::<D, _>(|tx, current| {
                let before = tx.len();
                let out = tx.run_op(command)?;
                if tx.len() == before {
                    return Ok((out, None));
                }
                let previous = Arc::clone(current);
                *current = tx.version_here(&previous);
                Ok((
                    out,
                    Some(add(
                        at.made,
                        previous,
                        Arc::clone(current),
                        true,
                        Duration::ZERO,
                        Duration::ZERO,
                    )),
                ))
            })
            .unwrap_or_else(|| Err(CommitRefused::Store(Error::<D>::NotHeld)))
            .map_err(CommitRefused::into_tool)?,
        None => {
            let done = at.store.run(at.caller, command).map_err(CommitRefused::into_tool)?;
            let made = done.previous.filter(|_| done.changed).map(|previous| {
                let timing = done.timing;
                add(at.made, previous, done.version, false, timing.held, timing.waited)
            });
            (done.out, made)
        }
    };
    let changed = made.is_some();
    if let Some(made) = made {
        *at.made.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(made));
    }
    Ok((out, changed))
}

/// The call's versions so far with the edit that went from `previous` to `version` added.
fn add<D: DocModel>(
    made: &Mutex<Option<Box<dyn Any + Send>>>,
    previous: Snapshot<D>,
    version: Snapshot<D>,
    batch: bool,
    held: Duration,
    waited: Duration,
) -> Made<D> {
    let so_far = made
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|m| m.downcast_ref::<Made<D>>())
        .cloned();
    match so_far {
        Some(m) => Made {
            last: version,
            held: m.held + held,
            waited: m.waited + waited,
            ..m
        },
        None => Made {
            before: previous,
            first: Arc::clone(&version),
            last: version,
            batch,
            held,
            waited,
        },
    }
}

#[cfg(test)]
mod tests;
