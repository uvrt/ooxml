//! Owns: [`Session::refresh`], another editor's version of an open document coming in
//! (co-authoring refresh, phase 3 CF2): its file, made from a version this session gave (the
//! feed's token, `<session nonce>-<seq>`), committed as one step by that editor, so the
//! changes feed shows it as an ordinary version. This session's steps since that version
//! that touched what it changed are taken back first and named ([`Refreshed::handed_back`]),
//! with who made each, so the host tells those callers; the rest stay. What the format does
//! with the file is its own ([`crate::FormatDoc::refresh`]).
//!
//! What their save was made from is named by a token or by its bytes ([`RefreshFrom`]), and
//! found in this order ([`RefreshedFrom`]): a token of this session's for a version it keeps;
//! else bytes that are a file this session saved (by hash, [`SavedFiles`]) of a version it
//! keeps; else bytes holding what a kept version holds, part by part (the `docProps` stamps
//! a save rewrites set aside), newest first; else bytes of a version this session never had:
//! their change from it merged three ways onto ours, weighing the steps since the newest
//! version another editor's version made, else the oldest kept (none older can be handed
//! back: `history_from`).
//!
//! Must not: refuse a version because of this session's steps (the server's accepted version
//! is the truth; main's ruling for CF2), or read the file itself.

use crate::document::Document;
use crate::format::AnyVersion;
use crate::owners::StepOwner;
use crate::{CallContext, DocId, DocKind, Session, SessionError};
use ooxml_base::Limits;
use serde_json::{Map, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

/// How many files saved of a document are remembered by hash, the newest kept.
const SAVED_KEPT: usize = 32;

/// The tool name another editor's steps are owned by.
pub const REFRESH: &str = "refresh";

/// What another editor's save was made from, as the caller names it: a token, its bytes, or
/// both (a token this session holds wins).
#[derive(Debug, Clone, Default)]
pub struct RefreshFrom<'a> {
    /// A token of this session's changes feed (`<session nonce>-<seq>`).
    pub token: Option<&'a str>,
    /// The bytes of the file their save was made from.
    pub data: Option<Arc<[u8]>>,
}

impl<'a> RefreshFrom<'a> {
    /// Made from the version the token `token` names.
    #[must_use]
    pub fn token(token: &'a str) -> Self {
        Self {
            token: Some(token),
            data: None,
        }
    }

    /// Made from the file `data`.
    #[must_use]
    pub fn data(data: Arc<[u8]>) -> Self {
        Self {
            token: None,
            data: Some(data),
        }
    }
}

/// How the version another editor's save was made from was found ([`RefreshFrom`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshedFrom {
    /// A token of this session's.
    Token,
    /// The bytes of a file this session saved.
    Saved,
    /// Bytes holding what a version this session keeps holds.
    Kept,
    /// Bytes of a version this session never had: merged three ways.
    Foreign,
}

impl RefreshedFrom {
    /// As a reply names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            RefreshedFrom::Token => "token",
            RefreshedFrom::Saved => "saved",
            RefreshedFrom::Kept => "kept",
            RefreshedFrom::Foreign => "foreign",
        }
    }
}

/// The version their save was made from, as a format is asked to take it.
#[derive(Debug, Clone)]
pub enum AskedBase {
    /// A version of this document (the store's seq).
    Version(u64),
    /// A version this document never had, opened ([`crate::FormatDoc::incoming`]): their
    /// change from it is merged onto the head, weighing the steps since the oldest version
    /// kept.
    Foreign(ooxml_opc::Package),
}

/// Another editor's version, as a format is asked to take it in.
#[derive(Clone)]
pub struct RefreshAsk<'a> {
    /// The document's kind.
    pub kind: DocKind,
    /// The other editor, as its steps are named.
    pub editor: &'a str,
    /// The version their save was made from.
    pub base: AskedBase,
    /// Their file.
    pub file: Arc<[u8]>,
    /// The limits to read it within.
    pub limits: Limits,
    /// The session's cache budget, what a base opened for the refresh reserves from.
    pub budget: Arc<dyn ooxml_base::CacheBudget>,
}

/// A step of this session's taken back first, as the format reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenBack {
    /// The state number the step made.
    pub number: u64,
    /// The caller that made it (the store's key), if any.
    pub caller: Option<String>,
    /// The blocks it wrote, by id.
    pub blocks: Vec<String>,
    /// The version the undo that took it back made, and its state number.
    pub undo: (u64, u64),
}

