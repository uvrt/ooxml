//! Owns: a call's admission, the one step every call goes through before it runs -- a call on
//! its own, a `batch`'s op, a `read_batch`'s op ([`Admit`] says which): 1. the tool's name read
//! (a namespace stripped, another spelling read as the one tool it names); an unknown one
//! refused (a data tool with no data directory, the application's own tool in a batch, else
//! the tools it most likely means); 2. an op's tool that its batch cannot run; 3. the role of
//! the tool; then, its arguments: 4. the one acceptance (the tool's spec, rule 1's intent
//! rules; the host's words for an action or a key the tool lacks); 5. the call's own role; 6.
//! a `read_batch`'s op that would change its document. Each refusal is worded once, here; an
//! op's is at its field in the op (`tool`, `arguments.x`).
//!
//! Must not: run anything, or reach a document: the pipeline does once the call is admitted.

use crate::catalogue::{Catalogue, Entry, Own};
use crate::session::HostSession;
use ooxml_session::READ_BATCH;
use ooxml_tools::roles::RoleSet;
use ooxml_tools::typed::{Read, Typed};
use ooxml_tools::{Given, GivenCall, Refusal, ToolError, WayOut};
use serde_json::{Map, Value};
use std::sync::Arc;

/// The tool `batch`'s name.
const BATCH: &str = "batch";

/// Where a call is admitted: on its own, or as an op of a `batch` or a `read_batch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Admit {
    /// A call on its own.
    Call,
    /// An op of a `batch`.
    Batch,
    /// An op of a `read_batch`: reads only.
    ReadBatch,
}

impl Admit {
    /// The batch an op runs within (`batch` for a call on its own: the tools a model may
    /// mean are every tool of its roles, as a `batch`'s are).
    fn within(self) -> &'static str {
        match self {
            Admit::Call | Admit::Batch => BATCH,
            Admit::ReadBatch => READ_BATCH,
        }
    }

    /// Whether it is an op of a batch.
    fn in_batch(self) -> bool {
        self != Admit::Call
    }

    /// `error` about the call's arguments at its field in the op: `arguments.x` (or
    /// `arguments`) in a batch, as it is for a call on its own.
    fn at_arguments(self, error: ToolError) -> ToolError {
        if !self.in_batch() {
            return error;
        }
        let field = error
            .field()
            .map_or_else(|| "arguments".to_owned(), |f| format!("arguments.{f}"));
        error.at(field)
    }
}

/// A call whose tool is known, its role allowed, its arguments not yet taken.
pub(crate) struct Named<'c> {
    /// Its tool.
    pub(crate) entry: &'c Entry,
    /// The call as given, with its tool's name as read: its refusals' way out.
    pub(crate) given: Arc<Given>,
    /// What was read as what.
    pub(crate) notes: Vec<String>,
}

/// A call admitted: its tool, its arguments taken as meant.
pub(crate) struct Admitted<'c> {
    /// Its tool.
    pub(crate) entry: &'c Entry,
    /// The call as given, with its tool's name as read: its refusals' way out.
    pub(crate) given: Arc<Given>,
    /// Its arguments taken as meant.
    pub(crate) arguments: Map<String, Value>,
    /// Its typed field, taken apart from them ([`ooxml_tools::typed`]).
    pub(crate) typed: Option<Typed>,
    /// What was read as what: the reply's first warnings.
    pub(crate) notes: Vec<String>,
    /// Whether it changes its document.
    pub(crate) changes: bool,
}

/// A call not admitted: why, and what was read on the way.
pub(crate) struct Refused<'c> {
    /// The refusal, with its way out.
    pub(crate) error: ToolError,
    /// The tool's name as read (as given, or the name after its namespace, where it is no
    /// tool).
    pub(crate) tool: String,
    /// The tool, where the name is one.
    pub(crate) entry: Option<&'c Entry>,
    /// The call as given (with its tool's name as read, where it is a tool).
    pub(crate) given: Arc<Given>,
    /// What was read as what.
    pub(crate) notes: Vec<String>,
}

impl HostSession {
    /// Admit a call of the tool `name` with `arguments` (as given), with `roles`, `how` it is
    /// called: [`HostSession::admit_tool`], then [`HostSession::admit_arguments`].
    pub(crate) fn admit(
        &self,
        name: &str,
        arguments: Value,
        roles: RoleSet,
        how: Admit,
    ) -> Result<Admitted<'_>, Refused<'_>> {
        let given = Given::new(name, &arguments);
        let named = self.admit_tool(given, roles, how)?;
        self.admit_arguments(named, arguments, roles, how)
    }

    /// Steps 1 to 3: the tool `given` names read, refused where it is none, where the batch
    /// `how` names cannot run it, or where `roles` reach none of its toolsets.
    pub(crate) fn admit_tool(&self, given: Given, roles: RoleSet, how: Admit) -> Result<Named<'_>, Refused<'_>> {
        let catalogue = &self.host.catalogue;
        let mut notes = Vec::new();
        let tool = catalogue.tool_named(given.tool(), &mut notes, true);
        let Some(entry) = catalogue.get(&tool) else {
            let error = self.no_tool(&given, roles, how);
            return Err(Refused {
                error,
                tool,
                entry: None,
                given: Arc::new(given),
                notes,
            });
        };
        let given = Arc::new(given.named(tool));
        let refused = |error: ToolError, notes: Vec<String>| Refused {
            error,
            tool: entry.name().to_owned(),
            entry: Some(entry),
            given: Arc::clone(&given),
            notes,
        };
        if how.in_batch() && !entry.runs_in(how.within()) {
            return Err(refused(not_runnable(entry, how, &given), notes));
        }
        let field = how.in_batch().then_some("tool");
        if let Err(error) = Catalogue::check_role(entry, None, roles, field, &given) {
            return Err(refused(error, notes));
        }
        Ok(Named { entry, given, notes })
    }

