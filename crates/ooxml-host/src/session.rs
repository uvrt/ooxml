//! Owns: [`Host`], one per toolbox -- its formats, its catalogue of tools ([`Catalogue`]:
//! the formats' tools and the host's own, with their host facts, the formats' hints and
//! withdrawn names), its settings ([`HostSettings`]) and the seam its session tools run
//! through ([`SessionTools`]); and [`HostSession`], one per application session -- the
//! session's documents (`ooxml-session`'s [`Session`], which names them `d1`, `d2`...)
//! and its stores behind one lock ([`Stores`]: blobs, outputs, image budgets, datasets,
//! each document's refs, retry keys and the call log); opening a document from bytes, adding
//! a blob, closing; and the roles and context of a call ([`CallAs`], a view's).
//!
//! Must not: hold the stores' lock while a handler runs or a package is parsed or written;
//! run a call (the pipeline does: [`crate::pipeline`]).

use crate::catalogue::{Catalogue, Entry, Own, Seamed};
use crate::own::{specs, SessionTools};
use crate::records::{CallRecord, RetryKeys};
use ooxml_base::{Context, LocalMoment};
use ooxml_session::blobs::{BlobLimits, BlobStore, LimitError};
use ooxml_session::datasets::{DatasetLimits, DatasetStore};
use ooxml_session::numbers::NumberRules;
use ooxml_session::outputs::{ImageBudgets, OutputStore};
use ooxml_session::{
    DocId, DocKind, FeedAnswer, FeedError, Format, RefTable, RefreshFrom, Registry, Session, SessionConfig,
    SessionError,
};
use ooxml_tools::offered::Offered;
use ooxml_tools::roles::{HostFacts, RoleSet};
use ooxml_tools::{Failure, Limits, ToolError, WayOut};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// What a host's sessions run with, the application's settings.
#[derive(Debug, Clone)]
pub struct HostSettings {
    /// The roles a session holds unless the application narrows them.
    pub roles: RoleSet,
    /// The limits on a call's reply.
    pub limits: Limits,
    /// Whether a call's record keeps its arguments.
    pub log_arguments: bool,
    /// The limits on the inputs a session registers.
    pub blobs: BlobLimits,
    /// The limits on a session's datasets.
    pub datasets: DatasetLimits,
    /// The room for open documents.
    pub documents: crate::documents::DocumentLimits,
    /// Whether a save may add validation problems the document did not open with (the
    /// save gate let through).
    pub allow_new_problems: bool,
    /// The images a session may show, and a round: `None`, no budget.
    pub image_budget: Option<usize>,
    /// The images a round may show.
    pub image_budget_per_round: Option<usize>,
    /// The bytes each document's store of drawn images keeps at most, per document, not one
    /// budget for the host as in 0.1 (`Limits.image_cache_bytes`), given to the sessions in
    /// their context's limits; `None`: the context's own.
    pub image_cache_bytes: Option<u64>,
    /// The bytes of decoded pictures the host's deck raster keeps across slides and renders
    /// (`Limits.picture_cache_bytes`, [`ooxml_slides_render::PICTURE_CACHE_BYTES`] by default): one
    /// cache for the host, every session's decks together, dropped with the host.
    pub picture_cache_bytes: usize,
    /// The bytes each open deck keeps of its versions read as decks (`Limits.version_cache_bytes`),
    /// given to the sessions in their context's limits; `None`: the context's own
    /// (`ooxml_base::VERSION_CACHE_BYTES` where it sets none).
    pub version_cache_bytes: Option<u64>,
    /// The ops a `batch` may hold (`Limits.max_batch_ops`).
    pub max_batch_ops: usize,
    /// How long a `batch` may run its ops (`Limits.batch_timeout`): the ops it has not
    /// started by then are not run.
    pub batch_timeout: std::time::Duration,
    /// How long laying a document out may take in a call, from its start (ooxml-edit's
    /// `Limits.layout_timeout`); `None`: as long as the call.
    pub layout_timeout: Option<Duration>,
    /// A `read_batch`'s reply budget, characters (`Limits.max_read_batch_chars`).
    pub read_batch_chars: usize,
    /// The cells one `read_cells` reads at most (`Limits.max_read_cells`); `None`: no cap
    /// (round 69: `read_rows` is the bounded read).
    pub read_cells: Option<usize>,
    /// The rules of a session's checks of numbers, unless the application sets its own
    /// ([`HostSession::set_number_rules`]).
    pub numbers: NumberRules,
    /// The application's own tools, which its facade runs outside the host (design phase 3,
    /// decision D1): an op of a `batch` or a `read_batch` naming one is refused with the way
    /// out "call it alone" ([`HostSettings::own_tool_refused`]).
    pub own_tools: Vec<String>,
    /// The application's asset catalogue (`docx_format(assets=...)`): the formats' search
    /// tools are served, and their placing tools take an asset, only with one.
    pub assets: Option<Arc<dyn ooxml_session::assets::AssetCatalogue>>,
    /// The data tools' settings (`ooxml-tools-data`): its data directory, limits and user
    /// locale. `None`: the data tools are not offered, and a call of one is refused naming
    /// the setting (`data_dir`).
    pub data: Option<ooxml_tools_data::DataSettings>,
    /// The bytes of one field of a data export (`Limits.max_field_bytes`): the data tools'
    /// sessions read with it, in place of their settings' own (round 65, L1).
    pub max_field_bytes: u64,
    /// Whether a deck opens with a redline ([`ooxml_session::HIDDEN_SLIDES`]: its changed
    /// slides' hidden copies written as it is saved) unless the open says otherwise
    /// ([`crate::Opening::redline`]); off by default.
    pub redline: bool,
}

