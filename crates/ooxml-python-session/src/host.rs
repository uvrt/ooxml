//! Owns: the Rust host for Python (`ooxml_core.Host`, one per toolbox, and
//! `ooxml_core.HostSession`, one per application session: design phase 3, decision D7) --
//! its Python signatures; the application's settings read as values (ooxml-edit's `Limits`
//! by field name, the roles, the rules of `check`'s numbers, docx-agent's format settings);
//! every call made with the interpreter lock let go; and its answers handed back as JSON
//! text and bytes.
//!
//! Must not: call back into Python (the clock's date of a call, the blobs, the sources'
//! values all come in as values), hold a Python object, or do a host's work itself.

use crate::adapters::{context, SessionStop};
use crate::errors::to_py;
use crate::layout::PyWordPages;
use crate::locale::{data_locale_of, locale_of};
use crate::pages::PyPageSetup;
use crate::rows::PyRowsStream;
use crate::version::PyVersion;
use ooxml_base::context::Timestamp;
use ooxml_base::LocalMoment;
use ooxml_fonts::{BundleError, FontBundle, OfficeTables};
use ooxml_host::{CallAs, DeckFontCache, DeckFontDirs, Host, HostBuilder, HostSession, HostSettings, Opening};
use ooxml_session::blobs::LimitError;
use ooxml_session::numbers::NumberRules;
use ooxml_session::{DocId, DocKind, SessionConfig};
use ooxml_session_sheets::SheetsFormat;
use ooxml_session_slides::SlidesFormat;
use ooxml_session_word::prelude::*;
use ooxml_session_word::WordFormat;
use ooxml_store::StoreConfig;
use ooxml_tools::compact;
use ooxml_tools::roles::RoleSet;
use ooxml_tools::rows::RowsForm;
use ooxml_word_pages::DiskFonts;
use pyo3::exceptions::{PyKeyError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyList};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pyo3::create_exception!(
    ooxml_core,
    OpenRefused,
    PyValueError,
    "A document the host did not open: `args` is `(message, why)`, `why` one of `argument` \
(an id that is no id or is in use, a kind no format opens), `limit` (a package's or the \
session's room broken), `unreadable` (bytes no format reads) and `state` (the state given \
beside the bytes refused). A `limit` with its numbers is `(message, \"limit\", details)`, \
`details` the JSON text of `{limit, given, setting}`; `refused` is `(message, \"refused\", \
error)`, the format's refusal as a tool error's JSON."
);

/// A limit broken, as Python raises it: a `ValueError` whose `args` are `(message,
/// details)`, `details` the JSON text of its numbers (`{limit, given, setting}`, `{}` for
/// bytes that are not what they claim).
fn limit_error(error: &LimitError) -> PyErr {
    PyValueError::new_err((error.message.clone(), compact(&Value::Object(error.details()))))
}

fn refused(error: &ooxml_host::OpenRefused) -> PyErr {
    let why = match error {
        ooxml_host::OpenRefused::Argument(_) => "argument",
        ooxml_host::OpenRefused::Limit(limit) if limit.bound.is_some() => {
            let details = compact(&Value::Object(limit.details()));
            return OpenRefused::new_err((error.to_string(), "limit", details));
        }
        ooxml_host::OpenRefused::Limit(_) => "limit",
        ooxml_host::OpenRefused::Unreadable(_) => "unreadable",
        ooxml_host::OpenRefused::State(_) => "state",
        ooxml_host::OpenRefused::Tool(refusal) => {
            // (the format's refusal whole, as a tool's error: an open not supported yet)
            let json = compact(&refusal.to_json());
            return OpenRefused::new_err((error.to_string(), "refused", json));
        }
    };
    OpenRefused::new_err((error.to_string(), why))
}

fn json_of(text: &str, what: &str) -> PyResult<Value> {
    serde_json::from_str(text).map_err(|e| PyValueError::new_err(format!("{what}: {e}")))
}

fn object_of(text: Option<&str>, what: &str) -> PyResult<Map<String, Value>> {
    match text.map(|t| json_of(t, what)).transpose()? {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(map)) => Ok(map),
        Some(_) => Err(PyValueError::new_err(format!("{what}: a JSON object"))),
    }
}

/// The deck format with the application's minimum text size (`deck_min_text_size`, JSON
/// text) and minimum contrast (`contrast`: any text's and large text's), its text measured with `office`; its assets and fonts are set by
/// [`HostBuilder::build`].
fn deck_format(
    min_text_size: Option<&str>,
    contrast: (Option<f64>, Option<f64>),
    office: &Arc<OfficeTables>,
) -> PyResult<SlidesFormat> {
    let min_text_size = match min_text_size {
        Some(text) => {
            ooxml_tools_slides::text_minimums(&json_of(text, "deck_min_text_size")?).map_err(PyValueError::new_err)?
        }
        None => ooxml_tools_slides::TextMinimums::new(),
    };
    let (text, large) = (Value::from(contrast.0), Value::from(contrast.1));
    let min_contrast = ooxml_tools_slides::MinContrast::given(&text, &large).map_err(PyValueError::new_err)?;
    Ok(SlidesFormat {
        min_text_size,
        min_contrast,
        ..SlidesFormat::new(Arc::clone(office))
    })
}

/// The folder of the ooxml-fonts distribution's files (ooxml-core's dependency), found when
/// the module is imported ([`find_font_bundle`]); `None` until then, or where it is not
/// installed as files.
static FONT_BUNDLE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// The ooxml-fonts distribution's files folder, as `importlib.resources` finds it (`None`: not
/// installed, or not as files a rasteriser can open by name, as in a zipped install): what the
/// module keeps as [`font_bundle`] and names `FONT_BUNDLE`. Called once, at import.
pub(crate) fn find_font_bundle(py: Python<'_>) -> Option<PathBuf> {
    let found = (|| -> PyResult<PathBuf> {
        let files = py
            .import("importlib.resources")?
            .call_method1("files", ("ooxml_fonts",))?;
        let folder = files.call_method1("joinpath", ("files",))?;
        py.import("os")?.call_method1("fspath", (folder,))?.extract()
    })();
    let bundle = found.ok().filter(|path| path.is_dir());
    FONT_BUNDLE.get_or_init(|| bundle).clone()
}

/// The font bundle ([`find_font_bundle`]'s folder), opened: every file the one this build is
/// pinned to, checked once per process. What every host draws decks with after the
/// application's folders.
///
/// # Errors
/// `ValueError` saying the bundle is missing or differs, and the ooxml-fonts to install.
fn font_bundle(py: Python<'_>) -> PyResult<FontBundle> {
    static OPENED: OnceLock<Result<FontBundle, BundleError>> = OnceLock::new();
    let folder = FONT_BUNDLE.get().cloned().flatten();
    let opened = py.detach(|| {
        OPENED.get_or_init(|| match folder {
            Some(folder) => FontBundle::open(&DiskFonts, &folder.to_string_lossy()),
            None => Err(BundleError::missing(None)),
        })
    });
    opened.clone().map_err(|e| PyValueError::new_err(e.to_string()))
}

