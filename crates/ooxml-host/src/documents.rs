//! Owns: a session's documents as the application opens, saves, undoes and closes them
//! (ooxml-edit's `Session.open`, `save`, `undo`/`redo` and `close`, ported exactly): a
//! document opened from its bytes under an id the application gives (a resumed run's) or
//! the next one counted, with the state saved beside its bytes, its format found from them
//! where the application names none, within the session's room for documents ([`Opening`],
//! [`OpenRefused`], today's words); what the session keeps of each beside its versions
//! ([`Held`]: where it came from, its size); its bytes and state of one version
//! ([`Saved`]); the application's undo and redo; the files tools saved for it; and what
//! the application's own tools (decision D1) keep in the session's stores through it:
//! datasets ([`KeptDataset`]), outputs, the images shown.
//!
//! Must not: run a tool, or hold the stores' lock while a package is parsed or written.

use crate::pipeline::At;
use crate::session::HostSession;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::{BaseError, LocalMoment};
use ooxml_session::blobs::{check_package, LimitError};
use ooxml_session::outputs::Output;
use ooxml_session::{CallContext, Direction, DocId, DocKind, Format, SaveHow, SessionError};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::sync::Arc;

const MB: u64 = 1024 * 1024;

/// The room a session has for open documents (ooxml-edit's `Limits`' documents).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentLimits {
    /// How many may be open at once.
    pub max_documents: usize,
    /// Their bytes together, as opened.
    pub max_total_document_bytes: u64,
}

impl Default for DocumentLimits {
    fn default() -> Self {
        DocumentLimits {
            max_documents: 4,
            // upload-limits-raised-2026-12-09: two packages at max_package_bytes
            max_total_document_bytes: 400 * MB,
        }
    }
}

/// What the session keeps of an open document beside its versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// Where it came from: the blob it was opened from (`b1`), `new`, or `app`.
    pub source: String,
    /// Its bytes as opened.
    pub size: u64,
}

/// How the application opens a document.
#[derive(Debug, Clone, Copy, Default)]
pub struct Opening<'a> {
    /// Its kind; `None`: found from its bytes and name.
    pub kind: Option<DocKind>,
    /// Where it came from (`app` by default; a blob's handle, `new`).
    pub source: Option<&'a str>,
    /// The id it opens under (`d3`, a resumed run's); `None`: the next one counted.
    pub doc_id: Option<&'a str>,
    /// The state saved beside its bytes ([`Saved::state`]); `None` or empty: the bytes alone.
    pub state: Option<&'a str>,
    /// Its redline: [`ooxml_session::HIDDEN_SLIDES`] (a deck's changed slides written as
    /// hidden copies as it is saved) or [`REDLINE_OFF`]; `None`: the host's setting
    /// ([`crate::HostSettings::redline`]) for a deck, none for another kind.
    pub redline: Option<&'a str>,
    /// The bytes of the version its redline shows changes against; `None`: the version
    /// opened. Given alone, it asks for the redline.
    pub redline_base: Option<&'a [u8]>,
}

/// The redline mode that writes no copies.
pub const REDLINE_OFF: &str = "off";

/// Why a document was not opened.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum OpenRefused {
    /// The application's argument: an id that is no id or is in use, a kind no format
    /// opens, a state refused.
    #[error("{0}")]
    Argument(String),
    /// A limit broken: the package's, or the session's room for documents; its numbers
    /// where it has them.
    #[error("{0}")]
    Limit(LimitError),
    /// Bytes no format opens: none takes them, or the one that does cannot read them.
    #[error("{0}")]
    Unreadable(String),
    /// The format refused with a tool's error (an open not supported yet).
    #[error("{}", .0.message())]
    Tool(ToolError),
    /// The state given beside the bytes refused: a format that keeps none, or a state that
    /// is not these bytes' (the format's words say what to pass instead).
    #[error("{0}")]
    State(String),
}

/// An open document's bytes and the state to open them again with, of one version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// Its id.
    pub doc: String,
    /// Its name.
    pub name: String,
    /// Its kind.
    pub kind: DocKind,
    /// The version saved.
    pub version: u64,
    /// The bytes.
    pub data: Vec<u8>,
    /// Its format's state beside them; `None` where the format keeps none.
    pub state: Option<String>,
    /// What its redline wrote ([`ooxml_session::RedlineSaved`]); `None` where it has none.
    pub redline: Option<ooxml_session::RedlineSaved>,
}

