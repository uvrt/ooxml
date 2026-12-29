//! Owns: a deck's edits as one call runs them ([`CallEditor`], the call's
//! [`ooxml_tools_slides::DeckEditor`]): each edit worked out on the head and committed
//! through the deck's store as one step ([`DeckChange`]s: the parts it wrote, and the ids it
//! drew, which the ledger keeps, the edit or its batch refused too: `Txn::keep`; a preview
//! keeps only those ids), prepared
//! again where another commit came first -- or, in a
//! host's batch, run as one op of the batch's transaction on the version the ops before it
//! left, published with the batch's one commit; and the versions the call made ([`Made`]),
//! kept for the call as soon as each is made, which the format's `finish` reads.
//!
//! Must not: work an edit out (the tool's [`DeckEdit`] does), or outlive the call.

use crate::deck_reads::DeckReads;
use crate::model::{DeckChange, DeckDoc, DeckKey};
use crate::sheet_patch;
use ooxml_opc::Package;
use ooxml_session::{store_error, PartChange, PartContent};
use ooxml_slides::ShapeIndex;
use ooxml_store::{Caller, Command, Error, OpTxn, Snapshot, Store, Txn};
use ooxml_tools::{Meanwhile, Outcome, ToolError, ToolResult};
use ooxml_tools_slides::checks::{Measuring, Told};
use ooxml_tools_slides::edit::Reads;
use ooxml_tools_slides::edit::{Content, Working};
use ooxml_tools_slides::followed::{self, Followed};
use ooxml_tools_slides::{DeckEdit, DeckEditor, Edited};
use ooxml_xml::Tree;
use serde_json::Value;
use std::any::Any;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Where a deck's edit errors say they came from.
const WHERE: &str = "session-slides:editor";

/// What an edit says beside its out, and the edits of a call.
#[derive(Debug, Clone, Default)]
pub(crate) struct Beside {
    /// The slide numbers by reference it kept current; of several edits, their net
    /// (`ooxml_tools_slides::slide_refs::merged`).
    pub(crate) renumbered: Vec<Value>,
    /// What the call's reply tells itself (`ooxml_tools_slides::edit::Working::tells`).
    pub(crate) told: Vec<Told>,
    /// What became of the icons tied to the tables it changed; of several edits, in the end.
    pub(crate) followed: Vec<Followed>,
}

impl Beside {
    /// This edit's, then `later`'s.
    pub(crate) fn then(self, later: Beside) -> Beside {
        Beside {
            renumbered: ooxml_tools_slides::slide_refs::merged(self.renumbered, later.renumbered),
            told: [self.told, later.told].concat(),
            followed: followed::merged(self.followed, later.followed),
        }
    }
}

/// `result` with the icons its call's edits (`made`) deleted with their cells among what it removed:
/// ids the call did not name.
pub(crate) fn with_gone(made: &Mutex<Option<Box<dyn Any + Send>>>, result: &mut ToolResult) {
    let made = made.lock().unwrap_or_else(PoisonError::into_inner);
    let made = made.as_ref().and_then(|made| made.downcast_ref::<Made>());
    if let (Some(made), Outcome::Done(done)) = (made, &mut result.outcome) {
        let gone = || made.beside.followed.iter().flat_map(|table| table.gone.iter().cloned());
        done.removed.extend(gone());
        if let Some(news) = &mut done.news {
            news.removed.extend(gone());
        }
    }
}

/// The versions one call's edits made.
#[derive(Debug, Clone)]
pub(crate) struct Made {
    /// The version its first changing edit was applied to: where the call's step begins.
    pub(crate) before: Snapshot<DeckDoc>,
    /// The version its first changing edit made.
    pub(crate) first: Snapshot<DeckDoc>,
    /// The version its last changing edit made.
    pub(crate) last: Snapshot<DeckDoc>,
    /// Whether its edits ran in a host's batch (whose commit makes the step).
    pub(crate) batch: bool,
    /// How long its commits held the deck's commit lock, all together.
    pub(crate) held: Duration,
    /// How long they waited for it and the deck's gate.
    pub(crate) waited: Duration,
    pub(crate) beside: Beside,
}

