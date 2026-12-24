//! `Toy`: a made-up format for the host's tests (design phase 3, section 7.4: the generic
//! host tests run against a toy format, as ooxml-edit's run against `tools_toys`). A toy
//! document is a package whose parts hold text; its tools read a part (`toy_read`), write
//! one (`toy_set`, defining a ref to it and taking a retry key) and list or change its notes
//! (`toy_notes`, whose `list` a reviewer may call). Its format declares its tools' host
//! facts, a hints table and a withdrawn tool, as a real format does.
//!
//! Every name and figure here is made up.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, PartStore};
use ooxml_host::{CallAs, Host, HostBuilder, HostSession, HostSettings};
use ooxml_opc::Package;
use ooxml_session::numbers::NumberText;
use ooxml_session::problems::{Problem, Severity, Validation};
use ooxml_session::{
    AnyVersion, DocKind, Finished, Format, FormatDoc, FormatRun, NewDocument, OpenEnv, PackageDoc, PackageFormat,
    PartChange, PartContent, ReadTexts, Registry, SessionConfig, SessionError, StoreClock, Stored, StoredDoc,
    ValueRead, WithState,
};
use ooxml_store::{Caller, Store, StoreConfig};
use ooxml_tools::roles::{HostFacts, Needs, Role};
use ooxml_tools::{
    ArgEnum, CallEnv, Done, FormatCall, FormatTypes, Refusal, Registrar, Run, Tool, ToolArgs, ToolError, ToolResult,
    WayOut,
};
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::{json, Map, Value};
use std::any::Any;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The toy format's types.
pub struct Toy;

/// What a toy reading tool reads: the version's package, and the values the host resolved
/// for the call.
pub struct ToyVersion<'a> {
    pub package: &'a Package,
    pub values: &'a ooxml_tools::written::CallValues,
    pub datasets: Option<&'a dyn ooxml_tools::datasets::DatasetAccess>,
    /// The host's limits, and its budgets of images as they stand when the call starts.
    pub limits: ooxml_tools::Limits,
    pub budgets: &'a [ooxml_tools::ImageBudget],
}

/// What a toy editing tool edits through: a part written as one step.
pub struct ToyEditing<'a> {
    write: &'a dyn Fn(&str, &str) -> Result<(), ToolError>,
}

impl FormatTypes for Toy {
    type Version<'a> = ToyVersion<'a>;
    type Editing<'a> = ToyEditing<'a>;
    type Tracked = ();
}

/// `toy_read`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "toy_read", description = "Read a part's text.")]
pub struct ToyRead {
    /// Document id.
    pub doc: String,
    /// The part, or a $ref to one.
    #[arg(refs)]
    pub target: String,
}

/// `toy_set`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "toy_set", description = "Write a part's text.", mutates)]
pub struct ToySet {
    /// Document id.
    pub doc: String,
    /// The part.
    #[arg(alias = "where")]
    pub target: String,
    /// The text.
    pub text: String,
    /// A ref to define for the part.
    #[arg(rename = "ref", alias = "name")]
    pub reference: Option<String>,
    /// A retry key.
    pub key: Option<String>,
}

/// `toy_notes`' actions.
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotesAction {
    /// List them.
    List,
    /// Add one.
    Add,
    /// Delete one.
    Delete,
}

/// `toy_notes`' arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "toy_notes", description = "List, add or delete notes.", mutates)]
pub struct ToyNotes {
    /// Document id.
    pub doc: String,
    /// What to do.
    pub action: NotesAction,
    /// A note's text.
    pub text: Option<String>,
}

/// `toy_snapshot`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "toy_snapshot", description = "Draw pictures of the deck.")]
pub struct ToySnapshot {
    /// Document id.
    pub doc: String,
    /// How many pictures.
    pub count: Option<i64>,
}

/// A PNG's first bytes, as far as its pixel size (`width` x `height`).
pub fn png_of(width: u32, height: u32) -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 13];
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&width.to_be_bytes());
    png.extend_from_slice(&height.to_be_bytes());
    png
}

/// `toy_snapshot`: `count` pictures, as a render gives them (PNG files the host makes images
/// of), the budgets checked before it draws.
fn toy_snapshot(args: &ToySnapshot, version: &ToyVersion<'_>, _cancel: &dyn Cancel) -> Result<Done, ToolError> {
    let count = usize::try_from(args.count.unwrap_or(1)).unwrap_or(0);
    version.limits.check_images(count, version.budgets)?;
    let mut done = Done::new(format!("Drew {count}"));
    for k in 0..count {
        done.files.push(ooxml_tools::File {
            name: format!("picture-{k}"),
            format: "png".to_owned(),
            bytes: png_of(56, 28),
        });
    }
    Ok(done)
}

/// `toy_fill`'s arguments: a source and a text with references.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "toy_fill", description = "Read a source and a text.")]
pub struct ToyFill {
    /// Document id.
    pub doc: String,
    /// Rows, or one value.
    #[arg(rename = "from", sources, rows_or_one)]
    pub source: Option<String>,
    /// A text.
    #[arg(facts)]
    pub text: Option<String>,
}