/// What a format made of another editor's version.
#[derive(Clone)]
pub struct FormatRefreshed {
    /// The version it made (the head it found, where it changed nothing).
    pub version: AnyVersion,
    /// Whether it changed the document.
    pub changed: bool,
    /// The parts it changed.
    pub parts: Vec<String>,
    /// The blocks it changed, by id.
    pub blocks: Vec<String>,
    /// The addresses given before it that no longer name what they were given for, each with
    /// that one's address now (`None`: gone).
    pub renumbered: Vec<(String, Option<String>)>,
    /// The steps taken back first, newest first.
    pub handed_back: Vec<TakenBack>,
    /// For a foreign base ([`AskedBase::Foreign`]): the version whose later steps were
    /// weighed (the store's seq); none older could be handed back.
    pub history_from: Option<u64>,
}

/// A step of this session's taken back because another editor's version changed what it
/// touched (or because it was entangled with one that did).
#[derive(Debug, Clone, PartialEq)]
pub struct HandedBackStep {
    /// The state number the step made.
    pub step: u64,
    /// The caller that made it (the store's key), if any.
    pub caller: Option<String>,
    /// The tool that made it, where a tool did.
    pub tool: Option<String>,
    /// The caller's context, as the step's owner keeps it (empty: none).
    pub context: Map<String, Value>,
    /// The blocks it wrote, by id.
    pub blocks: Vec<String>,
    /// The state number of the undo that took it back.
    pub undo: u64,
}

/// What another editor's version did.
#[derive(Debug, Clone, PartialEq)]
pub struct Refreshed {
    /// The version after it (the store's seq): the feed's `version`.
    pub version: u64,
    /// Its state number.
    pub number: u64,
    /// The feed's token for it (`<session nonce>-<seq>`): the base of the next refresh.
    pub token: String,
    /// Whether it changed the document.
    pub changed: bool,
    /// The parts it changed.
    pub parts: Vec<String>,
    /// The blocks it changed, by id.
    pub blocks: Vec<String>,
    /// The addresses this session gave that no longer name what they were given for, each with
    /// that one's address now (`None`: gone); a slide's or a layout's stands for every address
    /// on it.
    pub renumbered: Vec<(String, Option<String>)>,
    /// This session's steps taken back first, newest first.
    pub handed_back: Vec<HandedBackStep>,
    /// How the version their save was made from was found.
    pub base: RefreshedFrom,
    /// For a foreign base: the version whose later steps were weighed (the store's seq);
    /// steps older than it could not be handed back.
    pub history_from: Option<u64>,
}

/// The files saved of a document, by hash, the newest last: what a refresh's base bytes
/// name where they are one of them.
#[derive(Debug, Default)]
pub(crate) struct SavedFiles(Mutex<VecDeque<([u8; 32], u64)>>);

impl SavedFiles {
    /// `data` was saved of the version `seq`.
    pub(crate) fn note(&self, data: &[u8], seq: u64) {
        let hash = *blake3::hash(data).as_bytes();
        let mut saved = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        saved.retain(|(h, _)| *h != hash);
        saved.push_back((hash, seq));
        while saved.len() > SAVED_KEPT {
            saved.pop_front();
        }
    }

    /// The version `data` was saved of, where it is a file saved of this document.
    fn version_of(&self, data: &[u8]) -> Option<u64> {
        let hash = *blake3::hash(data).as_bytes();
        let saved = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        saved.iter().rev().find(|(h, _)| *h == hash).map(|(_, seq)| *seq)
    }
}

impl Session {
    /// Take in another editor's version of the open document `id`: `file`, their file, made
    /// from the version `from` names (a token of this session's feed, `<nonce>-<seq>`, or the
    /// bytes of that file: found as the module says), committed as one step by `editor`. The
    /// steps of this session's since that version that touched what it changed are taken
    /// back first and named.
    ///
    /// # Errors
    /// [`SessionError::NotOpen`]; [`SessionError::RefreshNoBase`] where `from` names
    /// nothing; [`SessionError::RefreshBase`] for a token of another session's, one past the
    /// head, or a version no longer kept with every step after it, where no bytes are given;
    /// [`SessionError::NoRefresh`] where the document's format takes no other editor's
    /// versions; the format's refusal of either file.
    pub fn refresh(
        &self,
        id: &DocId,
        from: &RefreshFrom<'_>,
        file: Arc<[u8]>,
        editor: &str,
        context: &CallContext,
    ) -> Result<Refreshed, SessionError> {
        let document = self.document(id)?;
        let cancel = crate::CallCancel::new(context, &*self.context.cancel, &*self.context.clock);
        if let Err(error) = ooxml_base::Cancel::check(&cancel) {
            self.counts.cancelled.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Err(error.into());
        }
        let (base, mut found) = self.refresh_base(&document, from)?;
        let mut asked = RefreshAsk {
            kind: document.kind,
            editor,
            base,
            file,
            limits: self.context.limits,
            budget: Arc::clone(&self.context.budget),
        };
        let refused = |error| cannot_come_in(error, document.stored().owners());
        let made = match (document.doc.refresh(&asked), &from.data) {
            // the version found let go meanwhile (writers beside it): their bytes, a version
            // this session no longer has, merged three ways
            (Err(SessionError::RefreshBase(_)), Some(data)) if matches!(asked.base, AskedBase::Version(_)) => {
                asked.base = AskedBase::Foreign(document.doc.incoming(Arc::clone(data), &self.context.limits)?);
                found = RefreshedFrom::Foreign;
                document.doc.refresh(&asked).map_err(refused)?
            }
            (made, _) => made.map_err(refused)?,
        };
        let stored = document.stored();
        let handed_back = made
            .handed_back
            .into_iter()
            .map(|taken| {
                let owner = stored.owners().of(taken.number);
                HandedBackStep {
                    step: taken.number,
                    caller: taken.caller,
                    tool: owner.as_ref().map(|o| o.tool.to_string()),
                    context: owner.map(|o| (*o.context).clone()).unwrap_or_default(),
                    blocks: taken.blocks,
                    undo: taken.undo.1,
                }
            })
            .collect();
        let (version, number) = (made.version.seq(), made.version.number());
        if made.changed {
            let owner = StepOwner::of(REFRESH, &another_editor(editor, context));
            stored.arrived_step(version, number, owner);
        }
        Ok(Refreshed {
            version,
            number,
            token: format!("{}-{version}", self.nonce),
            changed: made.changed,
            parts: made.parts,
            blocks: made.blocks,
            renumbered: made.renumbered,
            handed_back,
            base: found,
            history_from: made.history_from,
        })
    }

