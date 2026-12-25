//! Owns: [`SessionError`], what the session's own operations (open, save, close, refresh)
//! report to their host, and its mapping to a tool's [`ToolError`] where a call meets it.
//!
//! Must not: lose which document or part an error is about.

use ooxml_base::BaseError;
use ooxml_opc::OpcError;
use ooxml_store::StoreError;
use ooxml_tools::{Failure, Refusal, ToolError, TryCall, WayOut};

/// Why a session operation did nothing.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// No open document has the id.
    #[error("no open document {id:?}; open: {open:?}")]
    NotOpen {
        /// The id asked for.
        id: String,
        /// The ids open.
        open: Vec<String>,
    },
    /// A kind no session opens.
    #[error("no document kind {0:?}; one of docx, pptx, xlsx")]
    Kind(String),
    /// A part name that names no part.
    #[error("{0:?} is not a part name")]
    PartName(String),
    /// The package refused it.
    #[error(transparent)]
    Package(#[from] OpcError),
    /// A document's store refused it (any format's).
    #[error("{0}")]
    Store(Box<dyn std::error::Error + Send + Sync>),
    /// The document's format could not read or change it (a Word document that cannot be
    /// read or edited: the format's own error, which its code reads back by downcast).
    #[error("{0}")]
    Format(Box<dyn std::error::Error + Send + Sync>),
    /// A caller's own latest change is not the document's latest: others changed it since.
    #[error("the change that made state {step} is not the latest: {} later change(s)", later.len())]
    Entangled {
        /// The state number the caller's change made.
        step: u64,
        /// The later steps, oldest first: the state number each made.
        later: Vec<u64>,
    },
    /// A caller's own latest undo is not the next redo brings back: another caller undid a
    /// change since.
    #[error("the undone change that made state {step} is not the next to redo")]
    RedoNotNext {
        /// The state number the undone change made.
        step: u64,
    },
    /// A caller's own undo of a change taken out from under later ones cannot be brought
    /// back: what it read or wrote changed since the undo (ooxml-edit's `OwnUndoing.redo`).
    #[error(
        "the undone change that made state {step} cannot come back: {} changed since the undo",
        changed_since(shared)
    )]
    RedoEntangled {
        /// The state number the undone change made.
        step: u64,
        /// The parts the change changed.
        parts: Vec<String>,
        /// The parts changed since the undo that are in the way.
        shared: Vec<String>,
    },
    /// An undo or redo asked for while a batch over several documents holds the document.
    #[error("a batch over several documents is still running on this document: nothing was undone or redone")]
    GroupOpen,
    /// Saving was refused: the document has validation problems it did not open with.
    #[error("{} new validation problem(s): {}", new.len(), new.join("; "))]
    NewProblems {
        /// The new problems, as text.
        new: Vec<String>,
    },
    /// A port failed, or the work was cancelled.
    #[error(transparent)]
    Base(#[from] BaseError),
    /// The state given to open a document with was refused: its format keeps none
    /// (`reason` `None`), or it is not the state of these bytes (the format's words).
    #[error("{}", reason.clone().unwrap_or_else(|| format!("{} documents keep no state beside their bytes", kind.as_str())))]
    StateRefused {
        /// The document's kind.
        kind: crate::DocKind,
        /// Why, where the format keeps a state and refused this one.
        reason: Option<String>,
    },
    /// An id the application gave a document to open is open already.
    #[error("doc_id {0:?} is in use")]
    IdTaken(String),
    /// Another editor's version ([`crate::Session::refresh`]) is in the way: it changed what
    /// an edit or batch prepared before it read (not run again over it), or what an undo or
    /// redo would take back.
    #[error("{editor} changed {} (version {version})", changed.join(", "))]
    ChangedMeanwhile {
        /// An edit's or an undo's.
        meanwhile: ooxml_tools::Meanwhile,
        /// Who.
        editor: String,
        /// The document's version their change made.
        version: u64,
        /// What it changed that is in the way: block ids, part names.
        changed: Vec<String>,
    },
    /// Another editor's version was asked to come in on a base this session does not hold:
    /// a token of another session's, one past the head, or a version no longer kept with
    /// every step after it.
    #[error("{0}")]
    RefreshBase(String),
    /// Another editor's version was asked to come in with nothing that names the version it
    /// was made from: neither a token nor its base's bytes.
    #[error("refresh needs the version their save was made from: send base (a token the changes feed gave) or base_data (the bytes of the file their save was made from)")]
    RefreshNoBase,
    /// The document's format refused with a tool's error: an open it does not support yet
    /// (a workbook while the application's declared tables apply, until their port).
    #[error("{}", .0.message())]
    Refused(ToolError),
    /// An undo or redo by scope on a document whose format undoes document-wide only.
    #[error("{doc} ({}) undoes document-wide only: leave scope out", kind.as_str())]
    WholeDocument {
        /// The document's id.
        doc: String,
        /// Its kind.
        kind: crate::DocKind,
    },
    /// The latest change in an undo's scope (or, `undone`, its latest scoped undo) cannot be
    /// taken back (brought back) alone: it changed `parts`, of which `shared` are parts every
    /// scope shares (`by_all`) or later changes outside the scope changed too.
    #[error("{}", scope_entangled(scope, shared, *by_all, *undone))]
    ScopeEntangled {
        /// The scope as given.
        scope: String,
        /// The parts the change changed.
        parts: Vec<String>,
        /// The parts in the way.
        shared: Vec<String>,
        /// Whether those are parts every scope shares (else: later changes' too).
        by_all: bool,
        /// A redo's: the change was undone by scope.
        undone: bool,
    },
    /// The document's format takes no other editor's versions.
    #[error("another editor's version of a {} document", .0.as_str())]
    NoRefresh(crate::DocKind),
    /// The document's format keeps no redline (only a deck does).
    #[error(
        "redline ({}) is for pptx decks, not a {} document",
        crate::HIDDEN_SLIDES,
        .0.as_str()
    )]
    NoRedline(crate::DocKind),
}