/// The Office tables of the font bundle ([`font_bundle`]), made once per process: what every
/// host and every [`crate::fonts::PyWordFonts`] measures with after a document's own faces
/// and the application's folders.
///
/// # Errors
/// As [`font_bundle`].
pub(crate) fn office_tables(py: Python<'_>) -> PyResult<Arc<OfficeTables>> {
    static MADE: OnceLock<Arc<OfficeTables>> = OnceLock::new();
    if let Some(made) = MADE.get() {
        return Ok(Arc::clone(made));
    }
    let bundle = font_bundle(py)?;
    Ok(Arc::clone(MADE.get_or_init(|| {
        Arc::new(OfficeTables::new(bundle, Arc::new(DiskFonts)))
    })))
}

/// The module's deck font registry: every host of the process (one per toolbox and set of
/// session font folders) asks it, so hosts with the same folders share one reading of them
/// while any of them lives. It holds weak references only -- the rule for a process-wide
/// static (round 70, A1): counters or weak references, never the bytes a cache keeps --, so
/// the fonts go with the last host drawing with them, and each host's picture caches with it.
fn deck_font_cache() -> &'static Arc<DeckFontCache> {
    static CACHE: OnceLock<Arc<DeckFontCache>> = OnceLock::new();
    CACHE.get_or_init(|| Arc::new(DeckFontCache::new()))
}

/// What a host's decks draw and measure with: the application's folders `own` before the bundle.
fn deck_dirs(py: Python<'_>, own: Option<Vec<PathBuf>>) -> PyResult<DeckFontDirs> {
    Ok(DeckFontDirs {
        own: own.unwrap_or_default(),
        bundle: font_bundle(py)?,
    })
}

/// Say what there is to say of the application's folders of `dirs` ([`crate::fonts::tell`]), where
/// a host holds them.
fn tell_deck_fonts(py: Python<'_>, dirs: &DeckFontDirs) -> PyResult<()> {
    let held = deck_font_cache().held(dirs);
    held.map_or(Ok(()), |folders| crate::fonts::tell(py, &folders))
}

/// The bytes the process's caches hold now, by kind of cache (`ooxml_base::held`): a deck's
/// pictures (as read, prepared and halved), its backdrops, its pictures' passes, the fonts
/// decks draw with, decks' embedded faces kept, and what sessions' documents keep against
/// their budgets (`session_caches`, `session_memos`), workbooks' whole-sheet facts
/// (`sheet_facts`), the index and marks of sheets held as their rows (`sheet_rows`), and the
/// values calculated for their formulas (`calculated_values`, which `session_caches` counts
/// too: they are taken from the session's budget).
/// Counts of what is alive, not of the process's memory: what the allocator keeps after a
/// cache lets go is not counted.
#[pyfunction]
pub(crate) fn memory_held(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    let held = PyDict::new(py);
    for (name, bytes) in ooxml_base::held::held() {
        held.set_item(name, bytes)?;
    }
    Ok(held)
}

/// The kinds named by `names` (`kinds`, `asset_kinds`): a name no format holds names none.
fn kinds_of(names: &[String]) -> Vec<DocKind> {
    [DocKind::Docx, DocKind::Pptx, DocKind::Xlsx]
        .into_iter()
        .filter(|kind| names.iter().any(|n| n == kind.as_str()))
        .collect()
}

/// The workbook format with the application's settings of it (`workbook`, JSON text:
/// `format(grouping=..., local_dates=..., tables=...)`'s), checked for their form; its column
/// widths measured with `office`.
fn workbook_format(settings: Option<&str>, office: &Arc<OfficeTables>) -> PyResult<SheetsFormat> {
    let config = match settings {
        Some(text) => {
            ooxml_tools_sheets::config::format_config(&json_of(text, "workbook")?).map_err(|e| config_error(&e))?
        }
        None => ooxml_tools_sheets::config::FormatConfig::default(),
    };
    Ok(SheetsFormat {
        config,
        office: Arc::clone(office),
    })
}

/// A workbook configuration refused, as Python raises it: a `ValueError` whose arguments are
/// the message, the code, the path and the valid options.
pub(crate) fn config_error(error: &ooxml_tools_sheets::config::ConfigError) -> PyErr {
    PyValueError::new_err((
        error.message.clone(),
        error.code.clone(),
        error.path.clone(),
        error.valid_options.clone(),
    ))
}

/// The data tools' settings from `{"dir": <folder>}`: the cache directory, the defaults else.
fn data_settings(value: &Value) -> PyResult<ooxml_tools_data::DataSettings> {
    let given = value
        .as_object()
        .ok_or_else(|| PyValueError::new_err("settings.data: a JSON object"))?;
    let mut dir = None;
    for (key, value) in given {
        match key.as_str() {
            "dir" => {
                dir = Some(
                    value
                        .as_str()
                        .ok_or_else(|| PyValueError::new_err("settings.data.dir: a folder's path"))?,
                );
            }
            other => return Err(PyValueError::new_err(format!("settings.data has no {other:?}"))),
        }
    }
    let dir = dir.ok_or_else(|| PyValueError::new_err("settings.data: no dir"))?;
    Ok(ooxml_tools_data::DataSettings::new(dir))
}

fn roles_of(names: Vec<String>) -> PyResult<RoleSet> {
    RoleSet::parse(names.iter().map(String::as_str)).map_err(PyValueError::new_err)
}

/// One host: Word's, the deck and the workbook format (with the application's settings of
/// each), the host's tools, and the application's settings, which every session it makes runs
/// with.
#[pyclass(frozen, name = "Host", module = "ooxml_core")]
pub struct PyHost {
    inner: Arc<Host>,
}