/// A deck's editor for one call.
pub(crate) struct CallEditor<'a> {
    pub(crate) store: &'a Store<DeckDoc>,
    /// The deck's versions read as decks.
    pub(crate) decks: &'a DeckReads,
    pub(crate) caller: &'a Caller,
    /// The host's batch's transaction the call's edits run in; `None`: each commits.
    pub(crate) txn: Option<&'a dyn OpTxn>,
    /// The addresses the call sent, each with its argument: none may name another editor's
    /// at the version an edit runs on (`crate::addresses::in_flight`).
    pub(crate) sent: &'a [(String, String)],
    /// The call's `made` (the session's): the versions its edits made, set as each is made.
    pub(crate) made: &'a Mutex<Option<Box<dyn Any + Send>>>,
    /// How its edits measure the deck's text.
    pub(crate) measuring: Measuring<'a>,
}

impl DeckEditor for CallEditor<'_> {
    fn run(&self, edit: &dyn DeckEdit) -> Result<Edited, ToolError> {
        self.commit(&Commit {
            edit,
            decks: self.decks,
            measuring: self.measuring,
            sent: self.sent,
            preview: false,
        })
    }

    fn preview(&self, edit: &dyn DeckEdit) -> Result<Value, ToolError> {
        let commit = Commit {
            edit,
            decks: self.decks,
            measuring: self.measuring,
            sent: self.sent,
            preview: true,
        };
        // a preview ends as a refusal does, so the store publishes no version: only the ids
        // it drew are kept on the head (`Store::keep`), never drawn again
        let ran = match self.txn {
            Some(txn) => txn
                .with::<DeckDoc, _>(|tx, _| tx.run_op(&commit).map(|_| Value::Null))
                .unwrap_or_else(|| Err(Refused::Store(Error::<DeckDoc>::NotHeld))),
            None => self.store.run(self.caller, &commit).map(|_| Value::Null),
        };
        match ran {
            Err(Refused::Previewed(out)) => Ok(out),
            Err(refused) => Err(refused.into_tool()),
            Ok(_) => Err(ToolError::internal("a preview was committed", WHERE)),
        }
    }
}

impl CallEditor<'_> {
    /// `commit` run: on its own, or as an op of the host's batch.
    fn commit(&self, commit: &Commit<'_>) -> Result<Edited, ToolError> {
        let (out, made) = match self.txn {
            Some(txn) => txn
                .with::<DeckDoc, _>(|tx, current| {
                    let before = tx.len();
                    let (out, beside) = tx.run_op(commit)?;
                    if tx.len() == before {
                        return Ok((out, None));
                    }
                    let previous = Arc::clone(current);
                    *current = tx.version_here(&previous);
                    let step = (previous, Arc::clone(current));
                    Ok((
                        out,
                        Some(self.made(step, true, (Duration::ZERO, Duration::ZERO), beside)),
                    ))
                })
                .unwrap_or_else(|| Err(Refused::Store(Error::<DeckDoc>::NotHeld)))
                .map_err(Refused::into_tool)?,
            None => {
                let done = self.store.run(self.caller, commit).map_err(Refused::into_tool)?;
                let (out, beside) = done.out;
                let made = done.previous.filter(|_| done.changed).map(|previous| {
                    let timing = (done.timing.held, done.timing.waited);
                    self.made((previous, done.version), false, timing, beside)
                });
                (out, made)
            }
        };
        let changed = made.is_some();
        if let Some(made) = made {
            *self.made.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(made));
        }
        Ok(Edited { out, changed })
    }

    /// The call's versions with the edit that went from `previous` to `version` added, and what it says
    /// `beside`.
    fn made(
        &self,
        (previous, version): (Snapshot<DeckDoc>, Snapshot<DeckDoc>),
        batch: bool,
        (held, waited): (Duration, Duration),
        beside: Beside,
    ) -> Made {
        let so_far = self
            .made
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .and_then(|m| m.downcast_ref::<Made>())
            .cloned();
        match so_far {
            Some(m) => Made {
                last: version,
                held: m.held + held,
                waited: m.waited + waited,
                beside: m.beside.then(beside),
                ..m
            },
            None => Made {
                before: previous,
                first: Arc::clone(&version),
                last: version,
                batch,
                held,
                waited,
                beside,
            },
        }
    }
}

/// A tool's edit as the deck's store runs it.
struct Commit<'e> {
    edit: &'e dyn DeckEdit,
    decks: &'e DeckReads,
    measuring: Measuring<'e>,
    /// The addresses its call sent.
    sent: &'e [(String, String)],
    /// A preview: nothing it wrote is kept, only the ids it drew.
    preview: bool,
}

