//! Owns: steps 6 to 8 of a call (design phase 3, sections 5 and 6; ooxml-edit's dispatcher
//! `_sources`, `_with_datasets`, `_with_facts` and docx-agent's adapters' host part, ported):
//! every address in a declared source qualified with its document (`t:sales` ->
//! `d2/t:sales`) and that document held for reading, a refusal of one that names no rows
//! refined (round 56: [`CallSources::refine`]); every dataset a declared argument names
//! checked; every reference in a declared text replaced by the value it names
//! ([`expand_arguments`]); and what the call's format reads of its sources, handed to it as
//! values ([`CallValues`]): the rows each declared source names, or the host's refusal of an
//! unknown dataset, keyed by the value as given; and, for a source naming one value, its
//! text and record as a value written ([`Written`]) and where it is in the rows it reads
//! ([`OneValue`]), or its refusal. At the call's end the datasets it named are kept
//! ([`CallDatasets::finish`], [`HostSession::finish_datasets`]).
//!
//! Must not: know a format's rules for what it reads (which rows a Word table takes, a
//! value that is not text refused as Markdown: the format's), or hold the stores' lock
//! while a document's rows are read.

use crate::catalogue::Entry;
use crate::markup;
use crate::session::HostSession;
use ooxml_base::LocalMoment;
use ooxml_session::datasets::{CallDatasetAccess, CallDatasets, DatasetStore, DocMeta, OpenSource};
use ooxml_session::facts::{
    expand_arguments, known_prefixes, not_own, one_value, qualify_text, walk_texts, FactEnv, OwnValue,
};
use ooxml_session::sources::{offered, CallSources, FormatMerge, FormatOpen, FormatSources, SourceHost};
use ooxml_session::SourceRead;
use ooxml_session::{AnyVersion, CallContext, CallRefs, DocId, Format, FormatDoc, RefTable};
use ooxml_store::OpTxn;
use ooxml_tools::datasets::{dataset_id, row_range, DATASET_PREFIX};
use ooxml_tools::sources::qualify;
use ooxml_tools::sources::{SourceRefused, SourceRows};
use ooxml_tools::written::{CallValues, HeldTable, OneValue, Written};
use ooxml_tools::{ErrorCode, Given, GivenCall, Holding, Refusal, ToolError, WayOut};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::sync::Arc;

/// An open document as the call's sources read it.
struct Open {
    handle: String,
    name: String,
    format: Arc<dyn Format>,
    doc: Arc<dyn FormatDoc>,
    at: AnyVersion,
}

/// A call's arguments with its sources qualified and its references written, and the
/// values handed to its format.
pub(crate) struct WithValues {
    /// The arguments.
    pub(crate) arguments: Map<String, Value>,
    /// The values.
    pub(crate) values: CallValues,
    /// The other documents it holds for reading (those its sources name).
    pub(crate) held: Vec<String>,
    /// How its tool writes a run of the addresses of the sources resolved here (each by its
    /// document's format); `None`: none resolved.
    pub(crate) merge: Option<Arc<FormatMerge>>,
}

impl WithValues {
    /// The values handed to the call's `context`, and how its sources' addresses are
    /// written; its arguments.
    pub(crate) fn hand(self, context: &mut CallContext) -> Map<String, Value> {
        context.values = self.values;
        context.sources_merge = self
            .merge
            .map(|m| m as Arc<dyn ooxml_tools::sources::WritesValues + Send + Sync>);
        self.arguments
    }
}

/// A refusal at steps 6 to 8: where it came (`before`: a source qualified or a dataset
/// named, before the documents are held; else after), and the documents held then.
pub(crate) struct Refused {
    /// The refusal.
    pub(crate) error: ToolError,
    /// Whether it came before the call's documents were held.
    pub(crate) before: bool,
    /// The other documents held when it came.
    pub(crate) held: Vec<String>,
}

impl Refused {
    fn after(error: ToolError, held: &[String]) -> Refused {
        Refused {
            error,
            before: false,
            held: held.to_vec(),
        }
    }
}

/// What a call's own references (`{{slide:$intro}}`: [`Format::own_prefixes`]) are read
/// with: the call's refs, which resolve a `$ref` in a name, and, in a host's batch, the
/// transaction whose version the op reads.
#[derive(Clone, Copy)]
pub(crate) struct OwnRefs<'a> {
    /// The call's (or its batch's) refs.
    pub(crate) refs: &'a CallRefs,
    /// The batch's transaction of the call's document, where it runs in one.
    pub(crate) txn: Option<&'a dyn OpTxn>,
}