#[pymethods]
impl PyHost {
    /// A host with `settings` -- JSON text: `limits` (ooxml-edit's `Limits`, by field name;
    /// the fields only the Python host reads are left to it), `roles` (a list of role
    /// names), `log_arguments`, `allow_new_problems`, `numbers` (the rules of `check`'s
    /// numbers), `own_tools` (the application's own tools, which its facade runs: refused
    /// inside a batch), `data` (`{"dir": <folder>}`: the data tools' cache directory; none,
    /// no data tools), `redline` (`hidden-slides` or `off`: how a deck opens unless its open
    /// says) -- laying its Word documents out with `pages` (a `PageSetup`), docx-agent's
    /// `min_text_size` (JSON text: points, or points by kind) and `typography`, and the
    /// application's asset catalogue `assets` (`(folder, index)`: a folder and its index
    /// file, `None` for `index.json` or `index.csv` in it), read once here, offered by the
    /// formats of `asset_kinds` (`None`: every format); pptx-agent's `min_text_size` for decks
    /// (`deck_min_text_size`, JSON text: points, or points by kind of deck text), its
    /// `min_contrast` and `min_contrast_large` (`deck_min_contrast`: the two ratios) and the
    /// application's font folders, which a deck's text is measured with and its pictures drawn
    /// with after the font bundle (`deck_font_dirs`; `None`: none; the bundle is required:
    /// ooxml-fonts at the version this build is pinned to); xlsx-agent's
    /// `format(...)` settings for workbooks (`workbook`, JSON text: `grouping`, `local_dates`
    /// and `tables`, checked for their form: a refusal's `ValueError` arguments are its
    /// message, code, path and valid options). `kinds`: the
    /// kinds whose tools the application's toolbox offers (`None`: every kind); a format of
    /// another kind holds its documents as packages, with no tools, so neither its tools nor
    /// their names are the toolbox's.
    ///
    /// # Errors
    /// `ValueError` for a setting the host cannot take, or where the font bundle is missing or
    /// is not the ooxml-fonts release this build is pinned to.
    #[new]
    #[pyo3(signature = (
        settings = None,
        *,
        pages = None,
        min_text_size = None,
        typography = true,
        assets = None,
        asset_kinds = None,
        deck_min_text_size = None,
        deck_min_contrast = (None, None),
        deck_font_dirs = None,
        workbook = None,
        kinds = None
    ))]
    #[allow(clippy::too_many_arguments)] // (Python's keywords, one per setting)
    fn new(
        py: Python<'_>,
        settings: Option<&str>,
        pages: Option<PyRef<'_, PyPageSetup>>,
        min_text_size: Option<&str>,
        typography: bool,
        assets: Option<(String, Option<String>)>,
        asset_kinds: Option<Vec<String>>,
        deck_min_text_size: Option<&str>,
        deck_min_contrast: (Option<f64>, Option<f64>),
        deck_font_dirs: Option<Vec<PathBuf>>,
        workbook: Option<&str>,
        kinds: Option<Vec<String>>,
    ) -> PyResult<Self> {
        let given = object_of(settings, "settings")?;
        let mut host = HostSettings::default();
        for (key, value) in &given {
            match key.as_str() {
                "limits" => {
                    let limits = value
                        .as_object()
                        .ok_or_else(|| PyValueError::new_err("settings.limits: a JSON object"))?;
                    host.take_limits(limits).map_err(PyValueError::new_err)?;
                }
                "roles" => host.take_roles(value).map_err(PyValueError::new_err)?,
                "log_arguments" => host.log_arguments = value.as_bool().unwrap_or(false),
                "allow_new_problems" => host.allow_new_problems = value.as_bool().unwrap_or(false),
                "numbers" => host.numbers = NumberRules::from_json(value).map_err(PyValueError::new_err)?,
                "own_tools" => {
                    host.own_tools = value
                        .as_array()
                        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                        .ok_or_else(|| PyValueError::new_err("settings.own_tools: a list of tool names"))?;
                }
                "data" => host.data = Some(data_settings(value)?),
                "redline" => {
                    host.redline = match value.as_str() {
                        Some(ooxml_session::HIDDEN_SLIDES) => true,
                        Some(ooxml_host::REDLINE_OFF) => false,
                        _ => {
                            return Err(PyValueError::new_err(format!(
                                "settings.redline: {:?} or {:?}, not {value}",
                                ooxml_session::HIDDEN_SLIDES,
                                ooxml_host::REDLINE_OFF
                            )))
                        }
                    };
                }
                other => return Err(PyValueError::new_err(format!("settings has no {other:?}"))),
            }
        }
        let minimum = match min_text_size {
            Some(text) => {
                ooxml_tools_word::minimum_of(&json_of(text, "min_text_size")?).map_err(PyValueError::new_err)?
            }
            None => None,
        };
        if let Some((folder, index)) = assets {
            let read = py.detach(|| {
                ooxml_session::assets::FolderCatalogue::open(
                    std::path::Path::new(&folder),
                    index.as_deref().map(std::path::Path::new),
                )
            });
            let catalogue = read.map_err(PyValueError::new_err)?;
            host.assets = Some(Arc::new(catalogue));
        }
        let word = WordFormat {
            pages: pages.map(|p| p.inner.clone()),
            min_text_size: minimum,
            as_given: !typography,
            ..WordFormat::default()
        };
        let office = office_tables(py)?;
        let dirs = deck_dirs(py, deck_font_dirs)?;
        let mut made = HostBuilder::new(host)
            .word(word)
            .deck_with_fonts(
                deck_format(deck_min_text_size, deck_min_contrast, &office)?,
                dirs.clone(),
                deck_font_cache(),
            )
            .workbook(workbook_format(workbook, &office)?);
        if let Some(names) = &kinds {
            made = made.kinds(kinds_of(names));
        }
        if let Some(names) = &asset_kinds {
            made = made.asset_kinds(kinds_of(names));
        }
        // (the deck's fonts are read here, only where the toolbox offers decks)
        let host = py.detach(|| made.build());
        tell_deck_fonts(py, &dirs)?;
        Ok(Self { inner: Arc::new(host) })
    }

    /// A new session: each document keeps `history_depth` undo steps; `locale` (ooxml-common's
    /// `Locale` or a BCP 47 tag) is the one its documents are read under unless a call names
    /// its own -- its language and number separators those of every document it makes --;
    /// `None`: each document's own language. `fixed_time` (whole seconds since 1970-01-01
    /// UTC) is the moment every write of the session is dated by, whatever the format;
    /// `None`: the system's time.
    /// `data_locale` (a `Locale` or a BCP 47 tag, whose ways the CLDR gives) is the user's
    /// locale for the data tools, given only where the application stated one: it settles a
    /// column that reads both ways; `None`, or a tag whose ways are not known, no locale
    /// decides. `tools`: the names of the tools the application sends the session's model,
    /// so that a refusal names no other as its way out; `None`: every tool of the host.
    #[pyo3(signature = (*, locale = None, history_depth = 50, fixed_time = None, data_locale = None, tools = None))]
    fn session(
        &self,
        locale: Option<&Bound<'_, PyAny>>,
        history_depth: usize,
        fixed_time: Option<i64>,
        data_locale: Option<&Bound<'_, PyAny>>,
        tools: Option<Vec<String>>,
    ) -> PyResult<PyHostSession> {
        let locale = locale.map(locale_of).transpose()?;
        // (a session's tag whose ways the CLDR table lacks decides nothing for the data tools: its
        // documents still take it; a registration naming one is refused)
        let data_locale = match data_locale {
            Some(tag) if tag.is_instance_of::<pyo3::types::PyString>() => data_locale_of(tag).ok(),
            Some(given) => Some(data_locale_of(given)?),
            None => None,
        };
        let tag = locale.as_ref().map(ooxml_base::Locale::from).unwrap_or_default();
        let stop = Arc::new(SessionStop::default());
        let config = SessionConfig {
            store: StoreConfig {
                history_depth,
                ..StoreConfig::default()
            },
            locale,
            fixed_time: fixed_time.map(|seconds| Timestamp { seconds, nanos: 0 }),
        };
        let inner = self
            .inner
            .session(config, context(Arc::clone(&stop), tag))
            .with_data_locale(data_locale)
            .with_tools(tools);
        Ok(PyHostSession {
            inner: Arc::new(inner),
            stop,
        })
    }

    /// The tools' names, in the host's catalogue order.
    fn tools(&self) -> Vec<String> {
        self.inner
            .catalogue()
            .entries()
            .iter()
            .map(|e| e.name().to_owned())
            .collect()
    }
}

/// What `HostSession.call` answers: the reply's JSON text, its files `(name, format, bytes)`
/// (a `render`'s PNG pages among them), and what only the application reads ([`AppPart`]).
type Reply = (String, Vec<(String, String, Py<PyBytes>)>, AppPart);