impl SessionError {
    /// The error as a tool reply carries it.
    #[must_use]
    pub fn to_tool_error(&self) -> ToolError {
        match self {
            SessionError::NotOpen { id, open } => {
                let message = format!("no open document {}", ooxml_tools::pyfmt::repr_str(id));
                let way_out = WayOut::names(open.iter().cloned()).unwrap_or_else(|| {
                    // nothing is open: the way out is opening one
                    let mut arguments = serde_json::Map::new();
                    arguments.insert("blob".into(), "b1".into());
                    WayOut::call(TryCall {
                        tool: "open_document".into(),
                        arguments,
                        fill: vec!["blob".into()],
                    })
                });
                ToolError::refusal(Refusal::NotFound, message, way_out).at("doc")
            }
            SessionError::Base(BaseError::Cancelled) => ToolError::failure(
                Failure::Timeout,
                "the call stopped before it finished (cancelled, or past its deadline); nothing changed",
            ),
            SessionError::ChangedMeanwhile {
                meanwhile,
                editor,
                version,
                changed,
            } => ToolError::changed_meanwhile(*meanwhile, editor, *version, changed),
            SessionError::RefreshBase(message) => ToolError::refusal(
                Refusal::NotFound,
                format!("{message}: send base_data, the bytes of the file their save was made from, or a token this session's changes feed gave"),
                refresh_bases(),
            ),
            SessionError::RefreshNoBase => {
                ToolError::refusal(Refusal::InvalidArguments, self.to_string(), refresh_bases())
            }
            SessionError::NoRefresh(kind) => ToolError::not_supported(
                &format!("another editor's version of a {} document", kind.as_str()),
                WayOut::names(["docx", "pptx"]).unwrap_or_else(|| WayOut::one(serde_json::Value::from("docx"))),
            ),
            SessionError::NoRedline(kind) => ToolError::not_supported(
                &format!("a redline of a {} document", kind.as_str()),
                WayOut::one(serde_json::Value::from("pptx")),
            ),
            SessionError::Refused(error) => error.clone(),
            SessionError::WholeDocument { .. } => ToolError::refusal(
                Refusal::InvalidArguments,
                self.to_string(),
                WayOut::one(serde_json::Value::from("undo without scope")),
            )
            .at("scope"),
            SessionError::ScopeEntangled { parts, shared, .. } => {
                ToolError::failure(Failure::Entangled, self.to_string())
                    .at("scope")
                    .with_detail("parts", serde_json::json!(parts))
                    .with_detail("shared", serde_json::json!(shared))
            }
            SessionError::GroupOpen => ToolError::refusal(
                Refusal::Refused,
                format!("{self}. Call undo again once it is done"),
                WayOut::one("undo again once the batch is done".into()),
            ),
            SessionError::Entangled { step, later } => ToolError::failure(
                Failure::Entangled,
                format!(
                    "{self}, and undoing it would take back what came after. Change it back with an edit, or ask \
                     whoever made the later change to undo it first"
                ),
            )
            .with_detail("version", serde_json::json!(step))
            .with_detail("later", later.iter().map(|n| serde_json::json!({"version": n})).collect()),
            SessionError::RedoNotNext { step } => {
                ToolError::failure(Failure::Entangled, format!("{self}. Make the change again instead"))
                    .with_detail("version", serde_json::json!(step))
            }
            SessionError::RedoEntangled { step, parts, shared } => {
                ToolError::failure(Failure::Entangled, format!("{self}. Make the change again instead"))
                    .with_detail("version", serde_json::json!(step))
                    .with_detail("parts", serde_json::json!(parts))
                    .with_detail("shared", serde_json::json!(shared))
            }
            other => ToolError::internal(other.to_string(), "session"),
        }
    }
}