impl Default for HostSettings {
    fn default() -> Self {
        HostSettings {
            roles: RoleSet::all(),
            limits: Limits::DEFAULT,
            log_arguments: false,
            blobs: BlobLimits::default(),
            datasets: DatasetLimits::default(),
            documents: crate::documents::DocumentLimits::default(),
            allow_new_problems: false,
            image_budget: Some(40),
            image_budget_per_round: None,
            image_cache_bytes: None,
            version_cache_bytes: None,
            picture_cache_bytes: ooxml_slides_render::PICTURE_CACHE_BYTES,
            max_batch_ops: 200,
            batch_timeout: std::time::Duration::from_secs(120),
            layout_timeout: Some(Duration::from_secs(30)),
            read_batch_chars: ooxml_session::MAX_READ_BATCH_CHARS,
            read_cells: None,
            numbers: NumberRules::default(),
            own_tools: Vec::new(),
            assets: None,
            data: None,
            max_field_bytes: ooxml_data::Limits::default().max_field_bytes,
            redline: false,
        }
    }
}

/// One host: its formats, its tools and its settings.
pub struct Host {
    pub(crate) formats: Vec<Arc<dyn Format>>,
    pub(crate) catalogue: Catalogue,
    pub(crate) settings: HostSettings,
    pub(crate) own: Arc<dyn SessionTools>,
    /// The decoded column chunks every session's data exports share (with data settings).
    pub(crate) chunks: Option<Arc<ooxml_data::ChunkCache>>,
    /// The owners its batches of several documents hold their transactions as, one per batch.
    owners: AtomicU64,
}

/// Where the owners a host mints begin: above those the Python host's batches hold their
/// transactions as (one per thread, counted from 1: `ooxml-session`'s step groups, until
/// Phase 3 E2 deletes them), so the two never meet in one store.
const OWNERS_FROM: u64 = 1 << 63;