/// What only the application reads of a call, as plain values: `(touched, touched_by_op,
/// changed_parts, timing, memory, budget, ask, record, whole)` -- the lists as JSON text, `None`
/// where empty; `timing` `(total, lock_wait, work, held, cpu)` in seconds; `ask` the call
/// that asks for what does not fit the budget (`Done::ask`, JSON text), which a cut names;
/// the record ([`RecordRow`]); `whole` the summary, ids and checks of a reply that is short
/// (`AppOnly::whole`), as an object's JSON text.
type AppPart = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<(f64, f64, f64, f64, Option<f64>)>,
    Option<String>,
    Option<usize>,
    Option<String>,
    RecordRow,
    Option<String>,
);

/// A call's record: `(tool, docs, digest, shape, ok, code, summary, duration, version,
/// arguments, roles, context)` -- `shape`, `arguments` and `context` as JSON text.
type RecordRow = (
    String,
    Vec<String>,
    String,
    String,
    bool,
    Option<String>,
    String,
    f64,
    Option<u64>,
    Option<String>,
    Option<Vec<String>>,
    Option<String>,
);

/// A kept dataset as the application reads it: `(serial, entry, values, stale, closed,
/// source_version)` (`HostSession.dataset`).
type KeptRow = (u64, String, Option<String>, bool, bool, Option<u64>);

/// One saved document: `(doc, name, kind, version, bytes, state)`.
/// What a save of a document with a redline wrote: `(copies, removed, kept_from_file)`.
type RedlineRow = (usize, usize, usize);
type SavedRow = (
    String,
    String,
    &'static str,
    u64,
    Py<PyBytes>,
    Option<String>,
    Option<RedlineRow>,
);

/// One file a tool saved for the application: `(name, format, doc, bytes, validate, state)`,
/// `validate` as JSON text.
type OutputRow = (
    String,
    String,
    Option<String>,
    Py<PyBytes>,
    Option<String>,
    Option<String>,
);

/// A moment and the application's time zone at it: seconds since 1970 UTC, microseconds into
/// the second, and how many seconds more than UTC clocks show.
type ZonedNow = (i64, u32, i64);

fn local((seconds, micros, offset): ZonedNow) -> LocalMoment {
    let nanos = micros.saturating_mul(1_000);
    LocalMoment::of(Timestamp { seconds, nanos }, offset)
}

/// One application session of a host: its documents (`d1`...), blobs, outputs, image
/// budgets, datasets, refs, retry keys and log. Every method lets go of the interpreter lock
/// for its Rust work; any number of threads may use one session.
#[pyclass(frozen, name = "HostSession", module = "ooxml_core")]
pub struct PyHostSession {
    inner: Arc<HostSession>,
    stop: Arc<SessionStop>,
}

impl PyHostSession {
    fn doc(&self, doc: &str) -> PyResult<DocId> {
        DocId::parse(doc)
            .filter(|id| self.inner.session().kind_of(id).is_ok())
            .ok_or_else(|| {
                let open: Vec<String> = self
                    .inner
                    .session()
                    .documents()
                    .iter()
                    .map(ToString::to_string)
                    .collect();
                PyKeyError::new_err(format!("no open document {doc:?}; open: {}", open.join(", ")))
            })
    }

    /// A call's roles and caller, as the bindings take them.
    fn how(roles: Option<Vec<String>>, context: Option<&str>, now: Option<ZonedNow>) -> PyResult<CallAs> {
        Ok(CallAs {
            roles: roles.map(roles_of).transpose()?,
            context: Some(object_of(context, "context")?).filter(|c| !c.is_empty()),
            date: None,
            now: now.map(local),
        })
    }
}

#[pymethods]
impl PyHostSession {
    /// Open a package's bytes as `name`: its id (`d1`). `kind`: its format (`None`: found
    /// from the bytes and name); `source`: where it came from (`app`); `doc_id`: the id to
    /// open it under (a resumed run's); `state`: what was saved beside the bytes (text, or
    /// ASCII bytes); `redline`: `hidden-slides` or `off` (`None`: the host's setting for a
    /// deck); `redline_base`: the bytes of the version a deck's redline shows changes
    /// against (`None`: the version opened).
    ///
    /// # Errors
    /// `OpenRefused`, in today's words; `StateRefused` for a state that is no text.
    #[pyo3(signature = (data, *, name, kind = None, source = None, doc_id = None, state = None, redline = None, redline_base = None))]
    #[allow(clippy::too_many_arguments)] // (Session.open's keywords, as Python passes them)
    fn open(
        &self,
        py: Python<'_>,
        data: &[u8],
        name: &str,
        kind: Option<&str>,
        source: Option<&str>,
        doc_id: Option<&str>,
        state: Option<&Bound<'_, PyAny>>,
        redline: Option<&str>,
        redline_base: Option<&[u8]>,
    ) -> PyResult<String> {
        let state = state.map(crate::errors::state_text).transpose()?;
        let kind = match kind {
            Some(k) => Some(
                DocKind::parse(k)
                    .ok_or_else(|| refused(&ooxml_host::OpenRefused::Argument(format!("no format {k:?}"))))?,
            ),
            None => None,
        };
        let bytes: Arc<[u8]> = Arc::from(data);
        let how = Opening {
            kind,
            source,
            doc_id,
            state: state.as_deref(),
            redline,
            redline_base,
        };
        let session = &self.inner;
        py.detach(|| session.open_with(bytes, name, &how))
            .map(|id| id.to_string())
            .map_err(|e| refused(&e))
    }

    /// Register an input: its handle (`b1`).
    ///
    /// # Errors
    /// `ValueError`: a limit broken, or bytes that are not what they claim.
    #[pyo3(signature = (data, name, mime = None))]
    fn add_blob(&self, py: Python<'_>, data: &[u8], name: &str, mime: Option<&str>) -> PyResult<String> {
        let bytes: Arc<[u8]> = Arc::from(data);
        let session = &self.inner;
        py.detach(|| session.add_blob(bytes, name, mime))
            .map_err(|e| limit_error(&e))
    }

    /// A blob by its handle: `(name, mime, bytes)`, `None` where there is none.
    fn blob(&self, py: Python<'_>, handle: &str) -> Option<(String, String, Py<PyBytes>)> {
        let stores = self.inner.stores();
        let found = stores.blobs.blobs().iter().find(|b| b.handle == handle)?;
        Some((
            found.name.clone(),
            found.mime.clone(),
            PyBytes::new(py, &found.data).unbind(),
        ))
    }

    /// Every blob as `(handle, name, mime, size)`, in the order registered.
    fn blobs(&self) -> Vec<(String, String, String, usize)> {
        let stores = self.inner.stores();
        stores
            .blobs
            .blobs()
            .iter()
            .map(|b| (b.handle.clone(), b.name.clone(), b.mime.clone(), b.data.len()))
            .collect()
    }

