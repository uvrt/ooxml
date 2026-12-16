//! Owns: the dispatch of a tool call ([`Session::call`], [`Session::edit`], a batch's op):
//! the arguments taken as meant, the tool and its document found, the handler run on the
//! versions the call's context names (else on the documents' heads), and what the call made
//! -- its versions ([`CallMade`]), the ids it retired, who made its step -- noted; `undo`
//! handed to the session's own.
//!
//! Must not: hold a lock while a handler runs, implement a tool, or run `read_batch` (the
//! host's: its one implementation, `ooxml-host`'s `read_batch`).

use crate::batch::READ_BATCH;
use crate::context::CallCancel;
use crate::format::{Deferred, Finished, FormatRun, LockSpent};
use crate::session::Opened;
use crate::undo::UNDO;
use crate::{CallContext, DocId, DocKind, Session, SessionError};
use ooxml_base::Cancel;
use ooxml_store::OpTxn;
use ooxml_tools::{Accepted, Refusal, ToolError, ToolResult, ToolSpec, WayOut};
use serde_json::{Map, Value};
use std::any::Any;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

/// A call's tool and its arguments as meant: those the host took as meant, borrowed as
/// given, unless a field is ignored for the document's kind.
type Found<'a> = (Arc<dyn ooxml_tools::Tool>, Cow<'a, Map<String, Value>>);

/// The versions a batch reads, by document.
pub(crate) type Pinned = BTreeMap<DocId, Opened>;

/// What one call gathers as it runs: the document version it read, its warnings, the
/// versions its batch reads, and where it may ask where blocks are laid out.
pub(crate) struct CallState<'p> {
    opened: Option<Opened>,
    warnings: Vec<String>,
    pinned: Option<&'p mut Pinned>,
    /// The other documents the call names, by the names it gives them, at the versions
    /// pinned for it.
    others: Vec<(String, Opened)>,
    /// The name the call gives its own document.
    named: String,
    /// What the call's edits made, as its document's format keeps it.
    made: Mutex<Option<Box<dyn Any + Send>>>,
    /// The date the call's writes carry.
    date: String,
    /// Whether the call's arguments were taken as meant already (by the host: design phase
    /// 3, one acceptance), so the session takes them as they are.
    accepted: bool,
    /// The batch's transaction the call's edits run in, where it is handed one.
    txn: Option<&'p dyn OpTxn>,
    /// What the call keeps once its batch is published.
    deferred: Mutex<Vec<Deferred>>,
    /// The typed field the session's own acceptance took apart (a call not taken by the
    /// host; the host's is in the call's context).
    typed: Option<ooxml_tools::typed::Typed>,
}

impl<'p> CallState<'p> {
    /// A call's state as it starts: the versions its batch reads (`pinned`), its writes'
    /// `date`, whether its arguments were taken as meant already, and the batch's transaction
    /// its edits run in.
    fn new(pinned: Option<&'p mut Pinned>, date: String, accepted: bool, txn: Option<&'p dyn OpTxn>) -> Self {
        CallState {
            opened: None,
            warnings: Vec::new(),
            pinned,
            others: Vec::new(),
            named: String::new(),
            made: Mutex::new(None),
            date,
            accepted,
            txn,
            deferred: Mutex::new(Vec::new()),
            typed: None,
        }
    }
}

/// The versions one changing call made ([`Session::edit`]): its first edit's number and its
/// last edit's version, held -- the call's own, whatever other calls committed meanwhile.
#[derive(Clone)]
pub struct CallMade {
    /// The number of the version its first edit made.
    pub first: u64,
    /// The version its first edit was applied to, held ([`Opened::number`] its state
    /// number): the state its step goes from, the call's own however many steps others
    /// commit before the host reads it (the session's history may have let it go by then).
    pub before: Opened,
    /// The version its last edit made.
    pub last: Opened,
    /// What its format says of the call beside ([`Finished::format`]: a Word call's touched,
    /// validation and reflow, `ooxml-session-word`'s `WordMade`).
    pub format: Option<Arc<dyn Any + Send + Sync>>,
    /// Where its commits' time went ([`Finished::lock`]).
    pub lock: LockSpent,
}