/// `toy_fill`: what the tool was handed, as its data.
fn toy_fill(args: &ToyFill, version: &ToyVersion<'_>, _cancel: &dyn Cancel) -> Result<Done, ToolError> {
    let values = version.values;
    let mut done = Done::new("Filled");
    done.data = Some(json!({
        "from": args.source,
        "text": args.text,
        "written": values.written.iter().map(|w| json!({"field": w.field, "text": w.text, "start": w.start, "end": w.end})).collect::<Vec<_>>(),
        "rows": values.sources.rows.iter().map(|r| json!({"given": r.given, "address": r.address, "rows": r.rows.len()})).collect::<Vec<_>>(),
        "refused": values.sources.refused.iter().map(|r| json!({"given": r.given, "field": r.field, "message": r.message})).collect::<Vec<_>>(),
        "one": values.one_values.iter().map(|v| json!({"field": v.field, "shown": v.shown, "row": v.row, "column": v.column})).collect::<Vec<_>>(),
    }).into());
    Ok(done)
}

/// `toy_dataset_access`'s arguments: a dataset read, one defined, or both.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "toy_dataset_access", description = "Read a dataset, define one.")]
pub struct ToyData {
    /// Document id.
    pub doc: String,
    /// A dataset to read (and derive from).
    #[arg(rename = "from", datasets)]
    pub source: Option<String>,
    /// A dataset to define: one row, the part `a`'s text.
    pub id: Option<String>,
    /// Whether the call fails after defining.
    pub fail: Option<bool>,
}

/// `toy_dataset_access`: the dataset `from` names as the call sees it; `id` defined (from `from`,
/// else from the document); refused after defining where `fail`.
fn toy_data(args: &ToyData, version: &ToyVersion<'_>, _cancel: &dyn Cancel) -> Result<Done, ToolError> {
    use ooxml_tools::datasets::{DefinedFrom, Definition};
    let access = version
        .datasets
        .ok_or_else(|| ToolError::internal("no datasets handed", "toy"))?;
    let mut done = Done::new("Data");
    let mut data = Map::new();
    if let Some(from) = &args.source {
        let named = access.dataset(from, Some("from"))?;
        data.insert(
            "read".into(),
            json!({"id": named.id, "doc": named.doc, "version": named.version, "stale": named.stale,
                   "rows": named.dataset.rows().len(), "origin": named.origin}),
        );
    }
    if let Some(id) = &args.id {
        let text = version.package.read("toy/a.xml").ok().flatten().unwrap_or_default();
        let text = String::from_utf8_lossy(&text).into_owned();
        let dataset = ooxml_tools::datasets::Dataset::new(
            vec!["text".into()],
            vec![vec![ooxml_tools::sources::Cell::Text(text)]],
        )
        .unwrap();
        let mut definition = Definition::new(id, Arc::new(dataset));
        if let Some(from) = &args.source {
            definition.from = DefinedFrom::Dataset(from.clone());
        }
        data.insert("defined".into(), Value::from(access.define(definition, "id")?));
    }
    if args.fail == Some(true) {
        return Err(ToolError::refusal(Refusal::Refused, "made to fail", WayOut::one(json!(false))).at("fail"));
    }
    done.data = Some(Value::Object(data).into());
    Ok(done)
}

/// The toy `save_document`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "save_document", description = "Save the deck for the application.")]
pub struct ToySave {
    /// Document id.
    pub doc: String,
    /// File name.
    pub name: String,
    /// pptx, or outline: a text copy.
    pub format: String,
}

/// The toy `describe` and `check`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq, Eq)]
#[tool(name = "describe", description = "Describe the deck.")]
pub struct ToyDescribe {
    /// Document id; omit for the session.
    pub doc: Option<String>,
}

/// The toy `check`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(name = "check", description = "Check the deck.")]
pub struct ToyCheck {
    /// Document id.
    pub doc: String,
    /// What to check.
    pub include: Option<Vec<String>>,
    /// The parts to check.
    pub slides: Option<Vec<String>>,
    /// Values styled by a scale's steps or not.
    pub scale: Option<ToyScale>,
}

/// One step of a toy scale.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct ToyStep {
    pub fill: String,
    pub min: Option<f64>,
    pub label: Option<String>,
}

/// A toy scale.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct ToyScale {
    pub steps: Vec<ToyStep>,
    pub targets: Vec<String>,
    pub name: Option<String>,
}

fn toy_save(args: &ToySave, version: &ToyVersion<'_>, _cancel: &dyn Cancel) -> Result<Done, ToolError> {
    let bytes = if args.format == "outline" {
        b"the outline".to_vec()
    } else {
        version
            .package
            .save()
            .map_err(|e| ToolError::internal(e.to_string(), "toy:save"))?
    };
    let mut done = Done::new(format!("Saved {} for the application", args.name));
    done.data = Some(json!({"coverage": {"complete": true}}).into());
    done.files.push(ooxml_tools::File {
        name: args.name.clone(),
        format: args.format.clone(),
        bytes,
    });
    Ok(done)
}