    /// The open documents' ids, in id order.
    fn documents(&self) -> Vec<String> {
        self.inner
            .session()
            .documents()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    /// An open document's `(kind, name, version, file kind)`: the file kind a Word
    /// document's main part says (`docx`, `docm`, `dotx`, `dotm`), `None` for another.
    ///
    /// # Errors
    /// `KeyError` for a document not open.
    fn document(&self, py: Python<'_>, doc: &str) -> PyResult<(&'static str, String, u64, Option<&'static str>)> {
        let id = self.doc(doc)?;
        let head = self.inner.session().snapshot(&id).map_err(|e| to_py(&e))?;
        let file_kind = py.detach(|| head.file_kind()).ok().flatten();
        Ok((head.kind().as_str(), head.name().to_owned(), head.number(), file_kind))
    }

    /// The refs of the open document `doc` as they are now: `{name: address}` (JSON text).
    ///
    /// # Errors
    /// `KeyError` for a document not open.
    fn refs(&self, doc: &str) -> PyResult<String> {
        let id = self.doc(doc)?;
        let stores = self.inner.stores();
        let refs = stores
            .refs
            .get(&id.to_string())
            .map(|table| table.refs().to_json())
            .unwrap_or_default();
        Ok(compact(&Value::Object(refs)))
    }

    /// Where the values placed in the open document `doc` from sources came from, as its
    /// head keeps it: `[[address, record], ...]` in the document's order (JSON text; empty
    /// for a format that keeps none).
    ///
    /// # Errors
    /// `KeyError` for a document not open; a part holding records that cannot be read.
    fn provenance(&self, py: Python<'_>, doc: &str) -> PyResult<String> {
        let id = self.doc(doc)?;
        let session = &self.inner;
        let found = py.detach(|| session.provenance(&id)).map_err(|e| to_py(&e))?;
        let listed = found
            .into_iter()
            .map(|(address, record)| Value::Array(vec![Value::from(address), Value::Object(record)]))
            .collect();
        Ok(compact(&Value::Array(listed)))
    }

    /// What the opening of `doc` noticed and accepted, a sentence each.
    ///
    /// # Errors
    /// `KeyError` for a document not open.
    fn opening_warnings(&self, doc: &str) -> PyResult<Vec<String>> {
        let id = self.doc(doc)?;
        let found = self.inner.session().format_doc(&id).map_err(|e| to_py(&e))?;
        Ok(found.opening_warnings())
    }

    /// `doc` at its head version (an `ooxml_core.Version`, held while Python holds it).
    ///
    /// # Errors
    /// `KeyError` for a document not open.
    fn version(&self, doc: &str) -> PyResult<PyVersion> {
        let id = self.doc(doc)?;
        let inner = self.inner.session().snapshot(&id).map_err(|e| to_py(&e))?;
        Ok(PyVersion { inner })
    }

    /// The page engine `doc` is laid out with (a `WordPages`); `None` for a document that is
    /// not Word's or one the host lays out with nothing.
    ///
    /// # Errors
    /// `KeyError` for a document not open.
    fn pages(&self, doc: &str) -> PyResult<Option<PyWordPages>> {
        let id = self.doc(doc)?;
        let found = self.inner.session().pages(&id).map_err(|e| to_py(&e))?;
        Ok(found.as_deref().map(PyWordPages::of))
    }

    /// `doc`'s store counters: commits, conflicts, exclusive runs (a bench's, an
    /// application's monitoring).
    ///
    /// # Errors
    /// `KeyError` for a document not open.
    fn store_stats(&self, py: Python<'_>, doc: &str) -> PyResult<Vec<(&'static str, u64)>> {
        let id = self.doc(doc)?;
        let session = &self.inner;
        let s = py
            .detach(|| session.session().store_stats(&id))
            .map_err(|e| to_py(&e))?;
        Ok(vec![
            ("commits", s.commits),
            ("conflicts", s.conflicts),
            ("exclusive", s.exclusive),
        ])
    }

    /// What the session keeps of `doc` in its memory budget now, bytes: its page engine's
    /// accounts (0 where it has none).
    ///
    /// # Errors
    /// `KeyError` for a document not open.
    fn document_memory(&self, doc: &str) -> PyResult<usize> {
        let id = self.doc(doc)?;
        self.inner.session().document_memory(&id).map_err(|e| to_py(&e))
    }

    /// The live view of the Word document `doc`: a dict of its pages now (`token`, `pages`:
    /// `(number, blocks, width, height)` each, `changed`, `since`, `stale`, `note`,
    /// `version`), the pages changed since the view whose token is `since` (every page
    /// without one). Laid out by the document's own engine within the host's limit on laying
    /// out.
    ///
    /// # Errors
    /// `KeyError` for a document not open, `ValueError` for one that is not Word's,
    /// `ViewRefused` for a version not laid out, `TimeoutError` past the host's limit.
    #[pyo3(signature = (doc, since = None))]
    fn view<'py>(&self, py: Python<'py>, doc: &str, since: Option<&str>) -> PyResult<Bound<'py, PyDict>> {
        crate::view::view(py, &self.inner, (doc, since))
    }

    /// Page `page` (1-based) of the version a view's `token` names, as `(svg, warnings)`,
    /// its text drawn as `text` (`"text"`; outlines are refused).
    ///
    /// # Errors
    /// As [`Self::view`]; `UnknownToken` for a token no view gave or kept, `IndexError` for
    /// a page the version does not have.
    #[pyo3(signature = (doc, page, token, *, text = "text"))]
    fn page_svg(
        &self,
        py: Python<'_>,
        doc: &str,
        page: usize,
        token: &str,
        text: &str,
    ) -> PyResult<(String, Vec<String>)> {
        crate::view::page_svg(py, &self.inner, (doc, page, token), text)
    }

    /// What changed in the document `doc` after `since` (a token an answer gave; `None`:
    /// everything), with its pages where `pages` (`False` never lays out): the changes feed's
    /// answer as JSON text (`version`, `state`, `session`, `token`, `since`, `full`,
    /// `behind`, `parts`, `blocks`, `pages`), and the pictures new since `since` as `(hash,
    /// mime, bytes)`. Made with the interpreter lock released: readable from another thread
    /// while agents edit.
    ///
    /// # Errors
    /// `KeyError` for a document not open; `ViewRefused` for a refusal (`not_supported` for a
    /// format with no feed, a version not laid out yet); `TimeoutError` past the host's limit.
    #[pyo3(signature = (doc, since = None, *, pages = true))]
    fn changes(
        &self,
        py: Python<'_>,
        doc: &str,
        since: Option<&str>,
        pages: bool,
    ) -> PyResult<(String, Vec<crate::view::PictureRow>)> {
        self.doc(doc)?;
        crate::view::changes(py, &self.inner, (doc, since), pages)
    }

    /// Take in another editor's version of `doc` (co-authoring refresh): `data`, their file,
    /// made from the version `base` names (a token the changes feed gave) or `base_data`
    /// holds (the bytes of the file their save was made from: a file this session saved, one
    /// holding what a version it keeps holds, or another, merged three ways), committed as
    /// one step by `editor`. The answer as JSON text: `version`, `token` (the next base),
    /// `changed`, `parts`, `blocks`, `base` (`token`, `saved`, `kept` or `foreign`),
    /// `history_from` (foreign: the version whose later steps were weighed), `renumbered` (a
    /// deck's addresses given before that no longer name what they were given for: `was`,
    /// `now`), and `handed_back` -- this session's steps taken back first because they touched what it
    /// changed (`step`, `caller`, `tool`, `context`, `blocks`, `undo`). Made with the
    /// interpreter lock released.
    ///
    /// # Errors
    /// `KeyError` for a document not open; `ViewRefused` for a refusal (`invalid_arguments`
    /// for neither base given, `not_found` for a token this session does not hold with no
    /// `base_data`, `not_supported` for a format that takes none, `entangled` where a step of
    /// this session's cannot be taken back first).
    #[pyo3(signature = (doc, data, *, base = None, base_data = None, editor))]
    fn refresh(
        &self,
        py: Python<'_>,
        doc: &str,
        data: &[u8],
        base: Option<&str>,
        base_data: Option<&[u8]>,
        editor: &str,
    ) -> PyResult<String> {
        self.doc(doc)?;
        let file: std::sync::Arc<[u8]> = data.into();
        let from = ooxml_session::RefreshFrom {
            token: base,
            data: base_data.map(std::sync::Arc::from),
        };
        let session = &self.inner;
        let answer = py
            .detach(|| session.refresh(doc, &from, file, editor))
            .map_err(|e| crate::view::feed_raised(&e))?;
        Ok(answer.to_string())
    }

    /// Close `doc`: the addresses of its datasets, which stay, frozen.
    ///
    /// # Errors
    /// `KeyError` for a document not open.
    fn close(&self, py: Python<'_>, doc: &str) -> PyResult<Vec<String>> {
        let id = self.doc(doc)?;
        let session = &self.inner;
        py.detach(|| session.close(&id)).map_err(|e| to_py(&e))
    }

    /// `doc`'s bytes at its head and the state to open them again with. `now`: the moment of the
    /// save, as [`Self::call`]'s.
    ///
    /// # Errors
    /// `KeyError` for a document not open; the package's error writing a part.
    #[pyo3(signature = (doc, *, now = None))]
    fn save(&self, py: Python<'_>, doc: &str, now: Option<ZonedNow>) -> PyResult<SavedRow> {
        let id = self.doc(doc)?;
        let session = &self.inner;
        let saved = py
            .detach(|| session.save_as_of(&id, now.map(local)))
            .map_err(|e| to_py(&e))?;
        Ok((
            saved.doc,
            saved.name,
            saved.kind.as_str(),
            saved.version,
            PyBytes::new(py, &saved.data).unbind(),
            saved.state,
            saved.redline.map(|r| (r.copies, r.removed, r.kept_from_file)),
        ))
    }

    /// The application's ask of `doc`'s redline: `action` `list`, `accept` (`of`: the
    /// slides, `s:<sldId>`; `None`: all) or `off`; the answer as JSON text.
    ///
    /// # Errors
    /// `KeyError` for a document not open; `ValueError` for another action; `ViewRefused`
    /// for a refusal (`not_found` for a slide the deck does not have, `refused` for a
    /// document that keeps no redline).
    #[pyo3(signature = (doc, action, *, of = None))]
    fn redline(&self, py: Python<'_>, doc: &str, action: &str, of: Option<Vec<String>>) -> PyResult<String> {
        self.doc(doc)?;
        let ask = match (action, of) {
            ("list", None) => ooxml_session::RedlineAsk::List,
            ("accept", of) => ooxml_session::RedlineAsk::Accept { of },
            ("off", None) => ooxml_session::RedlineAsk::Off,
            ("list" | "off", Some(_)) => {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "of is for accept, not {action}: leave it out"
                )))
            }
            (other, _) => {
                return Err(pyo3::exceptions::PyValueError::new_err(format!(
                    "no redline action {other:?}; one of 'list', 'accept', 'off'"
                )))
            }
        };
        let session = &self.inner;
        let answer = py
            .detach(|| session.redline(doc, &ask))
            .map_err(|e| crate::view::feed_raised(&e))?;
        Ok(answer.to_string())
    }

    /// The application's undo (`redo`: redo) of up to `steps` calls on `doc`, with a caller
    /// (`context`, JSON text) its own, with `scope` within it (a deck's slide): `(how many
    /// it took back, None)`, or `(None, the refusal's JSON text)` -- `entangled` when the
    /// caller's latest call is not the document's latest change, or a scope's latest change
    /// cannot be taken back alone; `invalid_arguments` for a scope on a document that undoes
    /// document-wide only.
    ///
    /// # Errors
    /// `KeyError` for a document not open.
    #[pyo3(signature = (doc, steps = 1, *, redo = false, context = None, scope = None))]
    fn history(
        &self,
        py: Python<'_>,
        doc: &str,
        steps: usize,
        redo: bool,
        context: Option<&str>,
        scope: Option<&str>,
    ) -> PyResult<(Option<usize>, Option<String>)> {
        let id = self.doc(doc)?;
        let caller = object_of(context, "context")?;
        let session = &self.inner;
        match py.detach(|| session.history(&id, steps, redo, scope, Some(&caller))) {
            Ok(count) => Ok((Some(count), None)),
            Err(ooxml_session::SessionError::NotOpen { .. }) => {
                Err(PyKeyError::new_err(format!("no open document {doc:?}")))
            }
            Err(error) => Ok((None, Some(compact(&error.to_tool_error().to_json())))),
        }
    }

    /// Run the tool `name` with `arguments` (JSON text) as `roles` (role names; `None`: the
    /// session's) for `context` (JSON text: the caller's), its writes dated `date`
    /// (`2026-11-20T09:30:15Z`, the application's clock; `None`: the system's); `now`: the same
    /// moment with the application's zone at it, which `TODAY` and `NOW` give (`None`: not
    /// calculated).
    ///
    /// # Errors
    /// `ValueError` for roles the session does not hold (the application's mistake).
    #[pyo3(signature = (name, arguments, *, roles = None, context = None, date = None, now = None))]
    #[allow(clippy::too_many_arguments)] // the binding's keywords
    fn call(
        &self,
        py: Python<'_>,
        name: &str,
        arguments: String,
        roles: Option<Vec<String>>,
        context: Option<&str>,
        date: Option<String>,
        now: Option<ZonedNow>,
    ) -> PyResult<Reply> {
        let how = CallAs {
            date,
            ..Self::how(roles, context, now)?
        };
        let session = &self.inner;
        let (text, files, app) = py
            .detach(|| {
                // (the text read by the host, a tool's typed field straight into its values;
                // text that is no JSON goes on as text, which the host refuses in its words)
                let (mut result, record) = session.call_text(name, arguments, &how)?;
                let files = std::mem::take(&mut result.app.files);
                let app = app_part(&result, record);
                Ok((result.to_text(None), files, app))
            })
            .map_err(|ooxml_host::NotRun::Roles(why)| PyValueError::new_err(why))?;
        let files = files
            .into_iter()
            .map(|f| (f.name, f.format, PyBytes::new(py, &f.bytes).unbind()))
            .collect();
        Ok((text, files, app))
    }

    /// Every cell of `target` in the workbook `doc`, whole, as `xlsx_read` gives each, all
    /// of one version (`HostSession::read_cells`), with `options` (JSON text: the read's
    /// other arguments), stopping once `max_rows` rows are read where given, as `roles` for
    /// `context` as [`Self::call`] takes them: `(the answer as `json.loads` would give it,
    /// None)`, or `(None, the refusal's JSON text)`. Each page's rows are made Python's as it
    /// is read, with the interpreter lock let go for the reading.
    ///
    /// # Errors
    /// `KeyError` for a document not open; `ValueError` for options that are not a JSON
    /// object, or roles the session does not hold.
    #[pyo3(signature = (doc, target, options = None, *, max_rows = None, roles = None, context = None, now = None))]
    #[allow(clippy::too_many_arguments)] // the binding's keywords, as call's
    fn read_cells(
        &self,
        py: Python<'_>,
        doc: &str,
        target: &str,
        options: Option<&str>,
        max_rows: Option<usize>,
        roles: Option<Vec<String>>,
        context: Option<&str>,
        now: Option<ZonedNow>,
    ) -> PyResult<(Option<Py<PyAny>>, Option<String>)> {
        self.doc(doc)?;
        let options = object_of(options, "options")?;
        let how = Self::how(roles, context, now)?;
        let session = &self.inner;
        let page_rows = match max_rows {
            Some(most) => most.div_ceil(most.div_ceil(ooxml_host::CELLS_PAGE_ROWS).max(1)).max(1),
            None => ooxml_host::CELLS_PAGE_ROWS,
        };
        let opened = py.detach(|| session.rows(doc, target, &options, (RowsForm::Cells, page_rows), &how));
        let mut reader = match opened {
            Ok(reader) => reader,
            Err(error) => return Ok((None, Some(compact(&error.to_json())))),
        };
        let rows = PyList::empty(py);
        let mut joined = ooxml_host::CellsJoin::new(session.host().settings().read_cells);
        let mut next = None;
        while let Some(page) = py.detach(|| reader.next_page()) {
            let page = match page {
                Ok(page) => page,
                Err(error) => return Ok((None, Some(compact(&error.to_json())))),
            };
            let mut made = Vec::new();
            next = match joined.page(page, &mut |row| made.push(row)) {
                Ok(next) => next,
                Err(error) => return Ok((None, Some(compact(&error.to_json())))),
            };
            for row in made {
                let cells = PyList::empty(py);
                for cell in &row {
                    cells.append(crate::rows::json_of(py, cell)?)?;
                }
                rows.append(cells)?;
            }
            if next.is_none() || max_rows.is_some_and(|most| joined.rows >= most) {
                break;
            }
        }
        let answer = crate::rows::json_of(py, &joined.answer(next))?.cast_into::<PyDict>()?;
        if let Some(data) = answer.get_item("data")? {
            data.cast_into::<PyDict>()?.set_item("rows", rows)?;
        }
        Ok((Some(answer.into_any().unbind()), None))
    }

    /// A paged read of `target` in the workbook `doc` (`HostSession::rows`), with `options`
    /// (JSON text: `xlsx_read`'s other arguments), `page_rows` rows a page, as `form`
    /// (`values`, `cells`, or `arrow`: the values a pyarrow record batch a page), as `roles`
    /// for `context`: its pages, every one of the version the read started on, each read when
    /// it is asked for.
    ///
    /// # Errors
    /// `KeyError` for a document not open; `ImportError` for `arrow` without pyarrow;
    /// `ValueError` for a form that is none, options that
    /// are not a JSON object, or roles the session does not hold; `RowsRefused` for the
    /// read tool's refusal.
    #[pyo3(signature = (doc, target, options = None, *, form = "values", page_rows = 10_000, roles = None, context = None, now = None))]
    #[allow(clippy::too_many_arguments)] // the binding's keywords, as call's
    fn read_rows(
        &self,
        py: Python<'_>,
        doc: &str,
        target: &str,
        options: Option<&str>,
        form: &str,
        page_rows: usize,
        roles: Option<Vec<String>>,
        context: Option<&str>,
        now: Option<ZonedNow>,
    ) -> PyResult<PyRowsStream> {
        self.doc(doc)?;
        let (form, arrow) = match form {
            "values" => (RowsForm::Values, false),
            "cells" => (RowsForm::Cells, false),
            "arrow" => {
                // the values, a record batch a page: pyarrow reads them
                crate::rows::pyarrow_ipc(py)?;
                (RowsForm::Values, true)
            }
            other => {
                return Err(PyValueError::new_err(format!(
                    "form must be 'values', 'cells' or 'arrow', not {other:?}"
                )))
            }
        };
        if page_rows == 0 {
            return Err(PyValueError::new_err("page_rows must be at least 1"));
        }
        let options = object_of(options, "options")?;
        let how = Self::how(roles, context, now)?;
        let session = &self.inner;
        py.detach(|| session.rows(doc, target, &options, (form, page_rows), &how))
            .map(|reader| PyRowsStream::new(reader, arrow))
            .map_err(|e| crate::rows::rows_error(&e))
    }

    /// The files tools saved since the last take, each `(name, format, doc, bytes,
    /// validate, state)`; with `keep`, kept to be taken later.
    #[pyo3(signature = (*, keep = false))]
    fn take_outputs(&self, py: Python<'_>, keep: bool) -> Vec<OutputRow> {
        let outputs = if keep {
            self.inner.outputs()
        } else {
            self.inner.take_outputs()
        };
        outputs
            .into_iter()
            .map(|o| {
                let state = o.state.as_deref().and_then(|s| s.downcast_ref::<String>()).cloned();
                (
                    o.name,
                    o.format,
                    o.doc,
                    PyBytes::new(py, &o.data).unbind(),
                    o.validate.map(|v| compact(&v)),
                    state,
                )
            })
            .collect()
    }

    /// Keep datasets the application's own host defined (its producers' and its tools'):
    /// `entries` JSON text, a list of entries as `ooxml_session`'s `DatasetEntry::from_json`
    /// reads them, all or none: `(the serial each was kept under, None)`, or `(None, the
    /// refusal's JSON text)` (`limit`).
    ///
    /// # Errors
    /// `ValueError` for entries that are not such a list.
    fn keep_datasets(&self, py: Python<'_>, entries: &str) -> PyResult<(Option<Vec<u64>>, Option<String>)> {
        let given = json_of(entries, "entries")?;
        let entries = given
            .as_array()
            .ok_or_else(|| PyValueError::new_err("entries: a JSON list"))?
            .iter()
            .map(ooxml_session::datasets::DatasetEntry::from_json)
            .collect::<Result<Vec<_>, _>>()
            .map_err(PyValueError::new_err)?;
        let session = &self.inner;
        Ok(match py.detach(|| session.keep_datasets(entries)) {
            Ok(serials) => (Some(serials), None),
            Err(error) => (None, Some(compact(&error.to_json()))),
        })
    }

    /// The dataset `id` (no `d:`) as the application reads it: `(serial, entry, values,
    /// stale, closed, source_version)` -- `entry` the JSON text of its id, origin, time and
    /// source; `source_version` its source document's version now; `values`
    /// the JSON text of its dataset, `None` where `have` is its serial already (the caller's
    /// copy is of this keeping); `None` where there is no such dataset.
    #[pyo3(signature = (id, have = None))]
    fn dataset(&self, py: Python<'_>, id: &str, have: Option<u64>) -> Option<KeptRow> {
        let session = &self.inner;
        py.detach(|| {
            let kept = session.kept_dataset(id)?;
            let values = (have != Some(kept.serial)).then(|| compact(&Value::Object(kept.entry.dataset.to_json())));
            Some((
                kept.serial,
                compact(&Value::Object(kept.entry.meta_json())),
                values,
                kept.stale,
                kept.closed,
                kept.source_version,
            ))
        })
    }

    /// Every dataset's address (`d:` and its id), in the order defined.
    fn dataset_ids(&self) -> Vec<String> {
        self.inner.stores().datasets.ids()
    }

    /// Forget the dataset `address` names: `None`, or the refusal's JSON text (`not_found`).
    fn drop_dataset(&self, address: &str) -> Option<String> {
        self.inner.drop_dataset(address).err().map(|e| compact(&e.to_json()))
    }

    /// Keep a file a tool of the application's own host saved: `validate` JSON text,
    /// `state` the document's state beside the bytes (text).
    ///
    /// # Errors
    /// `ValueError` for `validate` that is no JSON.
    #[pyo3(signature = (name, format, data, *, doc = None, validate = None, state = None))]
    #[allow(clippy::too_many_arguments)] // (Output's fields, as Python passes them)
    fn add_output(
        &self,
        name: String,
        format: String,
        data: &[u8],
        doc: Option<String>,
        validate: Option<&str>,
        state: Option<String>,
    ) -> PyResult<()> {
        let validate = validate.map(|v| json_of(v, "validate")).transpose()?;
        self.inner.add_output(ooxml_session::outputs::Output {
            name,
            format,
            data: Arc::from(data),
            doc,
            validate,
            state: state.map(|s| Arc::new(s) as Arc<dyn std::any::Any + Send + Sync>),
        });
        Ok(())
    }

    /// The images the budgets still allow now; `None` where neither caps.
    fn images_remaining(&self) -> Option<usize> {
        self.inner.images_remaining()
    }

    /// Whether `count` images fit the budgets, counted with `reserve`: `None`, or the
    /// refusal's JSON text (`limit`, naming the budget).
    #[pyo3(signature = (count, *, reserve = false))]
    fn images(&self, count: usize, reserve: bool) -> Option<String> {
        self.inner.images(count, reserve).err().map(|e| compact(&e.to_json()))
    }

    /// Give back `count` images reserved that the model is never sent.
    fn release_images(&self, count: usize) {
        self.inner.release_images(count);
    }

    /// The roles its calls hold unless narrowed.
    fn roles(&self) -> Vec<&'static str> {
        self.inner.roles().roles().iter().map(|r| r.as_str()).collect()
    }

    /// Its calls hold `roles` (role names) from now on.
    ///
    /// # Errors
    /// `ValueError` for a name that is no role.
    fn set_roles(&self, roles: Vec<String>) -> PyResult<()> {
        self.inner.set_roles(roles_of(roles)?);
        Ok(())
    }

    /// Its checks of numbers read `rules` (JSON text) from now on.
    ///
    /// # Errors
    /// `ValueError` for rules the host cannot take.
    fn set_number_rules(&self, rules: &str) -> PyResult<()> {
        let rules = NumberRules::from_json(&json_of(rules, "rules")?).map_err(PyValueError::new_err)?;
        self.inner.set_number_rules(rules);
        Ok(())
    }

    /// Its workbooks open with `settings` (JSON text: `{"tables": declarations or null,
    /// "policies": [policy, ...]}`, xlsx-agent's `declare`, `policy` and `narrow`) from now
    /// on, checked for their form.
    ///
    /// # Errors
    /// `ValueError` (its arguments the message, code, path and valid options) for settings
    /// not in the form.
    fn set_workbook_settings(&self, settings: &str) -> PyResult<()> {
        let config = ooxml_tools_sheets::config::session_config(&json_of(settings, "settings")?)
            .map_err(|e| config_error(&e))?;
        self.inner
            .session()
            .format_settings()
            .set(DocKind::Xlsx, Arc::new(config));
        Ok(())
    }

    /// Register the file at `path` (a CSV, TSV, JSON or NDJSON export, or a zip of them)
    /// under `name`, which the data tools name it by; the model never sees the path. `key`:
    /// the SHA-256 hex digest the application holds for the file's bytes, trusted: a store
    /// built from it before opens without reading the file. `locale` (a `Locale`, or a BCP
    /// 47 tag whose ways the CLDR gives) is the user's locale for this export alone: it
    /// settles its columns that read both ways; the session's stays the documents'. `None`:
    /// the session's data locale.
    ///
    /// # Errors
    /// `ValueError`: the host has no data directory (naming `data_dir`), a name that is not
    /// one, a key that is not 64 hex digits, without a key a file that cannot be read, a
    /// locale refused.
    #[pyo3(signature = (name, path, key = None, *, locale = None))]
    fn register_data(
        &self,
        py: Python<'_>,
        name: &str,
        path: PathBuf,
        key: Option<&str>,
        locale: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let key = key
            .map(ooxml_tools_data::SourceKey::parse)
            .transpose()
            .map_err(PyValueError::new_err)?;
        let options = ooxml_tools_data::RegisterOptions {
            key,
            locale: locale.map(data_locale_of).transpose()?,
        };
        py.detach(|| self.inner.register_data(name, path, options))
            .map_err(PyValueError::new_err)
    }

    /// A new round: the round's image budget starts again.
    fn new_round(&self) {
        self.inner.new_round();
    }

    /// Stop every call in flight at its next safe point; later calls stop at once.
    fn stop(&self) {
        self.stop.stop();
    }

    /// End the session (ooxml-edit's `Session.shutdown()`): every call in flight stopped
    /// ([`PyHostSession::stop`]), every document closed and what the session keeps let go
    /// now. The host and its other sessions are untouched.
    fn shutdown(&self, py: Python<'_>) {
        self.stop.stop();
        py.detach(|| self.inner.shutdown());
    }
}