impl HostSession {
    /// Steps 6 to 8 for a call of `entry` on `doc` (`None`: a call naming no document) with
    /// `arguments` (refs resolved), at the moment `now` (`own`: what its own references are read with): its
    /// sources qualified, its datasets checked, its references written, what its format
    /// reads of its sources resolved; what it names noted in `datasets`.
    ///
    /// # Errors
    /// The refusal of a source, a dataset or a reference ([`Refused`]).
    pub(crate) fn with_values(
        &self,
        entry: &Entry,
        doc: Option<&str>,
        (arguments, now): (Map<String, Value>, Option<LocalMoment>),
        retry: &dyn GivenCall,
        datasets: &mut CallDatasets,
        own: Option<OwnRefs<'_>>,
    ) -> Result<WithValues, Refused> {
        let paths = Paths::of(&entry.spec);
        if paths.none() {
            return Ok(WithValues {
                arguments,
                values: CallValues::default(),
                held: Vec::new(),
                merge: None,
            });
        }
        let opens = self.opens();
        let host = sources_of(&self.host.formats, &opens, retry, self.source_read(now));
        // (the session's datasets as they stand: read without the stores' lock held)
        let store: DatasetStore = self.stores().datasets.clone();
        let heads = |d: &str| opens.iter().find(|o| o.handle == d).map(|o| o.at.number());
        let given = arguments.clone();
        let mut held: Vec<String> = Vec::new();
        let (known, own_prefixes) = host_known_prefixes(&self.host.formats);
        // 6. the sources, qualified (their documents held), and the datasets named
        let qualified = {
            let call = CallSources {
                host: &host,
                store: &store,
                datasets: RefCell::new(&mut *datasets),
                heads: &heads,
                tool: entry.name(),
                arguments: &given,
                primary: doc,
                held: &[],
                retry,
                own: None,
            };
            let prefixes = (&known[..], &own_prefixes[..]);
            qualify_sources(&call, arguments, &paths, prefixes, &mut held).map_err(|error| Refused {
                error,
                before: true,
                held: Vec::new(),
            })?
        };
        // 7. the references, and 8. what the format reads of its sources
        let locale = self.session.config().locale.clone().unwrap_or_default();
        let refs = doc.and_then(|d| self.stores().refs.get(d).cloned());
        let (formats, table) = (&self.host.formats, refs.as_ref());
        let own_fact = |prefix: &str, name: &str, field: &str| {
            own_value(formats, &opens, (doc, own, table), (prefix, name, field), retry)
        };
        let call = CallSources {
            host: &host,
            store: &store,
            datasets: RefCell::new(&mut *datasets),
            heads: &heads,
            tool: entry.name(),
            arguments: &given,
            primary: doc,
            held: &held,
            retry,
            own: Some(&own_fact),
        };
        let ids: Vec<String> = {
            let mut ids = call.datasets.borrow().ids();
            ids.extend(store.ids());
            ids.dedup();
            ids
        };
        let env = FactEnv {
            known: &known,
            own: &own_prefixes,
            datasets: &ids,
            locale: &locale,
            retry,
        };
        let (arguments, mut values) =
            read_values(&call, &env, &store, qualified, &paths).map_err(|e| Refused::after(e, &held))?;
        let merge = Some(Arc::new(call.merge_of(&values.sources.rows, self.host.formats.clone())));
        if opens.len() > 1 {
            values.tables = held_tables(&host, &store, retry);
        }
        Ok(WithValues {
            arguments,
            values,
            held,
            merge,
        })
    }