    /// Steps 4 to 6 of `named`'s `arguments` as given: [`HostSession::admit_read`] of them read
    /// for its tool (a typed field read apart: [`ooxml_tools::ToolSpec::read_value`]).
    pub(crate) fn admit_arguments<'c>(
        &'c self,
        named: Named<'c>,
        arguments: Value,
        roles: RoleSet,
        how: Admit,
    ) -> Result<Admitted<'c>, Refused<'c>> {
        // a batch's op is its tool and its arguments: what else it gives is not read
        let arguments = match named.entry.own {
            Some(Own::Batch | Own::ReadBatch) => ops_read(arguments),
            _ => arguments,
        };
        let read = named.entry.spec.read_value(arguments);
        self.admit_read(named, read, roles, how)
    }

    /// Steps 4 to 6: `named`'s arguments, as `read` for its tool, taken as meant (a refusal
    /// worded by the walk over the call as given: `named.given`), its own role, and in a
    /// `read_batch`, that it only reads.
    pub(crate) fn admit_read<'c>(
        &'c self,
        named: Named<'c>,
        read: Read,
        roles: RoleSet,
        how: Admit,
    ) -> Result<Admitted<'c>, Refused<'c>> {
        let Named {
            entry,
            given,
            mut notes,
        } = named;
        let refused = |error: ToolError, notes: Vec<String>| Refused {
            error,
            tool: entry.name().to_owned(),
            entry: Some(entry),
            given: Arc::clone(&given),
            notes,
        };
        let as_given = || Value::Object(given.arguments().clone());
        let accepted = match entry.spec.accept_read(read, &as_given) {
            Ok(accepted) => accepted,
            Err(error) => {
                let error = how.at_arguments(self.reworded(entry, &given, error, roles));
                return Err(refused(error, notes));
            }
        };
        notes.extend(accepted.notes);
        let (arguments, typed) = (accepted.arguments, accepted.typed);
        if let Err(error) = Catalogue::check_role(entry, Some(&arguments), roles, None, &given) {
            return Err(refused(how.at_arguments(error), notes));
        }
        let changes = entry.changes(&arguments);
        if changes && how == Admit::ReadBatch {
            return Err(refused(reads_only(entry, &given), notes));
        }
        Ok(Admitted {
            entry,
            given,
            arguments,
            typed,
            notes,
            changes,
        })
    }

    /// The refusal of a call of `given.tool`, which is no tool.
    fn no_tool(&self, given: &Given, roles: RoleSet, how: Admit) -> ToolError {
        let name = given.tool();
        let first = if how.in_batch() {
            self.host.settings.own_tool_refused(name, how.within(), given)
        } else {
            crate::data::data_unset(name, given)
        };
        first.unwrap_or_else(|| {
            self.host
                .catalogue
                .no_tool(name, roles, how.in_batch(), how.within(), given)
        })
    }

    /// The acceptance's refusal in the host's words where it knows more: the action a name
    /// meant, or why a tool takes no key.
    fn reworded(&self, entry: &Entry, given: &Given, error: ToolError, roles: RoleSet) -> ToolError {
        match error.field() {
            Some("action") => {
                let action = given.arguments().get("action").and_then(Value::as_str).unwrap_or("");
                let message = self
                    .host
                    .catalogue
                    .action_message(entry, action, error.message(), roles);
                error.with_message(message)
            }
            Some("key") if entry.spec.flags.mutates => error.with_message(format!(
                "{} takes no key: a retry key is for the tools that create something, so a repeat makes \
                 nothing twice; this one is safe to repeat as it is -- resend without key",
                entry.name()
            )),
            _ => error,
        }
    }
}

/// The refusal of an op whose tool its batch cannot run: the other batch that can, else on
/// its own.
fn not_runnable(entry: &Entry, how: Admit, given: &Given) -> ToolError {
    let (tool, within) = (entry.name(), how.within());
    let other = (how == Admit::Batch && entry.runs_in(READ_BATCH)).then_some(READ_BATCH);
    let error = match other {
        Some(other) => ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{tool} cannot run inside a {within}; call it in {other} (with other reads), or on its own"),
            WayOut::names([other.to_owned(), tool.to_owned()]).unwrap_or_else(|| given.way_out()),
        ),
        None => ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{tool} cannot run inside a {within}; call it on its own"),
            given.way_out(),
        ),
    };
    error.at("tool")
}

/// The refusal of a `read_batch`'s op that changes its document.
fn reads_only(entry: &Entry, given: &Given) -> ToolError {
    let tool = entry.name();
    let message = format!(
        "{tool} changes the document, and read_batch only reads: send this op in batch (with the other \
         changes), or call it on its own"
    );
    ToolError::refusal(
        Refusal::Refused,
        message,
        WayOut::names([BATCH.to_owned(), tool.to_owned()]).unwrap_or_else(|| given.way_out()),
    )
    .at("tool")
}

/// A `batch`'s or `read_batch`'s arguments with each op's keys other than `tool` and
/// `arguments` dropped (today's host reads those two alone).
fn ops_read(mut arguments: Value) -> Value {
    if let Some(Value::Array(ops)) = arguments.get_mut("ops") {
        for op in ops.iter_mut() {
            if let Value::Object(op) = op {
                op.retain(|key, _| key == "tool" || key == "arguments");
            }
        }
    }
    arguments
}