/// Why a commit refused.
enum Refused {
    /// A preview ran: what the edit returned (nothing it wrote is published).
    Previewed(Value),
    /// The edit's own refusal.
    Tool(ToolError),
    /// The store's.
    Store(Error<DeckDoc>),
}

impl From<Error<DeckDoc>> for Refused {
    fn from(error: Error<DeckDoc>) -> Self {
        Refused::Store(error)
    }
}

impl Refused {
    fn into_tool(self) -> ToolError {
        match self {
            Refused::Previewed(_) => ToolError::internal("a preview ran as an edit", WHERE),
            Refused::Tool(error) => error,
            Refused::Store(error) => store_error::<DeckDoc>(error, Meanwhile::Edit).to_tool_error(),
        }
    }
}

impl Command<DeckDoc> for Commit<'_> {
    type Out = (Value, Beside);
    type Error = Refused;

    fn validate(&self, _doc: &DeckDoc) -> Result<(), Refused> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, DeckDoc>) -> Result<(Value, Beside), Refused> {
        let doc = tx.doc();
        crate::addresses::in_flight(doc.given(), self.sent).map_err(Refused::Tool)?;
        // the parts as the edit reads them, which its patches are made on
        let on = doc.package().clone();
        // the version it starts from, as the call read it, until it changes anything
        let deck = if tx.is_empty() {
            self.decks.of(tx.base())
        } else {
            self.decks.read(doc.package())
        }
        .map_err(|e| Refused::Tool(ToolError::internal(e.to_string(), WHERE)))?;
        let presentation = deck.presentation().to_owned();
        let mut working = Working::new(deck, doc.seen().clone(), Arc::clone(self.measuring.office))
            .shapes_only(self.edit.reads_shapes_only());
        let out = match self.edit.prepare(&mut working) {
            Ok(out) => out,
            Err(error) => {
                // an id it drew stays drawn, though the edit is refused (0.1's contract)
                let drawn = working.into_drawn();
                if !drawn.is_empty() {
                    tx.keep(DeckChange::Seen(drawn))?;
                }
                return Err(Refused::Tool(error));
            }
        };
        if self.preview {
            // what a preview drew is never drawn again; what it wrote goes
            let drawn = working.into_drawn();
            if !drawn.is_empty() {
                tx.keep(DeckChange::Seen(drawn))?;
            }
            return Err(Refused::Previewed(out));
        }
        let mut writes = working.finish(self.measuring).map_err(Refused::Tool)?;
        read_keys(tx, &on, &writes.reads);
        for key in writes.reads.seen {
            tx.read(DeckKey::Seen(key));
        }
        if writes.reads.slide_ids {
            tx.read(DeckKey::SlideIds);
        }
        let lists = writes.parts.iter().any(|(part, content)| {
            let master = |tree: &Tree| ooxml_xml::view::local(tree.root()) == "sldMaster";
            *part == presentation || matches!(content, Content::Tree(tree) if master(tree))
        });
        parts_written(tx, &on, writes.parts)?;
        if lists {
            writes.drawn.templates = templates_drawn(&on, tx.doc().package(), &presentation);
        }
        if !writes.drawn.is_empty() {
            // kept should the call's batch be refused: an id drawn is never drawn again
            tx.keep(DeckChange::Seen(writes.drawn))?;
        }
        let beside = Beside {
            renumbered: writes.renumbered,
            told: writes.told,
            followed: writes.followed,
        };
        Ok((out, beside))
    }
}

/// The parts `parts` an edit wrote, made on `on`, written: a sheet's by its patches.
fn parts_written(
    tx: &mut Txn<'_, DeckDoc>,
    on: &Package,
    parts: impl IntoIterator<Item = (String, Content)>,
) -> Result<(), Refused> {
    for (part, content) in parts {
        if let Content::Tree(tree) = &content {
            if let Some(patches) = sheet_patches(on, &part, tree) {
                // (none: the sheet as it was, which is no change and makes no version)
                for (patch, keys) in patches {
                    tx.write(DeckChange::Patched {
                        part: part.clone(),
                        patch,
                        keys: keys.into(),
                        restores: None,
                    })?;
                }
                continue;
            }
            // (shared nodes are told alike by their pointers: only what the edit made
            // anew is compared)
            if on
                .tree(&part)
                .ok()
                .flatten()
                .is_some_and(|old| old.root() == tree.root())
            {
                continue;
            }
        }
        let change = match content {
            Content::Tree(tree) => PartChange::Put {
                part,
                content: PartContent::Tree(tree),
            },
            Content::Bytes(bytes) => PartChange::Put {
                part,
                content: PartContent::Bytes(bytes),
            },
            Content::Removed => PartChange::Remove { part },
        };
        tx.write(DeckChange::Part(change))?;
    }
    Ok(())
}