/// What only the application reads of `result`, with its `record`.
fn app_part(result: &ooxml_tools::ToolResult, record: ooxml_host::CallRecord) -> AppPart {
    let app = &result.app;
    let listed = |items: &[Value]| (!items.is_empty()).then(|| compact(&Value::from(items.to_vec())));
    let by_op = (!app.touched_by_op.is_empty()).then(|| {
        let by: Map<String, Value> = app
            .touched_by_op
            .iter()
            .map(|(op, t)| (op.to_string(), Value::from(t.clone())))
            .collect();
        compact(&Value::Object(by))
    });
    let timing = app
        .timing
        .as_ref()
        .map(|t| (t.total, t.lock_wait, t.work, t.held, t.cpu));
    let memory = app.memory.clone().map(|m| compact(&Value::Object(m)));
    let ask = match &result.outcome {
        ooxml_tools::Outcome::Done(done) => done.ask.as_ref().map(|ask| compact(&ask.to_json())),
        ooxml_tools::Outcome::Failed(_) => None,
    };
    let whole = app.whole.as_ref().map(|w| {
        serde_json::json!({"summary": w.summary, "changed": w.changed, "created": w.created, "removed": w.removed,
            "checks": w.checks})
        .to_string()
    });
    let row: RecordRow = (
        record.tool,
        record.docs,
        record.digest,
        compact(&record.shape),
        record.ok,
        record.code,
        record.summary,
        (record.duration.as_secs_f64() * 10_000.0).round() / 10_000.0,
        record.version,
        record.arguments.map(|a| compact(&Value::Object(a))),
        record.roles,
        record.context.map(|c| compact(&Value::Object(c))),
    );
    (
        listed(&app.touched),
        by_op,
        listed(&app.changed_parts),
        timing,
        memory,
        app.budget,
        ask,
        row,
        whole,
    )
}
