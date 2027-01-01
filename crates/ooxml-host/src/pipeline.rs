//! Owns: one call's pipeline (design phase 3, section 6), each step refusing with its way
//! out: 1. the tool's name read (a namespace stripped, another spelling read as the one tool
//! it names, a withdrawn tool refused with what to call instead, an unknown one with the
//! tools it most likely means); 2. the role check; 3. the one acceptance (the tool's spec:
//! rule 1's intent rules, their notes the reply's first warnings; the host's words for an
//! action or a key the tool lacks); 4.-5. the document and its refs (`$name` on the
//! declared paths, a changing call's ref names folded and owned first); a retry key's
//! repeat; 9. the handler, on the version the call reads, run by the document's format; 10.
//! its effects applied once its change is published (the refs it defined, kept with the
//! version it left; its images counted); 11. the checks its format makes of a changing call;
//! then the reply's warnings in today's order, and the call's record.
//!
//! Must not: hold the session's stores while the handler runs, or reach a document's head
//! for a handler: the format runs the handler on the version the call reads.

use crate::admit::{Admit, Admitted, Refused};
use crate::catalogue::{Entry, Own, Seamed};
use crate::own::OwnCall;
use crate::own_refs::OwnRefs;
use crate::records::{CallRecord, RecordedArguments};
use crate::session::{CallAs, HostSession};
use crate::values::WithValues;
use ooxml_base::LocalMoment;
use ooxml_session::datasets::CallDatasets;
use ooxml_session::{CallContext, CallRefs, DocId, RefOwner};
use ooxml_store::Caller;
use ooxml_tools::blobs::BlobList;
use ooxml_tools::roles::RoleSet;
use ooxml_tools::typed::{Read, Typed};
use ooxml_tools::{Given, GivenCall, Holding, OpEffects, Outcome, PlaceKind, ScopedStep, ToolError, ToolResult};
use serde_json::{Map, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

/// A call's arguments as the application gives them.
enum Arguments {
    /// A value.
    Value(Value),
    /// Their JSON text.
    Text(String),
}

/// Why a call was not run at all: the application's mistake, never the model's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRun {
    /// The roles asked for are not all the session's.
    Roles(String),
}

/// A call's arguments with their refs resolved.
pub(crate) struct WithRefs {
    /// The arguments.
    pub(crate) arguments: Map<String, Value>,
    /// What was read as what.
    pub(crate) notes: Vec<String>,
    /// Each ref name the call gives that it keeps folded: `(kept, given)`.
    pub(crate) folded: Vec<(String, String)>,
}

/// What one call gathers as it goes through the pipeline, for its reply and its record.
pub(crate) struct Going {
    /// The tool as the host read its name.
    tool: String,
    /// The notes on what was read as what: the reply's first warnings.
    pub(crate) notes: Vec<String>,
    /// The documents it named.
    pub(crate) docs: Vec<String>,
    /// Its arguments as its record keeps them, once taken as meant.
    taken: Option<RecordedArguments>,
    /// Its arguments as given: the way out of its refusals, and its record's where it failed
    /// before they were taken.
    given: Option<Arc<Given>>,
    /// Its arguments as given where they were no JSON object: their text, for its record.
    raw: Option<String>,
    /// Its typed field, taken apart from its arguments ([`ooxml_tools::typed`]): handed to
    /// its handler in its context.
    pub(crate) typed: Option<Typed>,
    /// The versions it reads, where a batch pins them (each document at the version the
    /// batch's first op on it read); `None`: each document's head.
    pub(crate) pinned: Option<Vec<ooxml_session::Opened>>,
    /// How long its commits held its documents' commit locks and waited for them and their
    /// gates.
    pub(crate) lock: ooxml_session::LockSpent,
    /// The moment the application dates the call's writes by ([`CallAs::date`]); `None`:
    /// the session's clock.
    pub(crate) date: Option<String>,
    /// Its moment in the application's time zone ([`CallAs::now`]).
    pub(crate) now: Option<LocalMoment>,
}

/// The moment a call runs at: the date its writes carry (`None`: the session's clock's), and
/// what `TODAY` and `NOW` give ([`CallAs::now`]).
#[derive(Clone, Copy, Default)]
pub(crate) struct At<'a> {
    pub(crate) date: Option<&'a str>,
    pub(crate) now: Option<LocalMoment>,
}

impl Going {
    /// A call of `tool` not yet read.
    pub(crate) fn new(tool: &str) -> Going {
        Going {
            tool: tool.to_owned(),
            notes: Vec::new(),
            docs: Vec::new(),
            taken: None,
            given: None,
            raw: None,
            typed: None,
            pinned: None,
            lock: ooxml_session::LockSpent::default(),
            date: None,
            now: None,
        }
    }

    pub(crate) fn at(&self) -> At<'_> {
        At {
            date: self.date.as_deref(),
            now: self.now,
        }
    }
}

impl HostSession {
    /// Run one call of the tool `name` with `arguments` (a JSON object, or its text), with
    /// the roles and context `how` gives: never fails for the model's mistakes -- what went
    /// wrong is the reply's error, with its way out -- and never panics (a panic is the
    /// reply's `internal` error).
    ///
    /// # Errors
    /// [`NotRun`] for the application's mistake (roles the session does not hold).
    pub fn call(&self, name: &str, arguments: Value, how: &CallAs) -> Result<ToolResult, NotRun> {
        self.call_recorded(name, arguments, how).map(|(result, _)| result)
    }