/// The layout and master ids an edit gave: those `after` lists that `on` does not.
fn templates_drawn(on: &Package, after: &Package, presentation: &str) -> BTreeSet<u64> {
    let ids = |package: &Package| -> BTreeSet<u64> {
        let listed = ooxml_slides::layout_list::template_ids(package, presentation).unwrap_or_default();
        listed.into_iter().map(|entry| entry.id).collect()
    };
    ids(after).difference(&ids(on)).copied().collect()
}

/// What an edit read, as the keys its transaction reads (`on`: the version it read): a part
/// read whole is its [`DeckKey::Part`] and its [`DeckKey::Content`]; a sheet part read by shape
/// only its [`DeckKey::Part`], with each shape's [`DeckKey::Shape`] (that of the tree's member
/// it is or is in; a shape without a durable member reads the part's content), and its
/// [`DeckKey::Sheet`] where its members were read (a new shape's id drawn: a shape the edit
/// added reads its own key).
fn read_keys(tx: &mut Txn<'_, DeckDoc>, on: &Package, reads: &Reads) {
    for part in &reads.parts {
        tx.read(DeckKey::Part(part.clone()));
        tx.read(DeckKey::Content(part.clone()));
    }
    for part in reads.sheets.difference(&reads.parts) {
        tx.read(DeckKey::Part(part.clone()));
    }
    for part in &reads.there {
        tx.read(DeckKey::Part(part.clone()));
    }
    for part in &reads.tied {
        tx.read(DeckKey::Tied(part.clone()));
    }
    for part in &reads.referenced {
        tx.read(DeckKey::Referenced(part.clone()));
    }
    for extension in &reads.named {
        tx.read(DeckKey::Named(extension.clone()));
    }
    for extension in &reads.defaulted {
        tx.read(DeckKey::NamedGone(extension.clone()));
    }
    if reads.tags {
        tx.read(DeckKey::Tags);
    }
    for part in reads.members.difference(&reads.parts) {
        tx.read(DeckKey::Sheet(part.clone()));
    }
    // (the shapes of one part after another)
    let mut indexed: Option<(&String, Option<ShapeIndex>)> = None;
    for (part, local) in reads.shapes.iter().filter(|(part, _)| !reads.parts.contains(part)) {
        if indexed.as_ref().is_none_or(|(of, _)| *of != part) {
            let tree = on.tree(part).ok().flatten();
            indexed = Some((part, tree.map(|tree| ShapeIndex::of_part(tree.root()))));
        }
        let index = indexed.as_ref().and_then(|(_, index)| index.as_ref());
        let member = index.and_then(|index| sheet_patch::member_of(index, local));
        // (a shape the edit added itself, its members read: by its own key)
        let added = || reads.members.contains(part) && !local.contains('#');
        tx.read(match member {
            Some(local) => DeckKey::Shape {
                part: part.clone(),
                local,
            },
            None if added() => DeckKey::Shape {
                part: part.clone(),
                local: local.clone(),
            },
            None => DeckKey::Content(part.clone()),
        });
    }
}

/// `tree`, `part` as an edit wrote it, as patches keyed by shape against the part as `on`
/// has it ([`sheet_patch::patched`]); `None` where it is written whole (a new part, not a
/// sheet's, or a change not of members), empty where the edit left it as it was.
fn sheet_patches(on: &Package, part: &str, tree: &Tree) -> Option<Vec<sheet_patch::Keyed>> {
    let old = on.tree(part).ok().flatten()?;
    if !sheet_patch::is_sheet(old.root()) {
        return None;
    }
    // (nothing to patch in a sheet that is not as it was: written whole)
    sheet_patch::patched(part, &old, tree).filter(|patches| !patches.is_empty() || old.root() == tree.root())
}

#[cfg(test)]
mod tests;
