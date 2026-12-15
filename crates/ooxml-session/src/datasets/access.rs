//! Owns: the session's side of what a call reads and defines of its datasets while it runs
//! ([`CallDatasetAccess`], `ooxml_tools`' [`DatasetAccess`]): the call's (or batch's)
//! [`CallDatasets`] behind its own lock, read with the session's datasets as they stood
//! when the call started and the open documents' versions then; handed back to the host
//! when the handler returns ([`CallDatasetAccess::into_call`]), which keeps what it
//! defined only when the call succeeds ([`CallDatasets::finish`]).
//!
//! Must not: keep anything in the session itself (the host does, at the call's end), or
//! read a document.

use super::{Also, CallDatasets, DatasetEntry, DatasetStore, DocMeta, Of};
use ooxml_tools::datasets::{DatasetAccess, DefinedFrom, Definition, NamedDataset};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// An open document as a call's datasets see it: what names it, its version when the call
/// started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenSource {
    /// Its handle, kind and name.
    pub meta: DocMeta,
    /// Its version.
    pub head: u64,
}

/// What a call reads and defines of the session's datasets while it runs.
#[derive(Debug)]
pub struct CallDatasetAccess {
    call: Mutex<CallDatasets>,
    store: DatasetStore,
    open: Vec<OpenSource>,
    primary: Option<String>,
    defined_at: String,
    retry: Arc<TryCall>,
}

impl CallDatasetAccess {
    /// `call` (what the call, or its batch so far, defined and named) read against `store`
    /// (the session's datasets now) and `open` (the open documents); `primary`: the
    /// call's own document, where it names one; `defined_at`: the session clock's time of
    /// the call; `retry`: the call as given, the way out of a refusal naming no option.
    #[must_use]
    pub fn new(
        call: CallDatasets,
        store: DatasetStore,
        open: Vec<OpenSource>,
        primary: Option<&str>,
        defined_at: &str,
        retry: Arc<TryCall>,
    ) -> CallDatasetAccess {
        CallDatasetAccess {
            call: Mutex::new(call),
            store,
            open,
            primary: primary.map(str::to_owned),
            defined_at: defined_at.to_owned(),
            retry,
        }
    }

    /// What the call defined and named, back for the host when its handler returned (the
    /// last holder of the access; one still held elsewhere is emptied).
    #[must_use]
    pub fn into_call(access: Arc<CallDatasetAccess>) -> CallDatasets {
        match Arc::try_unwrap(access) {
            Ok(own) => own.call.into_inner().unwrap_or_else(PoisonError::into_inner),
            Err(shared) => std::mem::take(&mut *shared.lock()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, CallDatasets> {
        self.call.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn head(&self, doc: &str) -> Option<u64> {
        self.open.iter().find(|o| o.meta.doc == doc).map(|o| o.head)
    }

    fn meta(&self, doc: &str, field: &str) -> Result<&DocMeta, ToolError> {
        self.open
            .iter()
            .find(|o| o.meta.doc == doc)
            .map(|o| &o.meta)
            .ok_or_else(|| {
                let open: Vec<String> = self.open.iter().map(|o| o.meta.doc.clone()).collect();
                let way_out = WayOut::names(open).unwrap_or_else(|| WayOut::call(TryCall::clone(&self.retry)));
                ToolError::refusal(Refusal::InvalidArguments, format!("no document {doc} is open"), way_out).at(field)
            })
    }

    /// The entry a dataset source names, as the call sees it.
    fn entry(&self, call: &CallDatasets, address: &str, field: &str) -> Result<DatasetEntry, ToolError> {
        call.dataset(address, Some(field), &self.store, &self.retry)
    }
}

/// What a definition's source resolves to, owned while the call's datasets are locked.
enum Resolved<'a> {
    Doc(&'a DocMeta),
    Dataset(DatasetEntry),
    Nothing,
}

impl Resolved<'_> {
    fn of(&self) -> Of<'_> {
        match self {
            Resolved::Doc(meta) => Of::Doc(meta),
            Resolved::Dataset(entry) => Of::Dataset(entry),
            Resolved::Nothing => Of::Nothing,
        }
    }

    fn also(&self) -> Option<Also<'_>> {
        match self {
            Resolved::Doc(meta) => Some(Also::Doc(meta)),
            Resolved::Dataset(entry) => Some(Also::Dataset(entry)),
            Resolved::Nothing => None,
        }
    }
}

impl CallDatasetAccess {
    fn resolve(&self, call: &CallDatasets, from: &DefinedFrom, field: &str) -> Result<Resolved<'_>, ToolError> {
        Ok(match from {
            DefinedFrom::Call => match &self.primary {
                Some(doc) => Resolved::Doc(self.meta(doc, field)?),
                None => Resolved::Nothing,
            },
            DefinedFrom::Doc(doc) => Resolved::Doc(self.meta(doc, field)?),
            DefinedFrom::Dataset(address) => Resolved::Dataset(self.entry(call, address, field)?),
            DefinedFrom::Nothing => Resolved::Nothing,
        })
    }
}

impl DatasetAccess for CallDatasetAccess {
    fn dataset(&self, address: &str, field: Option<&str>) -> Result<NamedDataset, ToolError> {
        let mut call = self.lock();
        let entry = call.dataset(address, field, &self.store, &self.retry)?;
        call.note_used(&entry);
        let heads = |doc: &str| self.head(doc);
        let stale = call.is_stale(&entry, &heads);
        Ok(NamedDataset {
            closed: entry.closed(),
            doc: entry.source.doc.clone(),
            version: entry.source.version,
            stale,
            id: entry.id,
            dataset: entry.dataset,
            origin: entry.origin,
            defined_at: entry.defined_at,
        })
    }

    fn define(&self, definition: Definition, field: &str) -> Result<String, ToolError> {
        let mut call = self.lock();
        let from = self.resolve(&call, &definition.from, field)?;
        let also = definition
            .also
            .iter()
            .map(|other| self.resolve(&call, other, field))
            .collect::<Result<Vec<_>, _>>()?;
        let also: Vec<Also<'_>> = also.iter().filter_map(Resolved::also).collect();
        call.define(
            &definition.id,
            definition.dataset,
            from.of(),
            definition.origin.as_deref(),
            &also,
            &self.store,
            &self.defined_at,
            field,
            &self.retry,
        )
    }

    fn max_cells(&self) -> Option<usize> {
        Some(self.store.limits.max_cells)
    }
}