    /// How a call at the moment `now` reads its sources.
    pub(crate) fn source_read(&self, now: Option<LocalMoment>) -> SourceRead<'_> {
        SourceRead {
            cancel: &*self.session.context().cancel,
            now,
        }
    }

    /// `read` run with what a reference writes in this session (the dispatcher's `Call.fact`):
    /// the text of the value an address names (`d:x/North/avg:0.0`, `d2/t:Scores/door/mean`),
    /// every open document held for reading; the refusal's message where it is refused.
    pub(crate) fn with_facts<R>(
        &self,
        retry: &dyn GivenCall,
        now: Option<LocalMoment>,
        read: impl FnOnce(&dyn Fn(&str) -> Result<String, String>) -> R,
    ) -> R {
        let opens = self.opens();
        let host = sources_of(&self.host.formats, &opens, retry, self.source_read(now));
        let store: DatasetStore = self.stores().datasets.clone();
        let heads = |d: &str| opens.iter().find(|o| o.handle == d).map(|o| o.at.number());
        let held: Vec<String> = opens.iter().map(|o| o.handle.clone()).collect();
        let row_prefixes = host_prefixes(&self.host.formats);
        let rows: Vec<&str> = row_prefixes.iter().map(String::as_str).collect();
        let known = known_prefixes(&rows, &[]);
        let locale = self.session.config().locale.clone().unwrap_or_default();
        let ids = store.ids();
        let arguments = Map::new();
        let mut datasets = CallDatasets::new();
        let call = CallSources {
            host: &host,
            store: &store,
            datasets: RefCell::new(&mut datasets),
            heads: &heads,
            tool: retry.tool(),
            arguments: &arguments,
            primary: None,
            held: &held,
            retry,
            own: None,
        };
        let env = FactEnv {
            known: &known,
            own: &[],
            datasets: &ids,
            locale: &locale,
            retry,
        };
        let fact = |address: &str| {
            let read =
                ooxml_session::facts::fact(address, "", &env, &call).map_err(|error| error.message().to_owned())?;
            // (a kept reference's row gone is not another row with a key near its own)
            match read.note {
                Some(note) => Err(note),
                None => Ok(read.text),
            }
        };
        read(&fact)
    }

    /// The call's datasets kept as it ends (at publish for a changing call): the warnings
    /// of the stale ones it named.
    ///
    /// # Errors
    /// `limit`: the session would keep over its limit.
    pub(crate) fn finish_datasets(&self, datasets: CallDatasets) -> Result<Vec<String>, ToolError> {
        let opens = self.opens();
        let heads = |d: &str| opens.iter().find(|o| o.handle == d).map(|o| o.at.number());
        datasets.finish(&mut self.stores().datasets, &heads)
    }

    /// `datasets` (what the call, or its batch so far, defined and named) handed to the
    /// call's handler in `context`, read against the session's datasets and open documents
    /// now; `doc`: the call's own document, where it names one. Taken back by
    /// [`HostSession::datasets_back`] when the handler returns.
    pub(crate) fn hand_datasets(
        &self,
        datasets: &mut CallDatasets,
        doc: Option<&str>,
        context: &mut CallContext,
        retry: &Arc<Given>,
    ) -> Arc<CallDatasetAccess> {
        let open: Vec<OpenSource> = self
            .session
            .documents()
            .into_iter()
            .filter_map(|id| self.session.snapshot(&id).ok())
            .map(|opened| OpenSource {
                meta: DocMeta {
                    doc: opened.id().to_string(),
                    kind: opened.kind(),
                    name: opened.name().to_owned(),
                },
                head: opened.any().number(),
            })
            .collect();
        let store: DatasetStore = self.stores().datasets.clone();
        let defined_at = context.date.clone().unwrap_or_else(|| self.session.date());
        let access = Arc::new(CallDatasetAccess::new(
            std::mem::take(datasets),
            store,
            open,
            doc,
            &defined_at,
            Arc::clone(retry) as Arc<dyn GivenCall>,
        ));
        context.datasets = Some(Arc::clone(&access) as Arc<dyn ooxml_tools::datasets::DatasetAccess>);
        access
    }

    /// What the call's handler defined and named, back from `context` into `datasets`.
    pub(crate) fn datasets_back(
        access: Arc<CallDatasetAccess>,
        context: &mut CallContext,
        datasets: &mut CallDatasets,
    ) {
        context.datasets = None;
        *datasets = CallDatasetAccess::into_call(access);
    }

    /// The open documents, each at its head.
    fn opens(&self) -> Vec<Open> {
        let mut out = Vec::new();
        for id in self.session.documents() {
            let (Ok(opened), Ok(doc)) = (self.session.snapshot(&id), self.session.format_doc(&id)) else {
                continue;
            };
            let Some(format) = self.host.formats.iter().find(|f| f.kind() == opened.kind()) else {
                continue;
            };
            out.push(Open {
                handle: id.to_string(),
                name: opened.name().to_owned(),
                format: Arc::clone(format),
                doc,
                at: opened.any().clone(),
            });
        }
        out
    }
}