impl Host {
    /// A host of `formats`' documents and tools, with `settings`, its session tools run by
    /// `own`: [`crate::HostBuilder::build`]'s last step.
    #[must_use]
    pub(crate) fn new(formats: Vec<Arc<dyn Format>>, settings: HostSettings, own: Arc<dyn SessionTools>) -> Host {
        let catalogue = catalogue_of(&formats, settings.assets.is_some(), settings.data.is_some());
        let chunks = settings
            .data
            .as_ref()
            .map(|data| Arc::new(ooxml_data::ChunkCache::new(data.limits.cache_bytes)));
        Host {
            formats,
            catalogue,
            settings,
            own,
            chunks,
            owners: AtomicU64::new(OWNERS_FROM),
        }
    }

    /// A batch's owner, never given before (design phase 3, section 4: minted per batch call).
    pub(crate) fn owner(&self) -> ooxml_store::TxnOwner {
        ooxml_store::TxnOwner::new(self.owners.fetch_add(1, Ordering::Relaxed))
    }

    /// Its tools.
    #[must_use]
    pub fn catalogue(&self) -> &Catalogue {
        &self.catalogue
    }

    /// Its settings.
    #[must_use]
    pub fn settings(&self) -> &HostSettings {
        &self.settings
    }

    /// A new session with `context`'s ports and `config`, its limits bounding the
    /// packages opened, the images stored and the decks read as the host's settings say
    /// ([`HostSettings::blobs`], [`HostSettings::image_cache_bytes`],
    /// [`HostSettings::version_cache_bytes`]).
    #[must_use]
    pub fn session(self: &Arc<Self>, config: SessionConfig, mut context: Context) -> HostSession {
        if let Some(bytes) = self.settings.image_cache_bytes {
            context.limits.image_cache_bytes = Some(bytes);
        }
        if let Some(bytes) = self.settings.version_cache_bytes {
            context.limits.version_cache_bytes = Some(bytes);
        }
        context.limits.zip = self.settings.blobs.zip();
        let registry = Registry::of(&self.formats);
        let session = Session::with_registry(config, context, self.formats.clone(), registry);
        let settings = &self.settings;
        HostSession {
            host: Arc::clone(self),
            roles: Mutex::new(settings.roles),
            numbers: Mutex::new(settings.numbers.clone()),
            session,
            stores: Mutex::new(Stores::new(settings)),
            data: crate::data::SessionData::default(),
            sent: None,
        }
    }
}

/// The catalogue of `formats`: the formats' tools in their order, with their host facts,
/// and the host's own around them in today's order (`new_document` first; the session
/// tools, `undo` and `read_batch` after); with the application's asset catalogue
/// (`assets`), each format's search of it after the formats' tools; with a data directory
/// (`data`), the data tools before `read_batch`.
fn catalogue_of(formats: &[Arc<dyn Format>], assets: bool, data: bool) -> Catalogue {
    let registry = Registry::of(formats);
    let facts: BTreeMap<String, HostFacts> = formats.iter().flat_map(|f| f.host_facts()).collect();
    let fact = |name: &str| facts.get(name).cloned().unwrap_or_default();
    let mut own = specs();
    let mut entries: Vec<Entry> = Vec::new();
    let mut push_own = |which: Own, entries: &mut Vec<Entry>| {
        if let Some(at) = own.iter().position(|(o, _)| *o == which) {
            let (_, spec) = own.remove(at);
            let name = spec.name.clone();
            entries.push(Entry::new(spec, fact(&name), Some(which)));
        }
    };
    push_own(Own::Seam(Seamed::NewDocument), &mut entries);
    for name in registry.names() {
        if matches!(name.as_str(), "undo" | "read_batch") {
            continue;
        }
        let Some(tool) = registry.named(&name) else { continue };
        let mut entry = Entry::new(tool.spec().clone(), fact(&name), None);
        entry.kinds = formats
            .iter()
            .map(|f| f.kind())
            .filter(|kind| registry.get(&name, *kind).is_some())
            .collect();
        entries.push(entry);
    }
    for search in formats.iter().filter(|_| assets).filter_map(|f| f.asset_search()) {
        entries.push(Entry::new(
            search.spec(),
            fact(search.name),
            Some(Own::Seam(Seamed::FindAsset)),
        ));
    }
    for which in [Own::Seam(Seamed::OpenDocument), Own::Seam(Seamed::CloseDocument)] {
        push_own(which, &mut entries);
    }
    entries.push(Entry::new(registry.undo_spec().clone(), fact("undo"), Some(Own::Undo)));
    for which in [Own::Batch, Own::Seam(Seamed::ReadBlob)] {
        push_own(which, &mut entries);
    }
    if data {
        for spec in ooxml_tools_data::DataSession::specs() {
            let name = spec.name.clone();
            entries.push(Entry::new(spec, fact(&name), Some(Own::Data)));
        }
    }
    entries.push(Entry::new(
        registry.batch_spec().clone(),
        fact("read_batch"),
        Some(Own::ReadBatch),
    ));
    let withdrawn = formats.iter().flat_map(|f| f.withdrawn()).collect();
    let hints = formats.iter().flat_map(|f| f.tool_hints()).collect();
    Catalogue::new(entries, withdrawn, hints)
}