fn toy_describe(_args: &ToyDescribe, version: &ToyVersion<'_>, _cancel: &dyn Cancel) -> Result<Done, ToolError> {
    let mut done = Done::new("Described");
    done.data = Some(json!({"parts": version.package.part_names().len(), "controls": [], "after": true}).into());
    Ok(done)
}

fn toy_check(args: &ToyCheck, _version: &ToyVersion<'_>, _cancel: &dyn Cancel) -> Result<Done, ToolError> {
    let mut done = Done::new("Checked");
    done.data = Some(json!({"ok": true, "include": args.include, "timing": {"total": 0.0}}).into());
    Ok(done)
}

/// A toy problem is a part `toy/problem-<code>.xml`: each the version has.
fn problems_of(package: &Package) -> Vec<Problem> {
    package
        .part_names()
        .into_iter()
        .filter_map(|name| {
            let code = name.strip_prefix("toy/problem-")?.strip_suffix(".xml")?.to_owned();
            Some(Problem {
                message: format!("[{code}] {name}: made up"),
                code,
                part: name,
                element: "made up".into(),
                severity: Severity::Problem,
            })
        })
        .collect()
}

fn part(target: &str) -> String {
    format!("toy/{target}.xml")
}

fn toy_read(args: &ToyRead, version: &ToyVersion<'_>, _cancel: &dyn Cancel) -> Result<Done, ToolError> {
    let Some(bytes) = version.package.read(&part(&args.target)).ok().flatten() else {
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!("no part {}", args.target),
            WayOut::names(version.package.part_names()).unwrap_or_else(|| WayOut::one(json!("toy/a.xml"))),
        )
        .at("target"));
    };
    let mut done = Done::new(format!("Read {}", args.target));
    done.data = Some(Value::from(String::from_utf8_lossy(&bytes).into_owned()).into());
    Ok(done)
}

fn toy_set(args: &ToySet, editing: &ToyEditing<'_>) -> ToolResult {
    if args.text.is_empty() {
        let way_out = WayOut::names(["text"]).unwrap_or_else(|| WayOut::one(Value::from("text")));
        return ToolResult::failed(ToolError::refusal(Refusal::InvalidArguments, "text is empty", way_out).at("text"));
    }
    if let Err(error) = (editing.write)(&part(&args.target), &format!("<t>{}</t>", args.text)) {
        return ToolResult::failed(error);
    }
    let mut done = Done::new(format!("Set {}", args.target));
    done.changed.push(args.target.clone());
    if let Some(name) = &args.reference {
        done.refs.push((name.clone(), args.target.clone()));
    }
    ToolResult::done(done)
}

fn toy_notes(args: &ToyNotes, editing: &ToyEditing<'_>) -> ToolResult {
    match args.action {
        NotesAction::List => ToolResult::done(Done::new("0 notes")),
        NotesAction::Add | NotesAction::Delete => {
            let text = args.text.clone().unwrap_or_default();
            if let Err(error) = (editing.write)(&part("notes"), &format!("<n>{text}</n>")) {
                return ToolResult::failed(error);
            }
            ToolResult::done(Done::new("Notes changed"))
        }
    }
}

fn listing(arguments: &Map<String, Value>) -> bool {
    arguments.get("action").and_then(Value::as_str) == Some("list")
}

/// The toy format; `refusals_named`: whether a refused change names its document
/// ([`Format::refusal_names_document`]).
#[derive(Default)]
pub struct ToyFormat {
    pub refusals_named: bool,
}

impl Format for ToyFormat {
    fn kind(&self) -> DocKind {
        DocKind::Pptx
    }

    fn register(&self, tools: &mut Registry) {
        let mut r = tools.registrar(self.kind());
        Registrar::<Toy>::read::<ToyRead>(&mut r, toy_read);
        Registrar::<Toy>::edit::<ToySet>(&mut r, toy_set);
        Registrar::<Toy>::edit::<ToyNotes>(&mut r, toy_notes);
        Registrar::<Toy>::read::<ToySave>(&mut r, toy_save);
        Registrar::<Toy>::read::<ToyFill>(&mut r, toy_fill);
        Registrar::<Toy>::read::<ToyData>(&mut r, toy_data);
        Registrar::<Toy>::read::<ToyDescribe>(&mut r, toy_describe);
        Registrar::<Toy>::read::<ToyCheck>(&mut r, toy_check);
        Registrar::<Toy>::read::<ToySnapshot>(&mut r, toy_snapshot);
    }

    fn host_facts(&self) -> Vec<(String, HostFacts)> {
        vec![(
            "toy_notes".into(),
            HostFacts {
                action_roles: vec![("list".into(), Needs::Role(Role::Review))],
                reads: Some(listing),
                ..HostFacts::default()
            },
        )]
    }