/// What changed since an undo, as its redo's refusal says it (a change no name was found for:
/// in general words).
pub(crate) fn changed_since(shared: &[String]) -> String {
    if shared.is_empty() {
        "what it changed".to_owned()
    } else {
        shared.join(", ")
    }
}

/// A scope's latest change (`undone`: its latest scoped undo) that cannot be taken back
/// (brought back) alone, in today's words (ooxml-edit's `_scoped`): it changed `shared`,
/// parts every page shows (`by_all`), or shares parts with later changes outside it.
fn scope_entangled(scope: &str, shared: &[String], by_all: bool, undone: bool) -> String {
    if by_all {
        format!(
            "the latest change to {scope} also changed {}, which other pages show too: undo without scope (it \
             reverts the latest changes, whoever made them), or change it back",
            shared.join(", ")
        )
    } else {
        let undone = if undone { "undone " } else { "" };
        format!(
            "the latest {undone}change to {scope} shares parts with later changes outside it: undo without scope \
             (it reverts the latest changes, whoever made them), or leave it"
        )
    }
}

impl SessionError {
    /// A format's error.
    #[must_use]
    pub fn format(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        SessionError::Format(Box::new(error))
    }
}

/// The store's refusal for the model `D`: another editor's change in the way as
/// [`SessionError::ChangedMeanwhile`] (its keys named as `D` names them, `meanwhile` saying
/// what met it), any other as the store's.
pub fn store_error<D: ooxml_store::DocModel>(
    error: ooxml_store::Error<D>,
    meanwhile: ooxml_tools::Meanwhile,
) -> SessionError
where
    D::Key: Send + Sync + 'static,
    D::Error: Send + Sync + 'static,
{
    match error {
        StoreError::ForeignChange { step, editor, overlap } => SessionError::ChangedMeanwhile {
            meanwhile,
            editor: editor.to_string(),
            version: step.0,
            changed: overlap
                .keys()
                .map_or_else(Vec::new, |keys| keys.iter().filter_map(D::key_name).collect()),
        },
        StoreError::GroupOpen => SessionError::GroupOpen,
        StoreError::NotKept { seq } => SessionError::RefreshBase(format!(
            "version {seq} is not one this session keeps with every step after it"
        )),
        other => SessionError::from(other),
    }
}

/// Any model's store refusal: a format's store errors convert with `?` too.
impl<K, E> From<StoreError<K, E>> for SessionError
where
    K: Ord + std::fmt::Debug + Send + Sync + 'static,
    E: std::error::Error + Send + Sync + 'static,
{
    fn from(error: StoreError<K, E>) -> Self {
        SessionError::Store(Box::new(error))
    }
}

/// The ways a refresh names the version their save was made from: either of them.
fn refresh_bases() -> WayOut {
    WayOut::names([
        "base_data: the bytes of the file their save was made from (any version: this session's own save, one it keeps, or another)",
        "base: a token this session's changes feed gave (the feed's `token`, or the last refresh's)",
    ])
    .unwrap_or_else(|| WayOut::one(serde_json::Value::from("base_data")))
}