/// A session's stores, behind its one lock.
pub struct Stores {
    /// The inputs the application registered.
    pub blobs: BlobStore,
    /// The files tools produced for the application.
    pub outputs: OutputStore,
    /// The images the session and the round may still show.
    pub images: ImageBudgets,
    /// The datasets.
    pub datasets: DatasetStore,
    /// Each document's refs, by its id; kept after it closes.
    pub refs: BTreeMap<String, RefTable>,
    /// What the session keeps of each open document beside its versions, by its id.
    pub docs: BTreeMap<String, crate::documents::Held>,
    /// The retry keys.
    pub keys: RetryKeys,
    /// Every call's record, in order.
    pub log: Vec<CallRecord>,
    /// The index of values its checks of numbers compare with, kept while nothing it was
    /// built from changes.
    pub numbers: Option<crate::KeptIndex>,
}

impl Stores {
    /// Empty stores, bounded as `settings` say.
    fn new(settings: &HostSettings) -> Stores {
        Stores {
            blobs: BlobStore::new(settings.blobs),
            outputs: OutputStore::new(None),
            images: ImageBudgets::new(settings.image_budget, settings.image_budget_per_round),
            datasets: DatasetStore::new(settings.datasets),
            refs: BTreeMap::new(),
            docs: BTreeMap::new(),
            keys: RetryKeys::default(),
            log: Vec::new(),
            numbers: None,
        }
    }
}

/// The roles and context a call runs with: a view's, or a dispatch's own.
#[derive(Debug, Clone, Default)]
pub struct CallAs {
    /// The roles, where the call narrows its session's.
    pub roles: Option<RoleSet>,
    /// The caller's context, its keys in the order given.
    pub context: Option<Map<String, Value>>,
    /// The moment the application dates the call's writes by (a revision's, a comment's, a
    /// new document's creation: `2026-11-20T09:30:15Z`), its own clock's as it read it for
    /// the call; `None`: the session's clock.
    pub date: Option<String>,
    /// The moment of the call in the application's time zone, from the same reading of its
    /// clock ([`CallContext::now`]).
    pub now: Option<LocalMoment>,
}

/// One application session of a host.
pub struct HostSession {
    pub(crate) host: Arc<Host>,
    roles: Mutex<RoleSet>,
    pub(crate) numbers: Mutex<NumberRules>,
    pub(crate) session: Session,
    stores: Mutex<Stores>,
    /// The session's data exports, made on first use.
    pub(crate) data: crate::data::SessionData,
    /// The tools the application sends the session's model, where it said
    /// ([`HostSession::with_tools`]); `None`: every tool of the catalogue.
    sent: Option<BTreeSet<String>>,
}

impl HostSession {
    /// The application's asset catalogue as the session's tools read it: its assets checked
    /// against the session's limits and kept once per content beside its blobs; `None`:
    /// the application configured none.
    #[must_use]
    pub fn assets(&self) -> Option<Arc<dyn ooxml_tools::assets::Assets>> {
        let catalogue = Arc::clone(self.host.settings.assets.as_ref()?);
        let assets = ooxml_session::assets::SessionAssets {
            catalogue,
            limits: self.host.settings.blobs,
            kept: self.stores().blobs.kept().clone(),
        };
        Some(Arc::new(assets))
    }