    /// [`HostSession::call`], with the call's record as the session's log keeps it.
    ///
    /// # Errors
    /// As [`HostSession::call`].
    pub fn call_recorded(
        &self,
        name: &str,
        arguments: Value,
        how: &CallAs,
    ) -> Result<(ToolResult, CallRecord), NotRun> {
        self.called(name, Arguments::Value(arguments), how)
    }

    /// [`HostSession::call_recorded`] of arguments given as JSON `text`, as a client sends
    /// them (phase 5, A3e): a tool's typed field is read from the text straight into its
    /// values ([`ooxml_tools::ToolSpec::read_text`]), the text kept as the call as given.
    /// Text that is no JSON, or no JSON object, is the call [`HostSession::call`] makes of
    /// it: its value, else the text as a string.
    ///
    /// # Errors
    /// As [`HostSession::call`].
    pub fn call_text(&self, name: &str, text: String, how: &CallAs) -> Result<(ToolResult, CallRecord), NotRun> {
        if !text.trim_start().starts_with('{') {
            let arguments = serde_json::from_str(&text).unwrap_or(Value::String(text));
            return self.call_recorded(name, arguments, how);
        }
        self.called(name, Arguments::Text(text), how)
    }

    /// One call, its arguments as given.
    fn called(&self, name: &str, arguments: Arguments, how: &CallAs) -> Result<(ToolResult, CallRecord), NotRun> {
        let roles = self.narrowed(how.roles).map_err(NotRun::Roles)?;
        let clock = &self.session.context().clock;
        let started = clock.monotonic();
        let cpu = clock.thread_cpu();
        let mut going = Going::new(name);
        // one moment for the whole call (a batch's ops, the edits a field update makes): the
        // application's, else the session's (its fixed time, or its clock's)
        going.now = how.now;
        going.date = Some(how.date.clone().unwrap_or_else(|| self.session.date()));
        let ran = catch_unwind(AssertUnwindSafe(|| self.go(name, arguments, roles, how, &mut going)));
        let mut result = ran.unwrap_or_else(|panic| {
            let said = panic
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "a panic".to_owned());
            let mut result = ToolResult::failed(ToolError::internal(
                format!("{} failed: {said}", going.tool),
                &format!("host:{}", going.tool),
            ));
            result.app.panic = Some(said);
            result
        });
        let mut warnings = std::mem::take(&mut going.notes);
        warnings.append(&mut result.warnings);
        result.warnings = warnings;
        result.app.tool.clone_from(&going.tool);
        let duration = clock.monotonic().saturating_sub(started);
        let cpu = cpu.zip(clock.thread_cpu()).map(|(then, now)| now.saturating_sub(then));
        result.app.timing = Some(timing(duration, cpu, going.lock));
        let record = self.record(&mut going, &result, roles, how, duration);
        Ok((result, record))
    }

    /// The pipeline, its notes and what it named gathered in `going`.
    fn go(&self, name: &str, arguments: Arguments, roles: RoleSet, how: &CallAs, going: &mut Going) -> ToolResult {
        // (the arguments as given, kept as their text: its refusals' way out, and the record's
        // where the call fails before they are taken)
        let (given, value) = match arguments {
            Arguments::Value(value) => {
                if !value.is_object() {
                    going.raw = Some(value.to_string());
                }
                (Given::new(name, &value), Some(value))
            }
            Arguments::Text(text) => (Given::of_text(name, text), None),
        };
        // 1.-3. the tool's name, its role (crate::admit)
        let named = match self.admit_tool(given, roles, Admit::Call) {
            Ok(named) => named,
            Err(refused) => {
                // (a text that is no JSON object recorded as its value's text, as given)
                if let (None, Some(text)) = (&value, refused.given.text()) {
                    read_as_value(text, going);
                }
                return self.not_admitted(refused, going);
            }
        };
        going.tool = named.entry.name().to_owned();
        going.given = Some(Arc::clone(&named.given));
        // the arguments read for the tool: a text that is no JSON as the binding reads it,
        // the text itself
        let read = match value {
            Some(value) => Read::Whole(value),
            None => {
                let text = named.given.text().unwrap_or_default();
                match named.entry.spec.read_text(text) {
                    Ok(read) => read,
                    Err(_) => Read::Whole(read_as_value(text, going)),
                }
            }
        };
        // a data tool takes its arguments as meant itself (its one acceptance)
        if named.entry.own == Some(Own::Data) {
            going.notes.extend(named.notes);
            return self.run_data(named.entry.name(), read.into_value(), going.at(), roles);
        }
        // 4.-5. the one acceptance, the call's own role
        let admitted = match read {
            Read::Whole(value) => self.admit_arguments(named, value, roles, Admit::Call),
            apart @ Read::Apart { .. } => self.admit_read(named, apart, roles, Admit::Call),
        };
        let Admitted {
            entry,
            given,
            arguments,
            typed,
            notes,
            ..
        } = match admitted {
            Ok(admitted) => admitted,
            Err(refused) => return self.not_admitted(refused, going),
        };
        going.notes.extend(notes);
        let logged = self.host.settings.log_arguments;
        going.taken = Some(RecordedArguments::of(&arguments, typed.as_ref(), logged));
        going.typed = typed;
        let retry = &given;
        let caller = how.context.as_ref().filter(|c| !c.is_empty());
        match entry.own {
            Some(Own::Undo) => return self.undo(arguments, caller, going),
            Some(Own::ReadBatch) => return self.read_batch(&arguments, roles, (caller, how.now)),
            Some(Own::Batch) => return self.batch(&arguments, roles, caller, going),
            Some(Own::Seam(own)) => return self.seamed(own, &arguments, caller, going.date.as_deref(), retry),
            Some(Own::Data) => {
                // run before the acceptance, above: a data tool takes its arguments itself
                debug_assert!(false, "a data tool reached the host's acceptance");
                return ToolResult::failed(ToolError::internal(
                    format!("{} is a data tool, run before the host's acceptance", entry.name()),
                    "call",
                ));
            }
            None => {}
        }
        self.run_format(entry, arguments, caller, going, retry)
    }

    /// A call not admitted: its refusal as its reply, its notes the reply's first warnings,
    /// its arguments as given its record's.
    fn not_admitted(&self, refused: Refused<'_>, going: &mut Going) -> ToolResult {
        let Refused {
            error,
            tool,
            entry,
            given,
            mut notes,
        } = refused;
        going.notes.append(&mut notes);
        going.tool = tool;
        if entry.is_some() {
            going.given = Some(given);
        } else {
            let logged = self.host.settings.log_arguments;
            going.taken = Some(RecordedArguments::given(
                Some(given.arguments()),
                going.raw.as_deref(),
                logged,
            ));
        }
        ToolResult::failed(error)
    }

    /// A call of a format's tool that names no document: `describe`, the session's
    /// ([`HostSession::describe_session`]); a workbook tool reading a dataset, the datasets it
    /// names checked and handed to it, its format's answer
    /// ([`ooxml_session::Format::without_document`]), else an internal error; what it
    /// defined kept when it succeeds.
    fn without_document(
        &self,
        entry: &Entry,
        arguments: Map<String, Value>,
        caller: Option<&Map<String, Value>>,
        going: &Going,
        retry: &Arc<Given>,
    ) -> ToolResult {
        if entry.name() == "describe" {
            return self.describe_session();
        }
        let mut datasets = CallDatasets::new();
        let with = match self.with_values(entry, None, (arguments, going.now), retry, &mut datasets, None) {
            Ok(with) => with,
            Err(refused) => return ToolResult::failed(refused.error),
        };
        let mut context = self.context(caller, going.at());
        context.typed.clone_from(&going.typed);
        let arguments = with.hand(&mut context);
        let access = self.hand_datasets(&mut datasets, None, &mut context, retry);
        let answered = self
            .host
            .formats
            .iter()
            .filter(|f| entry.kinds.contains(&f.kind()))
            .find_map(|f| f.without_document(entry.name(), &arguments, &context));
        Self::datasets_back(access, &mut context, &mut datasets);
        let mut result = answered.unwrap_or_else(|| {
            ToolResult::failed(ToolError::internal(
                format!("{} names no document", entry.name()),
                "host:documents",
            ))
        });
        if !result.is_error() {
            match self.finish_datasets(datasets) {
                Ok(mut stale) => result.warnings.append(&mut stale),
                Err(error) => return ToolResult::failed(error),
            }
        }
        result
    }

    /// A session tool run through the host's seam.
    pub(crate) fn seamed(
        &self,
        own: Seamed,
        arguments: &Map<String, Value>,
        caller: Option<&Map<String, Value>>,
        date: Option<&str>,
        retry: &Given,
    ) -> ToolResult {
        self.host.own.run(&OwnCall {
            own,
            arguments,
            session: self,
            caller,
            retry,
            date,
        })
    }

    /// A batch's reading op run as the same call alone is: a format's tool, or a session tool
    /// a batch takes (a format's search of the asset catalogue), which names no document.
    pub(crate) fn run_op(
        &self,
        entry: &Entry,
        arguments: Map<String, Value>,
        caller: Option<&Map<String, Value>>,
        going: &mut Going,
        retry: &Arc<Given>,
    ) -> ToolResult {
        match entry.own {
            Some(Own::Seam(own)) => self.seamed(own, &arguments, caller, going.date.as_deref(), retry),
            _ => self.run_format(entry, arguments, caller, going, retry),
        }
    }

    /// Steps 4 to 11 of a call of a format's tool, its arguments taken as meant.
    pub(crate) fn run_format(
        &self,
        entry: &Entry,
        mut arguments: Map<String, Value>,
        caller: Option<&Map<String, Value>>,
        going: &mut Going,
        retry: &Arc<Given>,
    ) -> ToolResult {
        // 4. the document, and the rules of its kind
        going.docs = ooxml_tools::documents::named(&entry.spec.documents, &arguments);
        let Some(doc) = going.docs.first().cloned() else {
            return self.without_document(entry, arguments, caller, going, retry);
        };
        let kind = DocId::parse(&doc).and_then(|id| self.session.kind_of(&id).ok());
        let mut ignored = entry.spec.ignored_for(kind.map(|k| k.as_str()), &mut arguments);
        going.notes.append(&mut ignored);
        // 5. its refs
        let changing = entry.changes(&arguments);
        let owner: Option<RefOwner> = caller.map(|c| Arc::from(caller_key(c).as_str()));
        let mut refs = CallRefs::new(owner.clone());
        // (a changing call of one document, no retry key and no value by reference is the
        // one today's host serves beside the others: refused, it names no document, unless
        // its format's refusals name it (Format::refusal_names_document); any other call
        // refused names its document at the version it read)
        let keyed = entry.spec.flags.retry_key && arguments.get("key").is_some_and(Value::is_string);
        let named_by_format = kind
            .and_then(|kind| self.host.formats.iter().find(|f| f.kind() == kind))
            .is_some_and(|format| format.refusal_names_document());
        let served = changing
            && going.docs.len() == 1
            && !keyed
            && !named_by_format
            && !holds_text(&arguments, "{{")
            && !going.typed.as_ref().is_some_and(|typed| typed.holds_text("{{"));
        let WithRefs {
            arguments,
            mut notes,
            folded,
        } = match self.with_refs(entry, &mut refs, &doc, arguments, changing, retry) {
            Ok(found) => found,
            Err(error) => return self.refused_at(error, (!served).then_some(doc.as_str())),
        };
        going.notes.append(&mut notes);
        // 6.-8. its sources, the datasets it names, its references
        let mut datasets = CallDatasets::new();
        let given = (arguments, &refs, going.now);
        let (with, served) = match self.values_of(entry, &doc, given, retry, &mut datasets, (served, named_by_format)) {
            Ok(found) => found,
            Err(refused) => return *refused,
        };
        // a retry key's repeat
        let key = (changing && entry.spec.flags.retry_key)
            .then(|| with.arguments.get("key").and_then(Value::as_str).map(str::to_owned))
            .flatten();
        if let Some(repeat) = key.as_deref().and_then(|key| self.repeated(&doc, entry.name(), key)) {
            return repeat;
        }
        // 9. the handler, by the document's format, on the version the call reads
        let mut context = self.run_context(caller, going);
        let arguments = with.hand(&mut context);
        let (mut result, made) = self.handler(entry, &doc, arguments, &mut context, &mut datasets, retry);
        crate::values::report_facts(&mut result, &context.values.written);
        crate::values::report_source_warnings(&mut result, &context.values);
        if let Some(made) = &made {
            going.lock = made.lock;
        }
        if !result.is_error() {
            match self.finish_datasets(datasets) {
                Ok(mut stale) => result.warnings.append(&mut stale),
                Err(error) => return ToolResult::failed(error),
            }
        }
        if served && result.is_error() {
            result.doc = None;
            result.version = None;
        }
        // 10. its effects, applied now its change is published
        if let Err(error) = self.apply_effects(&mut result, &mut refs, &doc, owner.as_ref(), changing, retry) {
            return ToolResult::failed(error);
        }
        let mut first: Vec<String> = folded
            .iter()
            .filter(|(kept, _)| matches!(&result.outcome, Outcome::Done(d) if d.refs.iter().any(|(n, _)| n == kept)))
            .map(|(kept, given)| ooxml_tools::refs::folded_warning(given, kept))
            .collect();
        first.append(&mut result.warnings);
        result.warnings = first;
        // 11. the checks of a changing call, and what it touched
        if changing && !result.is_error() {
            self.checks(&doc, made.as_ref(), &context, &mut result);
        }
        if let Some(made) = &made {
            self.touched(&doc, made, &mut result);
        }
        self.host_added(entry.name(), &doc, &mut result);
        if let (Some(key), false) = (&key, result.is_error()) {
            self.stores().keys.keep(&doc, entry.name(), key, &result);
        }
        result
    }

    /// Step 9: the handler, run by the document's format on the version the call reads, with
    /// what the host does around it (check's numbers, `style_by_value`'s choice), the call's
    /// `datasets` handed to it and back.
    fn handler(
        &self,
        entry: &Entry,
        doc: &str,
        arguments: Map<String, Value>,
        context: &mut CallContext,
        datasets: &mut CallDatasets,
        retry: &Arc<Given>,
    ) -> (ToolResult, Option<ooxml_session::CallMade>) {
        if let Err(error) = self.style_values((entry.name(), doc), &arguments, context, retry) {
            return (self.refused_at_read(error, doc, context), None);
        }
        let access = self.hand_datasets(datasets, Some(doc), context, retry);
        let ran = self.run_handler(entry, doc, arguments, context, retry);
        Self::datasets_back(access, context, datasets);
        ran
    }

    fn run_handler(
        &self,
        entry: &Entry,
        doc: &str,
        arguments: Map<String, Value>,
        context: &CallContext,
        retry: &dyn GivenCall,
    ) -> (ToolResult, Option<ooxml_session::CallMade>) {
        self.check_values(
            (entry.name(), doc),
            arguments,
            context,
            retry,
            (
                |arguments| self.session.edit_accepted(entry.name(), arguments, context),
                |alone| (alone, None),
                |ran: &mut (ToolResult, Option<ooxml_session::CallMade>)| &mut ran.0,
            ),
        )
    }

    /// Steps 6 to 8 ([`HostSession::with_values`]), and whether the call is still one
    /// today's host serves beside the others (`served`: not where it reads another
    /// document); a refusal as the call's reply -- naming its document at its head where its
    /// format's refusals name it (`named_by_format`: a dataset it names that is not there,
    /// as xlsx-agent's and pptx-agent's 0.1 replies did), else where it is not served, none
    /// where it came before the documents were held (docx-agent 0.1's).
    fn values_of(
        &self,
        entry: &Entry,
        doc: &str,
        (arguments, refs, now): (Map<String, Value>, &CallRefs, Option<LocalMoment>),
        retry: &dyn GivenCall,
        datasets: &mut CallDatasets,
        (served, named_by_format): (bool, bool),
    ) -> Result<(WithValues, bool), Box<ToolResult>> {
        let other = |held: &[String]| held.iter().any(|h| h != doc);
        let own = OwnRefs { refs, txn: None };
        match self.with_values(entry, Some(doc), (arguments, now), retry, datasets, Some(own)) {
            Ok(found) => {
                let served = served && !other(&found.held);
                Ok((found, served))
            }
            Err(refused) => {
                let named = named_by_format || (!refused.before && !(served && !other(&refused.held)));
                Err(Box::new(self.refused_at(refused.error, named.then_some(doc))))
            }
        }
    }

    /// The reply a retry key's earlier call left, for its repeat: at the document's version
    /// now, as a call that changed nothing.
    fn repeated(&self, doc: &str, tool: &str, key: &str) -> Option<ToolResult> {
        let mut repeat = self.stores().keys.repeat(doc, tool, key)?;
        repeat.doc = Some(doc.to_owned());
        repeat.version = DocId::parse(doc)
            .and_then(|id| self.session.snapshot(&id).ok())
            .map(|head| head.number());
        Some(repeat)
    }

    /// `error` as a call's reply, naming `doc` at its head where the call names one.
    fn refused_at(&self, error: ToolError, doc: Option<&str>) -> ToolResult {
        let mut result = ToolResult::failed(error);
        if let Some(doc) = doc {
            result.version = DocId::parse(doc)
                .and_then(|id| self.session.snapshot(&id).ok())
                .map(|head| head.number());
            result.doc = Some(doc.to_owned());
        }
        result
    }

    /// The context a format's tool runs with: the call's, its typed field handed over, the
    /// documents it reads pinned.
    fn run_context(&self, caller: Option<&Map<String, Value>>, going: &mut Going) -> CallContext {
        let mut context = self.context(caller, going.at());
        context.typed = going.typed.take();
        self.pin(going, &mut context);
        context
    }

    /// In a batch that pins versions, each document the call names read at the version the
    /// batch's first op on it read (pinned now where none did yet).
    fn pin(&self, going: &mut Going, context: &mut CallContext) {
        let Some(pinned) = &mut going.pinned else { return };
        for doc in &going.docs {
            let Some(id) = DocId::parse(doc) else { continue };
            if pinned.iter().all(|o| *o.id() != id) {
                if let Ok(head) = self.session.snapshot(&id) {
                    pinned.push(head);
                }
            }
        }
        context.at.clone_from(pinned);
    }

    /// A call's effects applied once its change is published: the refs it defined, kept
    /// with the version it left (a changing call's version keeps the refs as they are); the
    /// images it shows counted; its files and datasets back in its reply for the application.
    fn apply_effects(
        &self,
        result: &mut ToolResult,
        refs: &mut CallRefs,
        doc: &str,
        owner: Option<&RefOwner>,
        changing: bool,
        retry: &dyn GivenCall,
    ) -> Result<(), ToolError> {
        let mut effects = OpEffects::default();
        effects.take_from(result);
        let version = result.version.unwrap_or(0);
        // a PNG the tool gives back is an image the model is shown
        let shown = crate::images::shown(&effects);
        let mut defined = Vec::new();
        {
            let mut stores = self.stores();
            let table = stores.refs.get(doc);
            for (name, address) in &effects.refs {
                match refs.define(name, address, doc, table, retry) {
                    Ok((kept, _)) => defined.push((kept, address.clone())),
                    Err(_) if result.is_error() => {}
                    Err(error) => return Err(error),
                }
            }
            let (kept, said) = refs.offer(&effects.offered, doc, table, retry);
            if let Outcome::Done(done) = &mut result.outcome {
                done.keeps_only(&effects.offered, &kept);
            }
            defined.extend(kept);
            result.warnings.extend(said);
            if !result.is_error() {
                if let Some(table) = stores.refs.get_mut(doc) {
                    match refs.defined(doc) {
                        Some(own) => table.keep(own, owner, version),
                        None if changing => table.keep(&ooxml_session::RefMap::new(), owner, version),
                        None => {}
                    }
                }
                // (the images it shows, counted once: the tool checked the budgets before it drew)
                stores.images.spend(shown.count);
            }
        }
        result.app.files = std::mem::take(&mut effects.files);
        if let Outcome::Done(done) = &mut result.outcome {
            done.refs = defined;
            done.datasets = std::mem::take(&mut effects.datasets);
            done.images.extend(shown.descriptors);
        }
        Ok(())
    }

    /// `arguments` with their refs resolved on the tool's declared paths (and the notes of
    /// what was read as what); for a changing call, its ref names checked as the call keeps
    /// them (`(kept, given)` for each folded) and owned first.
    pub(crate) fn with_refs(
        &self,
        entry: &Entry,
        refs: &mut CallRefs,
        doc: &str,
        arguments: Map<String, Value>,
        changing: bool,
        retry: &dyn GivenCall,
    ) -> Result<WithRefs, ToolError> {
        let paths = entry.spec.paths(Holding::Refs);
        let stores = self.stores();
        let table = stores.refs.get(doc);
        let mut resolved = Value::Object(arguments);
        let mut notes = if paths.is_empty() {
            Vec::new()
        } else {
            refs.resolve_declared(&mut resolved, &paths, doc, table, retry)?
        };
        let Value::Object(mut arguments) = resolved else {
            return Err(ToolError::internal("refs resolved to no object", "host:refs"));
        };
        if let Some(places) = &entry.spec.places {
            let fields: &[&str] = if places.kind == PlaceKind::Sides {
                &["after", "before"]
            } else {
                &["at"]
            };
            for field in fields {
                let Some(Value::String(place)) = arguments.get(*field) else {
                    continue;
                };
                if !place.contains('$') {
                    continue;
                }
                let resolved = place_refs(place, places.kind == PlaceKind::Blocks, retry, |name| {
                    let (address, note) = refs.resolve_ref(name, doc, table, Some(field), retry)?;
                    notes.extend(note);
                    Ok(address)
                })?;
                arguments.insert((*field).to_owned(), Value::from(resolved));
            }
        }
        let mut folded = Vec::new();
        if changing {
            refs.own_first(&arguments, doc, table, retry)?;
            // A name that folds to one naming another address is refused before the handler
            // runs, so the refusal changes nothing (docx-agent's `_kept_refs`); one that folds
            // to none is the tool's to refuse (it may be a place written as a ref).
            kept_names(&mut arguments, |name| {
                match refs.ref_name(name, None, doc, table, retry) {
                    Ok(kept) if kept != name => {
                        folded.push((kept.clone(), name.to_owned()));
                        Ok(Some(kept))
                    }
                    Ok(_) => Ok(None),
                    Err(taken) if taken.details().contains_key("address") => Err(taken),
                    Err(_) => Ok(None),
                }
            })?;
        }
        Ok(WithRefs {
            arguments,
            notes,
            folded,
        })
    }

    /// The context a call of this session runs with: who calls, the host's limits, the
    /// session's blobs and image budgets as they stand, and the moment its writes are dated
    /// by, and what `TODAY` and `NOW` give in it (`at`).
    pub(crate) fn context(&self, caller: Option<&Map<String, Value>>, at: At<'_>) -> CallContext {
        let assets = self.assets();
        let stores = self.stores();
        CallContext {
            caller: caller.map_or_else(Caller::anonymous, |c| Caller::named(&caller_key(c))),
            caller_context: caller.map(|c| Arc::new(c.clone())),
            limits: self.host.settings.limits,
            layout_timeout: self.host.settings.layout_timeout,
            image_budgets: stores.images.budgets(),
            blobs: Some(Arc::new(BlobList(stores.blobs.blobs().to_vec()))),
            assets,
            kept: Some(Arc::new(stores.blobs.kept().clone())),
            date: at.date.map(str::to_owned),
            now: at.now,
            ..CallContext::default()
        }
    }

    /// The context the application's own reads of the session's documents outside a tool run
    /// with (the live view): no caller, the host's limits on a reply and on laying out.
    #[must_use]
    pub fn application_context(&self) -> CallContext {
        self.context(None, At::default())
    }

    /// The checks a changing call's reply carries, its format's of the version it left
    /// (else of the head) and of the ids the reply says it changed, created or removed, the tool's
    /// own checks kept over them, at the call's `context` (its one date).
    fn checks(
        &self,
        doc: &str,
        made: Option<&ooxml_session::CallMade>,
        context: &CallContext,
        result: &mut ToolResult,
    ) {
        let Some(id) = DocId::parse(doc) else { return };
        let Ok(format) = self.session.format_doc(&id) else {
            return;
        };
        let touched: Vec<String> = match &result.outcome {
            // what it removed was on a sheet it touched too (0.1's `call.touch` of a deleted
            // shape's slide): a format reads what is still there; and the sheets it only
            // looked at and kept (`checked`)
            Outcome::Done(done) => done
                .changed
                .iter()
                .chain(&done.created)
                .chain(&done.removed)
                .chain(&done.checked)
                .cloned()
                .collect(),
            Outcome::Failed(_) => Vec::new(),
        };
        let found = match made {
            Some(made) => format.checks(made.last.any(), made.format.as_deref(), &touched, context),
            None => format.checks(&format.stored().head(), None, &touched, context),
        };
        if let (Some(mut checks), Outcome::Done(done)) = (found, &mut result.outcome) {
            checks.extend(std::mem::take(&mut done.checks));
            done.checks = checks;
        }
    }

    /// What a call that made versions touched, for the application: its format's entries
    /// and the parts whose bytes changed, each with the document, from the state its first
    /// edit was applied to through the version its last made.
    pub(crate) fn touched(&self, doc: &str, made: &ooxml_session::CallMade, result: &mut ToolResult) {
        let Some(id) = DocId::parse(doc) else { return };
        let Ok(format) = self.session.format_doc(&id) else {
            return;
        };
        let before = &made.before;
        self.say_touched(
            doc,
            &*format,
            before.any(),
            made.last.any(),
            made.format.as_deref(),
            result,
        );
    }

    /// `result`'s touched and changed parts between `before` and `after` of `doc`.
    pub(crate) fn say_touched(
        &self,
        doc: &str,
        format: &dyn ooxml_session::FormatDoc,
        before: &ooxml_session::AnyVersion,
        after: &ooxml_session::AnyVersion,
        made: Option<&(dyn std::any::Any + Send + Sync)>,
        result: &mut ToolResult,
    ) {
        let with_doc = |mut entry: Map<String, Value>| {
            let mut out = Map::new();
            out.insert("doc".into(), Value::from(doc));
            out.append(&mut entry);
            Value::Object(out)
        };
        result.app.touched = format
            .touched(before, after, made)
            .into_iter()
            .map(|entry| match entry {
                Value::Object(entry) => with_doc(entry),
                other => other,
            })
            .collect();
        let mut parts = ooxml_session::changed_parts(before.package(), after.package());
        parts.sort();
        result.app.changed_parts = parts
            .into_iter()
            .map(|part| {
                let mut entry = Map::new();
                entry.insert("part".into(), Value::from(part));
                with_doc(entry)
            })
            .collect();
    }

    /// `undo`, the session's, its document's refs brought back to the state it returns to.
    fn undo(
        &self,
        arguments: Map<String, Value>,
        caller: Option<&Map<String, Value>>,
        going: &mut Going,
    ) -> ToolResult {
        going.docs = arguments
            .get("doc")
            .and_then(Value::as_str)
            .map(|d| vec![d.to_owned()])
            .unwrap_or_default();
        let context = self.context(caller, going.at());
        let id = going.docs.first().and_then(|d| DocId::parse(d));
        let before = id.as_ref().and_then(|id| self.session.snapshot(id).ok());
        let undone = !arguments.get("redo").and_then(Value::as_bool).unwrap_or(false);
        let mut result = self.session.call(&going.tool, Value::Object(arguments), &context);
        if let (false, Some(doc), Some(version)) = (result.is_error(), going.docs.first(), result.version) {
            if let Some(table) = self.stores().refs.get_mut(doc) {
                follow_refs(table, version, &result.app.scoped, undone);
            }
            let after = id.as_ref().and_then(|id| self.session.snapshot(id).ok());
            let format = id.as_ref().and_then(|id| self.session.format_doc(id).ok());
            if let (Some(before), Some(after), Some(format)) = (before, after, format) {
                self.say_touched(doc, &*format, before.any(), after.any(), None, &mut result);
            }
        }
        result
    }

    /// The call's record, kept in the log.
    fn record(
        &self,
        going: &mut Going,
        result: &ToolResult,
        roles: RoleSet,
        how: &CallAs,
        duration: std::time::Duration,
    ) -> CallRecord {
        let taken = going.taken.take().unwrap_or_else(|| {
            let given = going.given.as_ref().map(|given| given.arguments());
            RecordedArguments::given(given, going.raw.as_deref(), self.host.settings.log_arguments)
        });
        let (code, summary) = match &result.outcome {
            Outcome::Failed(error) => (Some(error.code().as_str().to_owned()), error.message().to_owned()),
            Outcome::Done(done) => (
                None,
                result.app.whole.as_ref().map_or(&done.summary, |w| &w.summary).clone(),
            ),
        };
        let record = CallRecord {
            tool: going.tool.clone(),
            docs: going.docs.clone(),
            digest: taken.digest,
            shape: taken.shape,
            ok: !result.is_error(),
            code,
            summary,
            duration,
            version: result.version,
            arguments: taken.arguments,
            roles: (roles != self.roles()).then(|| roles.roles().iter().map(|r| r.as_str().to_owned()).collect()),
            context: how.context.clone().filter(|c| !c.is_empty()),
            panic: result.app.panic.clone(),
        };
        self.stores().log.push(record.clone());
        record
    }
}