/// The values a call wrote for references, in its reply's `data.facts` where its tool said
/// none of its own (ooxml-edit's `_report_facts`): each reference, the text written and its
/// sources; news too, as the call names a value by its reference alone.
pub(crate) fn report_facts(result: &mut ooxml_tools::ToolResult, written: &[Written]) {
    if written.is_empty() {
        return;
    }
    let ooxml_tools::Outcome::Done(done) = &mut result.outcome else {
        return;
    };
    let said: Vec<Value> = written.iter().map(|w| Value::Object(w.brief.clone())).collect();
    if let Some(news) = &mut done.news {
        news.data.insert("facts".into(), Value::from(said.clone()));
    }
    match done.data.as_mut().map(ooxml_tools::Data::json_mut) {
        None => {
            let mut data = Map::new();
            data.insert("facts".into(), Value::from(said));
            done.data = Some(Value::Object(data).into());
        }
        Some(Value::Object(data)) if !data.contains_key("facts") => {
            data.insert("facts".into(), Value::from(said));
        }
        Some(_) => {}
    }
}

/// What the sources a call read say in its reply (a workbook's values its declared rules
/// cleaned: 0.1's `CleanedWarning`; a row read by a key near the one given), after the tool's own warnings, each once in the order
/// first met; a refused call says none. They come back with each source's rows.
pub(crate) fn report_source_warnings(result: &mut ooxml_tools::ToolResult, values: &CallValues) {
    if result.is_error() {
        return;
    }
    let read = values
        .sources
        .rows
        .iter()
        .chain(values.one_values.iter().map(|o| &o.rows));
    let near = values.written.iter().filter_map(|w| w.note.as_ref());
    for warning in near.chain(read.flat_map(|rows| rows.near.iter().map(|n| &n.note).chain(&rows.warnings))) {
        if !result.warnings.contains(warning) {
            result.warnings.push(warning.clone());
        }
    }
}

/// The argument paths a tool declares: sources, datasets, texts with references.
struct Paths {
    sources: Vec<String>,
    /// The sources that may also name one value (`Holding::RowsOrOne`).
    rows_or_one: Vec<String>,
    named: Vec<String>,
    facts: Vec<String>,
    /// The markup with references in its text (`Holding::MarkupFacts`).
    markup: Vec<String>,
}

impl Paths {
    /// The paths `spec` declares.
    fn of(spec: &ooxml_tools::ToolSpec) -> Paths {
        Paths {
            sources: spec.paths(Holding::Sources),
            rows_or_one: spec.paths(Holding::RowsOrOne),
            named: spec.paths(Holding::Datasets),
            facts: spec.paths(Holding::Facts),
            markup: spec.paths(Holding::MarkupFacts),
        }
    }

    /// Whether it declares none.
    fn none(&self) -> bool {
        self.sources.is_empty() && self.named.is_empty() && self.facts.is_empty() && self.markup.is_empty()
    }
}

/// Step 6: `arguments` with every address of a declared source (and of a reference in a
/// declared text, but a document's own: `own`) qualified with its document, each document
/// noted in `held`; every
/// dataset a declared argument names checked; with them the references in its markup.
fn qualify_sources(
    call: &CallSources<'_>,
    arguments: Map<String, Value>,
    paths: &Paths,
    (known, own): (&[String], &[String]),
    held: &mut Vec<String>,
) -> Result<(Value, Vec<markup::Asked>), ToolError> {
    let mut out = Value::Object(arguments);
    for path in &paths.sources {
        out = walk(&out, path, &mut |value, field| {
            if value.starts_with(DATASET_PREFIX) {
                call.name_dataset(value, field, true)?;
                return Ok(value.to_owned());
            }
            match call.qualify(value, field, false)? {
                Some((found, written)) => {
                    push(held, found);
                    Ok(written)
                }
                None => Ok(value.to_owned()),
            }
        })?;
    }
    for path in &paths.named {
        walk(&out, path, &mut |value, field| {
            if value.starts_with(DATASET_PREFIX) {
                call.name_dataset(value, field, false)?;
            }
            Ok(value.to_owned())
        })?;
    }
    for path in &paths.facts {
        out = walk(&out, path, &mut |text, field| {
            if !text.contains("{{") {
                return Ok(text.to_owned());
            }
            qualify_text(text, known, own, |address| {
                match call.qualify(address, field, true)? {
                    Some((found, written)) => {
                        push(held, found);
                        Ok(written)
                    }
                    None => Ok(address.to_owned()),
                }
            })
        })?;
    }
    let asked = markup::asked(call, &out, &paths.markup, (known, own), held)?;
    Ok((out, asked))
}