impl HostSession {
    /// Open a document from `bytes`, named `name`, as `how` says: its id (`d1`), its refs
    /// empty.
    ///
    /// # Errors
    /// [`OpenRefused`], in today's words.
    pub fn open_with(&self, bytes: Arc<[u8]>, name: &str, how: &Opening<'_>) -> Result<DocId, OpenRefused> {
        let given = how.doc_id.map(given_doc_id).transpose()?;
        if let Some(id) = &given {
            self.free_id(id)?;
        }
        let format = self.format_for(&bytes, name, how.kind)?;
        let state = how.state.filter(|s| !s.is_empty());
        let kind = format.kind();
        check_package(&bytes, &self.host.settings.blobs, name).map_err(OpenRefused::Limit)?;
        let size = bytes.len() as u64;
        self.room_for_document(size)?;
        if let Some(base) = how.redline_base {
            self.within_limits(&Arc::from(base), "redline_base")
                .map_err(OpenRefused::Limit)?;
        }
        let redline = self.redline_of(how, kind)?;
        let id = self
            .session
            .open_as(bytes, kind, name, given.as_ref(), state, redline.as_ref())
            .map_err(|error| match error {
                SessionError::StateRefused { reason: None, .. } => OpenRefused::State(format!(
                    "{name} is a {} document, and that format keeps no state beside its bytes: open it without \
                     state",
                    kind.as_str()
                )),
                SessionError::StateRefused { reason: Some(why), .. } => OpenRefused::State(why),
                SessionError::IdTaken(id) => self.taken(&id),
                SessionError::NoRedline(kind) => OpenRefused::Argument(format!(
                    "redline {} is for pptx decks, and {name} is a {} document: open it without redline",
                    repr_str(ooxml_session::HIDDEN_SLIDES),
                    kind.as_str()
                )),
                SessionError::Refused(error) => OpenRefused::Tool(error),
                stopped @ SessionError::Base(BaseError::Cancelled) => OpenRefused::Tool(stopped.to_tool_error()),
                other => OpenRefused::Unreadable(other.to_string()),
            })?;
        let mut stores = self.stores();
        stores.refs.insert(id.to_string(), ooxml_session::RefTable::new());
        stores.docs.insert(
            id.to_string(),
            Held {
                source: how.source.unwrap_or("app").to_owned(),
                size,
            },
        );
        Ok(id)
    }

    /// `bytes`, a package that comes in beside an open document, held to the host's limits as
    /// one opened is; bytes that are no package are left to what reads them to refuse.
    ///
    /// # Errors
    /// The limit broken.
    pub(crate) fn within_limits(&self, bytes: &Arc<[u8]>, name: &str) -> Result<(), LimitError> {
        check_package(bytes, &self.host.settings.blobs, name).or_else(|error| match error.bound {
            Some(_) => Err(error),
            None => Ok(()),
        })
    }

    /// The redline `how` asks for a document of `kind`: its own mode, else the host's
    /// setting for a deck; a base given alone asks for one.
    fn redline_of(&self, how: &Opening<'_>, kind: DocKind) -> Result<Option<ooxml_session::RedlineOpen>, OpenRefused> {
        let on = match how.redline {
            Some(ooxml_session::HIDDEN_SLIDES) => true,
            Some(REDLINE_OFF) if how.redline_base.is_some() => {
                return Err(OpenRefused::Argument(format!(
                    "redline_base is the version a redline shows changes against, and redline is {}: give                      redline={} with it, or leave redline_base out",
                    repr_str(REDLINE_OFF),
                    repr_str(ooxml_session::HIDDEN_SLIDES)
                )))
            }
            Some(REDLINE_OFF) => false,
            Some(other) => {
                return Err(OpenRefused::Argument(format!(
                    "no redline {}; one of [{}, {}]",
                    repr_str(other),
                    repr_str(ooxml_session::HIDDEN_SLIDES),
                    repr_str(REDLINE_OFF)
                )))
            }
            None => how.redline_base.is_some() || (self.host.settings.redline && kind == DocKind::Pptx),
        };
        Ok(on.then(|| ooxml_session::RedlineOpen {
            base: how.redline_base.map(Arc::from),
        }))
    }

    /// What `open_document` and `new_document` say of the open document `id`: its id, kind,
    /// name, where it came from and its version.
    pub(crate) fn described(&self, id: &DocId) -> Map<String, Value> {
        let mut out = Map::new();
        let opened = self.session.snapshot(id).ok();
        let source = self.stores().docs.get(&id.to_string()).map(|h| h.source.clone());
        out.insert("doc".into(), Value::from(id.to_string()));
        out.insert("kind".into(), Value::from(opened.as_ref().map(|o| o.kind().as_str())));
        out.insert("name".into(), Value::from(opened.as_ref().map(|o| o.name().to_owned())));
        out.insert("source".into(), Value::from(source));
        out.insert("version".into(), Value::from(opened.map(|o| o.number())));
        out
    }