/// Where a call's time went (R142, as 0.1's `Result.block`): the whole call, the time it
/// waited for its documents' commit locks and gates, the rest, and how long it held the
/// locks, and the CPU time of the thread the call ran on (`cpu`, where the clock gives it).
fn timing(
    total: std::time::Duration,
    cpu: Option<std::time::Duration>,
    lock: ooxml_session::LockSpent,
) -> ooxml_tools::Timing {
    let total = total.as_secs_f64();
    let lock_wait = lock.waited.as_secs_f64().min(total);
    ooxml_tools::Timing {
        total,
        lock_wait,
        work: total - lock_wait,
        cpu: cpu.map(|cpu| cpu.as_secs_f64()),
        held: lock.held.as_secs_f64(),
    }
}

/// A batch's arguments with each op held to what is read of it: its `tool` and `arguments`.
/// A document's refs after an undo or redo that brought it to state `version`: those of the
/// state it returns to, or, by scope, each step's names gone (`undone`) or back
/// (ooxml-edit's `restore_refs` and `scoped_refs`).
pub(crate) fn follow_refs(table: &mut ooxml_session::RefTable, version: u64, scoped: &[ScopedStep], undone: bool) {
    if scoped.is_empty() {
        table.restore(version);
    }
    for step in scoped {
        table.scoped(step, undone);
    }
}

