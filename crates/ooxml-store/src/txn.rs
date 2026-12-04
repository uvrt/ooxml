//! Owns: [`Txn`], a transaction: a snapshot, a private working version made from it, the
//! keys read, the keys written and the change set; savepoints for batches; the versions it
//! makes for its own reading, never published ([`Txn::version_here`]). A transaction
//! the store runs borrows the store's id allocator; one it hands out ([`crate::Store::begin`])
//! shares it, so it may outlive the call that began it.
//!
//! Must not: publish anything; [`crate::Store`] commits a transaction.

use crate::ids::IdAllocator;
use crate::{DocModel, Error, IdSeq, KeySet, ReadPredicate, Snapshot, StoreError};
use std::sync::Arc;

/// A transaction on a snapshot. Its working version is private and cheap (versions are
/// persistent); its changes reach the document only when the store commits it.
pub struct Txn<'s, D: DocModel> {
    base: Snapshot<D>,
    work: D,
    reads: KeySet<D::Key>,
    /// What it read by condition ([`Txn::read_where`]).
    predicates: Vec<Arc<dyn ReadPredicate<D>>>,
    writes: KeySet<D::Key>,
    /// The keys a change wrote as a merge ([`DocModel::merged`]).
    merges: KeySet<D::Key>,
    /// The keys a change wrote not as a merge: a key written both ways is no merge-only key
    /// ([`TxnParts::merges`]; lane fix-merge-only).
    unmerged: KeySet<D::Key>,
    /// The keys its changes create under stand-ins ([`DocModel::created`]).
    created: KeySet<D::Key>,
    changes: Vec<D::Change>,
    ids: Ids<'s>,
    /// The state number its commit is expected to be given ([`Txn::version_here`]'s).
    number: u64,
    /// Whether it is prepared behind the document's gate ([`Txn::gated`]).
    gated: bool,
    /// How many ops it ran ([`Txn::run_op`]), nested ones included.
    ops: u64,
    /// Whether the op that ended last refused ([`Txn::take_back`]).
    refused: bool,
    /// Its changes no refusal takes back ([`Txn::keep`]), in order.
    kept: Vec<D::Change>,
}

/// The id allocator a transaction draws from: the store's, borrowed by a run, or shared by
/// a transaction handed out to be committed later.
pub(crate) enum Ids<'s> {
    Borrowed(&'s IdAllocator),
    Shared(Arc<IdAllocator>),
}

impl Ids<'_> {
    fn get(&self) -> &IdAllocator {
        match self {
            Ids::Borrowed(ids) => ids,
            Ids::Shared(ids) => ids,
        }
    }
}

/// A point in a transaction to return to (a batch's failed op returns to the one taken
/// before it). Reads and reads by condition recorded after it are kept -- a refused op's
/// outcome depends on them as an applied one's does -- and so are the ids drawn after it: a
/// conflict on them only redoes the work, and an id is never given twice; so are the changes
/// it keeps ([`Txn::keep`]).
pub struct Savepoint<D: DocModel> {
    work: D,
    writes: KeySet<D::Key>,
    merges: KeySet<D::Key>,
    unmerged: KeySet<D::Key>,
    created: KeySet<D::Key>,
    changes: usize,
    /// How many ops the transaction had run at this point.
    ops: u64,
    /// How many changes it had kept at this point.
    kept: usize,
}

impl<D: DocModel> Clone for Savepoint<D> {
    fn clone(&self) -> Self {
        Self {
            work: self.work.clone(),
            writes: self.writes.clone(),
            merges: self.merges.clone(),
            unmerged: self.unmerged.clone(),
            created: self.created.clone(),
            changes: self.changes,
            ops: self.ops,
            kept: self.kept,
        }
    }
}

impl<D: DocModel> Savepoint<D> {
    /// How many changes the transaction held at this point.
    pub(crate) fn len(&self) -> usize {
        self.changes
    }
}

impl<'s, D: DocModel> Txn<'s, D> {
    pub(crate) fn new(base: Snapshot<D>, ids: Ids<'s>, setup: &D::Setup) -> Self {
        let mut work = base.doc().clone();
        work.begin();
        work.set_up(setup);
        Self {
            base,
            work,
            reads: KeySet::new(),
            predicates: Vec::new(),
            writes: KeySet::new(),
            merges: KeySet::new(),
            unmerged: KeySet::new(),
            created: KeySet::new(),
            changes: Vec::new(),
            ids,
            number: 0,
            gated: false,
            ops: 0,
            refused: false,
            kept: Vec::new(),
        }
    }