    /// The open document `doc`'s bytes at its head and the state to open them again with,
    /// both of that one version. Writes nothing anywhere.
    ///
    /// # Errors
    /// [`SessionError::NotOpen`]; the package's error writing a part.
    pub fn save(&self, doc: &DocId) -> Result<Saved, SessionError> {
        self.save_as_of(doc, None)
    }

    /// [`Self::save`] at `now`, the moment in the application's time zone, which a workbook's
    /// `TODAY` and `NOW` give.
    ///
    /// # Errors
    /// As [`Self::save`].
    pub fn save_as_of(&self, doc: &DocId, now: Option<LocalMoment>) -> Result<Saved, SessionError> {
        let head = self.session.snapshot(doc)?;
        let format = self.session.format_doc(doc)?;
        // (remembered by hash: a refresh whose base is this file comes in on this version)
        let saved = self.session.save_at(doc, head.any(), SaveHow { checked: false, now })?;
        Ok(Saved {
            doc: doc.to_string(),
            name: head.name().to_owned(),
            kind: head.kind(),
            version: head.number(),
            data: saved.data,
            state: format.state(head.any()),
            redline: saved.facts.redline,
        })
    }

    /// The application's ask of the open document `doc`'s redline ([`ooxml_session::RedlineAsk`]):
    /// its format's answer.
    ///
    /// # Errors
    /// A failure naming the document where none `doc` is open; `not_supported` for a
    /// document whose format keeps no redline; the format's refusal (`not_found` for a slide
    /// it does not have, naming those it has).
    pub fn redline(&self, doc: &str, ask: &ooxml_session::RedlineAsk) -> Result<Value, ToolError> {
        let id = DocId::parse(doc).ok_or_else(|| {
            ToolError::failure(ooxml_tools::Failure::Internal, format!("no open document {doc}")).at("doc")
        })?;
        let format = self.session.format_doc(&id).map_err(|e| e.to_tool_error().at("doc"))?;
        let kind = self.session.kind_of(&id).map_err(|e| e.to_tool_error().at("doc"))?;
        format
            .redline(ask)
            .unwrap_or_else(|| Err(SessionError::NoRedline(kind).to_tool_error().at("doc")))
    }

    /// Where the values placed in the open document `doc` from sources came from, as its
    /// head keeps it (ooxml-edit's `Session.provenance`, [`Format`]'s document's
    /// `provenance`): each `(address, record)` in the document's order; empty for a format
    /// that keeps none.
    ///
    /// # Errors
    /// [`SessionError::NotOpen`]; a part holding records that cannot be read.
    pub fn provenance(&self, doc: &DocId) -> Result<ooxml_session::KeptRecords, SessionError> {
        let head = self.session.snapshot(doc)?;
        self.session.format_doc(doc)?.provenance(head.any())
    }

    /// The application's undo (`redo`: redo) of up to `steps` calls on `doc` (with a caller,
    /// its own; with `scope`, within it: [`ooxml_session::Session::history_in`]): how many it
    /// took back; the refs those it took back defined go with them. Nothing to take is 0.
    ///
    /// # Errors
    /// [`SessionError::NotOpen`]; [`SessionError::Entangled`] when the caller's latest call
    /// is not the document's latest change; a scope's refusals.
    pub fn history(
        &self,
        doc: &DocId,
        steps: usize,
        redo: bool,
        scope: Option<&str>,
        caller: Option<&Map<String, Value>>,
    ) -> Result<usize, SessionError> {
        let context: CallContext = self.context(caller.filter(|c| !c.is_empty()), At::default());
        let direction = if redo { Direction::Redo } else { Direction::Undo };
        let done = match scope {
            Some(scope) => self.session.history_in(doc, steps, scope, &context, direction)?,
            None if redo => self.session.redo(doc, steps, &context)?,
            None => self.session.undo(doc, steps, &context)?,
        };
        if done.count > 0 {
            if let Some(table) = self.stores().refs.get_mut(&doc.to_string()) {
                crate::pipeline::follow_refs(table, done.version, &done.scoped, !redo);
            }
        }
        Ok(done.count)
    }