/// Whether a key or a string anywhere in `map` holds `text`: as whether the map's JSON text
/// holds it, where `text` has no character JSON escapes and does not start or end with a
/// quote (outside strings, JSON text has no two braces in a row), without writing the text.
fn holds_text(map: &Map<String, Value>, text: &str) -> bool {
    fn holds(value: &Value, text: &str) -> bool {
        match value {
            Value::String(s) => s.contains(text),
            Value::Array(items) => items.iter().any(|item| holds(item, text)),
            Value::Object(map) => holds_text(map, text),
            Value::Number(_) | Value::Bool(_) | Value::Null => false,
        }
    }
    map.iter().any(|(key, value)| key.contains(text) || holds(value, text))
}

/// A caller's context as the session's caller key: its JSON, keys sorted.
#[must_use]
pub fn caller_key(context: &Map<String, Value>) -> String {
    let sorted: std::collections::BTreeMap<&String, &Value> = context.iter().collect();
    serde_json::to_string(&sorted).unwrap_or_default()
}

/// A place (`after:$x`, `before:$a..$b`, `replace:$x`, `$x`) with each `$name` of its
/// address resolved by `resolve` (docx-agent's `blocks_at` and `sided`): the side kept, a
/// span's ends resolved each; for a place of new blocks (`blocks`), a span placed beside
/// read as its end on that side -- after its last block, before its first -- where it is
/// no range of characters.
fn place_refs(
    place: &str,
    blocks: bool,
    retry: &dyn GivenCall,
    mut resolve: impl FnMut(&str) -> Result<String, ToolError>,
) -> Result<String, ToolError> {
    let (side, rest) = match place.split_once(':') {
        Some((side, rest)) if matches!(side, "after" | "before" | "replace") => (Some(side), rest),
        _ => (None, place),
    };
    let parts: Result<Vec<String>, ToolError> = rest
        .split("..")
        .map(|part| {
            if part.starts_with('$') {
                resolve(part)
            } else {
                Ok(part.to_owned())
            }
        })
        .collect();
    let parts = parts?;
    if blocks && parts.iter().any(|p| p.starts_with("h:")) {
        let form = "placing at a heading's range by reference";
        return Err(ToolError::refusal(
            ooxml_tools::Refusal::Refused,
            format!("{form} is not supported yet; give the heading's first or last block's id"),
            retry.way_out(),
        )
        .with_detail("not_supported", Value::from(form))
        .at("at"));
    }
    let mut joined = parts.join("..");
    if let (true, Some(side @ ("after" | "before")), Some((first, last))) = (blocks, side, joined.split_once("..")) {
        if !joined.contains('@') {
            let end = if side == "before" { first } else { last }.trim();
            if !end.is_empty() {
                joined = end.to_owned();
            }
        }
    }
    Ok(match side {
        Some(side) => format!("{side}:{joined}"),
        None => joined,
    })
}