    fn tool_hints(&self) -> Vec<(String, String)> {
        vec![("toy_add_comment".into(), "toy_notes add".into())]
    }

    fn withdrawn(&self) -> Vec<(String, String)> {
        vec![("toy_draw".into(), "write the text with toy_set instead.".into())]
    }

    fn open(&self, package: Package, env: &OpenEnv<'_>) -> Result<Arc<dyn FormatDoc>, SessionError> {
        if package.has_part("toy/unreadable.xml") {
            return Err(SessionError::PartName("toy/unreadable.xml".into()));
        }
        env.context.cancel.check()?;
        let clock = Arc::new(StoreClock(Arc::clone(&env.context.clock)));
        let baseline = problems_of(&package);
        Ok(Arc::new(ToyDoc(
            Stored::new(Store::new(PackageDoc::new(package), env.store, clock)),
            baseline,
            AtomicUsize::new(0),
            AtomicUsize::new(0),
            Mutex::new(Vec::new()),
        )))
    }

    /// A toy state is `toy-state:<parts>:<version>:<highest>`: refused for a package of
    /// another number of parts.
    fn open_with_state(&self, package: Package, state: &str, env: &OpenEnv<'_>) -> Result<WithState, SessionError> {
        let numbers: Vec<u64> = state
            .strip_prefix("toy-state:")
            .map(|rest| rest.split(':').filter_map(|n| n.parse().ok()).collect())
            .unwrap_or_default();
        let parts = package.part_names().len() as u64;
        let [given, version, highest] = numbers[..] else {
            return Err(SessionError::StateRefused {
                kind: self.kind(),
                reason: Some(format!(
                    "{state} is not a toy state: give the one saved with these bytes"
                )),
            });
        };
        if given != parts {
            return Err(SessionError::StateRefused {
                kind: self.kind(),
                reason: Some("the state is another deck's: open these bytes without it".into()),
            });
        }
        Ok(WithState {
            doc: self.open(package, env)?,
            numbers: Some((version, highest)),
        })
    }

    fn gives_number_texts(&self) -> bool {
        true
    }

    fn gives_scale_values(&self) -> bool {
        true
    }

    fn refusal_names_document(&self) -> bool {
        self.refusals_named
    }

    fn detect(&self, bytes: &[u8], name: &str) -> bool {
        name.ends_with(".pptx") || ooxml_session::package_has_part(bytes, "toy/title.xml")
    }

    /// A new toy deck: an empty package with its title, sized 16:9 or 4:3.
    fn new_document(&self, made: &NewDocument<'_>, _env: &OpenEnv<'_>) -> Result<Vec<u8>, ToolError> {
        if let Some(size) = made.size.filter(|s| !["16:9", "4:3"].contains(s)) {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("a deck's size is 16:9 or 4:3, not {size}"),
                WayOut::names(["16:9", "4:3"]).unwrap(),
            )
            .at("size"));
        }
        let title = made.title.unwrap_or("");
        let from = made
            .template
            .map_or_else(String::new, |t| format!(" from {} bytes", t.len()));
        Ok(package_with(&[("toy/title.xml", &format!("<t>{title}{from} at {}</t>", made.created))]).to_vec())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A toy document: its package's versions; the problems it opened with; how many writes a
/// writer beside a batch is still to make (one each time a batch's op writes part `a`, so the
/// batch conflicts and runs again); how many of its batches' effects were kept; and what
/// else happens as that writer writes, once each (another document changed between two
/// attempts of the batch).
pub struct ToyDoc(
    pub Stored<PackageDoc>,
    Vec<Problem>,
    pub AtomicUsize,
    pub AtomicUsize,
    pub Mutex<Vec<Box<dyn FnOnce() + Send>>>,
);

impl ToyDoc {
    /// A writer beside a batch, writing the same part now (part `a` only: once an attempt,
    /// as the batch's first write), while it has writes to make: the batch conflicts and is
    /// prepared again; and what else happens then.
    fn write_beside(&self, name: &str, cancel: &dyn Cancel) -> Result<(), SessionError> {
        if name != part("a") || self.2.load(Ordering::SeqCst) == 0 {
            return Ok(());
        }
        self.2.fetch_sub(1, Ordering::SeqCst);
        let _ = cancel;
        let theirs: Arc<[u8]> = b"<t>theirs</t>".as_slice().into();
        put_part(&self.0, &Caller::named("other"), name, theirs)?;
        for also in std::mem::take(&mut *self.4.lock().unwrap()) {
            also();
        }
        Ok(())
    }
}

/// A toy edit's write: `bytes` put as `part` in one step by `caller`, reading the whole
/// document (it holds only on the version it was made on).
struct PutPart {
    part: String,
    bytes: Arc<[u8]>,
}

impl ooxml_store::Command<PackageDoc> for PutPart {
    type Out = ();
    type Error = ooxml_store::Error<PackageDoc>;