    /// Datasets the application keeps itself (ooxml-edit's `Session.keep_datasets`): each
    /// defined as a call would define it, a redefined id replaced; the serial each was kept
    /// under, in order. A source named by an open document's handle alone takes that
    /// document's kind and name, and (given no version) its head now: it goes stale when
    /// the document changes; one naming a document not open is closed.
    ///
    /// # Errors
    /// `limit`: the session would keep over its limit (nothing is kept).
    pub fn keep_datasets(
        &self,
        mut entries: Vec<ooxml_session::datasets::DatasetEntry>,
    ) -> Result<Vec<u64>, ooxml_tools::ToolError> {
        let open: Vec<(String, DocKind, String)> = self
            .session
            .documents()
            .into_iter()
            .filter_map(|id| {
                let head = self.session.snapshot(&id).ok()?;
                Some((id.to_string(), head.kind(), head.name().to_owned()))
            })
            .collect();
        let named = |doc: &str| {
            open.iter()
                .find(|(d, _, _)| d == doc)
                .map(|(_, kind, name)| (*kind, name.clone()))
        };
        for entry in &mut entries {
            entry.source.name_documents(&named);
        }
        let heads = self.heads_now();
        let heads = |doc: &str| heads.iter().find(|(d, _)| d == doc).map(|(_, n)| *n);
        let ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
        let mut stores = self.stores();
        stores.datasets.keep(entries, &heads)?;
        Ok(ids.iter().filter_map(|id| stores.datasets.serial(id)).collect())
    }

    /// The dataset `id` (no `d:`) as the application reads it ([`KeptDataset`]); `None`
    /// where there is none.
    #[must_use]
    pub fn kept_dataset(&self, id: &str) -> Option<KeptDataset> {
        let heads = self.heads_now();
        let heads = |doc: &str| heads.iter().find(|(d, _)| d == doc).map(|(_, n)| *n);
        let stores = self.stores();
        let entry = stores.datasets.find(id)?;
        Some(KeptDataset {
            serial: stores.datasets.serial(id)?,
            stale: entry.stale(&heads),
            closed: entry.closed(),
            source_version: entry.source.source_version(&heads),
            entry: entry.clone(),
        })
    }

    /// Forget the dataset `address` names (the application's housekeeping).
    ///
    /// # Errors
    /// `not_found`, naming the datasets there are.
    pub fn drop_dataset(&self, address: &str) -> Result<(), ooxml_tools::ToolError> {
        let retry = ooxml_tools::TryCall {
            tool: "drop_dataset".into(),
            arguments: Map::new(),
            fill: Vec::new(),
        };
        self.stores().datasets.drop_dataset(address, &retry)
    }

    /// Keep `output` for the application, as a tool of its own host saved it.
    pub fn add_output(&self, output: Output) {
        self.stores().outputs.add(output);
    }

    /// The files tools saved for the application since it last took them.
    pub fn take_outputs(&self) -> Vec<Output> {
        self.stores().outputs.take()
    }

    /// The files tools saved for the application since it last took them, kept for it.
    #[must_use]
    pub fn outputs(&self) -> Vec<Output> {
        self.stores().outputs.outputs().to_vec()
    }

    /// The images the session's budgets still allow now; `None` where neither caps.
    #[must_use]
    pub fn images_remaining(&self) -> Option<usize> {
        self.stores().images.remaining()
    }

    /// Refuse with `limit` when `count` images would pass a budget, counting none; with
    /// `reserve`, count them.
    ///
    /// # Errors
    /// The budget `count` passes.
    pub fn images(&self, count: usize, reserve: bool) -> Result<(), ooxml_tools::ToolError> {
        let mut stores = self.stores();
        if reserve {
            stores.images.reserve(count)
        } else {
            stores.images.check(count)
        }
    }

    /// Give back `count` images reserved that the model is never sent.
    pub fn release_images(&self, count: usize) {
        self.stores().images.release(count);
    }

    /// Each open document's id and its head's number now.
    fn heads_now(&self) -> Vec<(String, u64)> {
        self.session
            .documents()
            .into_iter()
            .filter_map(|id| Some((id.to_string(), self.session.snapshot(&id).ok()?.number())))
            .collect()
    }