/// Steps 7 and 8: the references in the declared texts written, and what the format reads
/// of each declared source; what those `asked` in its markup say.
fn read_values(
    call: &CallSources<'_>,
    env: &FactEnv<'_>,
    store: &DatasetStore,
    (qualified, asked): (Value, Vec<markup::Asked>),
    paths: &Paths,
) -> Result<(Map<String, Value>, CallValues), ToolError> {
    let (expanded, found) = if paths.facts.is_empty() {
        (qualified, Vec::new())
    } else {
        expand_arguments(&qualified, &paths.facts, env, call)?
    };
    let mut values = CallValues {
        written: found
            .iter()
            .map(|fact| written_of(fact, fact_markdown(&fact.address, &fact.field, call, env, store)))
            .collect(),
        markup: markup::said(asked, call, env),
        ..CallValues::default()
    };
    for path in &paths.sources {
        let one = paths.rows_or_one.contains(path);
        walk(&expanded, path, &mut |value, field| {
            read_source((value, one), field, call, env, store, &mut values)?;
            Ok(value.to_owned())
        })?;
    }
    let Value::Object(arguments) = expanded else {
        return Err(ToolError::internal("sources resolved to no object", "host:sources"));
    };
    Ok((arguments, values))
}

/// The tables of the open documents, each as a `from` names it (docx-agent's
/// `_host_tables`: `sources.offered`'s, each qualified with its document).
fn held_tables(host: &FormatSources<'_>, store: &DatasetStore, retry: &dyn GivenCall) -> Vec<HeldTable> {
    let documents = host.documents();
    let kinds: Vec<(String, String)> = documents
        .iter()
        .map(|d| (d.handle.clone(), d.kind.as_str().to_owned()))
        .collect();
    let (_, tables) = offered(host, &store.ids(), &[]);
    tables
        .into_iter()
        .filter_map(|name| {
            let (doc, _) = qualify(&name, &kinds, host.prefixes(), None, retry).ok()?;
            let kind = documents.iter().find(|d| d.handle == doc)?.kind.as_str().to_owned();
            Some(HeldTable { name, doc, kind })
        })
        .collect()
}

/// The sources of the open documents `opens`, as `formats` read them.
fn sources_of<'a>(
    formats: &'a [Arc<dyn Format>],
    opens: &'a [Open],
    retry: &'a dyn GivenCall,
    how: SourceRead<'a>,
) -> FormatSources<'a> {
    let formats: Vec<&dyn Format> = formats.iter().map(|f| &**f).collect();
    let docs = opens
        .iter()
        .map(|o| FormatOpen {
            handle: o.handle.clone(),
            name: o.name.clone(),
            format: &*o.format,
            doc: &*o.doc,
            at: Some(o.at.clone()),
        })
        .collect();
    FormatSources::new(formats, docs, retry, how)
}

/// The prefixes a call's references may begin with ([`known_prefixes`]) and, of them, those
/// the formats resolve in their own documents.
fn host_known_prefixes(formats: &[Arc<dyn Format>]) -> (Vec<String>, Vec<String>) {
    let row_prefixes = host_prefixes(formats);
    let rows: Vec<&str> = row_prefixes.iter().map(String::as_str).collect();
    let own_prefixes = host_own_prefixes(formats);
    let owns: Vec<&str> = own_prefixes.iter().map(String::as_str).collect();
    (known_prefixes(&rows, &owns), own_prefixes)
}

/// The prefixes of the references the formats resolve in their own documents.
fn host_own_prefixes(formats: &[Arc<dyn Format>]) -> Vec<String> {
    let mut out: Vec<String> = formats.iter().flat_map(|f| f.own_prefixes()).collect();
    out.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then_with(|| a.cmp(b)));
    out.dedup();
    out
}