    fn validate(&self, _doc: &PackageDoc) -> Result<(), Self::Error> {
        Ok(())
    }

    fn prepare(&self, tx: &mut ooxml_store::Txn<'_, PackageDoc>) -> Result<(), Self::Error> {
        tx.read_everything();
        tx.write(PartChange::Put {
            part: self.part.clone(),
            content: PartContent::Bytes(Arc::clone(&self.bytes)),
        })
    }
}

/// [`PutPart`] run on `stored`: the version it made.
pub fn put_part(
    stored: &Stored<PackageDoc>,
    caller: &Caller,
    part: &str,
    bytes: Arc<[u8]>,
) -> Result<AnyVersion, SessionError> {
    let put = PutPart {
        part: part.to_owned(),
        bytes,
    };
    let done = stored.store().run(caller, &put)?;
    Ok(Stored::<PackageDoc>::any(done.version))
}

/// What a toy edit made.
struct Made {
    first: u64,
    before: AnyVersion,
    last: AnyVersion,
    batch: bool,
}

/// A toy call's format context.
struct ToyCall<'a> {
    doc: &'a ToyDoc,
    run: &'a FormatRun<'a>,
}

impl FormatCall for ToyCall<'_> {
    fn run(&self, tool: &str, _arguments: &Map<String, Value>, run: &dyn Any) -> ToolResult {
        let Some(run) = run.downcast_ref::<Run<Toy>>() else {
            return ToolResult::failed(ToolError::internal(format!("{tool} is no toy tool"), "toy"));
        };
        match run {
            Run::Read(read) => {
                let version = ToyVersion {
                    package: self.run.doc.package(),
                    values: &self.run.context.values,
                    datasets: self.run.context.datasets.as_deref(),
                    limits: self.run.context.limits,
                    budgets: &self.run.context.image_budgets,
                };
                match read(&version, self.run.cancel) {
                    Ok(done) => ToolResult::done(done),
                    Err(error) => ToolResult::failed(error),
                }
            }
            Run::Edit(edit) => {
                let write = |name: &str, text: &str| -> Result<(), ToolError> {
                    let failed = |e: SessionError| ToolError::internal(e.to_string(), "toy:update");
                    let before = self.run.doc.any().clone();
                    let bytes: Arc<[u8]> = text.as_bytes().into();
                    let (version, batch) = match self.run.txn {
                        Some(txn) => {
                            self.doc.write_beside(name, self.run.cancel).map_err(failed)?;
                            // in the batch's transaction: the part read and written, alone
                            let put = PartChange::Put {
                                part: name.to_owned(),
                                content: PartContent::Bytes(text.as_bytes().into()),
                            };
                            let version = txn
                                .with::<PackageDoc, _>(|tx, current| {
                                    tx.read(name.to_owned());
                                    tx.write(put)?;
                                    *current = tx.version_here(current);
                                    Ok::<_, ooxml_store::Error<PackageDoc>>(Arc::clone(current))
                                })
                                .ok_or_else(|| ToolError::internal("no toy transaction", "toy"))?
                                .map_err(|e| ToolError::internal(e.to_string(), "toy:write"))?;
                            let kept: ooxml_session::Deferred = Box::new(|doc, _, _, _| {
                                if let Some(toy) = doc.as_any().downcast_ref::<ToyDoc>() {
                                    toy.3.fetch_add(1, Ordering::SeqCst);
                                }
                                Vec::new()
                            });
                            self.run.deferred.lock().unwrap().push(kept);
                            (Stored::<PackageDoc>::any(version), true)
                        }
                        None => {
                            let version =
                                put_part(&self.doc.0, &self.run.context.caller, name, bytes).map_err(failed)?;
                            (version, false)
                        }
                    };
                    *self.run.made.lock().unwrap() = Some(Box::new(Made {
                        first: version.seq(),
                        before,
                        last: version,
                        batch,
                    }));
                    Ok(())
                };
                edit(&ToyEditing { write: &write })
            }
            Run::Tracking(_) => ToolResult::failed(ToolError::internal("no tracking in toys", "toy")),
        }
    }
}

impl FormatDoc for ToyDoc {
    fn stored(&self) -> &dyn StoredDoc {
        &self.0
    }

    fn save(&self, at: &AnyVersion, how: ooxml_session::SaveHow) -> Result<ooxml_session::FormatSaved, SessionError> {
        FormatDoc::save(&self.0, at, how)
    }

    fn run(&self, tool: &dyn Tool, run: &FormatRun<'_>) -> ToolResult {
        let call = ToyCall { doc: self, run };
        let mut effects = ooxml_tools::OpEffects::default();
        let mut env = CallEnv {
            cancel: run.cancel,
            format: &call,
            effects: &mut effects,
            typed: run.typed,
        };
        let mut result = tool.run(run.arguments, &mut env);
        effects.give_to(&mut result);
        result
    }