    /// The version `from` names, and how it was found: a token of this session's kept; else
    /// `from`'s bytes as a file this session saved of a version it keeps, as what such a
    /// version holds part by part (newest first, the `docProps` stamps a save rewrites set
    /// aside), or a version it never had.
    fn refresh_base(
        &self,
        document: &Document,
        from: &RefreshFrom<'_>,
    ) -> Result<(AskedBase, RefreshedFrom), SessionError> {
        let stored = document.stored();
        let token = from.token.map(|token| self.base_of(token, document.head().seq()));
        let Some(data) = &from.data else {
            return match token {
                // (one no longer kept: the format names it)
                Some(seq) => Ok((AskedBase::Version(seq?), RefreshedFrom::Token)),
                None => Err(SessionError::RefreshNoBase),
            };
        };
        if let Some(Ok(seq)) = token {
            if stored.kept(seq) {
                return Ok((AskedBase::Version(seq), RefreshedFrom::Token));
            }
        }
        if let Some(seq) = document.saved.version_of(data).filter(|seq| stored.kept(*seq)) {
            return Ok((AskedBase::Version(seq), RefreshedFrom::Saved));
        }
        let base = document.doc.incoming(Arc::clone(data), &self.context.limits)?;
        let stamp = |name: &str| name.starts_with("docProps/");
        let kept = stored.kept_versions();
        let found = base
            .same_content_in(kept.iter().map(AnyVersion::package), stamp)
            .and_then(|index| kept.get(index));
        Ok(match found {
            Some(version) => (AskedBase::Version(version.seq()), RefreshedFrom::Kept),
            None => (AskedBase::Foreign(base), RefreshedFrom::Foreign),
        })
    }

    /// The seq a refresh's `base` token names: this session's, at or below `head`.
    fn base_of(&self, base: &str, head: u64) -> Result<u64, SessionError> {
        // the feed's own reading of its tokens (a deck's field key, `~<hash>`, set aside)
        match crate::feed::since_seq(base, &self.nonce) {
            Some(seq) if seq <= head => Ok(seq),
            _ => Err(SessionError::RefreshBase(format!(
                "{base:?} is not a version this session gave"
            ))),
        }
    }
}

/// A refresh's refusal: a step of this session's their version meets, which later changes
/// keep from being taken back first, said with what the application can do; any other as it is.
fn cannot_come_in(error: SessionError, owners: &crate::Owners) -> SessionError {
    let SessionError::Entangled { step, .. } = &error else {
        return error;
    };
    let tool = owners
        .of(*step)
        .map_or_else(|| "library".to_owned(), |o| o.tool.to_string());
    let message = format!(
        "their version cannot come in: it meets this session's change ({tool}, version {step}), which cannot be \
         taken back first without what came after it. Nothing changed. Open their file as a document of its own \
         and make this session's changes there"
    );
    SessionError::Refused(error.to_tool_error().with_message(message))
}

/// The context another editor's step is owned with: the editor as its caller.
fn another_editor(editor: &str, context: &CallContext) -> CallContext {
    let mut fields = Map::new();
    fields.insert("editor".to_owned(), Value::from(editor));
    CallContext {
        caller: ooxml_store::Caller::foreign(editor),
        caller_context: Some(Arc::new(fields)),
        ..context.clone()
    }
}