    /// The same, the versions it makes numbered `number` ([`Txn::version_here`]): the state
    /// number its commit is expected to be given.
    pub(crate) fn numbered(mut self, number: u64) -> Self {
        self.number = number;
        self
    }

    /// The same, prepared behind the document's gate (a run after conflicts, a held
    /// transaction): no other commit comes before its own, and other writers wait for it.
    pub(crate) fn behind_gate(mut self) -> Self {
        self.gated = true;
        self
    }

    /// Whether it is prepared behind the document's gate, other writers waiting for it to
    /// commit; else optimistically, prepared again where it conflicts.
    #[must_use]
    pub fn gated(&self) -> bool {
        self.gated
    }

    /// The snapshot the transaction started from.
    pub fn base(&self) -> &Snapshot<D> {
        &self.base
    }

    /// The working version: the snapshot with this transaction's changes so far.
    pub fn doc(&self) -> &D {
        &self.work
    }

    /// Record that the transaction's changes depend on `key`.
    pub fn read(&mut self, key: D::Key) {
        self.reads.insert(key);
    }

    /// Record that the transaction depends on the whole document: it commits only if no
    /// other commit came between its snapshot and its commit.
    pub fn read_everything(&mut self) {
        self.reads.insert_everything();
    }

    /// Record that the transaction depends on every key that meets `predicate` (a find over
    /// every paragraph depends on the paragraphs that hold its text): it commits unless a key
    /// written since its snapshot meets it on the head. The keys that met it on the snapshot
    /// and that the outcome used must also be read by key ([`ReadPredicate`]'s contract).
    pub fn read_where(&mut self, predicate: Arc<dyn ReadPredicate<D>>) {
        self.predicates.push(predicate);
    }

    /// Apply `change` to the working version and add it to the change set.
    pub fn write(&mut self, change: D::Change) -> Result<(), Error<D>> {
        let mut next = self.work.clone();
        next.apply(&change).map_err(StoreError::Model)?;
        self.work = next;
        let mut written = KeySet::new();
        D::written(&change, &mut written);
        let mut merged = KeySet::new();
        D::merged(&change, &mut merged);
        self.unmerged.extend(&written.without(&merged));
        self.writes.extend(&written);
        self.merges.extend(&merged);
        D::created(&change, &mut self.created);
        self.changes.push(change);
        Ok(())
    }

    /// Apply `change`, which writes only what no step takes back ([`DocModel::kept`]: an id
    /// ledger's draws), as [`Txn::write`] does, and keep it whatever happens to the rest: a
    /// rollback past it ([`Txn::rollback`]: a refused op of a batch) applies it again, and
    /// where the transaction is refused the store keeps it on the head ([`crate::Store::keep`]),
    /// so an id it drew is never drawn again.
    ///
    /// # Errors
    /// [`StoreError::NotLedger`] where it writes a key a step takes back (nothing written);
    /// the model's, where it cannot be applied.
    pub fn keep(&mut self, change: D::Change) -> Result<(), Error<D>> {
        let mut written = KeySet::new();
        D::written(&change, &mut written);
        let taken_back = written.without_where(D::kept);
        if !taken_back.is_empty() {
            return Err(StoreError::NotLedger { keys: taken_back });
        }
        self.write(change.clone())?;
        self.kept.push(change);
        Ok(())
    }

    /// What it kept ([`Txn::keep`]) so far.
    pub(crate) fn kept(&self) -> &[D::Change] {
        &self.kept
    }

    /// What it kept ([`Txn::keep`]), taken out: what the store keeps where it is refused.
    pub(crate) fn take_kept(&mut self) -> Vec<D::Change> {
        std::mem::take(&mut self.kept)
    }

    /// The next position of id sequence `seq`, never given before (also when this
    /// transaction is redone or fails: the position is then left unused).
    pub fn allocate(&mut self, seq: IdSeq) -> Result<u64, Error<D>> {
        Ok(self.ids.get().draw(seq)?)
    }

    /// Set the working version up for the next command with `setup` ([`DocModel::set_up`]):
    /// a transaction that runs several commands, each its call's setting.
    pub fn set_up(&mut self, setup: &D::Setup) {
        self.work.set_up(setup);
    }