    fn finish(&self, made: Box<dyn Any + Send>, _run: &FormatRun<'_>) -> Option<Finished> {
        let made = made.downcast::<Made>().ok()?;
        Some(Finished {
            first: made.first,
            before: made.before,
            last: made.last,
            batch: made.batch,
            format: None,
            lock: ooxml_session::LockSpent::default(),
        })
    }

    fn validation(&self, at: &AnyVersion) -> Option<Validation> {
        let now = problems_of(at.package());
        Some(Validation {
            new: now.iter().filter(|p| !self.1.contains(p)).cloned().collect(),
            fixed: self.1.iter().filter(|p| !now.contains(p)).cloned().collect(),
            baseline: self.1.len(),
        })
    }

    fn baseline(&self) -> Vec<Problem> {
        self.1.clone()
    }

    fn opening_warnings(&self) -> Vec<String> {
        let odd = self.1.iter().map(|_| "odd, and opened".to_owned());
        odd.collect()
    }

    fn summary(&self, at: &AnyVersion) -> Option<Map<String, Value>> {
        let mut summary = Map::new();
        summary.insert("parts".into(), Value::from(at.package().part_names().len()));
        Some(summary)
    }

    fn state(&self, at: &AnyVersion) -> Option<String> {
        let parts = at.package().part_names().len();
        Some(format!(
            "toy-state:{parts}:{}:{}",
            at.number(),
            self.0.highest().max(at.number())
        ))
    }

    fn checks(
        &self,
        at: &AnyVersion,
        _made: Option<&(dyn Any + Send + Sync)>,
        _touched: &[String],
        _context: &ooxml_session::CallContext,
    ) -> Option<Map<String, Value>> {
        let mut checks = Map::new();
        checks.insert("parts".into(), Value::from(at.package().part_names().len()));
        Some(checks)
    }

    /// The text of each target's `toy/text-<target>.xml` part, styled with no step; a target
    /// with no such part skipped.
    fn scale_values(
        &self,
        at: &AnyVersion,
        scale: &ooxml_session::scales::Scale,
        _read: &ValueRead<'_>,
    ) -> Option<Result<ooxml_session::ReadValues, ToolError>> {
        let package = at.package();
        let values = scale
            .targets
            .iter()
            .map(|target| {
                let bytes = package.read(&format!("toy/text-{target}.xml")).ok().flatten();
                let mut value = ooxml_session::scales::ScaleValue {
                    target: target.clone(),
                    exact: true,
                    ..Default::default()
                };
                match bytes {
                    Some(bytes) => {
                        let xml = String::from_utf8_lossy(&bytes).into_owned();
                        value.text = xml.trim_start_matches("<t>").trim_end_matches("</t>").to_owned();
                    }
                    None => value.skip = Some(format!("no text {target}")),
                }
                value
            })
            .collect();
        Some(Ok(ooxml_session::ReadValues {
            values,
            warnings: Vec::new(),
        }))
    }

    /// The text of each `toy/text-<at>.xml` part (`<t>...</t>`), within the slides asked for;
    /// none where the deck has a part `toy/no-texts.xml`.
    fn number_texts(&self, at: &AnyVersion, read: &ValueRead<'_>) -> Option<Result<ReadTexts, ToolError>> {
        let package = at.package();
        if package.has_part("toy/no-texts.xml") {
            return None;
        }
        let wanted: Option<Vec<String>> = read
            .scope
            .get("slides")
            .and_then(Value::as_array)
            .map(|s| s.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect());
        let mut texts = Vec::new();
        for name in package.part_names() {
            let Some(at) = name.strip_prefix("toy/text-").and_then(|n| n.strip_suffix(".xml")) else {
                continue;
            };
            if wanted.as_ref().is_some_and(|w| !w.iter().any(|s| s == at)) {
                continue;
            }
            let bytes = package.read(&name).ok().flatten().unwrap_or_default();
            let xml = String::from_utf8_lossy(&bytes);
            let text = xml.trim_start_matches("<t>").trim_end_matches("</t>").to_owned();
            let mut scope = Map::new();
            scope.insert("slides".into(), json!([at]));
            let mut place = Map::new();
            place.insert("slide".into(), json!(at));
            texts.push(NumberText {
                at: at.to_owned(),
                text,
                written: Vec::new(),
                scope,
                place,
            });
        }
        Some(Ok(ReadTexts {
            texts,
            warnings: Vec::new(),
        }))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A clock standing still, but for the thread's CPU time: 2 ms more at every reading.
#[derive(Default)]
struct Fixed(AtomicU64);

impl Clock for Fixed {
    fn now(&self) -> Timestamp {
        Timestamp {
            seconds: 1_767_603_600,
            nanos: 0,
        }
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
    fn thread_cpu(&self) -> Option<Duration> {
        Some(Duration::from_millis(self.0.fetch_add(2, Ordering::SeqCst) + 2))
    }
}

struct NoFonts;

impl FontSource for NoFonts {
    fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
        Ok(None)
    }
}

struct NoParts;

impl PartStore for NoParts {
    fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
        Ok(None)
    }
    fn store(&self, _: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
        Ok(())
    }
}

struct Unlimited;

impl CacheBudget for Unlimited {
    fn reserve(&self, _: usize) -> bool {
        true
    }
    fn release(&self, _: usize) {}
    fn used(&self) -> usize {
        0
    }
}

/// Never cancelled.
pub struct Never;

impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// A context with a fixed clock and no fonts.
fn context() -> Context {
    context_cancelled_by(Arc::new(Never))
}

/// [`context`], cancelled by `cancel`.
fn context_cancelled_by(cancel: Arc<dyn Cancel>) -> Context {
    Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Fixed::default()),
        budget: Arc::new(Unlimited),
        cancel,
        limits: ooxml_base::Limits::default(),
        locale: ooxml_base::Locale::default(),
    }
}