/// One op of a host's batch run in the batch's transaction ([`Session::edit_in`]).
pub struct InBatch {
    /// Its reply (its version the state number its batch's commit is expected to be given).
    pub result: ToolResult<Value>,
    /// The versions its edits made, the batch's own until it is published; `None` where it
    /// changed nothing.
    pub made: Option<CallMade>,
    /// What its format keeps once the batch is published, in order.
    pub deferred: Vec<Deferred>,
}

impl InBatch {
    /// The reply and the versions, as a call that is not a batch's op takes them.
    fn into_call(self) -> (ToolResult<Value>, Option<CallMade>) {
        (self.result, self.made)
    }
}

/// The versions `context` names, by document.
pub(crate) fn pinned_by(context: &CallContext) -> Pinned {
    context.at.iter().map(|o| (o.id.clone(), o.clone())).collect()
}

impl Session {
    /// Run the tool `name` with `arguments` (a JSON object, or its text) under `context`:
    /// the arguments taken as meant and validated, the document found, the handler run on
    /// the version `context` names for it, else on its head snapshot. Never panics and
    /// never fails: what went wrong is the result's error, with its way out -- a panic in
    /// the tool too, as an `internal` failure (counted in [`crate::SessionStats::panics`]).
    pub fn call(&self, name: &str, arguments: Value, context: &CallContext) -> ToolResult<Value> {
        if name == READ_BATCH {
            self.counts.calls.fetch_add(1, Ordering::Relaxed);
            let error = ToolError::internal(
                "read_batch runs in the host (ooxml-host), not in a session",
                "session:dispatch",
            );
            self.counts.failed(name, &error);
            return ToolResult::failed(error);
        }
        if name == UNDO {
            self.counts.calls.fetch_add(1, Ordering::Relaxed);
            let retry = arguments.clone();
            let result = catch_unwind(AssertUnwindSafe(|| self.call_undo(arguments, context)))
                .unwrap_or_else(|panic| self.panicked(name, retry, &*panic, false));
            if let ooxml_tools::Outcome::Failed(error) = &result.outcome {
                self.counts.failed(name, error);
            }
            return result;
        }
        let mut pinned = pinned_by(context);
        self.run_one(name, arguments, context, Some(&mut pinned)).0
    }

    /// Run the editing tool `name` as [`Session::call`] does, and the versions its edits
    /// made (`None` where it changed nothing): the call's step, as a host that numbers the
    /// document's steps takes it while other calls commit to the document concurrently.
    pub fn edit(&self, name: &str, arguments: Value, context: &CallContext) -> (ToolResult<Value>, Option<CallMade>) {
        let mut pinned = pinned_by(context);
        self.run_one(name, arguments, context, Some(&mut pinned))
    }

    /// [`Session::edit`] of a call whose arguments its host took as meant already
    /// ([`ooxml_tools::ToolSpec::accept`], the one acceptance): they are validated arguments,
    /// run as they are -- no note is added twice, no alias read again.
    pub fn edit_accepted(
        &self,
        name: &str,
        arguments: Map<String, Value>,
        context: &CallContext,
    ) -> (ToolResult<Value>, Option<CallMade>) {
        let mut pinned = pinned_by(context);
        self.run(name, Value::Object(arguments), context, Some(&mut pinned), true, None)
            .into_call()
    }

    /// [`Session::edit_accepted`] of one op of a host's batch of one document, its edits run in
    /// the batch's transaction `txn` (on the version the ops before it left): its step is the
    /// batch's, and what its format keeps waits for the batch's publish.
    pub fn edit_in(
        &self,
        name: &str,
        arguments: Map<String, Value>,
        context: &CallContext,
        txn: &dyn OpTxn,
    ) -> InBatch {
        let mut pinned = pinned_by(context);
        self.run(
            name,
            Value::Object(arguments),
            context,
            Some(&mut pinned),
            true,
            Some(txn),
        )
    }