    /// The working version as a version of its own that is never published, for the
    /// transaction's owner to read (a batch's op, the version its edits left): a version number
    /// never given before, the state number its commit is expected to be given (the store's
    /// next unless another commit comes first: the commit numbers the version it publishes),
    /// the keys it wrote stamped, and its changes against `previous` (the version its owner
    /// read before).
    pub fn version_here(&self, previous: &Snapshot<D>) -> Snapshot<D> {
        let seq = self.ids.get().next_seq();
        let doc = self.work.clone();
        doc.settle();
        let version = self.base.succeed(seq, self.number, doc, &self.writes);
        Arc::new(version.changed_from(previous.doc().clone()))
    }

    /// How many changes it holds: one that grew made a change.
    pub fn len(&self) -> usize {
        self.changes.len()
    }

    /// Whether it holds no change.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// The keys read so far.
    pub fn reads(&self) -> &KeySet<D::Key> {
        &self.reads
    }

    /// The keys written so far.
    pub fn writes(&self) -> &KeySet<D::Key> {
        &self.writes
    }

    /// The change set so far, in order.
    pub fn changes(&self) -> &[D::Change] {
        &self.changes
    }

    /// The point to return to.
    pub fn savepoint(&self) -> Savepoint<D> {
        Savepoint {
            work: self.work.clone(),
            writes: self.writes.clone(),
            merges: self.merges.clone(),
            unmerged: self.unmerged.clone(),
            created: self.created.clone(),
            changes: self.changes.len(),
            ops: self.ops,
            kept: self.kept.len(),
        }
    }

    /// Return to `point`: the changes after it are dropped (what was read after it is kept),
    /// but for those it keeps ([`Txn::keep`]), applied again.
    pub fn rollback(&mut self, point: Savepoint<D>) {
        self.work = point.work;
        self.writes = point.writes;
        self.merges = point.merges;
        self.unmerged = point.unmerged;
        self.created = point.created;
        self.changes.truncate(point.changes);
        let again = self.kept.split_off(point.kept);
        for change in again {
            // (applied once already, on content it does not read: it applies again)
            if self.write(change.clone()).is_ok() {
                self.kept.push(change);
            }
        }
    }

    /// Run `command` as one op of several in this transaction (a batch's op, an edit a
    /// command runs within its own): validated on the working version, then prepared. Where
    /// it refuses, its changes are taken back and the transaction goes on depending on the
    /// refusal -- on what the command read before it refused (kept) and on what its refusal
    /// rests on ([`Command::read_refusal`]) -- so that a commit meanwhile that would have let
    /// it apply is a conflict (design phase 3 §4: everything an op's outcome depends on,
    /// applied or refused, is in the transaction's read set).
    ///
    /// # Errors
    /// The command's refusal, its changes taken back.
    pub fn run_op<C: crate::Command<D>>(&mut self, command: &C) -> Result<C::Out, C::Error> {
        let point = self.savepoint();
        self.ops += 1;
        let ran = command.validate(self.doc()).and_then(|()| command.prepare(self));
        self.refused = ran.is_err();
        if ran.is_err() {
            self.rollback(point);
            command.read_refusal(self);
        }
        ran
    }

    /// Take back an op of a host's batch that failed since `point`, the transaction going on:
    /// its failure is part of what the transaction commits. Where the op ended in a command's
    /// refusal ([`Txn::run_op`]), that refusal read what it rests on; any other failure rests
    /// on what the op's code read outside the transaction, so the transaction depends on the
    /// whole document.
    pub fn take_back(&mut self, point: Savepoint<D>) {
        let read = self.refused && self.ops > point.ops;
        self.rollback(point);
        if !read {
            self.read_everything();
        }
    }

    pub(crate) fn into_parts(self) -> TxnParts<D> {
        TxnParts {
            base: self.base,
            work: self.work,
            reads: self.reads,
            predicates: self.predicates,
            writes: self.writes,
            merges: self.merges.without(&self.unmerged),
            created: self.created,
            changes: self.changes,
        }
    }
}

/// A prepared transaction, as the commit takes it.
pub(crate) struct TxnParts<D: DocModel> {
    pub(crate) base: Snapshot<D>,
    pub(crate) work: D,
    pub(crate) reads: KeySet<D::Key>,
    pub(crate) predicates: Vec<Arc<dyn ReadPredicate<D>>>,
    pub(crate) writes: KeySet<D::Key>,
    /// The keys it wrote only as merges: none of its changes wrote them otherwise (a whole
    /// part put beside a merge into it conflicts as a whole write).
    pub(crate) merges: KeySet<D::Key>,
    pub(crate) created: KeySet<D::Key>,
    pub(crate) changes: Vec<D::Change>,
}
