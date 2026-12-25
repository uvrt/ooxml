//! Sessions (docs/architecture/README.md, sections 3, 6 and 9; layer 5).
//!
//! Owns: a [`Session`] holding documents by [`DocId`], each as its format keeps it
//! ([`Format`], [`FormatDoc`]: Word's in `ooxml-session-word`, the kinds Rust does not own
//! yet as packages, [`PackageFormat`]) over one generic history ([`Stored`]); opening, saving
//! and closing; another editor's version of an open document coming in
//! ([`Session::refresh`], co-authoring); the tool [`Registry`], each tool's spec made once and the kinds it serves;
//! dispatch of a call ([`Session::call`]): arguments taken as meant, the document found,
//! the handler run on a snapshot, the reply as a [`ooxml_tools::ToolResult`]; and a call's
//! [`CallContext`]: who calls, its cancellation token and its deadline, read through the
//! [`ooxml_base::Clock`] and [`ooxml_base::Cancel`] ports of the session's
//! [`ooxml_base::Context`]; and the session's [`MemoryBudget`] (section 6, Memory): what
//! its documents keep that can be made again, within one limit, counted per document.
//!
//! Must not: know any format (each format's crate does: `ooxml-session-word`), hold
//! process-wide state (a session is a value; the Python module holds the
//! sessions), know providers, implement a tool's logic (the `ooxml-tools-*` crates do),
//! read the system clock or the environment (the host gives the ports), or depend on an
//! interpreter lock: every type here is `Send + Sync` and safe from any number of threads.
//!
//! Concurrency (section 6): readers load a document's head snapshot without a lock and
//! never wait for a writer; writers prepare on a snapshot in parallel and commit in the
//! store's short critical section, redone on a conflict. The session's own lock guards
//! only its table of documents, held for a lookup.
#![forbid(unsafe_code)]

pub mod assets;
pub mod batch;
mod batch_run;
pub mod blobs;
mod changes;
pub use changes::changed as changed_parts;
mod context;
pub mod datasets;
mod dispatch;
mod document;
pub mod edit_seam;
mod error;
pub mod facts;
pub mod feed;
mod format;
mod history;
mod ids;
mod memory;
mod model;
mod names;
pub mod numbers;
pub mod outputs;
mod owners;
mod panics;
pub mod problems;
pub mod redline;
mod refresh;
mod refs;
mod registry;
pub mod scales;
mod session;
pub mod sources;
mod stored;
mod undo;

pub use batch::{ReadBatch, ReadOp, MAX_READ_BATCH_CHARS, READ_BATCH};
pub use batch_run::{BatchCommitted, BatchOps, BatchRefused, OpRan};
pub use context::{revision_date, CallCancel, CallContext, CancelToken, FormatHost, LayoutCancel, StoreClock};
pub use dispatch::{CallMade, InBatch};
pub use document::{package_has_part, PackageFormat};
pub use error::{store_error, SessionError};
pub use feed::{FeedAnswer, FeedAsk, FeedBytes, FeedError};
pub use format::{
    no_source, AnyVersion, BatchHold, Deferred, Finished, Format, FormatDoc, FormatRun, FormatSettings, Holding,
    KeptRecords, LockSpent, NewDocument, OpenEnv, OwnFact, ReadTexts, ReadValues, SaveHow, SourceRead, ValueRead,
    WithState,
};
pub use history::{Direction, NumberedStep, Numbers, Undone};
pub use ids::{DocId, DocKind};
pub use memory::{Account, MemoryBudget};
pub use model::{ModelError, PackageDoc, PartChange, PartContent};
pub use ooxml_store::Caller;
pub use owners::{Owners, StepOwner};
pub use redline::{FormatSaved, RedlineAsk, RedlineOpen, RedlineSaved, SaveFacts, HIDDEN_SLIDES};
pub use refresh::{
    AskedBase, FormatRefreshed, HandedBackStep, RefreshAsk, RefreshFrom, Refreshed, RefreshedFrom, TakenBack, REFRESH,
};
pub use refs::{each_declared, CallRefs, RefMap, RefOwner, RefTable, RefsMark, ScopedStep};
pub use registry::{KindRegistrar, Registry};
pub use session::{Opened, Session, SessionConfig, SessionStats};
pub use stored::{Holds, Moved, StepBy, Stored, StoredDoc, UndoScopes};
pub use undo::{ScopedUndo, Undo, UNDO};