    /// One call and the versions its edits made; `pinned`, the versions it reads (its
    /// context's, each document else at its head).
    fn run_one(
        &self,
        name: &str,
        arguments: Value,
        context: &CallContext,
        pinned: Option<&mut Pinned>,
    ) -> (ToolResult<Value>, Option<CallMade>) {
        self.run(name, arguments, context, pinned, false, None).into_call()
    }

    /// [`Session::run_one`]; `accepted`: the arguments were taken as meant by the host;
    /// `txn`: the batch's transaction its edits run in.
    fn run(
        &self,
        name: &str,
        arguments: Value,
        context: &CallContext,
        pinned: Option<&mut Pinned>,
        accepted: bool,
        txn: Option<&dyn OpTxn>,
    ) -> InBatch {
        self.counts.calls.fetch_add(1, Ordering::Relaxed);
        let cancel = CallCancel::new(context, &*self.context.cancel, &*self.context.clock);
        let date = context.date.clone().unwrap_or_else(|| self.date());
        let mut state = CallState::new(pinned, date, accepted, txn);
        // a panic in the handler is the call's internal failure (crate::panics), never the host's
        // (the arguments borrowed by the run, so a panic's reply gives them as they came)
        let run = AssertUnwindSafe(|| self.dispatch(name, &arguments, context, &cancel, &mut state));
        let mut result = catch_unwind(run).unwrap_or_else(|panic| {
            let changed = state.made.get_mut().unwrap_or_else(PoisonError::into_inner).is_some();
            // (a typed field written back in, so the way out is the call whole)
            let arguments = match (arguments, state.typed.as_ref().or(context.typed.as_ref())) {
                (Value::Object(map), Some(typed)) => Value::Object(ooxml_tools::typed::whole(&map, Some(typed))),
                (arguments, _) => arguments,
            };
            self.panicked(name, arguments, &*panic, changed)
        });
        if let ooxml_tools::Outcome::Failed(error) = &result.outcome {
            self.counts.failed(name, error);
        }
        let made = state.made.get_mut().unwrap_or_else(PoisonError::into_inner).take();
        let mut call_made = None;
        if let Some(opened) = state.opened.take() {
            result.doc = Some(state.named.clone());
            // a changing call's version is the last it made (else the head it left); a
            // reading call's, the one read
            let mutates = self.registry.named(name).is_some_and(|t| t.spec().flags.mutates);
            let document = self.document(&opened.id).ok();
            let finished = made.zip(document.as_ref()).and_then(|(made, document)| {
                let none = Map::new();
                let run = self.format_run(name, &none, &opened, &state, context, &cancel);
                let finished = document.doc.finish(made, &run)?;
                // its step and who made it, unless it ran in a batch (whose close makes the step)
                if !finished.batch {
                    document.stepped(finished.last.seq(), finished.last.number(), Some(name), context);
                    // the version it published (in a batch, the batch's commit publishes)
                    result.app.commit = Some(finished.last.seq());
                }
                Some(finished)
            });
            call_made = finished.zip(document.as_ref()).map(|(finished, document)| {
                let Finished {
                    first,
                    before,
                    last,
                    format,
                    lock,
                    ..
                } = finished;
                CallMade {
                    first,
                    before: Self::opened(&opened.id, document, before),
                    last: Self::opened(&opened.id, document, last),
                    format,
                    lock,
                }
            });
            // (state numbers, as the tool layer numbers the document's states)
            let head = || document.as_ref().map(|d| d.head().number());
            let left = call_made.as_ref().map(|m| m.last.number());
            result.version = Some(
                left.or_else(|| if mutates { head() } else { None })
                    .unwrap_or_else(|| opened.number()),
            );
        }
        let mut warnings = state.warnings;
        warnings.append(&mut result.warnings);
        result.warnings = warnings;
        result.app.tool = name.to_owned();
        InBatch {
            result,
            made: call_made,
            deferred: std::mem::take(state.deferred.get_mut().unwrap_or_else(PoisonError::into_inner)),
        }
    }