/// An empty toy package's bytes.
pub fn package() -> Arc<[u8]> {
    package_with(&[])
}

/// A toy package of about `bytes` bytes: its content types and one stored part of zeros
/// that fills it, made up here and never committed. Its archive is written by hand so a
/// debug build does not checksum hundreds of megabytes: the filler's CRC is left 0, as
/// nothing reads that part.
pub fn package_of_size(bytes: usize) -> Arc<[u8]> {
    let types: &[u8] = b"<Types/>";
    let filler_size = u32::try_from(bytes).unwrap();
    let entries = [
        (
            "[Content_Types].xml",
            ooxml_zip::crc32(types),
            u32::try_from(types.len()).unwrap(),
        ),
        ("filler.bin", 0, filler_size),
    ];
    let mut out = Vec::with_capacity(bytes + 512);
    let mut central = Vec::new();
    for (index, (name, crc, size)) in entries.iter().enumerate() {
        let offset = u32::try_from(out.len()).unwrap();
        let fixed = |out: &mut Vec<u8>| {
            out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 33, 0]);
            for v in [*crc, *size, *size] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
            out.extend_from_slice(&[0, 0]);
        };
        out.extend_from_slice(b"PK\x03\x04");
        fixed(&mut out);
        out.extend_from_slice(name.as_bytes());
        if index == 0 {
            out.extend_from_slice(types);
        } else {
            out.resize(out.len() + bytes, 0);
        }
        central.extend_from_slice(b"PK\x01\x02\x14\x03");
        fixed(&mut central);
        central.extend_from_slice(&[0; 10]);
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let at = u32::try_from(out.len()).unwrap();
    let length = u32::try_from(central.len()).unwrap();
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06\0\0\0\0\x02\0\x02\0");
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out.into()
}

/// A toy package's bytes with `parts` beside its content types.
pub fn package_with(parts: &[(&str, &str)]) -> Arc<[u8]> {
    let mut writer = Writer::new();
    let entry = |name: &str| NewEntry {
        name: name.into(),
        method: Method::Deflated,
        dos_time: 0,
        dos_date: 33,
        external_attr: 0,
        create_system: 3,
    };
    writer.add(&entry("[Content_Types].xml"), b"<Types/>").unwrap();
    for (name, text) in parts {
        writer.add(&entry(name), text.as_bytes()).unwrap();
    }
    writer.finish(b"").unwrap().into()
}

/// A host of the toy format with `settings`, and a session of it with one toy document open
/// (`d1`).
pub fn session_with(settings: HostSettings) -> HostSession {
    let session = empty_session(settings);
    session.open(package(), DocKind::Pptx, "deck.pptx").unwrap();
    session
}

/// A host of the toy format (and of workbooks kept as packages, which keep no state) with
/// `settings`, its session tools the host's, and a session of it with nothing open.
pub fn empty_session(settings: HostSettings) -> HostSession {
    empty_session_of(
        settings,
        SessionConfig {
            store: StoreConfig::default(),
            locale: None,
            fixed_time: None,
        },
    )
}

/// [`empty_session`], the session made with `config`.
pub fn empty_session_of(settings: HostSettings, config: SessionConfig) -> HostSession {
    toy_session_of(ToyFormat::default(), settings, config)
}

/// A session of `toy` (and of workbooks kept as packages) with one toy document open (`d1`).
pub fn session_of_toys(toy: ToyFormat) -> HostSession {
    let config = SessionConfig {
        store: StoreConfig::default(),
        locale: None,
        fixed_time: None,
    };
    let session = toy_session_of(toy, HostSettings::default(), config);
    session.open(package(), DocKind::Pptx, "deck.pptx").unwrap();
    session
}

/// A host of `toy` and of workbooks held as packages, with `settings`.
fn toy_host(toy: Arc<dyn Format>, settings: HostSettings) -> Host {
    HostBuilder::new(settings)
        .format(toy)
        .format(Arc::new(PackageFormat(DocKind::Xlsx)))
        .build()
}

fn toy_session_of(toy: ToyFormat, settings: HostSettings, config: SessionConfig) -> HostSession {
    let host = Arc::new(toy_host(Arc::new(toy), settings));
    host.session(config, context())
}