    /// The format of `bytes` named `name`: `kind`'s where it is given, else the first that
    /// takes them, in the formats' order -- unless one before it refuses them first
    /// ([`Format::refused`]).
    fn format_for(&self, bytes: &[u8], name: &str, kind: Option<DocKind>) -> Result<&Arc<dyn Format>, OpenRefused> {
        let formats = &self.host.formats;
        let mut kinds: Vec<&str> = formats.iter().map(|f| f.kind().as_str()).collect();
        kinds.sort_unstable();
        if let Some(kind) = kind {
            return formats.iter().find(|f| f.kind() == kind).ok_or_else(|| {
                let listed: Vec<String> = kinds.iter().map(|k| repr_str(k)).collect();
                OpenRefused::Argument(format!(
                    "no format {}; one of [{}]",
                    repr_str(kind.as_str()),
                    listed.join(", ")
                ))
            });
        }
        for format in formats {
            if let Some(words) = format.refused(bytes, name) {
                return Err(OpenRefused::Unreadable(words));
            }
            if format.detect(bytes, name) {
                return Ok(format);
            }
        }
        let listed = if kinds.is_empty() {
            "none registered".to_owned()
        } else {
            kinds.join(", ")
        };
        Err(OpenRefused::Unreadable(format!(
            "{name} is not a document of any registered format ({listed})"
        )))
    }

    /// Refuse `id` where a document has it, saying which and how to free it.
    fn free_id(&self, id: &DocId) -> Result<(), OpenRefused> {
        if self.session.kind_of(id).is_ok() {
            return Err(self.taken(&id.to_string()));
        }
        Ok(())
    }

    /// The refusal of the id `doc`, which a document has.
    fn taken(&self, doc: &str) -> OpenRefused {
        let Some(held) = DocId::parse(doc).and_then(|id| self.session.snapshot(&id).ok()) else {
            return OpenRefused::Argument(format!("doc_id {} is in use", repr_str(doc)));
        };
        let others: Vec<String> = self
            .session
            .documents()
            .into_iter()
            .map(|d| d.to_string())
            .filter(|d| d != doc)
            .collect();
        let mut message = format!(
            "doc_id {quoted} is in use: {} ({}) is open as {doc}; close it first (session.close({quoted}), after \
             saving it if it changed), or open this one without doc_id for the next free id",
            held.name(),
            held.kind().as_str(),
            quoted = repr_str(doc)
        );
        if !others.is_empty() {
            let mut open = vec![doc.to_owned()];
            open.extend(others);
            message.push_str(&format!(" (open now: {})", open.join(", ")));
        }
        OpenRefused::Argument(message)
    }

    /// Refuse a document of `size` bytes past the session's room.
    fn room_for_document(&self, size: u64) -> Result<(), OpenRefused> {
        let limits = self.host.settings.documents;
        let stores = self.stores();
        let open = stores.docs.len();
        if open >= limits.max_documents {
            let message = format!(
                "{open} documents are open; at most {}: close_document one you are done with (save it first if it \
                 changed)",
                limits.max_documents
            );
            let most = limits.max_documents as u64;
            return Err(OpenRefused::Limit(LimitError::over(
                "max_documents",
                most,
                open as u64 + 1,
                message,
            )));
        }
        let used: u64 = stores.docs.values().map(|h| h.size).sum();
        if used + size > limits.max_total_document_bytes {
            let most = limits.max_total_document_bytes;
            let message = format!("open documents would total {} bytes; at most {most}", used + size);
            return Err(OpenRefused::Limit(LimitError::over(
                "max_total_document_bytes",
                most,
                used + size,
                message,
            )));
        }
        Ok(())
    }
}

/// `doc_id` as an application gives it, checked: `d1`, `d2`...
fn given_doc_id(doc_id: &str) -> Result<DocId, OpenRefused> {
    DocId::parse(doc_id).ok_or_else(|| {
        OpenRefused::Argument(format!(
            "doc_id {} is not a document id: 'd' and a whole number from 1 with no leading zero ('d1', 'd2', \
             'd17'), the form the session gives and addresses such as 'd2/p:A' read",
            repr_str(doc_id)
        ))
    })
}

/// A dataset kept in a session as the application's own host reads it: the entry, the
/// serial it was kept under (never given to another keeping: a copy read of it is that
/// keeping's alone), and whether it is stale and its source closed, now.
#[derive(Debug, Clone)]
pub struct KeptDataset {
    /// The entry.
    pub entry: ooxml_session::datasets::DatasetEntry,
    /// Its serial ([`ooxml_session::datasets::DatasetStore::serial`]).
    pub serial: u64,
    /// Whether it is stale now.
    pub stale: bool,
    /// Whether its source document is closed.
    pub closed: bool,
    /// Its source document's version now; `None` once closed, or with no source.
    pub source_version: Option<u64>,
}