    /// The run of `name` with `arguments` on `opened`, as its format is handed it.
    fn format_run<'a>(
        &'a self,
        name: &'a str,
        arguments: &'a Map<String, Value>,
        opened: &'a Opened,
        state: &'a CallState<'_>,
        context: &'a CallContext,
        cancel: &'a CallCancel<'a>,
    ) -> FormatRun<'a> {
        FormatRun {
            tool: name,
            arguments,
            typed: state.typed.as_ref().or(context.typed.as_ref()),
            doc: opened,
            named: &state.named,
            others: &state.others,
            context,
            cancel,
            date: &state.date,
            locale: context.locale.as_ref().or(self.config.locale.as_ref()),
            made: &state.made,
            txn: state.txn,
            deferred: &state.deferred,
        }
    }

    fn dispatch(
        &self,
        name: &str,
        arguments: &Value,
        context: &CallContext,
        cancel: &CallCancel<'_>,
        state: &mut CallState<'_>,
    ) -> ToolResult<Value> {
        let found = self.found(name, arguments, cancel, state);
        let (tool, arguments) = match found {
            Ok(found) => found,
            Err(error) => return ToolResult::failed(error),
        };
        let Some(doc) = state.opened.as_ref() else {
            return ToolResult::failed(ToolError::internal("no document", "session:dispatch"));
        };
        let document = match self.document(&doc.id) {
            Ok(document) => document,
            Err(error) => return ToolResult::failed(error.to_tool_error()),
        };
        let run = self.format_run(name, &arguments, doc, state, context, cancel);
        document.doc.run(&*tool, &run)
    }

    /// The tool a call names, its arguments as meant, and the document it reads (kept in
    /// `state`).
    fn found<'a>(
        &self,
        name: &str,
        arguments: &'a Value,
        cancel: &dyn Cancel,
        state: &mut CallState<'_>,
    ) -> Result<Found<'a>, ToolError> {
        cancel.check().map_err(|e| SessionError::from(e).to_tool_error())?;
        let spec = self.spec_named(name)?;
        let mut arguments = match arguments {
            Value::Object(arguments) if state.accepted => Cow::Borrowed(arguments),
            arguments => {
                let Accepted {
                    arguments,
                    notes,
                    typed,
                } = spec.accept(arguments.clone())?;
                state.warnings.extend(notes);
                state.typed = typed;
                Cow::Owned(arguments)
            }
        };
        let (named, doc) = self.document_of(spec, &arguments, state.pinned.as_deref_mut())?;
        state.others = self.others_of(spec, &arguments, &doc.id, state.pinned.as_deref_mut())?;
        state.named = named;
        let tool = self
            .registry
            .get(name, doc.kind)
            .ok_or_else(|| self.not_served(name, doc.kind))?;
        let kind = Some(doc.kind.as_str());
        if spec.ignores(kind, &arguments) {
            state.warnings.extend(spec.ignored_for(kind, arguments.to_mut()));
        }
        state.opened = Some(doc);
        Ok((Arc::clone(tool), arguments))
    }

    /// The definition of `name` (the first registered: tools of one name share it).
    fn spec_named(&self, name: &str) -> Result<&ToolSpec, ToolError> {
        if let Some(tool) = self.registry.named(name) {
            return Ok(tool.spec());
        }
        let names = self.registry.names();
        let message = format!("no tool {}", ooxml_tools::pyfmt::repr_str(name));
        let way_out =
            WayOut::names(names).ok_or_else(|| ToolError::internal("the session has no tools", "session:registry"))?;
        Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out))
    }

    /// `name` refused for a `kind` document, with the documents it serves.
    fn not_served(&self, name: &str, kind: DocKind) -> ToolError {
        let table = self.read_table();
        let open: Vec<String> = table
            .iter()
            .filter(|(_, d)| self.registry.get(name, d.kind).is_some())
            .map(|(id, _)| id.to_string())
            .collect();
        drop(table);
        let message = format!("{name} does not serve {kind} documents yet");
        match WayOut::names(open) {
            Some(way_out) => ToolError::refusal(Refusal::Refused, message, way_out).at("doc"),
            None => ToolError::failure(ooxml_tools::Failure::Internal, message).at("doc"),
        }
    }
}
