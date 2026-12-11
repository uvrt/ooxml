//! Owns: what a tool's handler reads and defines of the session's datasets while it runs
//! (ooxml-edit's `Call.dataset` and `Call.define_dataset`, the handler's side):
//! [`DatasetAccess`], the access the host hands a call; [`NamedDataset`], a dataset as the
//! call reads it; [`Definition`] and [`DefinedFrom`], a dataset the call defines and what it
//! was derived from.
//!
//! A definition is kept only when the call (or its batch) succeeds, by the host; one a
//! failed call made is dropped. A later op of a batch reads what an earlier one defined.
//!
//! Must not: keep datasets or say whether one is stale (the session's store does): the
//! access answers both.

use super::Dataset;
use crate::ToolError;
use std::sync::Arc;

/// A dataset as a call reads it: its values and where they came from, as the call sees it
/// (one an earlier op of its batch defined is stale only where a later op changed its
/// source).
#[derive(Debug, Clone, PartialEq)]
pub struct NamedDataset {
    /// Its id (`by_region`).
    pub id: String,
    /// The values.
    pub dataset: Arc<Dataset>,
    /// The handle of the document it was derived from; `None`: none.
    pub doc: Option<String>,
    /// That document's version when it was defined; `None` for one defined by this call
    /// (or batch), whose version is taken as it ends, or one derived from no document.
    pub version: Option<u64>,
    /// The address it was derived from (`t:sales`, `d:by_region`), where said.
    pub origin: Option<String>,
    /// The session clock's time of the call that defined it; `None` for one the
    /// application kept itself.
    pub defined_at: Option<String>,
    /// Whether its source document was closed.
    pub closed: bool,
    /// Whether it is stale as the call sees it.
    pub stale: bool,
}

impl NamedDataset {
    /// Its address: `d:` and its id.
    #[must_use]
    pub fn address(&self) -> String {
        format!("{}{}", super::DATASET_PREFIX, self.id)
    }
}

/// What a dataset a call defines was derived from (and, in [`Definition::also`], the other
/// sources it read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefinedFrom {
    /// The call's own document (none for a call that names none: never stale on its
    /// account).
    Call,
    /// An open document, by its handle (`d2`).
    Doc(String),
    /// A dataset, by its address or id (`d:by_region`): the new one inherits that one's
    /// source, version and fate, and has it as its origin unless given.
    Dataset(String),
    /// Nothing: never stale on its source's account.
    Nothing,
}

/// A dataset a call defines.
#[derive(Debug, Clone, PartialEq)]
pub struct Definition {
    /// Its id (`by_region`): one that exists is replaced.
    pub id: String,
    /// The values.
    pub dataset: Arc<Dataset>,
    /// What it was derived from.
    pub from: DefinedFrom,
    /// The address it was derived from (`t:sales`), as `describe` lists it; `None`: none
    /// said (a dataset's own address, for one derived from a dataset).
    pub origin: Option<String>,
    /// The other sources it read (a join's other table's document, or dataset): it is
    /// stale when any of them is too. [`DefinedFrom::Nothing`] here is ignored.
    pub also: Vec<DefinedFrom>,
}

impl Definition {
    /// `dataset` as `d:<id>`, derived from the call's own document, nothing else said.
    #[must_use]
    pub fn new(id: &str, dataset: Arc<Dataset>) -> Definition {
        Definition {
            id: id.to_owned(),
            dataset,
            from: DefinedFrom::Call,
            origin: None,
            also: Vec::new(),
        }
    }
}

/// The session's datasets as a call reads and defines them while it runs.
pub trait DatasetAccess: Send + Sync {
    /// The dataset `address` names (`d:by_region`, with or without what follows the id):
    /// one this call (or an earlier op of its batch) defined, else the session's; noted as
    /// named by the call (its staleness said when the call ends). `field`: the argument it
    /// came from, for a refusal.
    ///
    /// # Errors
    /// `not_found` naming the ids there are.
    fn dataset(&self, address: &str, field: Option<&str>) -> Result<NamedDataset, ToolError>;

    /// Keep `definition` as `d:<id>` once the call succeeds; its address. The source's
    /// version is taken when the call ends, so a changing call defines a dataset from the
    /// state it leaves. `field`: the argument the id came from.
    ///
    /// # Errors
    /// `invalid_arguments` for an id of the wrong shape (at `field`) or a source naming no
    /// open document or dataset; `limit` over the values a dataset may hold, or when the
    /// session would keep over its limit of datasets.
    fn define(&self, definition: Definition, field: &str) -> Result<String, ToolError>;

    /// The values (rows times columns) one dataset may hold ([`Definition`]s past it are
    /// refused), so a producer can stop reading past it; `None`: the session did not say.
    fn max_cells(&self) -> Option<usize> {
        None
    }
}