/// What the own reference `prefix` + `name` (`field`'s) writes in the call's document `doc`
/// (the dispatcher's `_own_fact`): `name`'s `$ref` resolved with the call's refs (`table`:
/// the document's), read by its format at the version the op reads; refused where its
/// format resolves no such reference, naming the kinds whose documents do.
fn own_value(
    formats: &[Arc<dyn Format>],
    opens: &[Open],
    (doc, own, table): (Option<&str>, Option<OwnRefs<'_>>, Option<&RefTable>),
    (prefix, name, field): (&str, &str, &str),
    retry: &dyn GivenCall,
) -> Result<OwnValue, ToolError> {
    let open = doc.and_then(|d| opens.iter().find(|o| o.handle == d));
    let refused = || {
        let mut takers: Vec<String> = formats
            .iter()
            .filter(|f| f.own_prefixes().iter().any(|p| p == prefix))
            .map(|f| f.kind().as_str().to_owned())
            .collect();
        takers.sort();
        let takers: Vec<&str> = takers.iter().map(String::as_str).collect();
        let kind = open.map(|o| o.format.kind().as_str().to_owned());
        not_own(
            &format!("{prefix}{name}"),
            prefix,
            kind.as_deref(),
            &takers,
            field,
            None,
            retry,
        )
    };
    let Some(open) = open.filter(|o| o.format.own_prefixes().iter().any(|p| p == prefix)) else {
        return Err(refused());
    };
    let name = match own.filter(|_| name.starts_with('$')) {
        Some(own) => own.refs.resolve_ref(name, &open.handle, table, Some(field), retry)?.0,
        None => name.to_owned(),
    };
    let at_field = |error: ToolError| {
        if error.field().is_none() {
            error.at(field)
        } else {
            error
        }
    };
    match open.doc.own_fact(&open.at, own.and_then(|o| o.txn), prefix, &name) {
        Some(Ok((text, fields))) => Ok(OwnValue { name, text, fields }),
        Some(Err(error)) => Err(at_field(error)),
        None => Err(refused()),
    }
}

/// The address prefixes the formats resolve to rows.
fn host_prefixes(formats: &[Arc<dyn Format>]) -> Vec<String> {
    formats.iter().flat_map(|f| f.source_prefixes()).collect()
}

pub(crate) fn push(held: &mut Vec<String>, doc: String) {
    if !held.contains(&doc) {
        held.push(doc);
    }
}

/// `node` with `visit(value, field)` applied to every non-empty string at the argument
/// path `path` (`cells[].from`).
pub(crate) fn walk(
    node: &Value,
    path: &str,
    visit: &mut dyn FnMut(&str, &str) -> Result<String, ToolError>,
) -> Result<Value, ToolError> {
    let parts: Vec<&str> = path.split('.').collect();
    walk_texts(node, &parts, "", &mut |value, field| {
        // ("": a strict decoder's placeholder for a source not given: left for the tool)
        if value.is_empty() {
            Ok(String::new())
        } else {
            visit(value, field)
        }
    })
}

/// Whether a source names one field of one row rather than rows: a dataset address past its
/// id that is no run of rows (`d:notes/#12/body`, `d:notes/Doors/body`).
#[must_use]
pub fn names_one_value(address: &str) -> bool {
    if !address.starts_with(DATASET_PREFIX) {
        return false;
    }
    let body = ooxml_session::facts::strip_format(address);
    let rest = body.get(DATASET_PREFIX.len()..).unwrap_or_default();
    rest.contains('/') && row_range(body).is_none()
}

/// Whether a source that is no dataset (`t:checks/Alpha/note`, `d2/t:...`) has the parts of
/// one value -- a table, a row and a column -- so that a refusal as rows is worth reading
/// it as one value.
#[must_use]
pub fn might_name_one_value(address: &str) -> bool {
    !address.starts_with(DATASET_PREFIX) && ooxml_session::facts::split(address).1.len() >= 2
}

/// What the format reads of the source `value` at `field`: its rows (or the host's refusal
/// of an unknown dataset); where it names one value -- or, being no dataset, has the parts
/// of one, names no rows and its argument takes one value (`rows_or_one`) -- that value, or
/// its refusal (docx-agent's `field_from`: a source that is no dataset is read as rows
/// first, as one value only when rows refuse it, and refused as rows when both do). Where
/// the argument takes rows only, their refusal stands (pptx-agent's chart and table `from`,
/// docx-agent's `edit_table` `from`: 0.1 read them as rows only).
fn read_source(
    (value, rows_or_one): (&str, bool),
    field: &str,
    call: &CallSources<'_>,
    env: &FactEnv<'_>,
    store: &DatasetStore,
    values: &mut CallValues,
) -> Result<(), ToolError> {
    let certain = names_one_value(value);
    let mut rows_refused = None;
    if !certain {
        match call.source(value, field, false) {
            Ok(rows) => {
                if !values.sources.rows.iter().any(|r| r.given == rows.given) {
                    values.sources.rows.push(rows);
                }
                return Ok(());
            }
            // a source its format does not serve yet: the call waits for it, never read as one
            // value instead
            Err(error) if error.not_supported_form().is_some() => return Err(error),
            Err(error) if value.starts_with(DATASET_PREFIX) && is_not_found(&error) => {
                values.sources.refused.push(refused(value, None, &error));
                return Ok(());
            }
            Err(error) if !rows_or_one || !might_name_one_value(value) => return Err(error),
            Err(error) => rows_refused = Some(error),
        }
    }
    let read = one_value(value, field, env, call)
        .and_then(|(rows, row, column)| Ok((ooxml_session::facts::fact(value, field, env, call)?, rows, row, column)));
    match (read, rows_refused) {
        (Ok((fact, rows, row, column)), _) => {
            let markdown = value_markdown(value, store, &rows, (row, column), call);
            values.written.push(as_written(value, field, fact, &markdown));
            values.one_values.push(OneValue {
                given: value.to_owned(),
                field: field.to_owned(),
                shown: shown(value).to_owned(),
                rows,
                row,
                column,
                markdown,
            });
        }
        (Err(_), Some(error)) => values.sources.refused.push(refused(value, None, &error)),
        (Err(error), None) => {
            let error = with_rows(value, field, error, call);
            values.sources.refused.push(refused(value, Some(field), &error));
        }
    }
    Ok(())
}

/// The Markdown of the one value a reference writes (`{{d:notes/Roof/body}}`,
/// `{{t:Notes/#2/Body}}`), where its source holds one apart from its text (docx-agent's
/// `written_json`: a reference standing alone as a paragraph writes it as blocks); `None` for
/// any other.
fn fact_markdown(
    address: &str,
    field: &str,
    call: &CallSources<'_>,
    env: &FactEnv<'_>,
    store: &DatasetStore,
) -> Option<String> {
    let (rows, row, column) = one_value(address, field, env, call).ok()?;
    value_markdown(address, store, &rows, (row, column), call)
}

/// The Markdown of the value at `(row, column)` of `rows`, which the source `address` names:
/// a dataset's ([`dataset_markdown`]), or the rows its document's format gives
/// (`Dataset::markdown_at`: a workbook cell's rich text).
fn value_markdown(
    address: &str,
    store: &DatasetStore,
    rows: &SourceRows,
    (row, column): (usize, usize),
    call: &CallSources<'_>,
) -> Option<String> {
    if address.starts_with(DATASET_PREFIX) {
        return dataset_markdown(address, store, rows, row, column);
    }
    let doc = rows.doc.as_deref()?;
    let read = rows.address.strip_prefix(doc)?.strip_prefix('/')?;
    call.host.resolve(doc, read).ok()?.markdown_at(row, column)
}

/// A source address as a message shows it: without its document handle or format.
fn shown(address: &str) -> &str {
    unhandled(ooxml_session::facts::strip_format(address))
}

fn is_not_found(error: &ToolError) -> bool {
    error.code() == ErrorCode::Refusal(Refusal::NotFound)
}

/// The host's refusal of `given` (at `field`, for one value), as the format words it.
fn refused(given: &str, field: Option<&str>, error: &ToolError) -> SourceRefused {
    SourceRefused {
        given: given.to_owned(),
        message: error.message().to_owned(),
        options: error
            .way_out()
            .map_or(&[][..], WayOut::valid_options)
            .iter()
            .map(|o| o.as_str().map_or_else(|| o.to_string(), str::to_owned))
            .collect(),
        field: field.map(str::to_owned),
        code: error.code(),
        details: error.details().clone(),
    }
}

/// A value a source names, written as a value by reference is (docx-agent's `as_fact`): all
/// of its text, the address without its document handle or format.
fn as_written(
    address: &str,
    field: &str,
    ooxml_session::facts::Read { text, record, note }: ooxml_session::facts::Read,
    markdown: &Option<String>,
) -> Written {
    let fact = ooxml_session::facts::Fact {
        field: field.to_owned(),
        start: 0,
        end: text.chars().count(),
        text,
        address: shown(address).to_owned(),
        record,
        note,
    };
    written_of(&fact, markdown.clone())
}

/// `fact` as a format is handed it, with the `markdown` of its value.
pub(crate) fn written_of(fact: &ooxml_session::facts::Fact, markdown: Option<String>) -> Written {
    Written {
        brief: fact.brief(),
        field: fact.field.clone(),
        start: fact.start,
        end: fact.end,
        text: fact.text.clone(),
        record: fact.record.clone(),
        markdown,
        note: fact.note.clone(),
    }
}

/// `address` without its document handle (`d2/t:x` -> `t:x`).
fn unhandled(address: &str) -> &str {
    match address.split_once('/') {
        Some((handle, rest)) if DocId::parse(handle).is_some() => rest,
        _ => address,
    }
}

/// The Markdown a dataset holds for the one value `address` names apart from its text (a
/// workbook cell's emphasis and list lines), where the rows are the whole dataset's.
fn dataset_markdown(
    address: &str,
    store: &DatasetStore,
    rows: &SourceRows,
    row: usize,
    column: usize,
) -> Option<String> {
    let id = dataset_id(address)?;
    let entry = store.find(id)?;
    (rows.address == format!("{DATASET_PREFIX}{id}")).then(|| entry.dataset.markdown_at(row, column))?
}

/// A refusal of a row or column a dataset lacks given the way out (docx-agent's
/// `with_rows`, rule 2): whole addresses -- the first and last rows with the same field, the
/// row's fields -- in place of none or of bare column names.
fn with_rows(address: &str, field: &str, error: ToolError, call: &CallSources<'_>) -> ToolError {
    if !is_not_found(&error) || !address.starts_with(DATASET_PREFIX) {
        return error;
    }
    let (source, segments, _format) = ooxml_session::facts::split(address);
    let [row, column] = segments.as_slice() else {
        return error;
    };
    let Ok(rows) = call.source(&source, field, false) else {
        return error;
    };
    let quote = ooxml_session::facts::quote;
    let row = if row.1 { quote(&row.0) } else { row.0.clone() };
    let count = rows.rows.len();
    let options = error.way_out().map_or(&[][..], WayOut::valid_options).to_vec();
    let numbered = row
        .strip_prefix('#')
        .is_some_and(|n| n.starts_with(|c: char| ('1'..='9').contains(&c)) && n.bytes().all(|b| b.is_ascii_digit()));
    let named: Option<Vec<String>> = options.iter().map(|o| o.as_str().map(str::to_owned)).collect();
    let replaced: Option<Vec<String>> = if options.is_empty() && numbered && count > 0 {
        let mut found = vec![
            format!("{source}/#1/{}", quote(&column.0)),
            format!("{source}/#{count}/{}", quote(&column.0)),
        ];
        found.dedup();
        Some(found)
    } else {
        named
            .filter(|n| !n.is_empty() && n.iter().all(|c| rows.columns.contains(c)))
            .map(|n| n.iter().map(|c| format!("{source}/{row}/{}", quote(c))).collect())
    };
    match replaced.and_then(WayOut::names) {
        Some(way_out) => error.with_way_out(way_out),
        None => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_tools::{Done, ToolResult};

    fn rows(given: &str, warnings: &[&str]) -> SourceRows {
        SourceRows {
            given: given.into(),
            address: given.into(),
            columns: Vec::new(),
            types: None,
            rows: Vec::new(),
            sources: None,
            doc: None,
            name: None,
            version: None,
            stale: false,
            cache: None,
            warnings: warnings.iter().map(|w| (*w).to_owned()).collect(),
            near: None,
        }
    }

    #[test]
    fn a_sources_warnings_follow_the_tools_own_each_once() {
        let mut values = CallValues::default();
        values
            .sources
            .rows
            .push(rows("t:a", &["CleanedWarning: t:a: 2 values were cleaned"]));
        values
            .sources
            .rows
            .push(rows("t:b", &["CleanedWarning: t:a: 2 values were cleaned", "b"]));
        let mut result: ToolResult = ToolResult::done(Done::new("done"));
        result.warnings.push("the tool's own".into());
        report_source_warnings(&mut result, &values);
        assert_eq!(
            result.warnings,
            ["the tool's own", "CleanedWarning: t:a: 2 values were cleaned", "b"]
        );
        let mut refused: ToolResult = ToolResult::failed(ToolError::internal("no", "here"));
        report_source_warnings(&mut refused, &values);
        assert!(refused.warnings.is_empty());
    }
}