    /// The host.
    #[must_use]
    pub fn host(&self) -> &Host {
        &self.host
    }

    /// The documents' session.
    #[must_use]
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The tools the application sends the session's model (ooxml-edit's
    /// `Toolbox.session(tools=...)`, as `system_prompt(tools=...)` reads them), so that a
    /// refusal names no other tool as its way out ([`HostSession::offered`]); names the
    /// catalogue lacks (the application's own tools) are kept, and say nothing. `None` (the
    /// default): every tool of the catalogue.
    #[must_use]
    pub fn with_tools(mut self, tools: Option<Vec<String>>) -> HostSession {
        self.sent = tools.map(|t| t.into_iter().collect());
        self
    }

    /// The tools a call holding `roles` may call: the catalogue's tools of those roles, of
    /// the tools the application sends where it said ([`HostSession::with_tools`]).
    #[must_use]
    pub fn offered(&self, roles: RoleSet) -> Offered {
        Offered::new(
            self.host
                .catalogue
                .entries()
                .iter()
                .filter(|e| e.roles().and(roles).is_some())
                .map(Entry::name)
                .filter(|name| self.sent.as_ref().is_none_or(|sent| sent.contains(*name))),
        )
    }

    /// The roles its calls hold unless narrowed.
    #[must_use]
    pub fn roles(&self) -> RoleSet {
        *self.roles.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The application sets the roles its calls hold from now on (ooxml-edit's
    /// `session.roles = ...`).
    pub fn set_roles(&self, roles: RoleSet) {
        *self.roles.lock().unwrap_or_else(PoisonError::into_inner) = roles;
    }

    /// The stores, held for as long as the guard lives: never across a handler.
    pub fn stores(&self) -> MutexGuard<'_, Stores> {
        self.stores.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Open a package of `kind` from its bytes, as `name`: its id (`d1`), its refs empty
    /// ([`HostSession::open_with`] as the application opens one of a kind it names).
    ///
    /// # Errors
    /// As [`HostSession::open_with`].
    pub fn open(&self, bytes: Arc<[u8]>, kind: DocKind, name: &str) -> Result<DocId, crate::OpenRefused> {
        let how = crate::Opening {
            kind: Some(kind),
            ..crate::Opening::default()
        };
        self.open_with(bytes, name, &how)
    }

    /// What changed in the document `doc` after `since` (the changes feed, phase 3
    /// changes-feed design section 2: `since` a token an answer gave, `<session nonce>-<seq>`;
    /// `None`: everything), with its pages where `pages` (`false` never lays out): the
    /// changes in their wire shape, the pictures new since `since` beside them.
    ///
    /// # Errors
    /// A failure naming the document where none `doc` is open; `not_supported` naming the
    /// format where it keeps no feed (xlsx); the format's refusal (a
    /// version it does not lay out yet) or failure (`timeout` past the limit on laying out).
    pub fn changes(&self, doc: &str, since: Option<&str>, pages: bool) -> Result<FeedAnswer, ToolError> {
        let id = DocId::parse(doc)
            .ok_or_else(|| ToolError::failure(Failure::Internal, format!("no open document {doc}")).at("doc"))?;
        let context = self.application_context();
        self.session
            .feed(&id, since, pages, &context)
            .map_err(|error| match error {
                FeedError::Session(error) => error.to_tool_error().at("doc"),
                FeedError::NoFeed(kind) => ToolError::not_supported(
                    &format!("the changes feed of a {kind} document"),
                    WayOut::names(["docx", "pptx"]).unwrap_or_else(|| WayOut::one(Value::from("docx"))),
                )
                .at("doc"),
                FeedError::Format(error) => error,
            })
    }

    /// Take in another editor's version of the open document `doc` (co-authoring refresh,
    /// phase 3 CF2): `file`, their file, made from the version `from` names -- a token of
    /// this session's changes feed (`<session nonce>-<seq>`), the bytes of the file their
    /// save was made from, or both (a token this session holds wins) -- committed as one step
    /// by `editor`, so the changes feed shows it as an ordinary version. This session's steps
    /// since that version that touched what it changed are taken back first; the answer
    /// names each, with who made it, so the host tells those callers. It is kept in the
    /// session's log as a call of `refresh`.
    ///
    /// The answer: `{version, token, changed, parts, blocks, base, history_from?,
    /// renumbered: [{was, now}], handed_back: [{step, caller, tool, context, blocks, undo}]}` --
    /// `token` the base of the next refresh, `step` and `undo` state numbers; `base` how the version their save was
    /// made from was found (`token`, `saved`: a file this session saved, `kept`: what a
    /// version it keeps holds, `foreign`: a version it never had, merged three ways), and for
    /// `foreign`, `history_from`, the version (the store's seq) whose later steps were weighed:
    /// none older could be handed back. `renumbered` lists each address of a deck given before
    /// that names their shape, slide or layout now, or nothing, with the address of what it was
    /// given for (`now`; null: gone); one of a slide or a layout stands for every address on
    /// it. A changing call by such an address is refused, naming both; this document's refs
    /// follow.
    ///
    /// # Errors
    /// A failure naming the document where none `doc` is open; `invalid_arguments` where
    /// `from` names nothing; `not_found` for a token this session does not hold (another
    /// session's, past the head, or no longer kept) with no bytes beside it; both naming the
    /// two ways to name the base; `not_supported` naming the formats that take other
    /// editors' versions (xlsx takes none); `limit` for a file past the host's limits on a
    /// package; a file that is not one.
    pub fn refresh(
        &self,
        doc: &str,
        from: &RefreshFrom<'_>,
        file: Arc<[u8]>,
        editor: &str,
    ) -> Result<Value, ToolError> {
        let id = DocId::parse(doc)
            .ok_or_else(|| ToolError::failure(Failure::Internal, format!("no open document {doc}")).at("doc"))?;
        let start = std::time::Instant::now();
        let context = self.application_context();
        let within = self.within_limits(&file, "their file").and_then(|()| match &from.data {
            Some(base) => self.within_limits(base, "base_data"),
            None => Ok(()),
        });
        let refreshed = match within {
            Ok(()) => self.session.refresh(&id, from, file, editor, &context),
            Err(error) => Err(SessionError::Refused(error.to_tool_error())),
        };
        let (ok, code, summary, version) = match &refreshed {
            Ok(r) => (
                true,
                None,
                format!(
                    "{editor}'s version came in: {} block(s) changed, {} step(s) handed back",
                    r.blocks.len(),
                    r.handed_back.len()
                ),
                Some(r.number),
            ),
            Err(error) => {
                let error = error.to_tool_error();
                (
                    false,
                    Some(error.code().as_str().to_owned()),
                    error.message().to_owned(),
                    None,
                )
            }
        };
        // (the bytes of their base by size: the log keeps no file)
        let mut arguments = serde_json::json!({"doc": doc, "editor": editor});
        if let Value::Object(given) = &mut arguments {
            if let Some(token) = from.token {
                given.insert("base".into(), Value::from(token));
            }
            if let Some(data) = &from.data {
                given.insert("base_data".into(), Value::from(data.len()));
            }
        }
        self.stores().log.push(CallRecord {
            tool: ooxml_session::REFRESH.to_owned(),
            docs: vec![doc.to_owned()],
            digest: crate::records::digest(&arguments),
            shape: crate::records::shape(&arguments),
            ok,
            code,
            summary,
            duration: start.elapsed(),
            version,
            arguments: None,
            roles: None,
            context: None,
            panic: None,
        });
        let refreshed = refreshed.map_err(|error| error.to_tool_error().at("doc"))?;
        if let Some(table) = self.stores().refs.get_mut(doc).filter(|_| refreshed.changed) {
            let moved = |(was, now): &(String, Option<String>)| Some((was.clone(), now.clone()?));
            table.renumbered(
                refreshed.renumbered.iter().filter_map(moved).collect(),
                refreshed.number,
            );
        }
        Ok(refresh_answer(&refreshed))
    }

    /// Register an input and return its handle (`b1`).
    ///
    /// # Errors
    /// A limit broken, or bytes that are not what they claim.
    pub fn add_blob(&self, bytes: Arc<[u8]>, name: &str, mime: Option<&str>) -> Result<String, LimitError> {
        self.stores().blobs.add(bytes, name, mime)
    }

    /// Close `doc`: its datasets stay, frozen as stale or current as they are now (their
    /// addresses returned); its refs are kept, its retry keys forgotten.
    ///
    /// # Errors
    /// The session's ([`SessionError::NotOpen`]).
    pub fn close(&self, doc: &DocId) -> Result<Vec<String>, SessionError> {
        let head = self.session.snapshot(doc)?.number();
        self.session.close(doc)?;
        let mut stores = self.stores();
        stores.docs.remove(&doc.to_string());
        stores.keys.forget(&doc.to_string());
        Ok(stores.datasets.document_closed(&doc.to_string(), Some(head)))
    }

    /// End the session (round 70, A1): every document closed, and what its stores and data
    /// exports keep let go -- blobs, outputs, datasets, refs, retry keys, the call log, the
    /// numbers index --, so what it held goes now, not when the last reference to it does.
    /// The host and its other sessions are untouched; a call after it finds no document.
    pub fn shutdown(&self) {
        for doc in self.session.documents() {
            // (one closed by a call in flight meanwhile is closed already)
            let _ = self.session.close(&doc);
        }
        let emptied = std::mem::replace(&mut *self.stores(), Stores::new(&self.host.settings));
        drop(emptied);
        self.data.shut();
    }

    /// Start a round: the round's image budget starts again.
    pub fn new_round(&self) {
        self.stores().images.new_round();
    }

    /// Every call's record so far.
    #[must_use]
    pub fn log(&self) -> Vec<CallRecord> {
        self.stores().log.clone()
    }

    /// The roles `asked` narrows the session's to.
    ///
    /// # Errors
    /// The application's mistake: roles the session does not hold.
    pub fn narrowed(&self, asked: Option<RoleSet>) -> Result<RoleSet, String> {
        match asked {
            None => Ok(self.roles()),
            Some(asked) if self.roles().covers(asked) => Ok(asked),
            Some(asked) => Err(format!(
                "roles {} are not all this session's ({})",
                asked.listed(),
                self.roles().listed()
            )),
        }
    }
}

/// [`HostSession::refresh`]'s answer of what their version did.
fn refresh_answer(refreshed: &ooxml_session::Refreshed) -> Value {
    let renumbered: Vec<Value> = refreshed
        .renumbered
        .iter()
        .map(|(was, now)| serde_json::json!({"was": was, "now": now}))
        .collect();
    let handed_back: Vec<Value> = refreshed
        .handed_back
        .iter()
        .map(|h| {
            serde_json::json!({
                "step": h.step,
                "caller": h.caller,
                "tool": h.tool,
                "context": h.context,
                "blocks": h.blocks,
                "undo": h.undo,
            })
        })
        .collect();
    let mut answer = serde_json::json!({
        "version": refreshed.version,
        "token": refreshed.token,
        "changed": refreshed.changed,
        "parts": refreshed.parts,
        "blocks": refreshed.blocks,
        "base": refreshed.base.as_str(),
        "renumbered": renumbered,
        "handed_back": handed_back,
    });
    if let (Some(from), Value::Object(answer)) = (refreshed.history_from, &mut answer) {
        answer.insert("history_from".into(), Value::from(from));
    }
    answer
}