/// Each ref name a call gives (`ref`, `items[].ref`) as `keep` keeps it, where it says one;
/// the first refusal `keep` gives.
fn kept_names(
    arguments: &mut Map<String, Value>,
    mut keep: impl FnMut(&str) -> Result<Option<String>, ToolError>,
) -> Result<(), ToolError> {
    let mut kept = |holder: &mut Map<String, Value>| -> Result<(), ToolError> {
        let found = holder
            .get("ref")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
            .map(str::to_owned);
        if let Some(name) = found {
            if let Some(kept) = keep(&name)? {
                holder.insert("ref".into(), Value::from(kept));
            }
        }
        Ok(())
    };
    kept(arguments)?;
    if let Some(Value::Array(items)) = arguments.get_mut("items") {
        for item in items.iter_mut() {
            if let Value::Object(item) = item {
                kept(item)?;
            }
        }
    }
    Ok(())
}

/// A call's text read as the binding read it before the host read text: its JSON value, or
/// a text that is no JSON as a string; one that is no object recorded as its value's text.
fn read_as_value(text: &str, going: &mut Going) -> Value {
    let value = serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()));
    if !value.is_object() {
        going.raw = Some(value.to_string());
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The `{{` test walks the arguments and answers as their JSON text did (phase 5, A1).
    #[test]
    fn text_in_the_arguments_is_found_as_in_their_json() {
        let cases = [
            json!({}),
            json!({"text": "Hello {{name}}"}),
            json!({"{{key": 1}),
            json!({"rows": [[{"text": "a"}, {"text": "{"}], [{"text": "{{"}]]}),
            json!({"nested": {"a": {"b": [{}, {"c": "x{"}, "{y"]}}}),
            json!({"quote": "{\"{", "n": 1.5, "b": true, "z": null}),
            json!({"obj": {}, "arr": [{}], "deep": [[{}]]}),
        ];
        for value in &cases {
            let map = value.as_object().unwrap();
            assert_eq!(holds_text(map, "{{"), value.to_string().contains("{{"), "{value}");
        }
    }
}