/// A host of the toy format with `settings`, and a session of it cancelled by `cancel`,
/// one toy document open (`d1`).
pub fn session_cancelled_by(settings: HostSettings, cancel: Arc<dyn Cancel>) -> HostSession {
    let host = Arc::new(toy_host(Arc::new(ToyFormat::default()), settings));
    let config = SessionConfig {
        store: StoreConfig::default(),
        locale: None,
        fixed_time: None,
    };
    let session = host.session(config, context_cancelled_by(cancel));
    session.open(package(), DocKind::Pptx, "deck.pptx").unwrap();
    session
}

/// Workbooks whose sources wait for their port (as a workbook's defined names do until E2): packages with no
/// tools, their tables `t:Sales`, every source in them refused not supported.
pub struct WaitingBooks;

/// A workbook of [`WaitingBooks`].
pub struct WaitingBook(Arc<dyn FormatDoc>);

impl Format for WaitingBooks {
    fn kind(&self) -> DocKind {
        DocKind::Xlsx
    }

    fn source_prefixes(&self) -> Vec<String> {
        vec!["t:".into()]
    }

    fn register(&self, _tools: &mut Registry) {}

    fn open(&self, package: Package, env: &OpenEnv<'_>) -> Result<Arc<dyn FormatDoc>, SessionError> {
        Ok(Arc::new(WaitingBook(PackageFormat(DocKind::Xlsx).open(package, env)?)))
    }

    fn detect(&self, _bytes: &[u8], name: &str) -> bool {
        name.ends_with(".xlsx")
    }

    fn new_document(&self, made: &NewDocument<'_>, _env: &OpenEnv<'_>) -> Result<Vec<u8>, ToolError> {
        Err(ToolError::not_supported(
            "new_document of a workbook",
            made.retry.way_out(),
        ))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl FormatDoc for WaitingBook {
    fn stored(&self) -> &dyn StoredDoc {
        self.0.stored()
    }

    fn source(
        &self,
        _at: &AnyVersion,
        address: &str,
        _: ooxml_session::SourceRead<'_>,
    ) -> Option<Result<ooxml_tools::datasets::Dataset, ToolError>> {
        Some(Err(ToolError::not_supported(
            &format!("{address} from a workbook"),
            WayOut::one(Value::from("open_document")),
        )))
    }

    fn value_sources(&self, _at: &AnyVersion) -> Option<Vec<String>> {
        Some(vec!["t:Sales".into()])
    }

    fn save(&self, at: &AnyVersion, how: ooxml_session::SaveHow) -> Result<ooxml_session::FormatSaved, SessionError> {
        self.0.save(at, how)
    }

    fn run(&self, tool: &dyn Tool, run: &FormatRun<'_>) -> ToolResult {
        self.0.run(tool, run)
    }

    fn finish(&self, made: Box<dyn Any + Send>, run: &FormatRun<'_>) -> Option<Finished> {
        self.0.finish(made, run)
    }

    fn baseline(&self) -> Vec<Problem> {
        Vec::new()
    }

    fn summary(&self, _at: &AnyVersion) -> Option<Map<String, Value>> {
        None
    }

    fn state(&self, _at: &AnyVersion) -> Option<String> {
        None
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A host of the toy format and of [`WaitingBooks`], and a session of it with the toy
/// document `d1` and the workbook `d2` open.
pub fn session_with_a_waiting_workbook() -> HostSession {
    let host = Arc::new(
        HostBuilder::new(HostSettings::default())
            .format(Arc::new(ToyFormat::default()))
            .format(Arc::new(WaitingBooks))
            .build(),
    );
    let session = host.session(
        SessionConfig {
            store: StoreConfig::default(),
            locale: None,
            fixed_time: None,
        },
        context(),
    );
    session.open(package(), DocKind::Pptx, "deck.pptx").unwrap();
    session.open(package(), DocKind::Xlsx, "sales.xlsx").unwrap();
    session
}

/// [`session_with`] the default settings.
pub fn session() -> HostSession {
    session_with(HostSettings::default())
}

/// The toy document `d1` of `session`.
pub fn toy(session: &HostSession) -> Arc<dyn FormatDoc> {
    session.session().format_doc(&ooxml_session::DocId::nth(1)).unwrap()
}

/// `doc` as a toy document.
pub fn as_toy(doc: &dyn FormatDoc) -> &ToyDoc {
    doc.as_any().downcast_ref().unwrap()
}

/// A call's reply as the model reads it.
pub fn call(session: &HostSession, tool: &str, arguments: Value) -> Value {
    call_as(session, tool, arguments, &CallAs::default())
}

/// [`call`] with roles and a context.
pub fn call_as(session: &HostSession, tool: &str, arguments: Value, how: &CallAs) -> Value {
    let result = session.call(tool, arguments, how).unwrap();
    Value::Object(result.to_json())
}
